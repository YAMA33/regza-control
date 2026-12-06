use crate::config::{
    format_url_host, load_creds, load_key_map, resolve_input_path, Creds, DEFAULT_CONFIG_FILENAME,
    DEFAULT_CREDS_FILENAME,
};
use crate::http_client::{build_client, get_with_digest, DigestCredentials};
use anyhow::{bail, Result};
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct ApiResponse {
    pub status: u16,
    pub body: String,
}

pub enum RemoteAction {
    Support,
    Status,
    Get(String),
    Hdmi(String),
    Raw(String),
    Key(String),
}

pub fn print_usage(key_map: &HashMap<String, String>) {
    let mut keys: Vec<&str> = key_map.keys().map(String::as_str).collect();
    keys.sort_unstable();

    println!("Usage:");
    println!("  regza_control pair [-c <credentials-file>] [--host <host>] [--port <port>] [--user-id <id>]");
    println!("  regza_control webui [--bind <addr>] [--port <port>] [--open] [--lang <auto|ja|en>] [--web-dir <dir>]");
    println!("  regza_control [-c <credentials-file>] [--config <config-file>] <command>");
    println!("  regza_control [-c <credentials-file>] [--config <config-file>] hdmi <1-4>");
    println!("  regza_control [-c <credentials-file>] raw <key code, e.g. 40BF0F>");
    println!("  regza_control [-c <credentials-file>] get <v2 path, e.g. /v2/remote/support>");
    println!();
    println!("Options:");
    println!("  -c, --creds <PATH>   Path to the credentials file (default: {DEFAULT_CREDS_FILENAME})");
    println!("  --config <PATH>      Path to the config file (default: {DEFAULT_CONFIG_FILENAME})");
    println!();
    println!(
        "Available commands: {}, hdmi <1-4>, support, status, pair, webui",
        keys.join(", ")
    );
}

pub fn show_usage(config_arg: Option<&Path>) -> Result<()> {
    let config_path = resolve_input_path(config_arg, DEFAULT_CONFIG_FILENAME);
    let key_map = load_key_map(&config_path)?;
    print_usage(&key_map);
    Ok(())
}

pub fn run_remote(
    creds_arg: Option<&Path>,
    config_arg: Option<&Path>,
    action: RemoteAction,
) -> Result<()> {
    let config_path = resolve_input_path(config_arg, DEFAULT_CONFIG_FILENAME);
    let creds_path = resolve_input_path(creds_arg, DEFAULT_CREDS_FILENAME);

    let creds = load_creds(&creds_path, creds_arg.is_none())?;
    let host = match creds.target_host() {
        Some(h) => h,
        None => bail!(
            "Credentials file does not contain a target host (host / ip): {}",
            creds_path.display()
        ),
    };

    let base_url = format!("https://{}:{}", format_url_host(host), creds.port);
    let auth = DigestCredentials {
        user_id: &creds.user_id,
        password: &creds.password,
    };
    let client = build_client(5)?;

    match action {
        RemoteAction::Support => {
            let resp = get_with_digest(&client, &format!("{base_url}/v2/remote/support"), &auth)?;
            let status = resp.status().as_u16();
            let text = resp.text().unwrap_or_default();
            println!("HTTP {status}\n{text}");
            return Ok(());
        }
        RemoteAction::Status => {
            let resp =
                get_with_digest(&client, &format!("{base_url}/v2/remote/play/status"), &auth)?;
            let status = resp.status().as_u16();
            let text = resp.text().unwrap_or_default();
            println!("HTTP {status}\n{text}");
            return Ok(());
        }
        RemoteAction::Get(raw_path) => {
            let path = if raw_path.starts_with('/') {
                raw_path
            } else {
                format!("/{raw_path}")
            };
            let resp = get_with_digest(&client, &format!("{base_url}{path}"), &auth)?;
            let status = resp.status().as_u16();
            let text = resp.text().unwrap_or_default();
            println!("HTTP {status}\n{text}");
            return Ok(());
        }
        RemoteAction::Hdmi(num) => {
            if !matches!(num.as_str(), "1" | "2" | "3" | "4") {
                bail!("Usage: regza_control [-c <credentials-file>] [--config <config-file>] hdmi <1-4>");
            }
            let key_map = load_key_map(&config_path)?;
            let hdmi_key = format!("hdmi{num}");
            let key_code = match key_map.get(&hdmi_key) {
                Some(code) => code.clone(),
                None => bail!(
                    "Key '{}' is not defined in config: {}",
                    hdmi_key,
                    config_path.display()
                ),
            };
            send_key(&client, &base_url, &auth, &key_code)?;
        }
        RemoteAction::Raw(code) => {
            let key_code = code.to_uppercase();
            send_key(&client, &base_url, &auth, &key_code)?;
        }
        RemoteAction::Key(name) => {
            let key_map = load_key_map(&config_path)?;
            let cmd = name.to_lowercase();
            let key_code = match key_map.get(&cmd) {
                Some(code) => code.clone(),
                None => bail!("Unknown command: {cmd}"),
            };
            send_key(&client, &base_url, &auth, &key_code)?;
        }
    }

    Ok(())
}

pub fn execute_raw(creds: &Creds, key_code: &str) -> Result<ApiResponse> {
    let host = match creds.target_host() {
        Some(h) => h,
        None => bail!("Credentials do not contain a target host (host / ip)"),
    };
    let base_url = format!("https://{}:{}", format_url_host(host), creds.port);
    let auth = DigestCredentials {
        user_id: &creds.user_id,
        password: &creds.password,
    };
    let client = build_client(5)?;
    let code = key_code.trim().to_uppercase();
    let url = format!("{base_url}/remote/remote.htm?key={code}");
    let resp = get_with_digest(&client, &url, &auth)?;
    let status = resp.status().as_u16();
    let body = resp.text().unwrap_or_default();
    Ok(ApiResponse { status, body })
}

pub fn execute_key(
    creds: &Creds,
    key_map: &HashMap<String, String>,
    key_name: &str,
) -> Result<(String, ApiResponse)> {
    let cmd = key_name.trim().to_lowercase();
    let key_code = match key_map.get(&cmd) {
        Some(code) => code.clone(),
        None => bail!("Unknown command: {cmd}"),
    };
    let resp = execute_raw(creds, &key_code)?;
    Ok((key_code, resp))
}

pub fn execute_get(creds: &Creds, raw_path: &str) -> Result<ApiResponse> {
    let host = match creds.target_host() {
        Some(h) => h,
        None => bail!("Credentials do not contain a target host (host / ip)"),
    };
    let base_url = format!("https://{}:{}", format_url_host(host), creds.port);
    let auth = DigestCredentials {
        user_id: &creds.user_id,
        password: &creds.password,
    };
    let client = build_client(5)?;
    let path = if raw_path.starts_with('/') {
        raw_path.to_string()
    } else {
        format!("/{raw_path}")
    };
    let url = format!("{base_url}{path}");
    let resp = get_with_digest(&client, &url, &auth)?;
    let status = resp.status().as_u16();
    let body = resp.text().unwrap_or_default();
    Ok(ApiResponse { status, body })
}

fn send_key(
    client: &reqwest::blocking::Client,
    base_url: &str,
    auth: &DigestCredentials<'_>,
    key_code: &str,
) -> Result<()> {
    let url = format!("{base_url}/remote/remote.htm?key={key_code}");
    let resp = get_with_digest(client, &url, auth)?;
    let status = resp.status().as_u16();
    let text = resp.text().unwrap_or_default();
    println!("GET {url} -> HTTP {status} | Body: {text:?}");
    Ok(())
}
