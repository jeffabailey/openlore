//! Crafter-owned (step 06-01): what moto cannot play. A loopback server gives the
//! adapter a trickling body, a short body, a refusal, an outage and a silent store,
//! so these checks need no moto.
//!
//! Layer 3 (real HTTP), example-only: they verify the wiring between the SDK's
//! answers and the pure mapping in `s3.rs`, which holds the properties.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use adapter_s3_index_object::{
    S3IndexObjectAdapter, S3Location, SsmLocation, SsmRepoDidListAdapter, StoreCall,
    WRITE_PROBE_KEY,
};
use ports::{
    HeadOutcome, IndexObjectError, IndexObjectReadPort, IndexObjectWritePort, LastPass,
    ProbeOutcome, ProbeRefusalReason, PublishMetadata, PublishOutcome, RepoDidListSourcePort,
    WriteCondition,
};

const LIMIT: Duration = Duration::from_secs(35);
const TWO_SECONDS: Duration = Duration::from_secs(2);
const THREE_SECONDS: Duration = Duration::from_secs(3);
const FIVE_SECONDS: Duration = Duration::from_secs(5);
/// A budget's overrun: scheduling, and the connection closing.
const MARGIN: Duration = Duration::from_secs(2);

const NO_SUCH_KEY: &str = "<Error><Code>NoSuchKey</Code></Error>";
const NO_SUCH_BUCKET: &str = "<Error><Code>NoSuchBucket</Code></Error>";

/// One request as the store saw it, with the header names lowercased.
struct Seen {
    head: String,
    /// The request's own body, as text (the delete request's XML).
    body: String,
}

impl Seen {
    fn method(&self) -> &str {
        self.head.split(' ').next().unwrap_or_default()
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.head
            .lines()
            .find_map(|line| line.strip_prefix(&format!("{name}: ")))
    }
}

/// Read one request, whatever its framing asks for.
fn read_request(stream: &mut TcpStream) -> Option<Seen> {
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 4096];
    let end = loop {
        if let Some(end) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
            break end + 4;
        }
        let read = stream.read(&mut chunk).ok()?;
        if read == 0 {
            return None;
        }
        bytes.extend_from_slice(&chunk[..read]);
    };
    let raw = String::from_utf8_lossy(&bytes[..end]).into_owned();
    let head = raw
        .lines()
        .map(|line| match line.split_once(": ") {
            Some((name, value)) => format!("{}: {value}", name.to_lowercase()),
            None => line.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n");
    let seen = Seen {
        head,
        body: String::new(),
    };
    if seen.header("expect").is_some() {
        stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").ok()?;
    }
    let length: usize = seen
        .header("content-length")
        .and_then(|length| length.parse().ok())
        .unwrap_or(0);
    let mut left = (end + length).saturating_sub(bytes.len());
    while left > 0 {
        let read = stream.read(&mut chunk).ok()?;
        if read == 0 {
            return None;
        }
        bytes.extend_from_slice(&chunk[..read]);
        left = left.saturating_sub(read);
    }
    Some(Seen {
        body: String::from_utf8_lossy(&bytes[end..]).into_owned(),
        ..seen
    })
}

fn answer_with(stream: &mut TcpStream, status: &str, headers: &[&str], body: &str) {
    let headers: String = headers.iter().map(|line| format!("{line}\r\n")).collect();
    let answer = format!(
        "HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(answer.as_bytes());
}

/// A store that hands each request to `respond`, one per connection.
struct LoopbackStore {
    endpoint: String,
    requests: Arc<Mutex<Vec<(String, String)>>>,
}

impl LoopbackStore {
    fn answering(respond: impl Fn(&Seen, &mut TcpStream) + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind the store");
        let endpoint = format!("http://{}", listener.local_addr().expect("address"));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let recorded = requests.clone();
        let respond = Arc::new(respond);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (respond, recorded) = (respond.clone(), recorded.clone());
                thread::spawn(move || {
                    let mut stream = stream;
                    if let Some(seen) = read_request(&mut stream) {
                        recorded
                            .lock()
                            .expect("log")
                            .push((seen.head.clone(), seen.body.clone()));
                        respond(&seen, &mut stream);
                    }
                });
            }
        });
        Self { endpoint, requests }
    }

    fn requests(&self) -> Vec<Seen> {
        let log = self.requests.lock().expect("log");
        log.iter()
            .map(|(head, body)| Seen {
                head: head.clone(),
                body: body.clone(),
            })
            .collect()
    }

    fn set_credentials() {
        for (key, value) in [
            ("AWS_ACCESS_KEY_ID", "testing"),
            ("AWS_SECRET_ACCESS_KEY", "testing"),
        ] {
            std::env::set_var(key, value);
        }
    }

    async fn did_list(&self) -> SsmRepoDidListAdapter {
        Self::set_credentials();
        SsmRepoDidListAdapter::connect(SsmLocation {
            region: "us-east-1".to_string(),
            endpoint_url: Some(self.endpoint.clone()),
            parameter: "/openlore/test/repo-dids".to_string(),
        })
        .await
        .expect("connect")
    }

    async fn adapter(&self) -> S3IndexObjectAdapter {
        Self::set_credentials();
        S3IndexObjectAdapter::connect(S3Location {
            region: "us-east-1".to_string(),
            endpoint_url: Some(self.endpoint.clone()),
            bucket: "openlore-index-test".to_string(),
            index_key: "index/index.duckdb".to_string(),
            last_pass_key: "index/last-pass.json".to_string(),
        })
        .await
        .expect("connect")
    }
}

/// Headers, then a byte every 200 ms for as long as the client stays.
fn trickle(stream: &mut TcpStream) {
    let head = "HTTP/1.1 200 OK\r\nETag: \"e\"\r\nContent-Length: 100000\r\n\r\n";
    let _ = stream.write_all(head.as_bytes());
    while stream.write_all(b"x").is_ok() {
        let _ = stream.flush();
        thread::sleep(Duration::from_millis(200));
    }
}

fn metadata() -> PublishMetadata {
    PublishMetadata {
        published_at: "2026-10-27T14:00:02Z".to_string(),
        pass_id: "pass-1".to_string(),
    }
}

