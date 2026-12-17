//! Local OAuth server for handling ChatGPT login flow

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result};
use base64::Engine;
use rand::RngCore;
use sha2::{Digest, Sha256};
use tiny_http::{Header, Request, Response, Server};
use tokio::sync::oneshot;

use crate::types::{parse_chatgpt_id_token_claims, OAuthLoginInfo, StoredAccount};

const DEFAULT_ISSUER: &str = "https://auth.openai.com";
const CLIENT_ID: &str = "app_EMoamEEZ73f0CkXaXp7hrann";
const DEFAULT_PORT: u16 = 1455; // Same as official Codex

/// PKCE codes for OAuth
#[derive(Debug, Clone)]
pub struct PkceCodes {
    pub code_verifier: String,
    pub code_challenge: String,
}

/// Generate PKCE codes
pub fn generate_pkce() -> PkceCodes {
    let mut bytes = [0u8; 64];
    rand::rng().fill_bytes(&mut bytes);

    let code_verifier = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
    let digest = Sha256::digest(code_verifier.as_bytes());
    let code_challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest);

    PkceCodes {
        code_verifier,
        code_challenge,
    }
}

/// Generate a random state parameter
fn generate_state() -> String {
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// Build the OAuth authorization URL
fn build_authorize_url(
    issuer: &str,
    client_id: &str,
    redirect_uri: &str,
    pkce: &PkceCodes,
    state: &str,
) -> String {
    let params = [
        ("response_type", "code"),
        ("client_id", client_id),
        ("redirect_uri", redirect_uri),
        ("scope", "openid profile email offline_access"),
        ("code_challenge", &pkce.code_challenge),
        ("code_challenge_method", "S256"),
        ("id_token_add_organizations", "true"),
        ("codex_cli_simplified_flow", "true"),
        ("state", state),
        ("originator", "codex_cli_rs"), // Required by OpenAI OAuth
    ];

    let query_string = params
        .iter()
        .map(|(k, v)| format!("{k}={}", urlencoding::encode(v)))
        .collect::<Vec<_>>()
        .join("&");

    format!("{issuer}/oauth/authorize?{query_string}")
}

/// Token response from the OAuth server
#[derive(Debug, Clone, serde::Deserialize)]
struct TokenResponse {
    id_token: String,
    access_token: String,
    refresh_token: String,
}

/// Exchange authorization code for tokens
async fn exchange_code_for_tokens(
    issuer: &str,
    client_id: &str,
    redirect_uri: &str,
    pkce: &PkceCodes,
    code: &str,
) -> Result<TokenResponse> {
    let client = crate::net::client();

    let body = format!(
        "grant_type=authorization_code&code={}&redirect_uri={}&client_id={}&code_verifier={}",
        urlencoding::encode(code),
        urlencoding::encode(redirect_uri),
        urlencoding::encode(client_id),
        urlencoding::encode(&pkce.code_verifier)
    );

    let resp = client
        .post(format!("{issuer}/oauth/token"))
        // An unresponsive token endpoint must not leave the login dialog
        // waiting indefinitely. OAuth authorization codes are single-use:
        // don't automatically retry the exchange after a timeout.
        .timeout(Duration::from_secs(25))
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(body)
        .send()
        .await
        .context("Failed to send token request")?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        anyhow::bail!("Token exchange failed: {status} - {body}");
    }

    let tokens: TokenResponse = resp
        .json()
        .await
        .context("Failed to parse token response")?;
    Ok(tokens)
}

/// OAuth login flow result
pub struct OAuthLoginResult {
    pub account: StoredAccount,
}

/// Start the OAuth login flow
pub async fn start_oauth_login(
    account_name: String,
) -> Result<(
    OAuthLoginInfo,
    oneshot::Receiver<Result<OAuthLoginResult>>,
    Arc<AtomicBool>,
)> {
    let pkce = generate_pkce();
    let state = generate_state();

    println!("[OAuth] Starting login for account: {account_name}");
    println!("[OAuth] PKCE challenge: {}", &pkce.code_challenge[..20]);

    // Prefer the official port on IPv4 loopback, fall back to a random free port.
    // Also listen on the IPv6 loopback: Windows resolves "localhost" to ::1 first.
    let (servers, actual_port) = bind_callback_servers(DEFAULT_PORT)?;

    let redirect_uri = format!("http://localhost:{actual_port}/auth/callback");
    let auth_url = build_authorize_url(DEFAULT_ISSUER, CLIENT_ID, &redirect_uri, &pkce, &state);

    println!("[OAuth] Server started on port {actual_port}");
    println!("[OAuth] Redirect URI: {redirect_uri}");
    println!("[OAuth] Auth URL: {auth_url}");

    let login_info = OAuthLoginInfo {
        auth_url: auth_url.clone(),
        callback_port: actual_port,
    };

    // Create a channel for the result
    let (tx, rx) = oneshot::channel();
    let cancelled = Arc::new(AtomicBool::new(false));

    // Spawn the server in a background thread
    let pkce_clone = pkce.clone();
    let state_clone = state.clone();
    let cancelled_clone = cancelled.clone();

    thread::spawn(move || {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let result = runtime.block_on(run_oauth_server(
            servers,
            pkce_clone,
            state_clone,
            redirect_uri,
            account_name,
            cancelled_clone,
        ));
        let _ = tx.send(result);
    });

    Ok((login_info, rx, cancelled))
}

