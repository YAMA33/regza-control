use crate::config::{
    Creds, DEFAULT_CREDS_FILENAME, DEFAULT_PORT, DEFAULT_TARGET_NAME, load_creds_file,
    load_key_map_or_embedded, resolve_input_path,
};
use crate::pair::{PendingPair, cancel_pairing, confirm_pairing, start_pairing};
use crate::remote::{execute_key, execute_raw};
use anyhow::{Context, Result, bail};
use clap::ValueEnum;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

const EMBEDDED_INDEX_HTML: &str = include_str!("../web/index.html");
const EMBEDDED_STYLE_CSS: &str = include_str!("../web/style.css");
const EMBEDDED_APP_JS: &str = include_str!("../web/app.js");
const EMBEDDED_LOCALE_JA: &str = include_str!("../web/locales/ja.json");
const EMBEDDED_LOCALE_EN: &str = include_str!("../web/locales/en.json");

const MAX_BODY_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum UiLang {
    /// Detect from the browser language
    Auto,
    /// Japanese
    Ja,
    /// English
    En,
}

impl UiLang {
    pub fn as_str(self) -> &'static str {
        match self {
            UiLang::Auto => "auto",
            UiLang::Ja => "ja",
            UiLang::En => "en",
        }
    }
}

impl std::fmt::Display for UiLang {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

pub struct ServeOptions {
    pub bind: String,
    pub port: u16,
    pub creds_path: Option<PathBuf>,
    pub initial_target: Option<String>,
    pub config_path: Option<PathBuf>,
    pub web_dir: Option<PathBuf>,
    pub open_browser: bool,
    pub default_lang: UiLang,
}

#[derive(Debug, Clone, Serialize)]
struct TargetInfo {
    name: String,
    host: String,
    port: u16,
    is_default: bool,
    #[serde(skip_serializing)]
    creds: Creds,
}

struct AppState {
    explicit_creds: Option<PathBuf>,
    initial_target: Option<String>,
    explicit_config: Option<PathBuf>,
    web_dir: Option<PathBuf>,
    default_lang: UiLang,
    pending_pair: Mutex<Option<PendingPair>>,
}

struct HttpRequest {
    method: String,
    path: String,
    body: Vec<u8>,
}

struct HttpResponse {
    status_code: u16,
    status_text: &'static str,
    content_type: &'static str,
    body: Vec<u8>,
}

impl HttpResponse {
    fn text(status_code: u16, content_type: &'static str, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status_code,
            status_text: reason_phrase(status_code),
            content_type,
            body: body.into(),
        }
    }

    fn json(status_code: u16, value: &Value) -> Self {
        let body = serde_json::to_vec(value).unwrap_or_else(|_| b"{}".to_vec());
        Self::text(status_code, "application/json; charset=utf-8", body)
    }

    fn error(status_code: u16, message: impl Into<String>) -> Self {
        Self::json(
            status_code,
            &json!({
                "ok": false,
                "error": message.into(),
            }),
        )
    }
}

fn reason_phrase(code: u16) -> &'static str {
    match code {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        _ => "OK",
    }
}

pub fn run_serve(opts: ServeOptions) -> Result<()> {
    // Validate key map upfront so any config syntax error is caught immediately.
    let _ = load_key_map_or_embedded(opts.config_path.as_deref())?;

    let addr = format!("{}:{}", opts.bind, opts.port);
    let listener = TcpListener::bind(&addr)
        .with_context(|| format!("Failed to bind HTTP server to {addr}"))?;

    let local_url = if opts.bind == "0.0.0.0" || opts.bind == "::" {
        format!("http://127.0.0.1:{}", opts.port)
    } else {
        format!("http://{}:{}", opts.bind, opts.port)
    };

    println!("REGZA Web Remote is running at {local_url}");
    if opts.bind == "0.0.0.0" {
        println!(
            "Listening on all interfaces (port {}). Accessible from your LAN.",
            opts.port
        );
    }
    if let Some(dir) = &opts.web_dir {
        println!("Serving custom web assets from: {}", dir.display());
    }
    if opts.default_lang != UiLang::Auto {
        println!("Default Web UI language: {}", opts.default_lang.as_str());
    }
    println!("Press Ctrl+C to stop.");

    if opts.open_browser {
        open_url_in_browser(&local_url);
    }

    let state = Arc::new(AppState {
        explicit_creds: opts.creds_path,
        initial_target: opts.initial_target,
        explicit_config: opts.config_path,
        web_dir: opts.web_dir,
        default_lang: opts.default_lang,
        pending_pair: Mutex::new(None),
    });

    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                let state = Arc::clone(&state);
                thread::spawn(move || {
                    handle_connection(stream, &state);
                });
            }
            Err(err) => {
                eprintln!("Accept error: {err}");
            }
        }
    }

    Ok(())
}