fn file_holding(dir: &Path, bytes: &[u8]) -> std::path::PathBuf {
    let file = dir.join("index.duckdb");
    std::fs::write(&file, bytes).expect("a file to publish");
    file
}

/// FROM 01-07: 5 bytes a second outlasts neither the operation timeout, which
/// ended at the headers, nor the stall check, so only the fetch's own bound stops
/// this.
#[tokio::test]
async fn a_body_that_trickles_past_the_budget_fails_and_leaves_no_file() {
    let store = LoopbackStore::answering(|_, stream| trickle(stream));
    let adapter = store.adapter().await.fetching_as(StoreCall::Reload);
    let scratch = tempfile::tempdir().expect("scratch");
    let dest = scratch.path().join("copy.duckdb");
    let started = Instant::now();

    let fetched = adapter.fetch_to(&dest).await;

    let took = started.elapsed();
    assert!(
        matches!(fetched, Err(IndexObjectError::Unavailable { .. })),
        "{fetched:?}"
    );
    assert!(took < THREE_SECONDS + MARGIN, "{took:?}");
    assert!(took >= THREE_SECONDS - MARGIN, "{took:?}");
    assert!(!dest.exists());
}

/// FROM 05-02: the probe's 23 s worst case depends on this.
#[tokio::test]
async fn a_pass_record_that_trickles_past_three_seconds_is_an_error() {
    let store = LoopbackStore::answering(|_, stream| trickle(stream));
    let adapter = store.adapter().await;
    let started = Instant::now();

    let read = adapter.get_last_pass().await;

    assert!(read.is_err(), "{read:?}");
    assert!(
        started.elapsed() < THREE_SECONDS + MARGIN,
        "{:?}",
        started.elapsed()
    );
}

/// FROM 04-08: chunked framing ends cleanly, so HTTP sees nothing wrong with a body
/// shorter than the Content-Length that described the object. The SDK refuses this
/// one before `whole_body` sees it; a property in `s3.rs` holds that check itself.
#[tokio::test]
async fn a_body_shorter_than_the_object_is_a_failed_fetch_and_leaves_no_file() {
    let store = LoopbackStore::answering(|_, stream| {
        let _ = stream.write_all(
            b"HTTP/1.1 200 OK\r\nETag: \"e\"\r\nContent-Length: 10\r\n\
              Transfer-Encoding: chunked\r\nConnection: close\r\n\r\n5\r\nhello\r\n0\r\n\r\n",
        );
    });
    let adapter = store.adapter().await;
    let scratch = tempfile::tempdir().expect("scratch");
    let dest = scratch.path().join("copy.duckdb");

    let fetched = adapter.fetch_to(&dest).await;

    assert!(
        matches!(fetched, Err(IndexObjectError::Unavailable { .. })),
        "{fetched:?}"
    );
    assert!(!dest.exists());
}

/// The connection dropping part way is the other way a body comes up short.
#[tokio::test]
async fn a_body_cut_off_part_way_is_a_failed_fetch_and_leaves_no_file() {
    let store = LoopbackStore::answering(|_, stream| {
        let _ =
            stream.write_all(b"HTTP/1.1 200 OK\r\nETag: \"e\"\r\nContent-Length: 10\r\n\r\nhello");
    });
    let adapter = store.adapter().await;
    let scratch = tempfile::tempdir().expect("scratch");
    let dest = scratch.path().join("copy.duckdb");

    let fetched = adapter.fetch_to(&dest).await;

    assert!(fetched.is_err(), "{fetched:?}");
    assert!(!dest.exists());
}

/// The download goes to `dest` and nowhere else, in pieces of any size.
#[tokio::test]
async fn a_whole_body_lands_at_dest_alone() {
    let store = LoopbackStore::answering(|_, stream| {
        answer_with(
            stream,
            "200 OK",
            &[
                "ETag: \"e\"",
                "x-amz-meta-published-at: stamp",
                "x-amz-meta-pass-id: pass",
            ],
            "whole index",
        );
    });
    let adapter = store.adapter().await;
    let scratch = tempfile::tempdir().expect("scratch");
    let dest = scratch.path().join("copy.duckdb");

    let fetched = adapter.fetch_to(&dest).await.expect("a fetch");

    let version = fetched.expect("an object");
    assert_eq!(version.size_bytes, 11);
    assert_eq!(version.published_at.as_deref(), Some("stamp"));
    assert_eq!(version.pass_id.as_deref(), Some("pass"));
    assert_eq!(std::fs::read(&dest).expect("the copy"), b"whole index");
    let entries = std::fs::read_dir(scratch.path()).expect("scratch").count();
    assert_eq!(entries, 1);
}

#[tokio::test]
async fn a_file_that_cannot_be_written_is_a_local_failure() {
    let store = LoopbackStore::answering(|_, stream| {
        answer_with(stream, "200 OK", &["ETag: \"e\""], "bytes");
    });
    let adapter = store.adapter().await;
    let scratch = tempfile::tempdir().expect("scratch");

    let fetched = adapter
        .fetch_to(&scratch.path().join("no-such-directory").join("copy"))
        .await;

    assert!(
        matches!(fetched, Err(IndexObjectError::LocalWrite { .. })),
        "{fetched:?}"
    );
}

/// `Absent` only when the key is what is missing: a `HEAD` 404 then asks a `GET`.
#[tokio::test]
async fn a_check_finds_no_index_only_when_the_bucket_is_there() {
    for (body, absent) in [(NO_SUCH_KEY, true), (NO_SUCH_BUCKET, false)] {
        let store = LoopbackStore::answering(move |seen, stream| {
            let body = if seen.method() == "HEAD" { "" } else { body };
            answer_with(stream, "404 Not Found", &[], body);
        });
        let adapter = store.adapter().await;

        let checked = adapter.head().await;

        assert_eq!(
            matches!(checked, Ok(HeadOutcome::Absent)),
            absent,
            "{checked:?}"
        );
        let sent: Vec<String> = store
            .requests()
            .iter()
            .map(|r| r.method().to_string())
            .collect();
        assert_eq!(sent, ["HEAD", "GET"]);
    }
}

