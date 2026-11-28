//! `http` — Transport-free [`dispatch_labeler`] and hand-rolled `hyper` 1.x HTTP
//! server for `GET /.well-known/did.json` and `GET /xrpc/com.atproto.label.queryLabels`.

use std::convert::Infallible;
use std::net::{SocketAddr, TcpListener as StdTcpListener};
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use http_body_util::Full;
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use labeler_domain::{
    labeler_did_document, materialize_labels, query_labels, LabelSigningKey, LabelerConfig,
    QueryLabelsRequest,
};
use lexicon::bsky_labeler::{XrpcErrorDto, DID_WEB_WELL_KNOWN_PATH, QUERY_LABELS_NSID};
use ports::LabelClaimReadPort;
use tokio::net::TcpListener;
use tokio::sync::Semaphore;

/// Maximum concurrent HTTP connections served simultaneously.
pub const MAX_CONCURRENT_CONNECTIONS: usize = 64;

/// Maximum time a connection may take to send request headers or idle on keep-alive.
pub const HEADER_READ_TIMEOUT: Duration = Duration::from_secs(10);

/// Closed route table for the Bluesky Philosophy Labeler (Core-2 / K2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LabelerRoute {
    /// `GET /.well-known/did.json`
    DidDocument,
    /// `GET /xrpc/com.atproto.label.queryLabels`
    QueryLabels,
    /// Any other method or path.
    NotFound,
}

/// Match an HTTP method and path against the closed labeler route table.
#[must_use]
pub fn labeler_route(method: &str, path: &str) -> LabelerRoute {
    if method != "GET" {
        return LabelerRoute::NotFound;
    }
    if path == DID_WEB_WELL_KNOWN_PATH {
        return LabelerRoute::DidDocument;
    }
    match path.strip_prefix("/xrpc/") {
        Some(nsid) if nsid == QUERY_LABELS_NSID => LabelerRoute::QueryLabels,
        _ => LabelerRoute::NotFound,
    }
}

/// Transport-free HTTP request passed to [`dispatch_labeler`].
#[derive(Debug, Clone, Copy)]
pub struct LabelerHttpRequest<'a> {
    pub method: &'a str,
    pub path: &'a str,
    pub query: Option<&'a str>,
}

/// Transport-free HTTP response returned by [`dispatch_labeler`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelerHttpResponse {
    pub status: u16,
    pub content_type: &'static str,
    pub body: Bytes,
}

/// Transport-free dispatcher for `/.well-known/did.json` and
/// `/xrpc/com.atproto.label.queryLabels`.
///
/// Validates all query parameters BEFORE invoking `reads.read_claims_snapshot()`
/// so invalid requests fail closed with HTTP 400 `XrpcErrorDto` and zero store
/// reads (L5 / B1 / Y1).
pub fn dispatch_labeler(
    request: LabelerHttpRequest<'_>,
    config: &LabelerConfig,
    signing_key: &LabelSigningKey,
    reads: &dyn LabelClaimReadPort,
) -> LabelerHttpResponse {
    match labeler_route(request.method, request.path) {
        LabelerRoute::DidDocument => {
            let doc = labeler_did_document(config, &signing_key.verifying_key());
            json_response(200, &doc)
        }
        LabelerRoute::QueryLabels => handle_query_labels(request.query, config, signing_key, reads),
        LabelerRoute::NotFound => xrpc_error_response(404, "NotFound", "route not found"),
    }
}

fn handle_query_labels(
    raw_query: Option<&str>,
    config: &LabelerConfig,
    signing_key: &LabelSigningKey,
    reads: &dyn LabelClaimReadPort,
) -> LabelerHttpResponse {
    let parsed_request = match parse_query_labels_params(raw_query) {
        Ok(req) => req,
        Err(message) => return xrpc_error_response(400, "InvalidRequest", &message),
    };

    let claims = match reads.read_claims_snapshot() {
        Ok(claims) => claims,
        Err(_err) => {
            return xrpc_error_response(500, "IndexUnavailable", "index unavailable");
        }
    };

    let signed_labels = match materialize_labels(config.did(), &claims, signing_key) {
        Ok(labels) => labels,
        Err(err) => {
            return xrpc_error_response(500, "InternalServerError", &err.to_string());
        }
    };

    let page = query_labels(&signed_labels, &parsed_request);
    json_response(200, &page.to_dto())
}