fn open_url_in_browser(url: &str) {
    #[cfg(target_os = "windows")]
    let _ = Command::new("cmd").args(["/C", "start", "", url]).spawn();

    #[cfg(target_os = "macos")]
    let _ = Command::new("open").arg(url).spawn();

    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = Command::new("xdg-open").arg(url).spawn();
}

fn handle_connection(mut stream: TcpStream, state: &AppState) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));

    let resp = match parse_http_request(&mut stream) {
        Ok(Some(req)) => route_request(&req, state),
        Ok(None) => return,
        Err(err) => HttpResponse::error(400, format!("Invalid HTTP request: {err}")),
    };

    let _ = write_http_response(&mut stream, &resp);
}

fn parse_http_request(stream: &mut TcpStream) -> Result<Option<HttpRequest>> {
    let mut reader = BufReader::new(stream);
    let mut request_line = String::new();
    let bytes_read = reader.read_line(&mut request_line)?;
    if bytes_read == 0 {
        return Ok(None);
    }

    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 2 {
        bail!("Malformed request line");
    }
    let method = parts[0].to_uppercase();
    let target = parts[1];

    let raw_path = target.split_once('?').map(|(p, _)| p).unwrap_or(target);
    let path = percent_decode(raw_path);

    let mut content_length: usize = 0;
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line)?;
        if n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.trim().eq_ignore_ascii_case("content-length")
        {
            content_length = value.trim().parse::<usize>().unwrap_or(0);
        }
    }

    if content_length > MAX_BODY_BYTES {
        bail!("Request body exceeds maximum size ({MAX_BODY_BYTES} bytes)");
    }

    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        reader.read_exact(&mut body)?;
    }

    Ok(Some(HttpRequest { method, path, body }))
}

fn write_http_response(stream: &mut TcpStream, resp: &HttpResponse) -> Result<()> {
    let header = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        resp.status_code,
        resp.status_text,
        resp.content_type,
        resp.body.len()
    );
    stream.write_all(header.as_bytes())?;
    stream.write_all(&resp.body)?;
    stream.flush()?;
    Ok(())
}

fn route_request(req: &HttpRequest, state: &AppState) -> HttpResponse {
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/") | ("GET", "/index.html") => serve_asset(
            state,
            "index.html",
            "text/html; charset=utf-8",
            EMBEDDED_INDEX_HTML,
        ),
        ("GET", "/style.css") => serve_asset(
            state,
            "style.css",
            "text/css; charset=utf-8",
            EMBEDDED_STYLE_CSS,
        ),
        ("GET", "/app.js") => serve_asset(
            state,
            "app.js",
            "application/javascript; charset=utf-8",
            EMBEDDED_APP_JS,
        ),
        ("GET", "/locales/ja.json") => serve_asset(
            state,
            "locales/ja.json",
            "application/json; charset=utf-8",
            EMBEDDED_LOCALE_JA,
        ),
        ("GET", "/locales/en.json") => serve_asset(
            state,
            "locales/en.json",
            "application/json; charset=utf-8",
            EMBEDDED_LOCALE_EN,
        ),
        ("GET", "/api/info") => handle_api_info(state),
        ("POST", "/api/key") => handle_api_key(req, state),
        ("POST", "/api/pair/start") => handle_pair_start(req, state),
        ("POST", "/api/pair/confirm") => handle_pair_confirm(req, state),
        ("POST", "/api/pair/cancel") => handle_pair_cancel(state),
        _ if req.path.starts_with("/api/") => HttpResponse::error(
            404,
            format!("Unknown API endpoint: {} {}", req.method, req.path),
        ),
        _ => HttpResponse::text(404, "text/plain; charset=utf-8", "404 Not Found"),
    }
}

