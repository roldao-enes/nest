// SPDX-License-Identifier: GPL-3.0-or-later
//! Temporary same-origin HTTP adapter used by the local PWA spike.

use std::collections::HashMap;
use std::fs;
use std::io::{Cursor, Read};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::time::Instant;

use nest_core::{Household, Store};
use tiny_http::{Header, Request, Response, Server, StatusCode};

#[cfg(test)]
use std::sync::atomic::{AtomicBool, Ordering};

/// Largest `/api/sync` body accepted by the browser adapter.
pub const MAX_WEB_BODY_BYTES: usize = 4 * 1024 * 1024;
const MAX_AUTH_FAILURES: u32 = 5;
const AUTH_FAILURE_WINDOW: Duration = Duration::from_secs(60);

/// Static files served by the hub, constrained to the canonical web root.
#[derive(Debug, Clone)]
pub struct WebAssets {
    root: PathBuf,
}

impl WebAssets {
    /// Canonicalize and validate a directory of static PWA files.
    pub fn open(root: impl AsRef<Path>) -> Result<Self, String> {
        let path = root.as_ref();
        let canonical = fs::canonicalize(path)
            .map_err(|error| format!("cannot open web root {}: {error}", path.display()))?;
        if !canonical.is_dir() {
            return Err(format!(
                "web root {} is not a directory",
                canonical.display()
            ));
        }
        Ok(Self { root: canonical })
    }

    fn locate(&self, url_path: &str) -> Option<(PathBuf, &'static str)> {
        let relative = if url_path == "/" {
            "index.html"
        } else {
            url_path.strip_prefix('/')?
        };
        let decoded = percent_decode(relative)?;
        if decoded.is_empty()
            || decoded.contains('\\')
            || decoded.contains('\0')
            || decoded
                .split('/')
                .any(|segment| segment.is_empty() || segment == "." || segment == "..")
        {
            return None;
        }
        let candidate = self.root.join(&decoded);
        let canonical = fs::canonicalize(candidate).ok()?;
        if !canonical.starts_with(&self.root) || !canonical.is_file() {
            return None;
        }
        Some((canonical, content_type(&decoded)))
    }
}

fn percent_decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = hex_digit(*bytes.get(index + 1)?)?;
            let low = hex_digit(*bytes.get(index + 2)?)?;
            output.push((high << 4) | low);
            index += 3;
        } else {
            output.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(output).ok()
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn content_type(path: &str) -> &'static str {
    match Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
    {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json; charset=utf-8",
        Some("webmanifest") => "application/manifest+json; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("ico") => "image/x-icon",
        _ => "application/octet-stream",
    }
}

fn header(name: &'static str, value: &'static str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("static response header is ASCII")
}

fn add_security_headers(response: Response<Cursor<Vec<u8>>>) -> Response<Cursor<Vec<u8>>> {
    response
        .with_header(header(
            "Content-Security-Policy",
            "default-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'",
        ))
        .with_header(header("Referrer-Policy", "no-referrer"))
        .with_header(header("X-Frame-Options", "DENY"))
        .with_header(header(
            "Permissions-Policy",
            "camera=(), geolocation=(), microphone=()",
        ))
}

fn respond(
    request: Request,
    status: u16,
    content_type: &'static str,
    cache_control: &'static str,
    body: Vec<u8>,
) {
    let response = add_security_headers(
        Response::from_data(body)
            .with_status_code(StatusCode(status))
            .with_header(header("Content-Type", content_type))
            .with_header(header("Cache-Control", cache_control))
            .with_header(header("X-Content-Type-Options", "nosniff")),
    );
    if let Err(error) = request.respond(response) {
        eprintln!("nest-hub: cannot send web response: {error}");
    }
}

fn respond_error(request: Request, status: u16, message: &str) {
    let body = serde_json::json!({ "error": message })
        .to_string()
        .into_bytes();
    respond(
        request,
        status,
        "application/json; charset=utf-8",
        "no-store",
        body,
    );
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut difference = 0u8;
    for (&left, &right) in left.iter().zip(right) {
        difference |= left ^ right;
    }
    difference == 0
}

fn is_authorized(headers: &[Header], key: &[u8; 32]) -> bool {
    let mut authorization = headers
        .iter()
        .filter(|header| header.field.equiv("Authorization"));
    let Some(header) = authorization.next() else {
        return false;
    };
    if authorization.next().is_some() {
        return false;
    }
    let Some((scheme, token)) = header.value.as_str().split_once(' ') else {
        return false;
    };
    if !scheme.eq_ignore_ascii_case("bearer") || token.is_empty() || token.contains(' ') {
        return false;
    }
    crate::decode_key(token).is_ok_and(|provided| constant_time_eq(&provided, key))
}