/// Parse raw URL query parameters into a validated [`QueryLabelsRequest`] (K4 / L5).
fn parse_query_labels_params(raw_query: Option<&str>) -> Result<QueryLabelsRequest, String> {
    let mut uri_patterns: Vec<String> = Vec::new();
    let mut sources: Vec<String> = Vec::new();
    let mut limit: Option<u32> = None;
    let mut cursor: Option<String> = None;

    if let Some(q) = raw_query {
        for pair in q.split('&').filter(|segment| !segment.is_empty()) {
            let (raw_key, raw_val) = pair.split_once('=').unwrap_or((pair, ""));
            let key = percent_decode(raw_key)
                .ok_or_else(|| "malformed percent-encoding in query parameter key".to_string())?;
            let val = percent_decode(raw_val).ok_or_else(|| {
                format!("malformed percent-encoding in query parameter `{key}`")
            })?;
            match key.as_str() {
                "uriPatterns" => uri_patterns.push(val),
                "sources" => sources.push(val),
                "limit" => {
                    if limit.is_some() {
                        return Err("duplicate `limit` query parameter".to_string());
                    }
                    let parsed = val.parse::<u32>().map_err(|_| {
                        format!("invalid limit {val:?}: expected integer in 1..=250")
                    })?;
                    limit = Some(parsed);
                }
                "cursor" => {
                    if cursor.is_some() {
                        return Err("duplicate `cursor` query parameter".to_string());
                    }
                    cursor = Some(val);
                }
                _ => {}
            }
        }
    }

    QueryLabelsRequest::parse(&uri_patterns, &sources, limit, cursor.as_deref())
        .map_err(|err| err.to_string())
}

