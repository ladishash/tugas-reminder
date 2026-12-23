//! The local connection for the browser extension (this PC only).

use std::io::Read;
use std::sync::Arc;

use serde_json::{Value, json};
use tiny_http::{Header, Method, Request, Response, Server};

use crate::app::Handle;

pub const PORT: u16 = 47321;
const MAX_BODY: usize = 3_000_000;

pub fn start(port: u16, h: Handle) -> Result<(), String> {
    let server = Arc::new(Server::http(("127.0.0.1", port)).map_err(|e| format!("port {port}: {e}"))?);
    // Two, so one slow request can't hold up the rest.
    for _ in 0..2 {
        let (server, h) = (server.clone(), h.clone());
        std::thread::spawn(move || {
            loop {
                let Ok(mut req) = server.recv() else {
                    std::thread::sleep(std::time::Duration::from_millis(200));
                    continue;
                };
                let (code, body) = answer(&mut req, &h);
                let json = Header::from_bytes("Content-Type", "application/json").unwrap();
                let _ = req.respond(Response::from_string(body.to_string()).with_status_code(code).with_header(json));
            }
        });
    }
    Ok(())
}

fn header<'a>(req: &'a Request, name: &'static str) -> &'a str {
    req.headers().iter().find(|h| h.field.equiv(name)).map_or("", |h| h.value.as_str())
}

/// Only our extension: the right host (no DNS rebinding), no web pages, and a
/// header that browsers don't let web pages send without asking first.
fn allowed(host: &str, origin: &str, client: &str) -> bool {
    let host = host.rsplit_once(':').map_or(host, |(h, _)| h);
    let ext = ["chrome-extension://", "moz-extension://", "extension://"];
    matches!(host, "127.0.0.1" | "localhost")
        && (origin.is_empty() || ext.iter().any(|p| origin.starts_with(p)))
        && client == "extension"
}

fn answer(req: &mut Request, h: &Handle) -> (u16, Value) {
    let ok = (200, json!({"ok": true}));
    if !allowed(header(req, "Host"), header(req, "Origin"), header(req, "X-Tugas-Client")) {
        return (403, json!({"error": "forbidden"}));
    }
    let path = req.url().to_owned();
    match req.method() {
        Method::Get if path == "/status" || path == "/tasks" => match h.call(move |a| a.api_reply(path == "/tasks")) {
            Ok(v) => (200, v),
            Err(e) => (500, json!({"error": e})),
        },
        Method::Post => {
            let mut raw = Vec::new();
            if req.body_length().is_some_and(|n| n > MAX_BODY)
                || req.as_reader().take(MAX_BODY as u64 + 1).read_to_end(&mut raw).is_err()
                || raw.len() > MAX_BODY
            {
                return (413, json!({"error": "too large"}));
            }
            if raw.is_empty() {
                raw = b"{}".to_vec();
            }
            let Ok(body) = serde_json::from_slice::<Value>(&raw) else {
                return (400, json!({"error": "bad json"}));
            };
            match path.as_str() {
                "/lms/timeline" if !body["events"].is_array() => (400, json!({"error": "events missing"})),
                "/lms/timeline" => {
                    h.send(move |a| a.on_timeline(&body));
                    ok
                }
                "/lms/status" => {
                    h.send(move |a| a.on_ext_status(&body));
                    ok
                }
                "/show" => {
                    h.send(|a| a.show());
                    ok
                }
                p => match p.strip_prefix("/tasks/").and_then(|r| r.strip_suffix("/toggle")) {
                    Some(id) if id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()) => {
                        let id = id.to_owned();
                        h.send(move |a| a.toggle_from_extension(&id));
                        ok
                    }
                    _ => (404, json!({"error": "not found"})),
                },
            }
        }
        Method::Get => (404, json!({"error": "not found"})),
        _ => (403, json!({"error": "forbidden"})),
    }
}

#[cfg(test)]
mod tests {
    use super::allowed;

    #[test]
    fn only_the_extension_gets_in() {
        assert!(allowed("127.0.0.1:47321", "chrome-extension://abc", "extension"));
        assert!(allowed("localhost:47321", "", "extension"));
        assert!(!allowed("127.0.0.1:47321", "https://evil.example", "extension"));
        assert!(!allowed("evil.example:47321", "", "extension"));
        assert!(!allowed("127.0.0.1:47321", "", ""));
        assert!(!allowed("", "", "extension"));
    }
}