/// The mutation note's two: neither reads as an empty start, on any read, and
/// one attempt reaches the store.
#[tokio::test]
async fn a_refusal_and_an_outage_are_never_absent() {
    let cases = [
        ("403 Forbidden", "AccessDenied", true),
        ("500 Internal Server Error", "InternalError", false),
    ];
    for (status, code, refused) in cases {
        let body = format!("<Error><Code>{code}</Code></Error>");
        let store = LoopbackStore::answering(move |_, stream| {
            answer_with(stream, status, &[], &body);
        });
        let adapter = store.adapter().await;
        let scratch = tempfile::tempdir().expect("scratch");

        let checked = adapter.head().await;
        let fetched = adapter.fetch_to(&scratch.path().join("copy")).await;
        let record = adapter.get_last_pass().await;

        for error in [checked.err(), fetched.err(), record.err()] {
            let error = error.expect("a failure");
            assert_eq!(
                matches!(error, IndexObjectError::Refused { .. }),
                refused,
                "{error:?}"
            );
            assert!(error.to_string().contains("service error"), "{error:?}");
        }
        assert_eq!(store.requests().len(), 3, "{status}: one attempt each");
    }
}

/// The publish sends its condition and stamps, and reports the size it published,
/// which the pass's `index_bytes` comes from.
#[tokio::test]
async fn a_publish_reports_the_size_it_sent_under_the_condition_it_was_given() {
    let store = LoopbackStore::answering(|_, stream| {
        answer_with(stream, "200 OK", &["ETag: \"new\""], "");
    });
    let adapter = store.adapter().await;
    let scratch = tempfile::tempdir().expect("scratch");
    let src = file_holding(scratch.path(), b"index bytes");

    let first = adapter
        .publish_if_match(&src, WriteCondition::IfNoneMatch, metadata(), LIMIT)
        .await
        .expect("a publish");
    let second = adapter
        .publish_if_match(
            &src,
            WriteCondition::IfMatch("\"old\"".to_string()),
            metadata(),
            LIMIT,
        )
        .await
        .expect("a publish");

    let PublishOutcome::Published(version) = first else {
        panic!("{first:?}")
    };
    assert_eq!(version.size_bytes, 11);
    assert_eq!(version.etag, "\"new\"");
    assert!(matches!(second, PublishOutcome::Published(_)), "{second:?}");
    let sent = store.requests();
    assert_eq!(sent.len(), 2, "one attempt each");
    assert_eq!(sent[0].header("if-none-match"), Some("*"));
    assert_eq!(sent[0].header("if-match"), None);
    assert_eq!(sent[1].header("if-match"), Some("\"old\""));
    assert_eq!(sent[1].header("if-none-match"), None);
    for request in &sent {
        assert_eq!(
            request.header("x-amz-meta-published-at"),
            Some("2026-10-27T14:00:02Z")
        );
        assert_eq!(request.header("x-amz-meta-pass-id"), Some("pass-1"));
    }
}

#[derive(Clone, Copy)]
enum PublishExpectation {
    Conflict,
    Refused,
    Unavailable,
}

fn assert_publish_outcome(
    status: &str,
    code: &str,
    expected: PublishExpectation,
    published: &Result<PublishOutcome, IndexObjectError>,
    attempts: usize,
) {
    match expected {
        PublishExpectation::Conflict => assert_eq!(
            *published,
            Ok(PublishOutcome::Conflict),
            "WHAT: {status} ({code}) returned {published:?} instead of Ok(PublishOutcome::Conflict); \
             WHY: conditional write conflicts must be classified as lost-update conflicts, not store failures; \
             HOW: map HTTP 412 and HTTP 409 ConditionalRequestConflict to Conflict"
        ),
        PublishExpectation::Refused => assert!(
            matches!(published, Err(IndexObjectError::Refused { .. })),
            "WHAT: {status} ({code}) returned {published:?} instead of Err(Refused); \
             WHY: non-conflict 4xx store rejections must surface as store failures, never as lost-update conflicts; \
             HOW: keep non-ConditionalRequestConflict 409 and 403 mapped to Refused"
        ),
        PublishExpectation::Unavailable => assert!(
            matches!(published, Err(IndexObjectError::Unavailable { .. })),
            "WHAT: {status} ({code}) returned {published:?} instead of Err(Unavailable); \
             WHY: 5xx store outages must surface as store failures, never as lost-update conflicts; \
             HOW: keep 500 mapped to Unavailable"
        ),
    }
    assert_eq!(
        attempts, 1,
        "WHAT: {status} ({code}) sent {attempts} requests instead of 1; \
         WHY: conditional publishes must not retry; \
         HOW: keep max_attempts at 1 for publish calls"
    );
}

#[tokio::test]
async fn conditional_publish_reports_conflict_for_precondition_and_concurrent_conflict_and_fails_other_errors(
) {
    let cases: [(&str, Option<&str>, PublishExpectation); 6] = [
        (
            "412 Precondition Failed",
            Some("PreconditionFailed"),
            PublishExpectation::Conflict,
        ),
        (
            "409 Conflict",
            Some("ConditionalRequestConflict"),
            PublishExpectation::Conflict,
        ),
        (
            "409 Conflict",
            Some("OperationAborted"),
            PublishExpectation::Refused,
        ),
        ("409 Conflict", None, PublishExpectation::Refused),
        (
            "403 Forbidden",
            Some("AccessDenied"),
            PublishExpectation::Refused,
        ),
        (
            "500 Internal Server Error",
            Some("InternalError"),
            PublishExpectation::Unavailable,
        ),
    ];
    let conditions = [
        WriteCondition::IfNoneMatch,
        WriteCondition::IfMatch("\"old\"".to_string()),
    ];
    for condition in conditions {
        for (status, code, expected) in cases {
            let body = code
                .map(|c| format!("<Error><Code>{c}</Code></Error>"))
                .unwrap_or_default();
            let store = LoopbackStore::answering(move |_, stream| {
                answer_with(stream, status, &[], &body);
            });
            let adapter = store.adapter().await;
            let scratch = tempfile::tempdir().expect("scratch");
            let src = file_holding(scratch.path(), b"index bytes");

            let published = adapter
                .publish_if_match(&src, condition.clone(), metadata(), LIMIT)
                .await;

            assert_publish_outcome(
                status,
                code.unwrap_or("<none>"),
                expected,
                &published,
                store.requests().len(),
            );
        }
    }
}

