use crate::config::{
    exe_dir, load_creds, load_key_map_or_embedded, Creds, DEFAULT_CREDS_FILENAME, DEFAULT_PORT,
};
use crate::pair::{cancel_pairing, confirm_pairing, start_pairing, PendingPair};
use crate::remote::{execute_get, execute_key, execute_raw};
use anyhow::{bail, Context, Result};
use clap::ValueEnum;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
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
    pub config_path: Option<PathBuf>,
    pub web_dir: Option<PathBuf>,
    pub open_browser: bool,
    pub default_lang: UiLang,
}

#[derive(Debug, Clone, Serialize)]
struct ProfileInfo {
    id: String,
    name: String,
    host: String,
    port: u16,
    #[serde(skip_serializing)]
    creds: Creds,
}

struct AppState {
    explicit_creds: Option<PathBuf>,
    explicit_config: Option<PathBuf>,
    web_dir: Option<PathBuf>,
    default_lang: UiLang,
    pending_pair: Mutex<Option<PendingPair>>,
}

struct HttpRequest {
    method: String,
    path: String,
    query: HashMap<String, String>,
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
        println!("Listening on all interfaces (port {}). Accessible from your LAN.", opts.port);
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

    let parts: Vec<&str> = request_line.trim_end().split_whitespace().collect();
    if parts.len() < 2 {
        bail!("Malformed request line");
    }
    let method = parts[0].to_uppercase();
    let target = parts[1];

    let (raw_path, raw_query) = match target.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (target, None),
    };
    let path = percent_decode(raw_path);
    let query = raw_query.map(parse_query_string).unwrap_or_default();

    let mut content_length: usize = 0;
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line)?;
        if n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-length") {
                content_length = value.trim().parse::<usize>().unwrap_or(0);
            }
        }
    }

    if content_length > MAX_BODY_BYTES {
        bail!("Request body exceeds maximum size ({MAX_BODY_BYTES} bytes)");
    }

    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        reader.read_exact(&mut body)?;
    }

    Ok(Some(HttpRequest {
        method,
        path,
        query,
        body,
    }))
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
        ("GET", "/") | ("GET", "/index.html") => {
            serve_asset(state, "index.html", "text/html; charset=utf-8", EMBEDDED_INDEX_HTML)
        }
        ("GET", "/style.css") => {
            serve_asset(state, "style.css", "text/css; charset=utf-8", EMBEDDED_STYLE_CSS)
        }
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
        ("GET", "/api/status") => handle_api_tv_get(req, state, "/v2/remote/play/status"),
        ("GET", "/api/support") => handle_api_tv_get(req, state, "/v2/remote/support"),
        ("POST", "/api/pair/start") => handle_pair_start(req, state),
        ("POST", "/api/pair/confirm") => handle_pair_confirm(req, state),
        ("POST", "/api/pair/cancel") => handle_pair_cancel(state),
        _ if req.path.starts_with("/api/") => {
            HttpResponse::error(404, format!("Unknown API endpoint: {} {}", req.method, req.path))
        }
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
    let profiles = discover_profiles(state.explicit_creds.as_deref());
    let active_profile = profiles.first().map(|p| p.id.clone());

    HttpResponse::json(
        200,
        &json!({
            "ok": true,
            "profiles": profiles,
            "active_profile": active_profile,
            "keys": key_map,
            "default_lang": state.default_lang.as_str(),
            "available_langs": ["ja", "en"],
        }),
    )
}

#[derive(Deserialize)]
struct KeyRequest {
    profile: Option<String>,
    key: Option<String>,
    raw: Option<String>,
}

fn handle_api_key(req: &HttpRequest, state: &AppState) -> HttpResponse {
    let payload: KeyRequest = match serde_json::from_slice(&req.body) {
        Ok(p) => p,
        Err(err) => return HttpResponse::error(400, format!("Invalid JSON body: {err}")),
    };

    let profile = match select_profile(state.explicit_creds.as_deref(), payload.profile.as_deref())
    {
        Ok(p) => p,
        Err(err) => return HttpResponse::error(400, format!("{err:#}")),
    };

    if let Some(raw_code) = payload.raw.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        return match execute_raw(&profile.creds, raw_code) {
            Ok(resp) => HttpResponse::json(
                200,
                &json!({
                    "ok": resp.status < 400,
                    "status": resp.status,
                    "body": resp.body,
                    "key_code": raw_code.to_uppercase(),
                    "profile": profile.id,
                }),
            ),
            Err(err) => HttpResponse::error(502, format!("{err:#}")),
        };
    }

    let Some(key_name) = payload.key.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
        return HttpResponse::error(400, "Either 'key' or 'raw' must be provided.");
    };

    let key_map = match load_key_map_or_embedded(state.explicit_config.as_deref()) {
        Ok(map) => map,
        Err(err) => return HttpResponse::error(500, format!("{err:#}")),
    };

    match execute_key(&profile.creds, &key_map, key_name) {
        Ok((key_code, resp)) => HttpResponse::json(
            200,
            &json!({
                "ok": resp.status < 400,
                "status": resp.status,
                "body": resp.body,
                "key": key_name.to_lowercase(),
                "key_code": key_code,
                "profile": profile.id,
            }),
        ),
        Err(err) => HttpResponse::error(502, format!("{err:#}")),
    }
}

