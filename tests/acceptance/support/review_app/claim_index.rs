//! The claim index as the review app reaches it over HTTP
//! (`org.openlore.appview.searchClaims`): shared by the public repo page's
//! suite and the local preview.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::Persona;

/// One published claim as the index serves it.
#[derive(Clone)]
pub struct IndexedRow(pub serde_json::Value);

impl IndexedRow {
    pub fn by(author: Persona, cid: &str, subject: &str, philosophy: &str) -> Self {
        Self(serde_json::json!({
            "author_did": author.did(),
            "cid": cid,
            "subject": subject,
            "predicate": "embodiesPhilosophy",
            "object": format!("org.openlore.philosophy.{philosophy}"),
            "confidence": 0.85,
            "composed_at": "2026-10-04T15:02:11Z",
            "verified_against": author.did(),
            "evidence": [format!(
                "https://github.com/{}",
                subject.strip_prefix("github:").unwrap_or(subject)
            )],
            "references": [],
            "provenance": "self-attested"
        }))
    }

    /// Signed with the author's OpenLore key: the index then names the author
    /// by a DID URL, `{did}#org.openlore.application`.
    pub fn app_signed(mut self) -> Self {
        let author = format!(
            "{}#org.openlore.application",
            self.0["author_did"].as_str().expect("an author")
        );
        self.0["author_did"] = author.clone().into();
        self.0["verified_against"] = author.into();
        self.0["provenance"] = "app-signed".into();
        self
    }

    pub fn predicate(mut self, predicate: &str) -> Self {
        self.0["predicate"] = predicate.into();
        self
    }

    pub fn confidence(mut self, confidence: f64) -> Self {
        self.0["confidence"] = confidence.into();
        self
    }

    /// This claim names another: `counters` or `retracts`.
    pub fn that(mut self, ref_type: &str, cid: &str) -> Self {
        self.0["references"] = serde_json::json!([{"ref_type": ref_type, "cid": cid}]);
        self
    }
}

/// What one search asked the index for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    pub dimension: String,
    pub value: String,
}

/// A claim index over HTTP. It answers a search with the rows whose subject,
/// author or philosophy matches EXACTLY, letter case included, as the real
/// index does: a philosophy is stored and found by its full object id, so a
/// short name finds nothing here unless the app resolved it first (ADR-015
/// D6). It also records every value it was asked for, so a scenario can read
/// what the app searched as well as what the person sees.
pub struct FakeIndex {
    pub url: String,
    /// `None` = the index answers `503`.
    rows: Arc<Mutex<Option<Vec<IndexedRow>>>>,
    asked: Arc<Mutex<Vec<Asked>>>,
}

impl FakeIndex {
    pub fn start(rows: Vec<IndexedRow>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind the fake index");
        let url = format!("http://{}", listener.local_addr().expect("its address"));
        let rows = Arc::new(Mutex::new(Some(rows)));
        let asked_log = Arc::new(Mutex::new(Vec::new()));
        let served = Arc::clone(&rows);
        let recorded = Arc::clone(&asked_log);
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let asked = read_json_body(&mut stream);
                if let (Some(dimension), Some(value)) =
                    (asked["dimension"].as_str(), asked["value"].as_str())
                {
                    recorded.lock().unwrap().push(Asked {
                        dimension: dimension.to_string(),
                        value: value.to_string(),
                    });
                }
                let (status, body) = match &*served.lock().unwrap() {
                    None => ("503 Service Unavailable", serde_json::json!({})),
                    Some(rows) => ("200 OK", search_answer(rows, &asked)),
                };
                let body = body.to_string();
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        Self {
            url,
            rows,
            asked: asked_log,
        }
    }

    pub fn publish(&self, row: IndexedRow) {
        self.rows
            .lock()
            .unwrap()
            .get_or_insert_with(Vec::new)
            .push(row);
    }

    pub fn go_down(&self) {
        *self.rows.lock().unwrap() = None;
    }

    /// Every search the index was asked, in order.
    pub fn asked(&self) -> Vec<Asked> {
        self.asked.lock().unwrap().clone()
    }

    /// The values searched in the philosophy dimension, in order.
    pub fn philosophies_asked_for(&self) -> Vec<String> {
        self.asked()
            .into_iter()
            .filter(|a| a.dimension == "object")
            .map(|a| a.value)
            .collect()
    }
}

fn matches(row: &serde_json::Value, asked: &serde_json::Value) -> bool {
    let value = asked["value"].as_str().unwrap_or_default();
    let is = |field: &str| row[field].as_str().unwrap_or_default().to_string();
    match asked["dimension"].as_str() {
        Some("subject") => is("subject") == value,
        Some("contributor") => is("author_did").split('#').next() == Some(value),
        // The real index matches the stored object id byte for byte: a short
        // name is the app's job to resolve (ADR-015 D6), never the index's.
        Some("object") => is("object") == value,
        _ => false,
    }
}

fn search_answer(rows: &[IndexedRow], asked: &serde_json::Value) -> serde_json::Value {
    let results: Vec<&serde_json::Value> = rows
        .iter()
        .map(|row| &row.0)
        .filter(|row| matches(row, asked))
        .collect();
    let authors: std::collections::BTreeSet<&str> = results
        .iter()
        .filter_map(|row| row["author_did"].as_str())
        .collect();
    serde_json::json!({
        "results": results,
        "distinct_author_count": authors.len(),
        "total_claims": results.len(),
    })
}

/// The JSON body of one HTTP request, or `null` when it carries none.
fn read_json_body(stream: &mut std::net::TcpStream) -> serde_json::Value {
    let mut raw = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let text = String::from_utf8_lossy(&raw).to_string();
        if let Some((head, body)) = text.split_once("\r\n\r\n") {
            let length = head
                .lines()
                .filter_map(|line| line.split_once(':'))
                .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                .and_then(|(_, value)| value.trim().parse::<usize>().ok())
                .unwrap_or(0);
            if body.len() >= length {
                return serde_json::from_str(body).unwrap_or(serde_json::Value::Null);
            }
        }
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return serde_json::Value::Null,
            Ok(n) => raw.extend_from_slice(&chunk[..n]),
        }
    }
}