/// D-STZ-40a: the narrowed limit is what holds a silent store, not the 35 s.
#[tokio::test]
async fn a_publish_stops_at_the_limit_it_is_given() {
    let store = LoopbackStore::answering(|_, _| thread::sleep(Duration::from_secs(60)));
    let adapter = store.adapter().await;
    let scratch = tempfile::tempdir().expect("scratch");
    let src = file_holding(scratch.path(), b"index bytes");
    let started = Instant::now();

    let published = adapter
        .publish_if_match(
            &src,
            WriteCondition::IfNoneMatch,
            metadata(),
            Duration::from_secs(1),
        )
        .await;

    assert!(
        matches!(published, Err(IndexObjectError::Unavailable { .. })),
        "{published:?}"
    );
    assert!(started.elapsed() < MARGIN * 2, "{:?}", started.elapsed());
}

/// D-STZ-40a: no time left is `publish_failed` at once, with nothing sent.
#[tokio::test]
async fn a_publish_with_no_time_left_fails_and_sends_nothing() {
    let store = LoopbackStore::answering(|_, stream| {
        answer_with(stream, "200 OK", &["ETag: \"new\""], "");
    });
    let adapter = store.adapter().await;
    let scratch = tempfile::tempdir().expect("scratch");
    let src = file_holding(scratch.path(), b"index bytes");

    let published = adapter
        .publish_if_match(
            &src,
            WriteCondition::IfNoneMatch,
            metadata(),
            Duration::ZERO,
        )
        .await;

    assert!(
        matches!(published, Err(IndexObjectError::Unavailable { .. })),
        "{published:?}"
    );
    assert!(store.requests().is_empty());
}

#[tokio::test]
async fn a_file_that_will_not_read_is_a_local_failure_and_sends_nothing() {
    let store = LoopbackStore::answering(|_, stream| {
        answer_with(stream, "200 OK", &["ETag: \"new\""], "");
    });
    let adapter = store.adapter().await;
    let scratch = tempfile::tempdir().expect("scratch");

    let published = adapter
        .publish_if_match(
            &scratch.path().join("never-written"),
            WriteCondition::IfNoneMatch,
            metadata(),
            LIMIT,
        )
        .await;

    assert!(
        matches!(published, Err(IndexObjectError::LocalWrite { .. })),
        "{published:?}"
    );
    assert!(store.requests().is_empty());
}

#[tokio::test]
async fn a_pass_record_that_is_refused_is_a_failure_and_goes_to_its_own_key() {
    for (status, refused) in [
        ("200 OK", None),
        ("403 Forbidden", Some(true)),
        ("500 Oops", Some(false)),
    ] {
        let store = LoopbackStore::answering(move |_, stream| {
            answer_with(stream, status, &[], "");
        });
        let adapter = store.adapter().await;

        let recorded = adapter
            .put_last_pass(&LastPass {
                pass_id: "pass-1".to_string(),
                exit_code: 0,
                finished_at: "2026-10-27T14:15:01Z".to_string(),
                published: false,
                index_published_at: None,
                older_versions_deleted_for: None,
            })
            .await;

        match refused {
            None => assert_eq!(recorded, Ok(())),
            Some(true) => assert!(matches!(recorded, Err(IndexObjectError::Refused { .. }))),
            Some(false) => assert!(matches!(
                recorded,
                Err(IndexObjectError::Unavailable { .. })
            )),
        }
        let sent = store.requests();
        assert_eq!(sent.len(), 1, "{status}: one attempt");
        assert!(
            sent[0].head.contains("/index/last-pass.json"),
            "{}",
            sent[0].head
        );
    }
}

/// RIO-2 against moto proves the record's round trip, but CI's `test` job has no
/// moto: this holds the key each way, and what the record is sent as.
#[tokio::test]
async fn a_pass_record_is_json_at_its_own_key_both_ways() {
    const STORED: &str = r#"{"pass_id":"pass-1","exit_code":0,"finished_at":"2026-10-27T14:15:01Z","published":false,"index_published_at":null}"#;
    let store = LoopbackStore::answering(|seen, stream| {
        let body = if seen.method() == "GET" { STORED } else { "" };
        answer_with(stream, "200 OK", &[], body);
    });
    let adapter = store.adapter().await;
    let record = LastPass {
        pass_id: "pass-1".to_string(),
        exit_code: 0,
        finished_at: "2026-10-27T14:15:01Z".to_string(),
        published: false,
        index_published_at: None,
        older_versions_deleted_for: None,
    };

    let written = adapter.put_last_pass(&record).await;
    let read = adapter.get_last_pass().await;

    assert_eq!(written, Ok(()));
    assert_eq!(read, Ok(Some(record)));
    let sent = store.requests();
    assert_eq!(sent[0].method(), "PUT");
    assert_eq!(sent[0].header("content-type"), Some("application/json"));
    assert_eq!(sent[1].method(), "GET");
    for request in &sent {
        assert!(
            request.head.contains("/index/last-pass.json"),
            "{}",
            request.head
        );
    }
}

/// A connection that is taken and never answered.
fn hold_silently(stream: &mut TcpStream) {
    let mut held = [0u8; 1];
    let _ = stream.read(&mut held);
}

/// Init's way in: sync, on a blocking thread of the running runtime.
async fn read_probe_as_init_runs_it(adapter: &Arc<S3IndexObjectAdapter>) -> ProbeOutcome {
    let adapter = Arc::clone(adapter);
    tokio::task::spawn_blocking(move || IndexObjectReadPort::probe(adapter.as_ref()))
        .await
        .expect("the probe answered")
}