fn handle_api_tv_get(req: &HttpRequest, state: &AppState, tv_path: &str) -> HttpResponse {
    let profile_id = req.query.get("profile").map(String::as_str);
    let profile = match select_profile(state.explicit_creds.as_deref(), profile_id) {
        Ok(p) => p,
        Err(err) => return HttpResponse::error(400, format!("{err:#}")),
    };

    match execute_get(&profile.creds, tv_path) {
        Ok(resp) => {
            let parsed_json: Option<Value> = serde_json::from_str(&resp.body).ok();
            HttpResponse::json(
                200,
                &json!({
                    "ok": resp.status < 400,
                    "status": resp.status,
                    "body": resp.body,
                    "json": parsed_json,
                    "profile": profile.id,
                }),
            )
        }
        Err(err) => HttpResponse::error(502, format!("{err:#}")),
    }
}

#[derive(Deserialize)]
struct PairStartRequest {
    host: String,
    port: Option<u16>,
    user_id: Option<String>,
    filename: Option<String>,
}

fn handle_pair_start(req: &HttpRequest, state: &AppState) -> HttpResponse {
    let payload: PairStartRequest = match serde_json::from_slice(&req.body) {
        Ok(p) => p,
        Err(err) => return HttpResponse::error(400, format!("Invalid JSON body: {err}")),
    };

    let creds_path = match resolve_pair_output_path(
        state.explicit_creds.as_deref(),
        payload.filename.as_deref(),
    ) {
        Ok(p) => p,
        Err(err) => return HttpResponse::error(400, format!("{err:#}")),
    };

    // Cancel any existing pending pairing session first.
    if let Ok(mut guard) = state.pending_pair.lock() {
        if let Some(prev) = guard.take() {
            cancel_pairing(&prev);
        }
    }

    let port = payload.port.unwrap_or(DEFAULT_PORT);
    match start_pairing(
        &payload.host,
        port,
        payload.user_id.as_deref(),
        creds_path.clone(),
    ) {
        Ok(pending) => {
            let resp_json = json!({
                "ok": true,
                "host": pending.host,
                "port": pending.port,
                "user_id": pending.user_id,
                "filename": pending.creds_path.file_name().and_then(|s| s.to_str()).unwrap_or(DEFAULT_CREDS_FILENAME),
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
            let profile_id = pending
                .creds_path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(DEFAULT_CREDS_FILENAME)
                .to_string();
            HttpResponse::json(
                200,
                &json!({
                    "ok": true,
                    "profile": profile_id,
                    "host": creds.target_host(),
                    "port": creds.port,
                }),
            )
        }
        Err(err) => HttpResponse::error(400, format!("{err:#}")),
    }
}

fn handle_pair_cancel(state: &AppState) -> HttpResponse {
    if let Ok(mut guard) = state.pending_pair.lock() {
        if let Some(pending) = guard.take() {
            cancel_pairing(&pending);
        }
    }
    HttpResponse::json(200, &json!({ "ok": true }))
}

fn resolve_pair_output_path(
    explicit_creds: Option<&Path>,
    raw_filename: Option<&str>,
) -> Result<PathBuf> {
    let trimmed = raw_filename.map(str::trim).filter(|s| !s.is_empty());
    if let Some(name) = trimmed {
        if name.contains('/') || name.contains('\\') || name.contains("..") {
            bail!("Filename must not contain path separators or '..'");
        }
        let final_name = if name.ends_with(".yaml") || name.ends_with(".yml") {
            name.to_string()
        } else {
            format!("{name}.yaml")
        };
        return Ok(PathBuf::from(final_name));
    }
    if let Some(explicit) = explicit_creds {
        return Ok(explicit.to_path_buf());
    }
    Ok(PathBuf::from(DEFAULT_CREDS_FILENAME))
}

fn discover_profiles(explicit_creds: Option<&Path>) -> Vec<ProfileInfo> {
    let mut profiles = Vec::new();
    let mut seen_paths: HashSet<PathBuf> = HashSet::new();

    if let Some(explicit) = explicit_creds {
        if explicit.exists() {
            if let Some(profile) = try_load_profile(explicit) {
                let canon = fs::canonicalize(explicit).unwrap_or_else(|_| explicit.to_path_buf());
                seen_paths.insert(canon);
                profiles.push(profile);
            }
        }
    }

    let mut search_dirs: Vec<PathBuf> = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        search_dirs.push(cwd);
    }
    if let Some(ed) = exe_dir() {
        if !search_dirs.contains(&ed) {
            search_dirs.push(ed);
        }
    }

    let mut discovered: Vec<ProfileInfo> = Vec::new();
    for dir in search_dirs {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
                continue;
            };
            if !ext.eq_ignore_ascii_case("yaml") && !ext.eq_ignore_ascii_case("yml") {
                continue;
            }
            let canon = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            if seen_paths.contains(&canon) {
                continue;
            }
            if let Some(profile) = try_load_profile(&path) {
                seen_paths.insert(canon);
                discovered.push(profile);
            }
        }
    }

    // Sort discovered profiles: regza_creds.yaml first, then alphabetically.
    discovered.sort_by(|a, b| {
        let a_default = a.id.eq_ignore_ascii_case(DEFAULT_CREDS_FILENAME);
        let b_default = b.id.eq_ignore_ascii_case(DEFAULT_CREDS_FILENAME);
        b_default.cmp(&a_default).then_with(|| a.id.cmp(&b.id))
    });

    profiles.extend(discovered);
    profiles
}

