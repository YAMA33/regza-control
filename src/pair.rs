use crate::config::{
    Creds, DEFAULT_CREDS_FILENAME, DEFAULT_TARGET_NAME, format_url_host, load_creds_file_optional,
    normalize_host, resolve_input_path, upsert_target_in_file, validate_target_name,
};
use crate::crypto::{decrypt_password, generate_user_id};
use crate::http_client::{DigestCredentials, build_client, post_empty_with_digest, post_form};
use anyhow::{Context, Result, bail};
use serde_json::Value;
use std::env;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub struct PairOptions {
    pub creds_path: Option<PathBuf>,
    pub target: Option<String>,
    pub set_default: bool,
    pub host: Option<String>,
    pub port: u16,
    pub user_id: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PendingPair {
    pub target: String,
    pub set_default: bool,
    pub host: String,
    pub port: u16,
    pub user_id: String,
    pub salt: String,
    pub encrypted_password: String,
    pub confirm_url: String,
    pub cancel_url: String,
    pub creds_path: PathBuf,
}

pub fn start_pairing(
    raw_target: &str,
    set_default: bool,
    raw_host: &str,
    port: u16,
    raw_user_id: Option<&str>,
    creds_path: PathBuf,
) -> Result<PendingPair> {
    let target = validate_target_name(raw_target)?;
    let host = normalize_host(raw_host);
    if host.is_empty() {
        bail!("No target host was specified.");
    }

    let user_id = match raw_user_id.map(str::trim).filter(|s| !s.is_empty()) {
        Some(uid) => uid.to_string(),
        None => generate_user_id(),
    };

    let base_url = format!("https://{}:{port}", format_url_host(&host));
    let req_url = format!("{base_url}/v2/public/request_connection");
    let confirm_url = format!("{base_url}/v2/remote/confirm_connection");
    let cancel_url = format!("{base_url}/v2/public/cancel_connection");

    let client = build_client(5)?;
    let data = request_pin(&client, &req_url, &cancel_url, &user_id)?;
    if data.get("status").and_then(Value::as_i64) != Some(0) {
        bail!("request_connection failed: {data}");
    }

    let salt = data
        .get("salt")
        .and_then(Value::as_str)
        .context("Missing 'salt' in request_connection response")?
        .to_string();
    let encrypted_password = data
        .get("password")
        .and_then(Value::as_str)
        .context("Missing 'password' in request_connection response")?
        .to_string();

    Ok(PendingPair {
        target,
        set_default,
        host,
        port,
        user_id,
        salt,
        encrypted_password,
        confirm_url,
        cancel_url,
        creds_path,
    })
}

pub fn confirm_pairing(pending: &PendingPair, pin: &str) -> Result<Creds> {
    let pin = pin.trim();
    if pin.is_empty() {
        bail!("PIN must not be empty.");
    }

    let client = build_client(5)?;
    let password = decrypt_password(pin, &pending.salt, &pending.encrypted_password)?;
    let auth = DigestCredentials {
        user_id: &pending.user_id,
        password: &password,
    };

    let cresp = post_empty_with_digest(&client, &pending.confirm_url, &auth)?;
    let status_code = cresp.status();
    let body_text = cresp.text().unwrap_or_default();
    if !status_code.is_success() {
        bail!(
            "confirm_connection failed with HTTP {}: {}",
            status_code.as_u16(),
            body_text
        );
    }

    let cjson: Value =
        serde_json::from_str(&body_text).context("Failed to parse confirm_connection JSON")?;
    if cjson.get("status").and_then(Value::as_i64) != Some(0) {
        bail!("Pairing failed: {cjson}");
    }

    let creds = Creds {
        host: pending.host.clone(),
        port: pending.port,
        user_id: pending.user_id.clone(),
        password,
    };
    upsert_target_in_file(
        &pending.creds_path,
        &pending.target,
        creds.clone(),
        pending.set_default,
    )?;
    Ok(creds)
}

pub fn cancel_pairing(pending: &PendingPair) {
    if let Ok(client) = build_client(3) {
        let _ = post_form(
            &client,
            &pending.cancel_url,
            &[("user_id", pending.user_id.as_str())],
        );
    }
}

fn prompt_line(prompt: &str) -> Result<String> {
    print!("{prompt}");
    io::stdout().flush()?;
    let mut buf = String::new();
    let n = io::stdin().read_line(&mut buf)?;
    if n == 0 {
        bail!("Interrupted.");
    }
    Ok(buf.trim().to_string())
}

fn request_pin(
    client: &reqwest::blocking::Client,
    req_url: &str,
    cancel_url: &str,
    user_id: &str,
) -> Result<Value> {
    let resp = post_form(client, req_url, &[("user_id", user_id)])?
        .error_for_status()
        .context("request_connection returned an HTTP error")?;
    let mut data: Value = resp
        .json()
        .context("Failed to parse request_connection JSON")?;

    if data.get("status").and_then(Value::as_i64) != Some(0) {
        // Try cancelling stale pairing session and retry once
        let _ = post_form(client, cancel_url, &[("user_id", user_id)]);
        let retry_resp = post_form(client, req_url, &[("user_id", user_id)])?
            .error_for_status()
            .context("request_connection retry returned an HTTP error")?;
        data = retry_resp
            .json()
            .context("Failed to parse request_connection retry JSON")?;
    }
    Ok(data)
}

pub fn run_pair(opts: PairOptions) -> Result<()> {
    let creds_path = resolve_input_path(opts.creds_path.as_deref(), DEFAULT_CREDS_FILENAME);
    let port = opts.port;

    let target = if let Some(t) = opts.target {
        validate_target_name(&t)?
    } else {
        let default_target = env::var("REGZA_TARGET")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| DEFAULT_TARGET_NAME.to_string());
        let entered = prompt_line(&format!(
            "Enter the target name (e.g. living) [{default_target}]: "
        ))?;
        if entered.is_empty() {
            validate_target_name(&default_target)?
        } else {
            validate_target_name(&entered)?
        }
    };

    let existing_file = load_creds_file_optional(&creds_path)?;
    if existing_file.targets.contains_key(&target) {
        println!(
            "Target '{target}' already exists in {}.",
            creds_path.display()
        );
        let ans = prompt_line("Overwrite it? [y/N]: ")?.to_lowercase();
        if ans != "y" && ans != "yes" {
            println!("Cancelled.");
            return Ok(());
        }
    }

    let host = if let Some(h) = opts.host {
        normalize_host(&h)
    } else {
        let env_host = env::var("REGZA_HOST")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| env::var("REGZA_IP").ok().filter(|s| !s.trim().is_empty()));

        if let Some(default_host) = env_host {
            let entered = prompt_line(&format!(
                "Enter the IP address or hostname of the TV [{default_host}]: "
            ))?;
            if entered.is_empty() {
                normalize_host(&default_host)
            } else {
                normalize_host(&entered)
            }
        } else {
            let entered = prompt_line("Enter the IP address or hostname of the TV: ")?;
            normalize_host(&entered)
        }
    };

    if host.is_empty() {
        bail!("No target host was specified. Aborting.");
    }

    let user_id = if let Some(uid) = opts.user_id {
        let trimmed = uid.trim();
        if trimmed.is_empty() {
            generate_user_id()
        } else {
            trimmed.to_string()
        }
    } else if let Some(env_uid) = env::var("REGZA_USER_ID")
        .ok()
        .filter(|s| !s.trim().is_empty())
    {
        let entered = prompt_line(&format!(
            "Enter the user ID / MAC address (e.g. AA-BB-CC-DD-EE-01) [{env_uid}]: "
        ))?;
        if entered.is_empty() { env_uid } else { entered }
    } else {
        let entered = prompt_line(
            "Enter the user ID / MAC address (e.g. AA-BB-CC-DD-EE-01, leave blank for random): ",
        )?;
        if entered.is_empty() {
            generate_user_id()
        } else {
            entered
        }
    };

    let base_url = format!("https://{}:{port}", format_url_host(&host));
    let req_url = format!("{base_url}/v2/public/request_connection");
    let confirm_url = format!("{base_url}/v2/remote/confirm_connection");
    let cancel_url = format!("{base_url}/v2/public/cancel_connection");

    // Register Ctrl+C handler to cancel the pairing request on the TV.
    let cancel_state: Arc<Mutex<Option<(String, String)>>> =
        Arc::new(Mutex::new(Some((cancel_url.clone(), user_id.clone()))));
    let cancel_state_handler = Arc::clone(&cancel_state);
    let _ = ctrlc::set_handler(move || {
        if let Ok(guard) = cancel_state_handler.lock()
            && let Some((url, uid)) = guard.as_ref()
            && let Ok(c) = build_client(3)
        {
            let _ = post_form(&c, url, &[("user_id", uid.as_str())]);
        }
        eprintln!("\nInterrupted. The connection request was cancelled.");
        std::process::exit(1);
    });

    let client = build_client(5)?;
    println!("Target REGZA [{target}]: {base_url} (user_id={user_id})");

    let data = request_pin(&client, &req_url, &cancel_url, &user_id)?;
    if data.get("status").and_then(Value::as_i64) != Some(0) {
        bail!("request_connection failed: {data}");
    }

    println!("A 4-digit PIN has been displayed on the TV screen.");
    let pin = prompt_line("Enter the 4-digit PIN shown on the TV: ")?;
    if pin.is_empty() {
        let _ = post_form(&client, &cancel_url, &[("user_id", &user_id)]);
        bail!("Pairing cancelled.");
    }

    let salt = data
        .get("salt")
        .and_then(Value::as_str)
        .context("Missing 'salt' in request_connection response")?;
    let encrypted_pw = data
        .get("password")
        .and_then(Value::as_str)
        .context("Missing 'password' in request_connection response")?;

    let password = decrypt_password(&pin, salt, encrypted_pw)?;
    let auth = DigestCredentials {
        user_id: &user_id,
        password: &password,
    };

    let cresp = post_empty_with_digest(&client, &confirm_url, &auth)?;
    let status_code = cresp.status();
    let headers_debug = format!("{:?}", cresp.headers());
    let body_text = cresp.text().unwrap_or_default();
    println!(
        "confirm_connection -> HTTP {}: {}",
        status_code.as_u16(),
        body_text
    );
    if !status_code.is_success() {
        println!("Headers: {headers_debug}");
        bail!(
            "confirm_connection failed with HTTP {}",
            status_code.as_u16()
        );
    }

    let cjson: Value =
        serde_json::from_str(&body_text).context("Failed to parse confirm_connection JSON")?;
    if cjson.get("status").and_then(Value::as_i64) != Some(0) {
        bail!("Pairing failed: {cjson}");
    }

    // Pairing succeeded; no longer need to cancel on Ctrl+C.
    if let Ok(mut guard) = cancel_state.lock() {
        *guard = None;
    }

    let creds = Creds {
        host,
        port,
        user_id: user_id.clone(),
        password: password.clone(),
    };
    let updated = upsert_target_in_file(&creds_path, &target, creds, opts.set_default)?;
    let default_note = if updated.default.as_deref() == Some(target.as_str()) {
        " (default)"
    } else {
        ""
    };
    println!(
        "\nPairing successful. Saved target '{target}'{default_note} to: {}",
        creds_path.display()
    );

    Ok(())
}