/// The same HEAD and GET as `head`: an empty store passes, a missing one refuses.
#[tokio::test]
async fn a_read_probe_passes_on_a_reachable_store_and_refuses_a_missing_one() {
    for (body, reachable) in [(NO_SUCH_KEY, true), (NO_SUCH_BUCKET, false)] {
        let store = LoopbackStore::answering(move |seen, stream| {
            let body = if seen.method() == "HEAD" { "" } else { body };
            answer_with(stream, "404 Not Found", &[], body);
        });
        let adapter = Arc::new(store.adapter().await);

        let outcome = read_probe_as_init_runs_it(&adapter).await;

        let refused = matches!(
            outcome,
            ProbeOutcome::Refused {
                reason: ProbeRefusalReason::IndexObjectUnusable,
                ..
            }
        );
        assert_eq!(refused, !reachable, "{outcome:?}");
        assert_eq!(matches!(outcome, ProbeOutcome::Ok), reachable);
        let sent: Vec<String> = store
            .requests()
            .iter()
            .map(|r| r.method().to_string())
            .collect();
        assert_eq!(sent, ["HEAD", "GET"]);
    }
}

#[tokio::test]
async fn a_read_probe_refuses_a_store_that_refuses_it_after_one_attempt() {
    let store = LoopbackStore::answering(|_, stream| {
        answer_with(stream, "403 Forbidden", &[], "");
    });
    let adapter = Arc::new(store.adapter().await);

    let outcome = read_probe_as_init_runs_it(&adapter).await;

    assert!(
        matches!(outcome, ProbeOutcome::Refused { .. }),
        "{outcome:?}"
    );
    assert_eq!(store.requests().len(), 1);
}

/// § Timeouts: the probe has 2 s of its own, not the freshness check's 1 s.
#[tokio::test]
async fn a_silent_store_refuses_a_read_probe_at_its_two_seconds() {
    let store = LoopbackStore::answering(|_, stream| hold_silently(stream));
    let adapter = Arc::new(store.adapter().await);
    let started = Instant::now();

    let outcome = read_probe_as_init_runs_it(&adapter).await;

    let took = started.elapsed();
    assert!(
        matches!(outcome, ProbeOutcome::Refused { .. }),
        "{outcome:?}"
    );
    assert!(took >= TWO_SECONDS - Duration::from_millis(200), "{took:?}");
    assert!(took < TWO_SECONDS + MARGIN, "{took:?}");
}

/// § Timeouts: a warm search waits 1 s for this, so a reload's 3 s is too long. The
/// bound sits between the two, as `MARGIN` would let the 3 s through.
#[tokio::test]
async fn a_silent_store_fails_a_freshness_check_before_a_reloads_budget() {
    let store = LoopbackStore::answering(|_, stream| hold_silently(stream));
    let adapter = store.adapter().await;
    let started = Instant::now();

    let checked = adapter.head().await;

    let took = started.elapsed();
    assert!(
        matches!(checked, Err(IndexObjectError::Unavailable { .. })),
        "{checked:?}"
    );
    assert!(
        took < THREE_SECONDS - Duration::from_millis(500),
        "{took:?}"
    );
}

/// § Timeouts: the record's 5 s is part of what a publish leaves over (D-STZ-40a).
#[tokio::test]
async fn a_silent_store_fails_a_pass_record_write_at_its_five_seconds() {
    let store = LoopbackStore::answering(|_, stream| hold_silently(stream));
    let adapter = store.adapter().await;
    let started = Instant::now();

    let written = adapter
        .put_last_pass(&LastPass {
            pass_id: "pass-1".to_string(),
            exit_code: 0,
            finished_at: "2026-10-27T14:15:01Z".to_string(),
            published: false,
            index_published_at: None,
            older_versions_deleted_for: None,
        })
        .await;

    let took = started.elapsed();
    assert!(
        matches!(written, Err(IndexObjectError::Unavailable { .. })),
        "{written:?}"
    );
    assert!(took < FIVE_SECONDS + MARGIN, "{took:?}");
}

/// § Timeouts: unless composed otherwise a fetch is a pass's, so a store that is
/// slower than search init's 8 s still delivers.
#[tokio::test]
async fn a_fetch_outlasts_search_inits_budget_unless_it_was_composed_for_search() {
    let store = LoopbackStore::answering(|_, stream| {
        thread::sleep(Duration::from_secs(9));
        answer_with(stream, "200 OK", &["ETag: \"e\""], "index");
    });
    let adapter = store.adapter().await;
    let scratch = tempfile::tempdir().expect("scratch");
    let dest = scratch.path().join("copy.duckdb");

    let fetched = adapter.fetch_to(&dest).await;

    assert!(matches!(fetched, Ok(Some(_))), "{fetched:?}");
}

type StoreAnswer = (&'static str, &'static str);

/// A store that gives each request the next `(status, body)` of `answers`, and the
/// last for good.
fn answering_in_turn_with_bodies(answers: &'static [StoreAnswer]) -> LoopbackStore {
    let turn = AtomicUsize::new(0);
    LoopbackStore::answering(move |_, stream| {
        let this_turn = turn.fetch_add(1, Ordering::SeqCst);
        let (status, body) = answers[this_turn.min(answers.len() - 1)];
        answer_with(stream, status, &[], body);
    })
}

/// A store that gives each request the next of `answers`, and the last for good.
fn answering_in_turn(answers: &'static [&'static str]) -> LoopbackStore {
    let turn = AtomicUsize::new(0);
    LoopbackStore::answering(move |_, stream| {
        let this_turn = turn.fetch_add(1, Ordering::SeqCst);
        let status = answers[this_turn.min(answers.len() - 1)];
        answer_with(stream, status, &[], "");
    })
}

/// Init's way in: sync, on a blocking thread of the running runtime.
async fn write_probe_as_init_runs_it(adapter: &Arc<S3IndexObjectAdapter>) -> ProbeOutcome {
    let adapter = Arc::clone(adapter);
    tokio::task::spawn_blocking(move || IndexObjectWritePort::probe(adapter.as_ref()))
        .await
        .expect("the probe answered")
}