fn serve_asset(
    state: &AppState,
    filename: &str,
    content_type: &'static str,
    embedded: &'static str,
) -> HttpResponse {
    if let Some(dir) = &state.web_dir {
        let candidate = dir.join(filename);
        if let Ok(bytes) = fs::read(&candidate) {
            return HttpResponse::text(200, content_type, bytes);
        }
    }
    HttpResponse::text(200, content_type, embedded.as_bytes())
}

fn handle_api_info(state: &AppState) -> HttpResponse {
    let key_map = match load_key_map_or_embedded(state.explicit_config.as_deref()) {
        Ok(map) => map,
        Err(err) => return HttpResponse::error(500, format!("{err:#}")),
    };
    let (targets, default_target) = match load_targets(state.explicit_creds.as_deref()) {
        Ok(res) => res,
        Err(err) => return HttpResponse::error(500, format!("{err:#}")),
    };

    let active_target = state
        .initial_target
        .as_deref()
        .filter(|req| targets.iter().any(|t| t.name == *req))
        .map(str::to_string)
        .or_else(|| default_target.clone())
        .or_else(|| targets.first().map(|t| t.name.clone()));

    HttpResponse::json(
        200,
        &json!({
            "ok": true,
            "targets": targets,
            "default_target": default_target,
            "active_target": active_target,
            "keys": key_map,
            "default_lang": state.default_lang.as_str(),
            "available_langs": ["ja", "en"],
        }),
    )
}

#[derive(Deserialize)]
struct KeyRequest {
    target: Option<String>,
    key: Option<String>,
    raw: Option<String>,
}

fn handle_api_key(req: &HttpRequest, state: &AppState) -> HttpResponse {
    let payload: KeyRequest = match serde_json::from_slice(&req.body) {
        Ok(p) => p,
        Err(err) => return HttpResponse::error(400, format!("Invalid JSON body: {err}")),
    };

    let requested_target = payload
        .target
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(state.initial_target.as_deref());
    let target = match select_target(state.explicit_creds.as_deref(), requested_target) {
        Ok(t) => t,
        Err(err) => return HttpResponse::error(400, format!("{err:#}")),
    };

    if let Some(raw_code) = payload
        .raw
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return match execute_raw(&target.creds, raw_code) {
            Ok(resp) => HttpResponse::json(
                200,
                &json!({
                    "ok": resp.status < 400,
                    "status": resp.status,
                    "body": resp.body,
                    "key_code": raw_code.to_uppercase(),
                    "target": target.name,
                }),
            ),
            Err(err) => HttpResponse::error(502, format!("{err:#}")),
        };
    }

    let Some(key_name) = payload
        .key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return HttpResponse::error(400, "Either 'key' or 'raw' must be provided.");
    };

    let key_map = match load_key_map_or_embedded(state.explicit_config.as_deref()) {
        Ok(map) => map,
        Err(err) => return HttpResponse::error(500, format!("{err:#}")),
    };

    match execute_key(&target.creds, &key_map, key_name) {
        Ok((key_code, resp)) => HttpResponse::json(
            200,
            &json!({
                "ok": resp.status < 400,
                "status": resp.status,
                "body": resp.body,
                "key": key_name.to_lowercase(),
                "key_code": key_code,
                "target": target.name,
            }),
        ),
        Err(err) => HttpResponse::error(502, format!("{err:#}")),
    }
}

#[derive(Deserialize)]
struct PairStartRequest {
    target: Option<String>,
    set_default: Option<bool>,
    host: String,
    port: Option<u16>,
    user_id: Option<String>,
}