#[derive(Debug, Default)]
struct FailureLimiter {
    failures: HashMap<IpAddr, (u32, Instant)>,
}

impl FailureLimiter {
    fn entry(&mut self, address: Option<IpAddr>) -> Option<&mut (u32, Instant)> {
        let address = address?;
        Some(self.failures.entry(address).or_insert((0, Instant::now())))
    }

    fn allowed(&mut self, address: Option<IpAddr>) -> bool {
        let Some(address) = address else {
            return true;
        };
        let now = Instant::now();
        let entry = self.failures.entry(address).or_insert((0, now));
        if now.duration_since(entry.1) >= AUTH_FAILURE_WINDOW {
            *entry = (0, now);
        }
        if entry.0 >= MAX_AUTH_FAILURES {
            return false;
        }
        true
    }

    fn record_failure(&mut self, address: Option<IpAddr>) {
        let Some(entry) = self.entry(address) else {
            return;
        };
        entry.0 += 1;
    }
}

fn handle_request(
    mut request: Request,
    key: &[u8; 32],
    store: &Store,
    assets: &WebAssets,
    now_ms: u64,
    limiter: &mut FailureLimiter,
) {
    let method = request.method().as_str().to_ascii_uppercase();
    let path = request.url().split('?').next().unwrap_or("").to_string();

    match path.as_str() {
        "/api/health" => {
            if method != "GET" {
                respond_error(request, 405, "method not allowed");
                return;
            }
            respond(
                request,
                200,
                "application/json; charset=utf-8",
                "no-store",
                br#"{"status":"ok"}"#.to_vec(),
            );
        }
        "/api/sync" => {
            if method != "POST" {
                respond_error(request, 405, "method not allowed");
                return;
            }
            let client_address = request.remote_addr().map(|address| address.ip());
            if !limiter.allowed(client_address) {
                respond_error(request, 429, "too many authentication failures");
                return;
            }
            if !is_authorized(request.headers(), key) {
                limiter.record_failure(client_address);
                respond_error(request, 401, "unauthorized");
                return;
            }
            if request
                .body_length()
                .is_some_and(|length| length > MAX_WEB_BODY_BYTES)
            {
                respond_error(request, 413, "request body is too large");
                return;
            }
            let mut body = Vec::new();
            let read = request
                .as_reader()
                .take((MAX_WEB_BODY_BYTES + 1) as u64)
                .read_to_end(&mut body);
            if let Err(error) = read {
                respond_error(request, 400, &format!("cannot read request body: {error}"));
                return;
            }
            if body.len() > MAX_WEB_BODY_BYTES {
                respond_error(request, 413, "request body is too large");
                return;
            }
            let client: Household = match serde_json::from_slice(&body) {
                Ok(household) => household,
                Err(_) => {
                    respond_error(request, 400, "malformed household JSON");
                    return;
                }
            };
            if let Err(error) = client.check_skew(now_ms) {
                respond_error(
                    request,
                    400,
                    &format!("client clock is too far ahead: {error}"),
                );
                return;
            }
            match crate::handle_household(store, client, now_ms) {
                Ok(merged) => match serde_json::to_vec(&merged) {
                    Ok(body) => respond(
                        request,
                        200,
                        "application/json; charset=utf-8",
                        "no-store",
                        body,
                    ),
                    Err(error) => {
                        eprintln!("nest-hub: cannot serialize merged household: {error}");
                        respond_error(request, 500, "cannot encode household");
                    }
                },
                Err(error) => {
                    eprintln!("nest-hub: web sync failed: {error}");
                    respond_error(request, 500, "cannot update household");
                }
            }
        }
        _ if path.starts_with("/api/") => respond_error(request, 404, "not found"),
        _ => {
            if method != "GET" {
                respond_error(request, 405, "method not allowed");
                return;
            }
            let Some((file, content_type)) = assets.locate(&path) else {
                respond_error(request, 404, "not found");
                return;
            };
            match fs::read(file) {
                Ok(body) => respond(request, 200, content_type, "no-cache", body),
                Err(error) => {
                    eprintln!("nest-hub: cannot read web asset {}: {error}", path);
                    respond_error(request, 500, "cannot read asset");
                }
            }
        }
    }
}