/// Bind the local OAuth callback listener(s).
///
/// The redirect URI is `http://localhost:<port>/auth/callback`. On Windows (and
/// some browsers elsewhere) `localhost` resolves to `::1` before `127.0.0.1`,
/// so the IPv6 loopback is bound on the same port whenever the OS allows it.
fn bind_callback_servers(preferred_port: u16) -> Result<(Vec<Arc<Server>>, u16)> {
    // The previous login flow may still be shutting down its listener for a
    // fraction of a second after being cancelled, so retry the preferred port
    // briefly before falling back to an OS-assigned port.
    let mut preferred_attempts = 0;
    let (primary, fallback_reason) = loop {
        match Server::http(("127.0.0.1", preferred_port)) {
            Ok(server) => break (server, None),
            Err(err) => {
                preferred_attempts += 1;
                if preferred_port != 0 && preferred_attempts < 8 {
                    thread::sleep(Duration::from_millis(150));
                    continue;
                }
                let server = Server::http(("127.0.0.1", 0)).map_err(|fallback_err| {
                    anyhow::anyhow!(
                        "Failed to start OAuth server: default port {preferred_port} error: {err}; fallback error: {fallback_err}"
                    )
                })?;
                break (server, Some(err));
            }
        }
    };
    let port = match primary.server_addr().to_ip() {
        Some(addr) => addr.port(),
        None => anyhow::bail!("Failed to determine OAuth server port"),
    };
    if let Some(err) = fallback_reason {
        println!(
            "[OAuth] Default callback port {preferred_port} unavailable ({err}), using a random local port {port}"
        );
    }

    let mut servers = vec![Arc::new(primary)];
    match Server::http(("::1", port)) {
        Ok(server) => {
            println!("[OAuth] Also listening on [::1]:{port}");
            servers.push(Arc::new(server));
        }
        Err(err) => {
            println!("[OAuth] IPv6 loopback listener unavailable on port {port}: {err}");
        }
    }
    Ok((servers, port))
}

/// Stops the callback listeners and lets their accept threads exit.
struct CallbackServerGuard(Vec<Arc<Server>>);

impl Drop for CallbackServerGuard {
    fn drop(&mut self) {
        for server in &self.0 {
            server.unblock();
        }
    }
}

/// Run the OAuth callback server
async fn run_oauth_server(
    servers: Vec<Arc<Server>>,
    pkce: PkceCodes,
    expected_state: String,
    redirect_uri: String,
    account_name: String,
    cancelled: Arc<AtomicBool>,
) -> Result<OAuthLoginResult> {
    let guard = CallbackServerGuard(servers.clone());

    // Bridge every listener (IPv4 and IPv6) into a single request queue.
    let (tx, rx) = std::sync::mpsc::channel::<Request>();
    for server in &servers {
        let server = server.clone();
        let tx = tx.clone();
        thread::spawn(move || {
            while let Ok(request) = server.recv() {
                if tx.send(request).is_err() {
                    break;
                }
            }
        });
    }
    drop(tx);

    let timeout = Duration::from_secs(300); // 5 minute timeout
    let start = std::time::Instant::now();

    loop {
        if cancelled.load(Ordering::Relaxed) {
            anyhow::bail!("OAuth login cancelled");
        }

        if start.elapsed() > timeout {
            anyhow::bail!("OAuth login timed out");
        }

        // Wait briefly for a callback so cancellation and timeout stay responsive.
        let request = match rx.recv_timeout(Duration::from_secs(1)) {
            Ok(request) => request,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                anyhow::bail!("OAuth callback server stopped unexpectedly")
            }
        };

        let result = handle_oauth_request(
            request,
            &pkce,
            &expected_state,
            &redirect_uri,
            &account_name,
        )
        .await;

        match result {
            HandleResult::Continue => continue,
            HandleResult::Success(account) => {
                drop(guard);
                return Ok(OAuthLoginResult { account });
            }
            HandleResult::Error(e) => {
                drop(guard);
                return Err(e);
            }
        }
    }
}

