use std::path::{Component, Path, PathBuf};

use anyhow::Context;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use include_dir::{include_dir, Dir};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};
use tokio::runtime::Runtime;

use crate::commands::{
    add_account_from_auth_json_text, add_account_from_file, cancel_login, check_codex_processes,
    cli_profiles_export, cli_profiles_import, cli_profiles_list, cli_profiles_remove,
    cli_profiles_save, cli_profiles_show, cli_profiles_status, cli_profiles_use,
    delete_account, export_accounts_full_encrypted_bytes,
    export_accounts_slim_text, fetch_usage, get_account_reset_credits, get_account_usage_stats,
    get_active_account_info,
    get_masked_account_ids, import_accounts_full_encrypted_bytes, import_accounts_slim_text,
    kill_codex_processes, list_accounts, refresh_account_metadata, refresh_all_accounts_usage,
    rename_account, set_masked_account_ids, start_login, switch_account, warmup_account,
    warmup_all_accounts,
};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AccountIdArgs {
    #[serde(alias = "account_id")]
    account_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RenameAccountArgs {
    #[serde(alias = "account_id")]
    account_id: String,
    #[serde(alias = "new_name")]
    new_name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LoginArgs {
    #[serde(alias = "account_name")]
    account_name: String,
}

#[derive(Debug, Deserialize)]
struct ImportSlimArgs {
    payload: String,
}

#[derive(Debug, Deserialize)]
struct MaskedIdsArgs {
    ids: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CloseCodexArgs {
    reopen_desktop: Option<bool>,
    force_close: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct UploadAuthJsonArgs {
    name: String,
    contents: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UploadEncryptedArgs {
    #[serde(alias = "contents_base64")]
    contents_base64: String,
}

#[derive(Debug, Deserialize)]
struct FileImportArgs {
    path: String,
    name: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CliListArgs {
    #[serde(default, alias = "with_usage")]
    with_usage: bool,
    #[serde(default, alias = "timeout_secs")]
    timeout_secs: Option<u64>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CliShowArgs {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    local: bool,
    #[serde(default, alias = "timeout_secs")]
    timeout_secs: Option<u64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CliSaveArgs {
    name: String,
    #[serde(default)]
    replace: bool,
}

#[derive(Debug, Deserialize)]
struct CliNameArgs {
    name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CliExportArgs {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    all: bool,
    path: String,
    #[serde(default)]
    replace: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CliImportArgs {
    path: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    replace: bool,
}

pub fn run_lan_server(host: &str, port: u16) -> anyhow::Result<()> {
    let address = format!("{host}:{port}");
    let server = Server::http(&address)
        .map_err(|err| anyhow::anyhow!("Failed to bind HTTP server on {address}: {err}"))?;
    println!("Codex Locker web server listening on http://{address}");
    run_server(server)
}

/// Serve requests from an already-bound server. Shared by the standalone
/// `codex-locker-web` binary and the desktop app's browser-panel fallback.
pub fn run_server(server: Server) -> anyhow::Result<()> {
    let runtime = Runtime::new().context("Failed to start async runtime")?;

    println!("Serving embedded frontend assets");

    for request in server.incoming_requests() {
        if let Err(error) = handle_request(request, &runtime) {
            eprintln!("[web] request failed: {error:#}");
        }
    }

    Ok(())
}

fn handle_request(mut request: Request, runtime: &Runtime) -> anyhow::Result<()> {
    let method = request.method().clone();
    let url = request.url().to_string();

    if method == Method::Get && url == "/api/health" {
        respond_json(request, StatusCode(200), &json!({ "ok": true }))?;
        return Ok(());
    }

    if method == Method::Post && url.starts_with("/api/invoke/") {
        let command = url.trim_start_matches("/api/invoke/");
        let payload = parse_request_json(&mut request)?;
        // Waiting for a browser callback may take five minutes. Leave the
        // request loop available for cancel_login and normal panel actions.
        if command == "complete_login" {
            let wait = match crate::commands::oauth::claim_login() {
                Ok(wait) => wait,
                Err(error) => return respond_result(request, Err(error)),
            };
            runtime.spawn(async move {
                if let Err(error) = respond_result(request, wait.await.and_then(to_json)) {
                    eprintln!("[web] login response failed: {error:#}");
                }
            });
            return Ok(());
        }
        let result = runtime.block_on(invoke_web_command(command, payload));
        return respond_result(request, result);
    }

    if method == Method::Get {
        serve_static(request, &url)?;
        return Ok(());
    }

    respond_text(
        request,
        StatusCode(405),
        "Method Not Allowed",
        "text/plain; charset=utf-8",
    )?;
    Ok(())
}

fn respond_result(request: Request, result: Result<Value, String>) -> anyhow::Result<()> {
    match result {
        Ok(value) => respond_json(request, StatusCode(200), &value),
        Err(error) => respond_json(request, StatusCode(400), &json!({ "error": error })),
    }
}

async fn invoke_web_command(command: &str, payload: Value) -> Result<Value, String> {
    match command {
        "list_accounts" => to_json(list_accounts().await?),
        "get_active_account_info" => to_json(get_active_account_info().await?),
        "add_account_from_file" => {
            let args: FileImportArgs = parse_args(payload)?;
            to_json(add_account_from_file(args.path, args.name).await?)
        }
        "add_account_from_auth_json_text" => {
            let args: UploadAuthJsonArgs = parse_args(payload)?;
            to_json(add_account_from_auth_json_text(args.name, args.contents).await?)
        }
        "get_usage" => {
            let args: AccountIdArgs = parse_args(payload)?;
            to_json(fetch_usage(&args.account_id).await?)
        }
        "get_account_reset_credits" => {
            let args: AccountIdArgs = parse_args(payload)?;
            to_json(get_account_reset_credits(args.account_id).await?)
        }
        "get_account_usage_stats" => {
            let args: AccountIdArgs = parse_args(payload)?;
            to_json(get_account_usage_stats(args.account_id).await?)
        }
        "refresh_account_metadata" => {
            let args: AccountIdArgs = parse_args(payload)?;
            to_json(refresh_account_metadata(args.account_id).await?)
        }
        "refresh_all_accounts_usage" => to_json(refresh_all_accounts_usage().await?),
        "warmup_account" => {
            let args: AccountIdArgs = parse_args(payload)?;
            to_json(warmup_account(args.account_id).await?)
        }
        "warmup_all_accounts" => to_json(warmup_all_accounts().await?),
        "switch_account" => {
            let args: AccountIdArgs = parse_args(payload)?;
            to_json(switch_account(args.account_id).await?)
        }
        "delete_account" => {
            let args: AccountIdArgs = parse_args(payload)?;
            to_json(delete_account(args.account_id).await?)
        }
        "rename_account" => {
            let args: RenameAccountArgs = parse_args(payload)?;
            to_json(rename_account(args.account_id, args.new_name).await?)
        }
        "start_login" => {
            let args: LoginArgs = parse_args(payload)?;
            to_json(start_login(args.account_name).await?)
        }
        "cancel_login" => to_json(cancel_login().await?),
        "export_accounts_slim_text" => to_json(export_accounts_slim_text().await?),
        "import_accounts_slim_text" => {
            let args: ImportSlimArgs = parse_args(payload)?;
            to_json(import_accounts_slim_text(args.payload).await?)
        }
        "export_accounts_full_encrypted_bytes" => {
            let encoded = STANDARD.encode(export_accounts_full_encrypted_bytes().await?);
            to_json(encoded)
        }
        "import_accounts_full_encrypted_bytes" => {
            let args: UploadEncryptedArgs = parse_args(payload)?;
            let bytes = STANDARD
                .decode(args.contents_base64)
                .map_err(|error| format!("Failed to decode uploaded backup: {error}"))?;
            to_json(import_accounts_full_encrypted_bytes(bytes).await?)
        }
        "get_masked_account_ids" => to_json(get_masked_account_ids().await?),
        "set_masked_account_ids" => {
            let args: MaskedIdsArgs = parse_args(payload)?;
            to_json(set_masked_account_ids(args.ids).await?)
        }
        "check_codex_processes" => to_json(check_codex_processes().await?),
        "kill_codex_processes" => {
            let args: CloseCodexArgs = parse_args(payload)?;
            to_json(kill_codex_processes(args.reopen_desktop, args.force_close).await?)
        }
        "cli_profiles_status" => to_json(cli_profiles_status()?),
        "cli_profiles_list" => {
            let args: CliListArgs = parse_args(payload)?;
            to_json(cli_profiles_list(args.with_usage, args.timeout_secs)?)
        }
        "cli_profiles_show" => {
            let args: CliShowArgs = parse_args(payload)?;
            to_json(cli_profiles_show(args.name, args.local, args.timeout_secs)?)
        }
        "cli_profiles_save" => {
            let args: CliSaveArgs = parse_args(payload)?;
            to_json(cli_profiles_save(args.name, args.replace)?)
        }
        "cli_profiles_use" => {
            let args: CliNameArgs = parse_args(payload)?;
            to_json(cli_profiles_use(args.name)?)
        }
        "cli_profiles_remove" => {
            let args: CliNameArgs = parse_args(payload)?;
            to_json(cli_profiles_remove(args.name)?)
        }
        "cli_profiles_export" => {
            let args: CliExportArgs = parse_args(payload)?;
            to_json(cli_profiles_export(
                args.name,
                args.all,
                args.path,
                args.replace,
            )?)
        }
        "cli_profiles_import" => {
            let args: CliImportArgs = parse_args(payload)?;
            to_json(cli_profiles_import(args.path, args.name, args.replace)?)
        }
        _ => Err(format!("Unsupported web command: {command}")),
    }
}

fn parse_request_json(request: &mut Request) -> anyhow::Result<Value> {
    let mut body = String::new();
    request
        .as_reader()
        .read_to_string(&mut body)
        .context("Failed to read request body")?;

    if body.trim().is_empty() {
        return Ok(json!({}));
    }

    serde_json::from_str(&body).context("Failed to parse request JSON")
}

fn parse_args<T>(value: Value) -> Result<T, String>
where
    T: DeserializeOwned,
{
    serde_json::from_value(value).map_err(|error| format!("Invalid command payload: {error}"))
}

fn to_json<T>(value: T) -> Result<Value, String>
where
    T: serde::Serialize,
{
    serde_json::to_value(value).map_err(|error| format!("Failed to serialize response: {error}"))
}

/// Frontend build output (`pnpm build` -> `../dist`) embedded at compile time so the
/// shipped `codex-locker-web` binary works on machines that do not have the source tree.
static EMBEDDED_DIST: Dir<'static> = include_dir!("$CARGO_MANIFEST_DIR/../dist");

fn serve_static(request: Request, url: &str) -> anyhow::Result<()> {
    let requested = if url == "/" {
        PathBuf::from("index.html")
    } else {
        sanitize_path(url)?
    };
    let key = requested.to_string_lossy().replace('\\', "/");

    if let Some(file) = EMBEDDED_DIST.get_file(&key) {
        return serve_embedded_file(request, &key, file.contents());
    }

    if requested.extension().is_some() {
        respond_text(
            request,
            StatusCode(404),
            "Not Found",
            "text/plain; charset=utf-8",
        )?;
        return Ok(());
    }

    match EMBEDDED_DIST.get_file("index.html") {
        Some(index) => serve_embedded_file(request, "index.html", index.contents()),
        None => respond_text(
            request,
            StatusCode(404),
            "Not Found",
            "text/plain; charset=utf-8",
        ),
    }
}

fn sanitize_path(url: &str) -> anyhow::Result<PathBuf> {
    let path = url.split('?').next().unwrap_or("/");
    let raw = path.trim_start_matches('/');
    let candidate = Path::new(raw);

    for component in candidate.components() {
        match component {
            Component::Normal(_) => {}
            _ => anyhow::bail!("Invalid request path"),
        }
    }

    Ok(candidate.to_path_buf())
}

fn serve_embedded_file(request: Request, key: &str, data: &[u8]) -> anyhow::Result<()> {
    let mime = mime_type_for_path(Path::new(key));
    let response = Response::from_data(data.to_vec())
        .with_header(header("Content-Type", mime)?)
        .with_header(header("Cache-Control", "no-cache")?);
    request.respond(response)?;
    Ok(())
}

fn respond_json(request: Request, status: StatusCode, payload: &Value) -> anyhow::Result<()> {
    let response = Response::from_string(serde_json::to_string(payload)?)
        .with_status_code(status)
        .with_header(header("Content-Type", "application/json; charset=utf-8")?);
    request.respond(response)?;
    Ok(())
}

fn respond_text(
    request: Request,
    status: StatusCode,
    body: &str,
    content_type: &str,
) -> anyhow::Result<()> {
    let response = Response::from_string(body.to_string())
        .with_status_code(status)
        .with_header(header("Content-Type", content_type)?);
    request.respond(response)?;
    Ok(())
}

fn header(name: &str, value: &str) -> anyhow::Result<Header> {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).map_err(|_| {
        anyhow::anyhow!("Failed to create header {name}: invalid header value `{value}`")
    })
}

fn mime_type_for_path(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "css" => "text/css; charset=utf-8",
        "html" => "text/html; charset=utf-8",
        "ico" => "image/x-icon",
        "jpeg" | "jpg" => "image/jpeg",
        "js" => "text/javascript; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "png" => "image/png",
        "svg" => "image/svg+xml",
        "txt" => "text/plain; charset=utf-8",
        "webp" => "image/webp",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(flavor = "current_thread")]
    async fn panel_routes_reset_credit_requests() {
        let _home = crate::auth::test_support::TestHome::new();
        let error = invoke_web_command("get_account_reset_credits", json!({"accountId": "absent"}))
            .await
            .unwrap_err();
        assert_eq!(error, "Account not found: absent");
    }

    #[test]
    fn embedded_frontend_contains_index_html() {
        let index = EMBEDDED_DIST
            .get_file("index.html")
            .expect("dist/index.html should be embedded in the web binary");
        assert!(!index.contents().is_empty());
    }
}