/// Serve the PWA and browser API from one `tiny_http` server forever.
pub fn serve_web(
    server: Server,
    key: [u8; 32],
    store: Store,
    assets: WebAssets,
) -> Result<(), String> {
    let mut limiter = FailureLimiter::default();
    loop {
        match server.recv_timeout(Duration::from_secs(1)) {
            Ok(Some(request)) => {
                handle_request(
                    request,
                    &key,
                    &store,
                    &assets,
                    crate::unix_now_ms(),
                    &mut limiter,
                );
            }
            Ok(None) => {}
            Err(error) => {
                return Err(format!("web listener error: {error}"));
            }
        }
    }
}

/// Testable loop with a stop flag and fixed hub time.
#[cfg(test)]
fn serve_web_until(
    server: &Server,
    stop: &AtomicBool,
    key: &[u8; 32],
    store: &Store,
    assets: &WebAssets,
    now_ms: u64,
) {
    let mut limiter = FailureLimiter::default();
    while !stop.load(Ordering::Relaxed) {
        match server.recv_timeout(Duration::from_millis(20)) {
            Ok(Some(request)) => handle_request(request, key, store, assets, now_ms, &mut limiter),
            Ok(None) => {}
            Err(error) => {
                eprintln!("nest-hub: web listener error: {error}");
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encode_key;
    use nest_core::clock::{Clock, DeviceId, MAX_SKEW_MS, Stamp};
    use nest_core::model::{RecordId, TaskDraft};
    use nest_core::{Household, Store};
    use std::io::{Read, Write};
    use std::net::{Shutdown, SocketAddr, TcpStream};
    use std::path::Path;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::Duration;
    use tempfile::TempDir;
    use tiny_http::Server;

    const NOW: u64 = 1_700_000_000_000;
    const KEY: [u8; 32] = [7u8; 32];

    struct Response {
        status: u16,
        headers: String,
        body: String,
    }

    fn http(
        addr: SocketAddr,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> Response {
        let mut raw = format!(
            "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Length: {}\r\n",
            body.len()
        );
        for (name, value) in headers {
            raw.push_str(&format!("{name}: {value}\r\n"));
        }
        raw.push_str("\r\n");
        let mut message = raw.into_bytes();
        message.extend_from_slice(body);
        raw_http(addr, &message)
    }

    fn http_with_duplicate_header(
        addr: SocketAddr,
        method: &str,
        path: &str,
        name: &str,
        first: &str,
        second: &str,
        body: &[u8],
    ) -> Response {
        let raw = format!(
            "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Length: {}\r\n{name}: {first}\r\n{name}: {second}\r\nContent-Type: application/json\r\n\r\n",
            body.len()
        );
        let mut message = raw.into_bytes();
        message.extend_from_slice(body);
        raw_http(addr, &message)
    }

    fn raw_http(addr: SocketAddr, message: &[u8]) -> Response {
        let mut stream = TcpStream::connect(addr).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        stream.write_all(message).unwrap();
        stream.flush().unwrap();
        stream.shutdown(Shutdown::Write).ok();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).unwrap();
        let split = bytes
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .expect("HTTP response has a header terminator");
        let head = String::from_utf8_lossy(&bytes[..split]);
        let status = head
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .expect("status line has a numeric status");
        Response {
            status,
            headers: head.to_ascii_lowercase(),
            body: String::from_utf8_lossy(&bytes[split + 4..]).into_owned(),
        }
    }

    fn task(title: &str) -> TaskDraft {
        TaskDraft {
            title: title.into(),
            notes: String::new(),
            done: false,
            due: None,
            assignee: None,
        }
    }

    fn client_household(now_ms: u64, title: &str) -> Household {
        let mut household = Household::default();
        let mut clock = Clock::new(DeviceId(1), None);
        household
            .upsert_task(&mut clock, now_ms, RecordId(1), task(title))
            .unwrap();
        household
    }

    fn seed_store(dir: &Path) {
        let store = Store::open(dir).unwrap();
        store
            .save_household(&client_household(NOW, "already here"))
            .unwrap();
    }

    fn asset_root(extra: &[(&str, &str)]) -> TempDir {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("index.html"), "<h1>Nest spike</h1>").unwrap();
        for (name, content) in extra {
            std::fs::write(root.path().join(name), content).unwrap();
        }
        root
    }

    fn with_server<T: Send + 'static>(
        key: [u8; 32],
        store: &Store,
        assets: &WebAssets,
        now_ms: u64,
        test: impl FnOnce(SocketAddr) -> T + Send + 'static,
    ) -> T {
        let server = Server::http("127.0.0.1:0").unwrap();
        let addr = server.server_addr().to_ip().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_for_client = Arc::clone(&stop);
        let handle = thread::spawn(move || {
            let _guard = StopGuard(stop_for_client);
            test(addr)
        });
        serve_web_until(&server, &stop, &key, store, assets, now_ms);
        handle.join().unwrap()
    }

    struct StopGuard(Arc<AtomicBool>);

    impl Drop for StopGuard {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }

    fn auth_headers(auth: &str) -> [(&str, &str); 2] {
        [
            ("Authorization", auth),
            ("Content-Type", "application/json"),
        ]
    }

    #[test]
    fn serves_health_and_static_assets_without_cors() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let assets_dir = asset_root(&[("app.js", "console.log('spike');")]);
        let assets = WebAssets::open(assets_dir.path()).unwrap();

        with_server(KEY, &store, &assets, NOW, move |addr| {
            let health = http(addr, "GET", "/api/health", &[], &[]);
            assert_eq!(health.status, 200);
            assert!(health.body.contains("\"status\":\"ok\""));
            assert!(health.headers.contains("content-type: application/json"));
            assert!(health.headers.contains("cache-control: no-store"));
            assert!(health.headers.contains("content-security-policy:"));
            assert!(health.headers.contains("referrer-policy: no-referrer"));
            assert!(health.headers.contains("x-frame-options: deny"));
            assert!(health.headers.contains("permissions-policy:"));
            assert!(!health.headers.contains("access-control-allow-origin"));

            let index = http(addr, "GET", "/", &[], &[]);
            assert_eq!(index.status, 200);
            assert!(index.body.contains("Nest spike"));
            assert!(index.headers.contains("content-type: text/html"));

            let script = http(addr, "GET", "/app.js", &[], &[]);
            assert_eq!(script.status, 200);
            assert!(script.body.contains("spike"));
            assert!(script.headers.contains("javascript"));

            let missing = http(addr, "GET", "/missing.js", &[], &[]);
            assert_eq!(missing.status, 404);

            let wrong_method = http(addr, "POST", "/", &[], b"x");
            assert_eq!(wrong_method.status, 405);
        });
    }

    #[test]
    fn static_path_traversal_is_rejected() {
        let parent = tempfile::tempdir().unwrap();
        let root = parent.path().join("root");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("index.html"), "<h1>Nest spike</h1>").unwrap();
        std::fs::write(parent.path().join("secret.txt"), "do not serve").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let assets = WebAssets::open(&root).unwrap();

        with_server(KEY, &store, &assets, NOW, move |addr| {
            for path in ["/../secret.txt", "/%2e%2e/secret.txt", "/..%2fsecret.txt"] {
                let response = http(addr, "GET", path, &[], &[]);
                assert_eq!(response.status, 404, "path {path} must be rejected");
                assert!(!response.body.contains("do not serve"));
            }
        });
        assert!(WebAssets::open(parent.path().join("missing")).is_err());
    }

    #[test]
    fn invalid_sync_requests_are_rejected_without_changing_the_store() {
        let dir = tempfile::tempdir().unwrap();
        seed_store(dir.path());
        let store = Store::open(dir.path()).unwrap();
        let before = std::fs::read(store.path()).unwrap();
        let assets_dir = asset_root(&[]);
        let assets = WebAssets::open(assets_dir.path()).unwrap();
        let key_hex = encode_key(&KEY);
        let body = serde_json::to_vec(&client_household(NOW, "from client")).unwrap();
        let wrong_key = encode_key(&[8u8; 32]);

        with_server(KEY, &store, &assets, NOW, move |addr| {
            let missing_auth = http(addr, "POST", "/api/sync", &[], &body);
            assert_eq!(missing_auth.status, 401);

            let malformed = http(
                addr,
                "POST",
                "/api/sync",
                &auth_headers("Bearer not-a-key"),
                &body,
            );
            assert_eq!(malformed.status, 401);

            let duplicate = http_with_duplicate_header(
                addr,
                "POST",
                "/api/sync",
                "Authorization",
                &format!("Bearer {key_hex}"),
                "Bearer not-a-key",
                &body,
            );
            assert_eq!(duplicate.status, 401);

            let wrong = http(
                addr,
                "POST",
                "/api/sync",
                &auth_headers(&format!("Bearer {wrong_key}")),
                &body,
            );
            assert_eq!(wrong.status, 401);

            let valid_auth = format!("Bearer {key_hex}");
            let bad_json = http(
                addr,
                "POST",
                "/api/sync",
                &auth_headers(&valid_auth),
                b"{not json",
            );
            assert_eq!(bad_json.status, 400);

            let wrong_shape = http(addr, "POST", "/api/sync", &auth_headers(&valid_auth), b"{}");
            assert_eq!(wrong_shape.status, 400);

            let wrong_method = http(addr, "GET", "/api/sync", &auth_headers(&valid_auth), &[]);
            assert_eq!(wrong_method.status, 405);

            let unknown = http(
                addr,
                "POST",
                "/api/unknown",
                &auth_headers(&valid_auth),
                &body,
            );
            assert_eq!(unknown.status, 404);
        });

        assert_eq!(
            std::fs::read(store.path()).unwrap(),
            before,
            "rejected requests must leave the hub file untouched"
        );
    }

    #[test]
    fn repeated_authentication_failures_are_throttled() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let assets_dir = asset_root(&[]);
        let assets = WebAssets::open(assets_dir.path()).unwrap();
        let body = serde_json::to_vec(&Household::default()).unwrap();

        with_server(KEY, &store, &assets, NOW, move |addr| {
            for _ in 0..5 {
                assert_eq!(
                    http(
                        addr,
                        "POST",
                        "/api/sync",
                        &auth_headers("Bearer wrong"),
                        &body
                    )
                    .status,
                    401
                );
            }
            assert_eq!(
                http(
                    addr,
                    "POST",
                    "/api/sync",
                    &auth_headers("Bearer wrong"),
                    &body
                )
                .status,
                429
            );
        });
    }

    #[test]
    fn oversized_sync_body_is_rejected_without_changing_the_store() {
        let dir = tempfile::tempdir().unwrap();
        seed_store(dir.path());
        let store = Store::open(dir.path()).unwrap();
        let before = std::fs::read(store.path()).unwrap();
        let assets_dir = asset_root(&[]);
        let assets = WebAssets::open(assets_dir.path()).unwrap();
        let key_hex = encode_key(&KEY);

        with_server(KEY, &store, &assets, NOW, move |addr| {
            let raw = format!(
                "POST /api/sync HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {key_hex}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                MAX_WEB_BODY_BYTES + 1
            );
            let response = raw_http(addr, raw.as_bytes());
            assert_eq!(response.status, 413);
        });
        assert_eq!(std::fs::read(store.path()).unwrap(), before);
    }

    #[test]
    fn sync_merges_saves_and_returns_household_state() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let assets_dir = asset_root(&[]);
        let assets = WebAssets::open(assets_dir.path()).unwrap();
        let key_hex = encode_key(&KEY);
        let body = serde_json::to_vec(&client_household(NOW, "buy milk")).unwrap();

        let merged_again = with_server(KEY, &store, &assets, NOW, move |addr| {
            let response = http(
                addr,
                "POST",
                "/api/sync",
                &auth_headers(&format!("Bearer {key_hex}")),
                &body,
            );
            assert_eq!(response.status, 200);
            assert!(response.headers.contains("content-type: application/json"));
            let merged: Household = serde_json::from_str(&response.body).unwrap();
            assert_eq!(merged.live_tasks().len(), 1);
            assert_eq!(merged.live_tasks()[0].1.title, "buy milk");

            let empty = serde_json::to_vec(&Household::default()).unwrap();
            let second = http(
                addr,
                "POST",
                "/api/sync",
                &auth_headers(&format!("Bearer {key_hex}")),
                &empty,
            );
            assert_eq!(second.status, 200);
            serde_json::from_str(&second.body).unwrap()
        });
        let merged_again: Household = merged_again;
        assert_eq!(merged_again.live_tasks()[0].1.title, "buy milk");
        let saved = store.load_household().unwrap();
        assert_eq!(saved.live_tasks()[0].1.title, "buy milk");
    }

    #[test]
    fn skewed_client_is_rejected_without_changing_the_store() {
        let dir = tempfile::tempdir().unwrap();
        seed_store(dir.path());
        let store = Store::open(dir.path()).unwrap();
        let before = std::fs::read(store.path()).unwrap();
        let assets_dir = asset_root(&[]);
        let assets = WebAssets::open(assets_dir.path()).unwrap();
        let key_hex = encode_key(&KEY);

        let future = NOW + MAX_SKEW_MS + 1_000;
        let mut skewed = Household::default();
        let mut clock = Clock::new(
            DeviceId(2),
            Some(Stamp {
                wall_ms: future,
                counter: 0,
                device: DeviceId(2),
            }),
        );
        skewed
            .upsert_task(&mut clock, NOW, RecordId(9), task("from the future"))
            .unwrap();
        let body = serde_json::to_vec(&skewed).unwrap();

        with_server(KEY, &store, &assets, NOW, move |addr| {
            let response = http(
                addr,
                "POST",
                "/api/sync",
                &auth_headers(&format!("Bearer {key_hex}")),
                &body,
            );
            assert_eq!(response.status, 400);
            assert!(response.body.to_ascii_lowercase().contains("clock"));
        });
        assert_eq!(std::fs::read(store.path()).unwrap(), before);
    }
}