fn handle_pair_start(req: &HttpRequest, state: &AppState) -> HttpResponse {
    let payload: PairStartRequest = match serde_json::from_slice(&req.body) {
        Ok(p) => p,
        Err(err) => return HttpResponse::error(400, format!("Invalid JSON body: {err}")),
    };

    let target_name = payload
        .target
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_TARGET_NAME);
    let creds_path = resolve_creds_path(state.explicit_creds.as_deref());

    // Cancel any existing pending pairing session first.
    if let Ok(mut guard) = state.pending_pair.lock()
        && let Some(prev) = guard.take()
    {
        cancel_pairing(&prev);
    }

    let port = payload.port.unwrap_or(DEFAULT_PORT);
    match start_pairing(
        target_name,
        payload.set_default.unwrap_or(false),
        &payload.host,
        port,
        payload.user_id.as_deref(),
        creds_path,
    ) {
        Ok(pending) => {
            let resp_json = json!({
                "ok": true,
                "target": pending.target,
                "host": pending.host,
                "port": pending.port,
                "user_id": pending.user_id,
            });
            if let Ok(mut guard) = state.pending_pair.lock() {
                *guard = Some(pending);
            }
            HttpResponse::json(200, &resp_json)
        }
        Err(err) => HttpResponse::error(502, format!("{err:#}")),
    }
}

#[derive(Deserialize)]
struct PairConfirmRequest {
    pin: String,
}

fn handle_pair_confirm(req: &HttpRequest, state: &AppState) -> HttpResponse {
    let payload: PairConfirmRequest = match serde_json::from_slice(&req.body) {
        Ok(p) => p,
        Err(err) => return HttpResponse::error(400, format!("Invalid JSON body: {err}")),
    };

    let pending = match state.pending_pair.lock() {
        Ok(guard) => guard.clone(),
        Err(_) => None,
    };

    let Some(pending) = pending else {
        return HttpResponse::error(400, "No active pairing session. Start pairing first.");
    };

    match confirm_pairing(&pending, &payload.pin) {
        Ok(creds) => {
            if let Ok(mut guard) = state.pending_pair.lock() {
                *guard = None;
            }
            HttpResponse::json(
                200,
                &json!({
                    "ok": true,
                    "target": pending.target,
                    "host": creds.target_host(),
                    "port": creds.port,
                }),
            )
        }
        Err(err) => HttpResponse::error(400, format!("{err:#}")),
    }
}

fn handle_pair_cancel(state: &AppState) -> HttpResponse {
    if let Ok(mut guard) = state.pending_pair.lock()
        && let Some(pending) = guard.take()
    {
        cancel_pairing(&pending);
    }
    HttpResponse::json(200, &json!({ "ok": true }))
}

fn resolve_creds_path(explicit_creds: Option<&Path>) -> PathBuf {
    resolve_input_path(explicit_creds, DEFAULT_CREDS_FILENAME)
}

fn load_targets(explicit_creds: Option<&Path>) -> Result<(Vec<TargetInfo>, Option<String>)> {
    let creds_path = resolve_creds_path(explicit_creds);
    if !creds_path.exists() {
        return Ok((Vec::new(), None));
    }

    let file = load_creds_file(&creds_path, explicit_creds.is_none())?;
    let default_target = file.effective_default_name().map(str::to_string);

    let targets = file
        .targets
        .into_iter()
        .filter_map(|(name, creds)| {
            let host = creds.target_host()?.to_string();
            let port = creds.port;
            let is_default = default_target.as_deref() == Some(name.as_str());
            Some(TargetInfo {
                name,
                host,
                port,
                is_default,
                creds,
            })
        })
        .collect();

    Ok((targets, default_target))
}