enum HandleResult {
    Continue,
    Success(StoredAccount),
    Error(anyhow::Error),
}

async fn handle_oauth_request(
    request: Request,
    pkce: &PkceCodes,
    expected_state: &str,
    redirect_uri: &str,
    account_name: &str,
) -> HandleResult {
    let url_str = request.url().to_string();
    let parsed = match url::Url::parse(&format!("http://localhost{url_str}")) {
        Ok(u) => u,
        Err(_) => {
            let _ = request.respond(Response::from_string("Bad Request").with_status_code(400));
            return HandleResult::Continue;
        }
    };

    let path = parsed.path();

    if path == "/auth/callback" {
        println!("[OAuth] Received callback request");
        let params: std::collections::HashMap<String, String> =
            parsed.query_pairs().into_owned().collect();

        println!(
            "[OAuth] Callback params: {:?}",
            params.keys().collect::<Vec<_>>()
        );

        // Check for error response
        if let Some(error) = params.get("error") {
            let error_desc = params
                .get("error_description")
                .map(|s| s.as_str())
                .unwrap_or("Unknown error");
            println!("[OAuth] Error from provider: {error} - {error_desc}");
            let _ = request.respond(
                Response::from_string(format!("OAuth Error: {error} - {error_desc}"))
                    .with_status_code(400),
            );
            return HandleResult::Error(anyhow::anyhow!("OAuth error: {error} - {error_desc}"));
        }

        // Verify state
        if params.get("state").map(String::as_str) != Some(expected_state) {
            println!("[OAuth] State mismatch!");
            let _ = request.respond(Response::from_string("State mismatch").with_status_code(400));
            return HandleResult::Error(anyhow::anyhow!("OAuth state mismatch"));
        }

        println!("[OAuth] State verified OK");

        // Get the authorization code
        let code = match params.get("code") {
            Some(c) if !c.is_empty() => c.clone(),
            _ => {
                println!("[OAuth] Missing authorization code");
                let _ = request.respond(
                    Response::from_string("Missing authorization code").with_status_code(400),
                );
                return HandleResult::Error(anyhow::anyhow!("Missing authorization code"));
            }
        };

        println!("[OAuth] Got authorization code, exchanging for tokens...");

        // Exchange code for tokens
        match exchange_code_for_tokens(DEFAULT_ISSUER, CLIENT_ID, redirect_uri, pkce, &code).await {
            Ok(tokens) => {
                println!("[OAuth] Token exchange successful!");
                // Parse claims from ID token
                let claims = parse_chatgpt_id_token_claims(&tokens.id_token);

                // Create the account
                let account = StoredAccount::new_chatgpt(
                    account_name.to_string(),
                    claims.email,
                    claims.plan_type,
                    claims.subscription_expires_at,
                    tokens.id_token,
                    tokens.access_token,
                    tokens.refresh_token,
                    claims.account_id,
                );

                // Send success response (in the browser's language)
                let accept_language = request
                    .headers()
                    .iter()
                    .find(|header| header.field.equiv("Accept-Language"))
                    .map(|header| header.value.as_str().to_string());
                let success_html = login_success_html(accept_language.as_deref());

                let response = Response::from_string(success_html).with_header(
                    Header::from_bytes(&b"Content-Type"[..], &b"text/html; charset=utf-8"[..])
                        .unwrap(),
                );
                let _ = request.respond(response);

                return HandleResult::Success(account);
            }
            Err(e) => {
                println!("[OAuth] Token exchange failed: {e}");
                let _ = request.respond(
                    Response::from_string(format!("Token exchange failed: {e}"))
                        .with_status_code(500),
                );
                return HandleResult::Error(e);
            }
        }
    }

    // Handle other paths
    let _ = request.respond(Response::from_string("Not Found").with_status_code(404));
    HandleResult::Continue
}

/// Wait for the OAuth login to complete
pub async fn wait_for_oauth_login(
    rx: oneshot::Receiver<Result<OAuthLoginResult>>,
) -> Result<StoredAccount> {
    let result = rx.await.context("OAuth login was cancelled")??;
    Ok(result.account)
}