fn try_load_profile(path: &Path) -> Option<ProfileInfo> {
    let creds = load_creds(path, false).ok()?;
    let host = creds.target_host()?.to_string();
    let id = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(DEFAULT_CREDS_FILENAME)
        .to_string();
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(&id)
        .to_string();

    Some(ProfileInfo {
        id,
        name,
        host,
        port: creds.port,
        creds,
    })
}

fn select_profile(explicit_creds: Option<&Path>, requested_id: Option<&str>) -> Result<ProfileInfo> {
    let profiles = discover_profiles(explicit_creds);
    if profiles.is_empty() {
        bail!("No paired TV credentials found. Use the Pair button to pair a REGZA TV first.");
    }
    if let Some(req_id) = requested_id.map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(found) = profiles.into_iter().find(|p| p.id == req_id) {
            return Ok(found);
        }
        bail!("Unknown TV profile: {req_id}");
    }
    Ok(profiles.into_iter().next().unwrap())
}

fn parse_query_string(query: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = match pair.split_once('=') {
            Some((k, v)) => (k, v),
            None => (pair, ""),
        };
        map.insert(percent_decode(k), percent_decode(v));
    }
    map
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

    #[test]
    fn test_parse_query_string() {
        let q = parse_query_string("profile=living_room.yaml&foo=bar+baz%201");
        assert_eq!(q.get("profile").map(String::as_str), Some("living_room.yaml"));
        assert_eq!(q.get("foo").map(String::as_str), Some("bar baz 1"));
    }

    #[test]
    fn test_resolve_pair_output_path_sanitization() {
        assert_eq!(
            resolve_pair_output_path(None, Some("bedroom")).unwrap(),
            PathBuf::from("bedroom.yaml")
        );
        assert_eq!(
            resolve_pair_output_path(None, Some("living.yaml")).unwrap(),
            PathBuf::from("living.yaml")
        );
        assert!(resolve_pair_output_path(None, Some("../evil.yaml")).is_err());
        assert!(resolve_pair_output_path(None, Some("a/b.yaml")).is_err());
    }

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
        assert_eq!(ja_keys, en_keys, "ja.json and en.json must have identical keys");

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
    fn test_http_routing_and_api_info() {
        let state = AppState {
            explicit_creds: None,
            explicit_config: None,
            web_dir: None,
            default_lang: UiLang::En,
            pending_pair: Mutex::new(None),
        };

        let index_req = HttpRequest {
            method: "GET".into(),
            path: "/".into(),
            query: HashMap::new(),
            body: Vec::new(),
        };
        let index_resp = route_request(&index_req, &state);
        assert_eq!(index_resp.status_code, 200);
        assert_eq!(index_resp.content_type, "text/html; charset=utf-8");

        let locale_req = HttpRequest {
            method: "GET".into(),
            path: "/locales/en.json".into(),
            query: HashMap::new(),
            body: Vec::new(),
        };
        let locale_resp = route_request(&locale_req, &state);
        assert_eq!(locale_resp.status_code, 200);
        assert_eq!(locale_resp.content_type, "application/json; charset=utf-8");

        let info_req = HttpRequest {
            method: "GET".into(),
            path: "/api/info".into(),
            query: HashMap::new(),
            body: Vec::new(),
        };
        let info_resp = route_request(&info_req, &state);
        assert_eq!(info_resp.status_code, 200);
        let parsed: Value = serde_json::from_slice(&info_resp.body).unwrap();
        assert_eq!(parsed.get("ok").and_then(Value::as_bool), Some(true));
        assert!(parsed.get("keys").and_then(Value::as_object).is_some());
        assert_eq!(parsed.get("default_lang").and_then(Value::as_str), Some("en"));
        assert_eq!(
            parsed
                .get("available_langs")
                .and_then(Value::as_array)
                .map(|a| a.len()),
            Some(2)
        );
    }
}
