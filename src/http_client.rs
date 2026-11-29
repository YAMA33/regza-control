use anyhow::{Context, Result};
use digest_auth::{AuthContext, HttpMethod};
use reqwest::blocking::{Client, Response};
use reqwest::header::{AUTHORIZATION, WWW_AUTHENTICATE};
use reqwest::{Method, StatusCode, Url};
use std::time::Duration;

pub struct DigestCredentials<'a> {
    pub user_id: &'a str,
    pub password: &'a str,
}

pub fn build_client(timeout_secs: u64) -> Result<Client> {
    Client::builder()
        .danger_accept_invalid_certs(true)
        .timeout(Duration::from_secs(timeout_secs))
        .build()
        .context("Failed to initialize HTTP client")
}

pub fn post_form(client: &Client, url: &str, form: &[(&str, &str)]) -> Result<Response> {
    client
        .post(url)
        .form(form)
        .send()
        .with_context(|| format!("POST request failed: {url}"))
}

pub fn get_with_digest(
    client: &Client,
    url: &str,
    auth: &DigestCredentials<'_>,
) -> Result<Response> {
    request_with_digest(client, Method::GET, url, auth, None)
}

pub fn post_empty_with_digest(
    client: &Client,
    url: &str,
    auth: &DigestCredentials<'_>,
) -> Result<Response> {
    request_with_digest(client, Method::POST, url, auth, Some(&[]))
}

fn request_with_digest(
    client: &Client,
    method: Method,
    url_str: &str,
    auth: &DigestCredentials<'_>,
    body: Option<&[u8]>,
) -> Result<Response> {
    let parsed_url = Url::parse(url_str).with_context(|| format!("Invalid URL: {url_str}"))?;

    let mut req = client.request(method.clone(), parsed_url.clone());
    if let Some(b) = body {
        req = req.body(b.to_vec());
    }
    let first_resp = req
        .send()
        .with_context(|| format!("{method} request failed: {url_str}"))?;

    if first_resp.status() != StatusCode::UNAUTHORIZED {
        return Ok(first_resp);
    }

    let www_auth = match first_resp.headers().get(WWW_AUTHENTICATE) {
        Some(val) => val
            .to_str()
            .context("Invalid WWW-Authenticate header encoding")?,
        None => return Ok(first_resp),
    };

    let mut prompt = digest_auth::parse(www_auth)
        .with_context(|| format!("Failed to parse WWW-Authenticate header: {www_auth}"))?;

    let uri = match parsed_url.query() {
        Some(q) => format!("{}?{}", parsed_url.path(), q),
        None => parsed_url.path().to_string(),
    };

    let digest_method = match method {
        Method::POST => HttpMethod::POST,
        _ => HttpMethod::GET,
    };

    let context = AuthContext::new_with_method(
        auth.user_id,
        auth.password,
        uri,
        body,
        digest_method,
    );

    let answer = prompt
        .respond(&context)
        .context("Failed to compute HTTP Digest authorization response")?
        .to_header_string();

    let mut retry_req = client
        .request(method.clone(), parsed_url)
        .header(AUTHORIZATION, answer);
    if let Some(b) = body {
        retry_req = retry_req.body(b.to_vec());
    }

    retry_req
        .send()
        .with_context(|| format!("Authenticated {method} request failed: {url_str}"))
}