/// D-STZ-39, on what moto cannot play: a store that ignores the condition, and every
/// answer that says nothing about it. Each row is how a run ends and how many PUTs it
/// took, so a retry or a repeat skipped or added shows here.
#[tokio::test]
async fn the_write_probe_refuses_only_two_accepted_puts_after_at_most_two_puts() {
    const TAKEN: StoreAnswer = ("200 OK", "");
    const HONOURED: StoreAnswer = ("412 Precondition Failed", "");
    const CONCURRENT_CONFLICT: StoreAnswer = (
        "409 Conflict",
        "<Error><Code>ConditionalRequestConflict</Code></Error>",
    );
    const DENIED: StoreAnswer = ("403 Forbidden", "");
    const DOWN: StoreAnswer = ("500 Internal Server Error", "");
    let rows: [(&[StoreAnswer], usize, bool); 9] = [
        (&[HONOURED], 1, false),
        (&[CONCURRENT_CONFLICT], 1, false),
        (&[DENIED], 1, false),
        (&[DOWN], 1, false),
        (&[TAKEN, HONOURED], 2, false),
        (&[TAKEN, CONCURRENT_CONFLICT], 2, false),
        (&[TAKEN, DENIED], 2, false),
        (&[TAKEN, DOWN], 2, false),
        (&[TAKEN, TAKEN], 2, true),
    ];
    for (answers, puts, refused) in rows {
        let store = answering_in_turn_with_bodies(answers);
        let adapter = Arc::new(store.adapter().await);

        let outcome = write_probe_as_init_runs_it(&adapter).await;

        let ignored = matches!(
            outcome,
            ProbeOutcome::Refused {
                reason: ProbeRefusalReason::IndexObjectWriteConditionIgnored,
                ..
            }
        );
        assert_eq!(ignored, refused, "{answers:?}: {outcome:?}");
        assert_eq!(matches!(outcome, ProbeOutcome::Ok), !refused, "{answers:?}");
        assert_eq!(store.requests().len(), puts, "{answers:?}");
    }
}

/// Every PUT is the same empty create-only write, on the marker's key alone.
#[tokio::test]
async fn each_write_probe_put_is_an_empty_create_only_write_to_the_marker() {
    let store = answering_in_turn(&["200 OK", "412 Precondition Failed"]);
    let adapter = Arc::new(store.adapter().await);

    write_probe_as_init_runs_it(&adapter).await;

    let sent = store.requests();
    assert_eq!(sent.len(), 2);
    for request in &sent {
        assert_eq!(request.method(), "PUT");
        assert!(
            request
                .head
                .lines()
                .next()
                .is_some_and(|line| { line.contains(&format!("/{WRITE_PROBE_KEY}")) }),
            "{}",
            request.head
        );
        assert_eq!(request.header("if-none-match"), Some("*"));
        assert_eq!(request.header("if-match"), None);
        assert_eq!(request.header("content-length"), Some("0"));
    }
}

/// § Timeouts: a silent first PUT is unknown, at its 2 s and not the 1 s below it, and
/// the one PUT sent means no repeat and no retry.
#[tokio::test]
async fn a_silent_store_passes_a_write_probe_at_its_two_seconds_after_one_put() {
    let store = LoopbackStore::answering(|_, stream| hold_silently(stream));
    let adapter = Arc::new(store.adapter().await);
    let started = Instant::now();

    let outcome = write_probe_as_init_runs_it(&adapter).await;

    let took = started.elapsed();
    assert!(matches!(outcome, ProbeOutcome::Ok), "{outcome:?}");
    assert!(took >= TWO_SECONDS - Duration::from_millis(200), "{took:?}");
    assert!(took < TWO_SECONDS + MARGIN, "{took:?}");
    assert_eq!(store.requests().len(), 1);
}

/// RIO-4's whitespace, which moto's seed does not send: the kill for a trimmed list.
#[tokio::test]
async fn the_list_keeps_the_whitespace_it_was_saved_with() {
    let store = LoopbackStore::answering(|_, stream| {
        let body = r#"{"Parameter":{"Value":"  did:plc:a\ndid:plc:b\n"}}"#;
        answer_with(stream, "200 OK", &[], body);
    });
    let list = store.did_list().await;

    let read = list.current().await;

    assert_eq!(read.as_deref(), Ok("  did:plc:a\ndid:plc:b\n"));
    let sent = store.requests();
    assert_eq!(sent.len(), 1);
    assert_eq!(
        sent[0].header("x-amz-target"),
        Some("AmazonSSM.GetParameter")
    );
}

/// Every failure is a failure and a refused probe, after one attempt each.
#[tokio::test]
async fn a_list_the_store_will_not_give_fails_and_refuses_the_probe() {
    let missing = r#"{"__type":"ParameterNotFound"}"#;
    for status in ["400 Bad Request", "500 Internal Server Error"] {
        let store = LoopbackStore::answering(move |_, stream| {
            answer_with(stream, status, &[], missing);
        });
        let list = Arc::new(store.did_list().await);

        let read = list.current().await;
        let probed = Arc::clone(&list);
        let outcome = tokio::task::spawn_blocking(move || probed.probe())
            .await
            .expect("the probe answered");

        assert!(read.is_err(), "{status}: {read:?}");
        let ProbeOutcome::Refused { reason, .. } = outcome else {
            panic!("{status}: {outcome:?}")
        };
        assert_eq!(reason, ProbeRefusalReason::IndexerConfigInvalid);
        assert_eq!(store.requests().len(), 2, "{status}: one attempt each");
    }
}

/// § Timeouts: 5 s, whichever way the parameter is read.
#[tokio::test]
async fn a_silent_parameter_store_fails_at_its_five_seconds() {
    let store = LoopbackStore::answering(|_, stream| hold_silently(stream));
    let list = store.did_list().await;
    let started = Instant::now();

    let read = list.current().await;

    let took = started.elapsed();
    assert!(read.is_err(), "{read:?}");
    assert!(
        took >= FIVE_SECONDS - Duration::from_millis(200),
        "{took:?}"
    );
    assert!(took < FIVE_SECONDS + MARGIN, "{took:?}");
}

// =============================================================================
// Deleting the older versions of the index object (ADR-016 D9): what the store
// really answers, over the wire
// =============================================================================

