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

/// A claim index over HTTP. It answers a search with the rows whose subject,
/// author or philosophy matches exactly, letter case included, as the real
/// index does. A philosophy may be asked for by its short name.
pub struct FakeIndex {
    pub url: String,
    /// `None` = the index answers `503`.
    rows: Arc<Mutex<Option<Vec<IndexedRow>>>>,
}

impl FakeIndex {
    pub fn start(rows: Vec<IndexedRow>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind the fake index");
        let url = format!("http://{}", listener.local_addr().expect("its address"));
        let rows = Arc::new(Mutex::new(Some(rows)));
        let served = Arc::clone(&rows);
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let asked = read_json_body(&mut stream);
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
        Self { url, rows }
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
}

fn matches(row: &serde_json::Value, asked: &serde_json::Value) -> bool {
    let value = asked["value"].as_str().unwrap_or_default();
    let is = |field: &str| row[field].as_str().unwrap_or_default().to_string();
    match asked["dimension"].as_str() {
        Some("subject") => is("subject") == value,
        Some("contributor") => is("author_did").split('#').next() == Some(value),
        Some("object") => {
            let object = is("object");
            object == value || object.strip_prefix("org.openlore.philosophy.") == Some(value)
        }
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