fn select_target(
    explicit_creds: Option<&Path>,
    requested_name: Option<&str>,
) -> Result<TargetInfo> {
    let creds_path = resolve_creds_path(explicit_creds);
    if !creds_path.exists() {
        bail!("No paired TV credentials found. Use the Pair button to pair a REGZA TV first.");
    }

    let file = load_creds_file(&creds_path, explicit_creds.is_none())?;
    let default_target = file.effective_default_name().map(str::to_string);
    let (name, creds) = file.select_target(requested_name)?;
    let host = creds
        .target_host()
        .context("Selected target does not contain a host")?
        .to_string();
    Ok(TargetInfo {
        name: name.to_string(),
        host,
        port: creds.port,
        is_default: default_target.as_deref() == Some(name),
        creds: creds.clone(),
    })
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                    out.push((hi << 4) | lo);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{CredsFile, save_creds_file};
    use std::collections::{HashMap, HashSet};

    #[test]
    fn test_embedded_assets_non_empty() {
        assert!(EMBEDDED_INDEX_HTML.contains("<html"));
        assert!(!EMBEDDED_STYLE_CSS.is_empty());
        assert!(!EMBEDDED_APP_JS.is_empty());

        let ja: HashMap<String, String> =
            serde_json::from_str(EMBEDDED_LOCALE_JA).expect("ja.json should be valid JSON");
        let en: HashMap<String, String> =
            serde_json::from_str(EMBEDDED_LOCALE_EN).expect("en.json should be valid JSON");
        let ja_keys: HashSet<&String> = ja.keys().collect();
        let en_keys: HashSet<&String> = en.keys().collect();
        assert_eq!(
            ja_keys, en_keys,
            "ja.json and en.json must have identical keys"
        );

        for attr in [
            "data-i18n=\"",
            "data-i18n-title=\"",
            "data-i18n-placeholder=\"",
            "data-i18n-aria-label=\"",
        ] {
            let mut rest = EMBEDDED_INDEX_HTML;
            while let Some(idx) = rest.find(attr) {
                rest = &rest[idx + attr.len()..];
                let end = rest.find('"').expect("unterminated data-i18n attribute");
                let key = &rest[..end];
                assert!(
                    ja.contains_key(key),
                    "HTML key '{key}' (from {attr}) missing in locale files"
                );
                rest = &rest[end + 1..];
            }
        }
    }

    #[test]
    fn test_http_routing_and_api_info_single_file_targets() {
        let tmp_path = std::env::temp_dir().join(format!(
            "regza_control_test_creds_{}.yaml",
            std::process::id()
        ));
        let mut creds_file = CredsFile::default();
        creds_file.upsert_target(
            "living".to_string(),
            Creds {
                host: "192.168.1.10".to_string(),
                port: 4430,
                user_id: "AA-BB-CC-DD-EE-01".to_string(),
                password: "pw1".to_string(),
            },
            true,
        );
        creds_file.upsert_target(
            "bedroom".to_string(),
            Creds {
                host: "192.168.1.11".to_string(),
                port: 4430,
                user_id: "AA-BB-CC-DD-EE-02".to_string(),
                password: "pw2".to_string(),
            },
            false,
        );
        save_creds_file(&tmp_path, &creds_file).unwrap();

        let state = AppState {
            explicit_creds: Some(tmp_path.clone()),
            initial_target: Some("bedroom".to_string()),
            explicit_config: None,
            web_dir: None,
            default_lang: UiLang::En,
            pending_pair: Mutex::new(None),
        };

        let index_req = HttpRequest {
            method: "GET".into(),
            path: "/".into(),
            body: Vec::new(),
        };
        let index_resp = route_request(&index_req, &state);
        assert_eq!(index_resp.status_code, 200);
        assert_eq!(index_resp.content_type, "text/html; charset=utf-8");

        let locale_req = HttpRequest {
            method: "GET".into(),
            path: "/locales/en.json".into(),
            body: Vec::new(),
        };
        let locale_resp = route_request(&locale_req, &state);
        assert_eq!(locale_resp.status_code, 200);
        assert_eq!(locale_resp.content_type, "application/json; charset=utf-8");

        let info_req = HttpRequest {
            method: "GET".into(),
            path: "/api/info".into(),
            body: Vec::new(),
        };
        let info_resp = route_request(&info_req, &state);
        assert_eq!(info_resp.status_code, 200);
        let parsed: Value = serde_json::from_slice(&info_resp.body).unwrap();
        assert_eq!(parsed.get("ok").and_then(Value::as_bool), Some(true));
        assert_eq!(
            parsed.get("default_target").and_then(Value::as_str),
            Some("living")
        );
        assert_eq!(
            parsed.get("active_target").and_then(Value::as_str),
            Some("bedroom")
        );
        assert_eq!(
            parsed
                .get("targets")
                .and_then(Value::as_array)
                .map(|a| a.len()),
            Some(2)
        );
        assert!(parsed.get("keys").and_then(Value::as_object).is_some());
        assert_eq!(
            parsed.get("default_lang").and_then(Value::as_str),
            Some("en")
        );
        assert_eq!(
            parsed
                .get("available_langs")
                .and_then(Value::as_array)
                .map(|a| a.len()),
            Some(2)
        );

        let _ = fs::remove_file(&tmp_path);
    }
}