const LOGIN_SUCCESS_HTML_EN: &str = r#"<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="utf-8">
    <title>Login Successful</title>
    <style>
        body { font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif; display: flex; justify-content: center; align-items: center; height: 100vh; margin: 0; background: linear-gradient(135deg, #667eea 0%, #764ba2 100%); }
        .container { text-align: center; background: white; padding: 40px 60px; border-radius: 16px; box-shadow: 0 20px 60px rgba(0,0,0,0.3); }
        h1 { color: #333; margin-bottom: 10px; }
        p { color: #666; }
        .checkmark { font-size: 48px; margin-bottom: 20px; }
    </style>
</head>
<body>
    <div class="container">
        <div class="checkmark">✓</div>
        <h1>Login Successful!</h1>
        <p>You can close this window and return to Codex Locker.</p>
    </div>
</body>
</html>"#;

const LOGIN_SUCCESS_HTML_ZH: &str = r#"<!DOCTYPE html>
<html lang="zh-CN">
<head>
    <meta charset="utf-8">
    <title>登录成功</title>
    <style>
        body { font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', 'PingFang SC', 'Microsoft YaHei', Roboto, sans-serif; display: flex; justify-content: center; align-items: center; height: 100vh; margin: 0; background: linear-gradient(135deg, #667eea 0%, #764ba2 100%); }
        .container { text-align: center; background: white; padding: 40px 60px; border-radius: 16px; box-shadow: 0 20px 60px rgba(0,0,0,0.3); }
        h1 { color: #333; margin-bottom: 10px; }
        p { color: #666; }
        .checkmark { font-size: 48px; margin-bottom: 20px; }
    </style>
</head>
<body>
    <div class="container">
        <div class="checkmark">✓</div>
        <h1>登录成功！</h1>
        <p>可以关闭此页面并返回 Codex Locker。</p>
    </div>
</body>
</html>"#;

/// Whether the browser's `Accept-Language` header prefers Chinese.
pub fn accepts_chinese(accept_language: Option<&str>) -> bool {
    let Some(value) = accept_language else {
        return false;
    };
    let mut best: Option<(String, f32)> = None;
    for part in value.split(',') {
        let mut pieces = part.trim().split(';');
        let Some(tag) = pieces.next() else {
            continue;
        };
        let tag = tag.trim().to_ascii_lowercase();
        if tag.is_empty() {
            continue;
        }
        let quality = pieces
            .find_map(|piece| {
                let piece = piece.trim();
                piece
                    .strip_prefix("q=")
                    .and_then(|q| q.trim().parse::<f32>().ok())
            })
            .unwrap_or(1.0);
        if quality <= 0.0 {
            continue;
        }
        let is_better = match &best {
            Some((_, best_quality)) => quality > *best_quality,
            None => true,
        };
        if is_better {
            best = Some((tag, quality));
        }
    }
    best.map(|(tag, _)| tag.starts_with("zh")).unwrap_or(false)
}

/// Page shown in the browser after a successful OAuth callback.
pub fn login_success_html(accept_language: Option<&str>) -> &'static str {
    if accepts_chinese(accept_language) {
        LOGIN_SUCCESS_HTML_ZH
    } else {
        LOGIN_SUCCESS_HTML_EN
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binds_ipv4_and_prefers_same_port_on_ipv6_loopback() {
        let (servers, port) = bind_callback_servers(0).expect("listener binds");
        assert!(port > 0);
        assert!(!servers.is_empty());
        assert_eq!(
            servers[0].server_addr().to_ip().map(|addr| addr.port()),
            Some(port)
        );
        for server in &servers {
            let addr = server.server_addr().to_ip().expect("ip listener");
            assert_eq!(addr.port(), port, "all listeners share the redirect port");
            assert!(addr.ip().is_loopback());
        }
        // Guard unblocks every listener so the accept threads can exit.
        drop(CallbackServerGuard(servers));
    }

    #[test]
    fn accepts_chinese_picks_highest_quality_language() {
        assert!(accepts_chinese(Some("zh-CN,zh;q=0.9,en;q=0.8")));
        assert!(!accepts_chinese(Some("en-US,en;q=0.9,zh-CN;q=0.8")));
        assert!(accepts_chinese(Some("zh-Hans-CN,zh;q=0.9")));
        assert!(accepts_chinese(Some("en;q=0.7,zh;q=0.9")));
        assert!(!accepts_chinese(Some("en-GB,en;q=0.9")));
        assert!(!accepts_chinese(Some("zh;q=0")));
        assert!(!accepts_chinese(None));
        assert!(!accepts_chinese(Some("")));
    }

    #[test]
    fn success_page_matches_browser_language() {
        assert!(login_success_html(Some("zh-CN,zh;q=0.9")).contains("登录成功"));
        assert!(login_success_html(Some("en-US,en;q=0.9")).contains("Login Successful"));
        assert!(login_success_html(None).contains("Login Successful"));
    }
}