/// The key every version below belongs to.
const INDEX_KEY: &str = "index/index.duckdb";

/// One `<Version>` of a listing.
fn version_entry(version_id: &str, is_latest: Option<bool>) -> String {
    let latest = match is_latest {
        Some(true) => "<IsLatest>true</IsLatest>".to_string(),
        Some(false) => "<IsLatest>false</IsLatest>".to_string(),
        None => String::new(),
    };
    entry_of("Version", INDEX_KEY, version_id, &latest)
}

/// One entry of any key, so a listing can carry a neighbour's versions too.
fn entry_of(tag: &str, key: &str, version_id: &str, latest: &str) -> String {
    format!(
        "<{tag}><Key>{key}</Key><VersionId>{version_id}</VersionId>{latest}\
         <LastModified>2026-10-27T14:00:00.000Z</LastModified><ETag>\"e\"</ETag>\
         <Size>7</Size><StorageClass>STANDARD</StorageClass></{tag}>"
    )
}

/// A whole `ListVersionsResult`, truncated or not.
fn listing(entries: &str, next: Option<(&str, &str)>) -> String {
    let (truncated, markers) = match next {
        Some((key, version)) => (
            "true",
            format!(
                "<NextKeyMarker>{key}</NextKeyMarker>\
                 <NextVersionIdMarker>{version}</NextVersionIdMarker>"
            ),
        ),
        None => ("false", String::new()),
    };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
         <ListVersionsResult xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
         <Name>openlore-index-test</Name><Prefix>{INDEX_KEY}</Prefix>\
         <KeyMarker></KeyMarker><MaxKeys>1000</MaxKeys>\
         <IsTruncated>{truncated}</IsTruncated>{markers}{entries}\
         </ListVersionsResult>"
    )
}

/// A truncated listing whose store names no marker at all.
fn listing_truncated_without_markers(entries: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
         <ListVersionsResult xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
         <Name>openlore-index-test</Name><Prefix>{INDEX_KEY}</Prefix>\
         <IsTruncated>true</IsTruncated>{entries}</ListVersionsResult>"
    )
}

/// `DeleteResult` saying every version of the request went.
fn deleted_result(version_ids: &[String]) -> String {
    let deleted: String = version_ids
        .iter()
        .map(|id| format!("<Deleted><Key>{INDEX_KEY}</Key><VersionId>{id}</VersionId></Deleted>"))
        .collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
         <DeleteResult xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">{deleted}</DeleteResult>"
    )
}

/// The version ids a delete request's body names.
fn version_ids_in(body: &str) -> Vec<String> {
    body.split("<VersionId>")
        .skip(1)
        .filter_map(|rest| rest.split("</VersionId>").next())
        .map(str::to_string)
        .collect()
}

fn is_a_listing(seen: &Seen) -> bool {
    seen.method() == "GET" && seen.head.contains("versions")
}

fn is_a_delete(seen: &Seen) -> bool {
    seen.method() == "POST" && seen.head.contains("delete")
}

/// A store that answers each listing from `pages` in turn, and every delete
/// with "all of them went".
fn store_listing(pages: Vec<String>) -> LoopbackStore {
    let listings = Arc::new(Mutex::new(pages.into_iter()));
    LoopbackStore::answering(move |seen, stream| {
        if is_a_listing(seen) {
            let page = listings.lock().expect("pages").next();
            match page {
                Some(body) => answer_with(stream, "200 OK", &[], &body),
                None => answer_with(stream, "500 Internal Server Error", &[], ""),
            }
        } else if is_a_delete(seen) {
            let asked = version_ids_in(&seen.body);
            answer_with(stream, "200 OK", &[], &deleted_result(&asked));
        } else {
            answer_with(stream, "404 Not Found", &[], NO_SUCH_KEY);
        }
    })
}

/// D9: the listing is read page by page, and the second page is asked for from
/// the markers the first one named.
#[tokio::test]
async fn both_markers_of_a_page_are_sent_back_and_every_page_is_deleted() {
    let store = store_listing(vec![
        listing(&version_entry("v1", Some(false)), Some((INDEX_KEY, "v1"))),
        listing(&version_entry("v2", Some(false)), None),
    ]);
    let adapter = store.adapter().await;

    let deleted = adapter.delete_older_versions().await;

    assert_eq!(deleted.as_ref().ok(), Some(&2), "{deleted:?}");
    let listings: Vec<Seen> = store.requests().into_iter().filter(is_a_listing).collect();
    assert_eq!(listings.len(), 2, "two pages were read");
    let second = &listings[1].head;
    assert!(
        second.contains("key-marker") && second.contains("version-id-marker"),
        "WHAT: the second page was asked for without both markers.\n\
         WHY: a listing of one key's versions is paged by key AND version id; \
         dropping one marker repeats or skips versions, and a version left \
         behind keeps a deleted claim readable (ADR-016 D9).\n\
         HOW: send back both markers the page named.\nAsked: {second}"
    );
    let asked: Vec<String> = store
        .requests()
        .into_iter()
        .filter(is_a_delete)
        .flat_map(|seen| version_ids_in(&seen.body))
        .collect();
    assert_eq!(asked, vec!["v1".to_string(), "v2".to_string()]);
}

/// D9: a listing that breaks part way deletes nothing. What was not listed
/// could still be a version that holds the deleted claim.
#[tokio::test]
async fn a_failing_second_page_deletes_nothing() {
    let store = store_listing(vec![listing(
        &version_entry("v1", Some(false)),
        Some((INDEX_KEY, "v1")),
    )]);
    let adapter = store.adapter().await;

    let deleted = adapter.delete_older_versions().await;

    assert!(deleted.is_err(), "{deleted:?}");
    assert_eq!(
        store.requests().into_iter().filter(is_a_delete).count(),
        0,
        "WHAT: versions were deleted although the listing never finished.\n\
         WHY: the pass must fail and try again rather than report a cleanup it \
         did not complete (ADR-016 D9).\nHOW: delete nothing until every page \
         was read."
    );
}