fn percent_decode(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' => {
                if i + 2 >= bytes.len() {
                    return None;
                }
                let hi = hex_nibble(bytes[i + 1])?;
                let lo = hex_nibble(bytes[i + 2])?;
                out.push((hi << 4) | lo);
                i += 3;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn json_response<T: serde::Serialize>(status: u16, payload: &T) -> LabelerHttpResponse {
    match serde_json::to_vec(payload) {
        Ok(bytes) => LabelerHttpResponse {
            status,
            content_type: "application/json",
            body: Bytes::from(bytes),
        },
        Err(err) => xrpc_error_response(
            500,
            "InternalServerError",
            &format!("failed to serialize JSON response: {err}"),
        ),
    }
}

fn xrpc_error_response(status: u16, error: &str, message: &str) -> LabelerHttpResponse {
    let dto = XrpcErrorDto {
        error: error.to_string(),
        message: message.to_string(),
    };
    let body = serde_json::to_vec(&dto)
        .unwrap_or_else(|_| br#"{"error":"InternalServerError","message":"error"}"#.to_vec());
    LabelerHttpResponse {
        status,
        content_type: "application/json",
        body: Bytes::from(body),
    }
}

/// Errors returned when binding or serving [`LabelerServer`].
#[derive(Debug, thiserror::Error)]
pub enum LabelerServerError {
    #[error("WHAT: failed to bind labeler HTTP listener on {addr}; WHY: {detail}; HOW: choose an available bind address/port")]
    BindFailed { addr: SocketAddr, detail: String },

    #[error("WHAT: labeler HTTP server failed; WHY: {detail}; HOW: inspect listener state and OS socket limits")]
    ServeFailed { detail: String },
}

/// Hand-rolled `hyper` 1.x HTTP server for `openlore-labeler` (K6).
pub struct LabelerServer {
    listener: StdTcpListener,
    local_addr: SocketAddr,
    config: Arc<LabelerConfig>,
    signing_key: Arc<LabelSigningKey>,
    reads: Arc<dyn LabelClaimReadPort>,
}

impl LabelerServer {
    /// Synchronously bind the TCP listener so callers can inspect [`Self::local_addr`]
    /// before driving [`Self::serve`].
    pub fn bind(
        addr: SocketAddr,
        config: LabelerConfig,
        signing_key: LabelSigningKey,
        reads: Arc<dyn LabelClaimReadPort>,
    ) -> Result<Self, LabelerServerError> {
        let listener =
            StdTcpListener::bind(addr).map_err(|err| LabelerServerError::BindFailed {
                addr,
                detail: err.to_string(),
            })?;
        listener
            .set_nonblocking(true)
            .map_err(|err| LabelerServerError::BindFailed {
                addr,
                detail: err.to_string(),
            })?;
        let local_addr = listener
            .local_addr()
            .map_err(|err| LabelerServerError::BindFailed {
                addr,
                detail: err.to_string(),
            })?;
        Ok(Self {
            listener,
            local_addr,
            config: Arc::new(config),
            signing_key: Arc::new(signing_key),
            reads,
        })
    }

    /// Actual bound socket address (useful when binding `:0`).
    #[must_use]
    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// Run the `hyper` 1.x HTTP/1.1 accept loop.
    pub async fn serve(self) -> Result<(), LabelerServerError> {
        let listener =
            TcpListener::from_std(self.listener).map_err(|err| LabelerServerError::ServeFailed {
                detail: format!("adopt nonblocking listener into tokio: {err}"),
            })?;
        let semaphore = Arc::new(Semaphore::new(MAX_CONCURRENT_CONNECTIONS));

        loop {
            let permit = semaphore
                .clone()
                .acquire_owned()
                .await
                .map_err(|err| LabelerServerError::ServeFailed {
                    detail: format!("connection semaphore closed: {err}"),
                })?;
            let (stream, _peer) = match listener.accept().await {
                Ok(conn) => conn,
                Err(_err) => {
                    drop(permit);
                    continue;
                }
            };

            let config = Arc::clone(&self.config);
            let signing_key = Arc::clone(&self.signing_key);
            let reads = Arc::clone(&self.reads);

            tokio::task::spawn(async move {
                let _permit = permit;
                let io = TokioIo::new(stream);
                let service = service_fn(move |req: Request<Incoming>| {
                    let config = Arc::clone(&config);
                    let signing_key = Arc::clone(&signing_key);
                    let reads = Arc::clone(&reads);
                    async move {
                        let method = req.method().as_str().to_string();
                        let path = req.uri().path().to_string();
                        let query = req.uri().query().map(str::to_string);

                        let answer = tokio::task::spawn_blocking(move || {
                            dispatch_labeler(
                                LabelerHttpRequest {
                                    method: &method,
                                    path: &path,
                                    query: query.as_deref(),
                                },
                                &config,
                                &signing_key,
                                reads.as_ref(),
                            )
                        })
                        .await
                        .unwrap_or_else(|_| {
                            xrpc_error_response(
                                500,
                                "InternalServerError",
                                "labeler worker task failed",
                            )
                        });

                        let status = StatusCode::from_u16(answer.status)
                            .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
                        let response = Response::builder()
                            .status(status)
                            .header("content-type", answer.content_type)
                            .body(Full::new(answer.body))
                            .unwrap_or_else(|_| {
                                Response::builder()
                                    .status(StatusCode::INTERNAL_SERVER_ERROR)
                                    .body(Full::new(Bytes::from_static(b"internal error")))
                                    .expect("fallback response")
                            });
                        Ok::<_, Infallible>(response)
                    }
                });

                let _ = hyper::server::conn::http1::Builder::new()
                    .timer(TokioTimer::new())
                    .header_read_timeout(HEADER_READ_TIMEOUT)
                    .serve_connection(io, service)
                    .await;
            });
        }
    }
}