/// D9: more versions than one request may carry go in separate batches, and
/// every one of them is asked for.
#[tokio::test]
async fn more_than_a_thousand_versions_go_in_separate_batches() {
    let entries: String = (1..=1001)
        .map(|n| version_entry(&format!("v{n:04}"), Some(false)))
        .collect();
    let store = store_listing(vec![listing(&entries, None)]);
    let adapter = store.adapter().await;

    let deleted = adapter.delete_older_versions().await;

    assert_eq!(deleted.as_ref().ok(), Some(&1001), "{deleted:?}");
    let batches: Vec<Vec<String>> = store
        .requests()
        .into_iter()
        .filter(is_a_delete)
        .map(|seen| version_ids_in(&seen.body))
        .collect();
    assert_eq!(
        batches.len(),
        2,
        "WHAT: 1001 versions were asked for in {} request(s).\n\
         WHY: the store takes at most 1000 keys in one delete; a bigger request \
         is refused whole, so nothing would be deleted.\n\
         HOW: send them in batches of at most 1000.",
        batches.len()
    );
    assert_eq!(batches[0].len(), 1000);
    assert_eq!(batches[1].len(), 1);
}

/// D9: a 200 answer that reports one version as not deleted is a failure. The
/// version is still there, so the claim in it is still readable.
#[tokio::test]
async fn a_per_version_error_inside_a_200_answer_is_a_failure() {
    let store = LoopbackStore::answering(|seen, stream| {
        if is_a_listing(seen) {
            let entries = format!(
                "{}{}",
                version_entry("v1", Some(false)),
                version_entry("v2", Some(false))
            );
            answer_with(stream, "200 OK", &[], &listing(&entries, None));
        } else if is_a_delete(seen) {
            let body = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
                 <DeleteResult xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
                 <Deleted><Key>{INDEX_KEY}</Key><VersionId>v1</VersionId></Deleted>\
                 <Error><Key>{INDEX_KEY}</Key><VersionId>v2</VersionId>\
                 <Code>InternalError</Code><Message>try again</Message></Error>\
                 </DeleteResult>"
            );
            answer_with(stream, "200 OK", &[], &body);
        } else {
            answer_with(stream, "404 Not Found", &[], NO_SUCH_KEY);
        }
    });
    let adapter = store.adapter().await;

    let deleted = adapter.delete_older_versions().await;

    assert!(
        deleted.is_err(),
        "WHAT: a delete whose answer reported an error for one version was \
         reported as done ({deleted:?}).\n\
         WHY: that version is still there, and a deleted claim inside it is \
         still readable; the pass must fail so the next one tries again \
         (ADR-016 D9).\nHOW: read the per-version errors of the 200 answer."
    );
}

/// D9: only versions of THIS key that the store calls not-current are deleted.
/// A neighbouring key shares the prefix, the current version is never touched,
/// and an entry the store says nothing about stays.
#[tokio::test]
async fn a_neighbouring_key_the_current_version_and_an_unsaid_entry_are_never_deleted() {
    let entries = format!(
        "{}{}{}{}",
        entry_of(
            "Version",
            "index/index.duckdb.backup",
            "v-neighbour",
            "<IsLatest>false</IsLatest>"
        ),
        version_entry("v-current", Some(true)),
        version_entry("v-unsaid", None),
        version_entry("v-stale", Some(false)),
    );
    let store = store_listing(vec![listing(&entries, None)]);
    let adapter = store.adapter().await;

    let deleted = adapter.delete_older_versions().await;

    assert_eq!(deleted.as_ref().ok(), Some(&1), "{deleted:?}");
    let asked: Vec<String> = store
        .requests()
        .into_iter()
        .filter(is_a_delete)
        .flat_map(|seen| version_ids_in(&seen.body))
        .collect();
    assert_eq!(
        asked,
        vec!["v-stale".to_string()],
        "WHAT: a delete request named {asked:?}.\n\
         WHY: the listing is by prefix, so another key's versions are in it; the \
         current version is what search serves; and an entry the store does not \
         call not-current says nothing, so it stays (ADR-016 D9).\n\
         HOW: delete only the entries of this exact key that the store calls \
         not current."
    );
}

/// D9: a delete marker of the key is an older version too, and goes with them.
#[tokio::test]
async fn the_delete_markers_of_the_key_are_deleted_as_well() {
    let entries = format!(
        "{}{}",
        version_entry("v-stale", Some(false)),
        entry_of(
            "DeleteMarker",
            INDEX_KEY,
            "v-marker",
            "<IsLatest>false</IsLatest>"
        ),
    );
    let store = store_listing(vec![listing(&entries, None)]);
    let adapter = store.adapter().await;

    let deleted = adapter.delete_older_versions().await;

    assert_eq!(deleted.as_ref().ok(), Some(&2), "{deleted:?}");
    let asked: Vec<String> = store
        .requests()
        .into_iter()
        .filter(is_a_delete)
        .flat_map(|seen| version_ids_in(&seen.body))
        .collect();
    assert!(
        asked.contains(&"v-marker".to_string()),
        "WHAT: the key's delete marker stayed ({asked:?}).\n\
         WHY: a delete marker is a version of the key, and leaving it behind \
         leaves a version the cleanup claims to have removed (ADR-016 D9).\n\
         HOW: read the delete markers of the listing by the same rule as the \
         versions."
    );
}

/// D9: a store that says more versions follow and names no marker cannot be
/// followed; asking again from the same place would never end.
#[tokio::test]
async fn a_truncated_page_with_no_marker_is_a_failure() {
    let store = store_listing(vec![listing_truncated_without_markers(&version_entry(
        "v1",
        Some(false),
    ))]);
    let adapter = store.adapter().await;

    let deleted = adapter.delete_older_versions().await;

    assert!(
        deleted.is_err(),
        "WHAT: a truncated listing with no marker was treated as complete \
         ({deleted:?}).\n\
         WHY: the versions after it were never read, so a version holding a \
         deleted claim could stay; and carrying on from the same place would \
         ask for ever.\nHOW: fail the pass, so the next one tries again."
    );
    assert_eq!(
        store.requests().into_iter().filter(is_a_delete).count(),
        0,
        "nothing is deleted on a listing that could not be read"
    );
}
