//! Bridge to the `codex-account` CLI (codex-account-switcher).
//!
//! Codex Locker keeps its own account store, while codex-account-switcher
//! stores named credential profiles under `$CODEX_HOME/account-switcher/`.
//! These commands let the GUI drive that CLI so both tools can be used from a
//! single window without re-implementing its storage or quota logic.

use serde::Serialize;
use serde_json::Value;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const CLI_ENV: &str = "CODEX_LOCKER_ACCOUNT_CLI";
const PYTHON_ENV: &str = "CODEX_LOCKER_PYTHON";

/// Bundled copy of codex-account-switcher 0.3.0 (MIT), patched with small
/// Windows portability shims (fcntl -> msvcrt, ps -> tasklist).
const CLI_SCRIPT: &str = include_str!("../../resources/codex-account/codex_account.py");
const NATIVE_SCRIPT: &str = include_str!("../../resources/codex-account/native_codex.py");

#[derive(Debug, Clone)]
enum CliLaunch {
    Direct {
        program: PathBuf,
    },
    Bundled {
        python: String,
        python_args: Vec<String>,
        script: PathBuf,
    },
}

#[derive(Debug)]
struct CliOutput {
    success: bool,
    stdout: String,
    stderr: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CliBridgeStatus {
    pub available: bool,
    /// "env" | "path" | "bundled" | "none"
    pub source: String,
    pub cli_path: Option<String>,
    pub version: Option<String>,
    pub codex_home: String,
    pub store_mode: String,
    pub store_ok: bool,
    pub error: Option<String>,
}

fn bundled_cli_dir() -> Result<PathBuf, String> {
    let config_dir = crate::auth::get_config_dir().map_err(|e| e.to_string())?;
    Ok(config_dir.join("codex-account-cli"))
}

fn write_if_changed(path: &Path, contents: &str) -> Result<(), String> {
    let unchanged = std::fs::read_to_string(path)
        .map(|existing| existing == contents)
        .unwrap_or(false);
    if unchanged {
        return Ok(());
    }
    std::fs::write(path, contents)
        .map_err(|e| format!("无法写入内置 codex-account CLI：{}: {e}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

/// Extract the embedded CLI to the app config directory (once per version).
fn ensure_bundled_script() -> Result<PathBuf, String> {
    let dir = bundled_cli_dir()?;
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("无法创建内置 CLI 目录：{}: {e}", dir.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    }
    write_if_changed(&dir.join("native_codex.py"), NATIVE_SCRIPT)?;
    let script = dir.join("codex_account.py");
    write_if_changed(&script, CLI_SCRIPT)?;
    Ok(script)
}

fn python_candidates() -> Vec<(String, Vec<String>)> {
    let mut candidates: Vec<(String, Vec<String>)> = Vec::new();
    if let Ok(custom) = std::env::var(PYTHON_ENV) {
        let custom = custom.trim().to_string();
        if !custom.is_empty() {
            candidates.push((custom, Vec::new()));
        }
    }
    if cfg!(windows) {
        candidates.push(("py".into(), vec!["-3".into()]));
        candidates.push(("python".into(), Vec::new()));
        candidates.push(("python3".into(), Vec::new()));
    } else {
        candidates.push(("python3".into(), Vec::new()));
        candidates.push(("python".into(), Vec::new()));
    }
    candidates
}

/// The bundled CLI needs `tomllib`, so Python 3.11+ is required.
fn python_version_ok(output: &str) -> bool {
    let Some(rest) = output.trim().strip_prefix("Python ") else {
        return false;
    };
    let mut parts = rest.split('.');
    let major: u32 = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    let minor: u32 = parts
        .next()
        .and_then(|p| p.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().ok())
        .unwrap_or(0);
    (major, minor) >= (3, 11)
}

/// On Windows the official installer does not always add Python to PATH;
/// look in the default install roots too (newest version first).
#[cfg(windows)]
fn extra_python_candidates() -> Vec<(String, Vec<String>)> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        roots.push(PathBuf::from(local).join("Programs").join("Python"));
    }
    if let Some(pf) = std::env::var_os("ProgramFiles") {
        roots.push(PathBuf::from(pf));
    }
    let mut exes: Vec<PathBuf> = Vec::new();
    for root in roots {
        let Ok(entries) = std::fs::read_dir(&root) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if !name.starts_with("python3") {
                continue;
            }
            let exe = entry.path().join("python.exe");
            if exe.is_file() {
                exes.push(exe);
            }
        }
    }
    exes.sort();
    exes.reverse();
    exes.into_iter()
        .map(|exe| (exe.to_string_lossy().into_owned(), Vec::new()))
        .collect()
}

fn find_python() -> Option<(String, Vec<String>)> {
    let mut candidates = python_candidates();
    #[cfg(windows)]
    candidates.extend(extra_python_candidates());
    for (program, args) in candidates {
        let Ok(output) = Command::new(&program)
            .args(&args)
            .arg("--version")
            .stdin(Stdio::null())
            .stderr(Stdio::piped())
            .stdout(Stdio::piped())
            .output()
        else {
            continue;
        };
        if !output.status.success() {
            continue;
        }
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        if python_version_ok(&text) {
            return Some((program, args));
        }
    }
    None
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&paths) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
        #[cfg(windows)]
        {
            for ext in ["exe", "cmd", "bat"] {
                let candidate = dir.join(format!("{name}.{ext}"));
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

fn resolve_launch() -> Result<CliLaunch, String> {
    if let Ok(custom) = std::env::var(CLI_ENV) {
        let custom = custom.trim().to_string();
        if !custom.is_empty() {
            let program = PathBuf::from(&custom);
            if !program.is_file() {
                return Err(format!("{CLI_ENV} 指向的文件不存在：{custom}"));
            }
            return Ok(CliLaunch::Direct { program });
        }
    }

    if let Some(program) = find_in_path("codex-account") {
        return Ok(CliLaunch::Direct { program });
    }

    let python = find_python().ok_or_else(|| {
        "未找到 codex-account 命令，也没有可用的 Python 3 运行内置 CLI。请安装 Python 3.11+ 或执行 pipx install 'git+https://github.com/shx2005/codex-account-switcher.git@v0.3.0'。".to_string()
    })?;
    let script = ensure_bundled_script()?;
    Ok(CliLaunch::Bundled {
        python: python.0,
        python_args: python.1,
        script,
    })
}

fn build_command(launch: &CliLaunch, args: &[String]) -> Command {
    let mut command = match launch {
        CliLaunch::Direct { program } => {
            let mut command = Command::new(program);
            command.args(args);
            command
        }
        CliLaunch::Bundled {
            python,
            python_args,
            script,
        } => {
            let mut command = Command::new(python);
            command.args(python_args).arg(script).args(args);
            command
        }
    };
    // The CLI prints UTF-8 Chinese messages; force Python on Windows to emit
    // UTF-8 instead of the legacy console code page (cp936/cp1252/...).
    command.env("PYTHONUTF8", "1").env("PYTHONIOENCODING", "utf-8");
    command
}

fn read_pipe<R: Read + Send + 'static>(mut pipe: R) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = pipe.read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).into_owned()
    })
}

fn run_with_timeout(mut command: Command, timeout: Duration) -> Result<CliOutput, String> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|e| format!("无法启动 codex-account：{e}"))?;
    let stdout_pipe = child
        .stdout
        .take()
        .ok_or_else(|| "无法读取 codex-account 输出".to_string())?;
    let stderr_pipe = child
        .stderr
        .take()
        .ok_or_else(|| "无法读取 codex-account 错误输出".to_string())?;
    let stdout_handle = read_pipe(stdout_pipe);
    let stderr_handle = read_pipe(stderr_pipe);

    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if started.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!(
                        "codex-account 执行超时（{} 秒）。",
                        timeout.as_secs()
                    ));
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            Err(error) => {
                let _ = child.kill();
                return Err(format!("等待 codex-account 失败：{error}"));
            }
        }
    };

    let stdout = stdout_handle.join().unwrap_or_default();
    let stderr = stderr_handle.join().unwrap_or_default();
    Ok(CliOutput {
        success: status.success(),
        stdout,
        stderr,
    })
}

fn run_cli(args: &[String], timeout: Duration) -> Result<CliOutput, String> {
    let launch = resolve_launch()?;
    run_with_timeout(build_command(&launch, args), timeout)
}

fn cli_error(out: &CliOutput) -> String {
    let raw = if !out.stderr.trim().is_empty() {
        out.stderr.trim()
    } else if !out.stdout.trim().is_empty() {
        out.stdout.trim()
    } else {
        return "codex-account 执行失败，未返回错误信息。".to_string();
    };
    raw.strip_prefix("错误：").unwrap_or(raw).to_string()
}

fn detect_store_mode(home: &Path) -> String {
    let Ok(text) = std::fs::read_to_string(home.join("config.toml")) else {
        return "file".to_string();
    };
    for raw_line in text.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        let Some(rest) = line.strip_prefix("cli_auth_credentials_store") else {
            continue;
        };
        let rest = rest.trim_start();
        let Some(value) = rest.strip_prefix('=') else {
            continue;
        };
        let value = value.trim().trim_matches('"').trim_matches('\'');
        if !value.is_empty() {
            return value.to_string();
        }
    }
    "file".to_string()
}

fn build_status() -> CliBridgeStatus {
    let codex_home = crate::auth::get_codex_home()
        .map(|path| path.display().to_string())
        .unwrap_or_default();
    let store_mode = if codex_home.is_empty() {
        "file".to_string()
    } else {
        detect_store_mode(Path::new(&codex_home))
    };

    match resolve_launch() {
        Ok(launch) => {
            let (source, cli_path) = match &launch {
                CliLaunch::Direct { program } => {
                    let source = if std::env::var(CLI_ENV)
                        .map(|value| !value.trim().is_empty())
                        .unwrap_or(false)
                    {
                        "env"
                    } else {
                        "path"
                    };
                    (source.to_string(), program.display().to_string())
                }
                CliLaunch::Bundled {
                    python, script, ..
                } => (
                    "bundled".to_string(),
                    format!("{python} {}", script.display()),
                ),
            };
            let version = match run_with_timeout(
                build_command(&launch, &["--version".to_string()]),
                Duration::from_secs(15),
            ) {
                Ok(out) if out.success => out
                    .stdout
                    .lines()
                    .next()
                    .map(|line| line.trim().to_string())
                    .filter(|line| !line.is_empty()),
                Ok(out) => {
                    return CliBridgeStatus {
                        available: false,
                        source,
                        cli_path: Some(cli_path),
                        version: None,
                        codex_home,
                        store_ok: store_mode == "file",
                        store_mode,
                        error: Some(cli_error(&out)),
                    }
                }
                Err(error) => {
                    return CliBridgeStatus {
                        available: false,
                        source,
                        cli_path: Some(cli_path),
                        version: None,
                        codex_home,
                        store_ok: store_mode == "file",
                        store_mode,
                        error: Some(error),
                    }
                }
            };
            CliBridgeStatus {
                available: version.is_some(),
                source,
                cli_path: Some(cli_path),
                version,
                codex_home,
                store_ok: store_mode == "file",
                store_mode,
                error: None,
            }
        }
        Err(error) => CliBridgeStatus {
            available: false,
            source: "none".to_string(),
            cli_path: None,
            version: None,
            codex_home,
            store_ok: store_mode == "file",
            store_mode,
            error: Some(error),
        },
    }
}

/// Report whether the `codex-account` CLI can be used, and from where.
#[tauri::command]
pub fn cli_profiles_status() -> Result<CliBridgeStatus, String> {
    Ok(build_status())
}

/// List saved codex-account profiles; `with_usage` queries live quota windows.
#[tauri::command]
pub fn cli_profiles_list(
    with_usage: bool,
    timeout_secs: Option<u64>,
) -> Result<Vec<Value>, String> {
    let per_account = timeout_secs.unwrap_or(25).clamp(1, 120);
    let mut args: Vec<String> = vec!["list".into(), "--json".into()];
    let timeout = if with_usage {
        args.push("--usage".into());
        args.push("--timeout".into());
        args.push(per_account.to_string());
        Duration::from_secs(per_account * 20 + 30)
    } else {
        Duration::from_secs(20)
    };
    let out = run_cli(&args, timeout)?;
    let stdout = out.stdout.trim();
    if stdout.is_empty() {
        return Err(cli_error(&out));
    }
    serde_json::from_str::<Vec<Value>>(stdout)
        .map_err(|error| format!("无法解析 codex-account 输出：{error}；{}", cli_error(&out)))
}

/// Show one profile (or the active login) with live usage unless `local`.
#[tauri::command]
pub fn cli_profiles_show(
    name: Option<String>,
    local: bool,
    timeout_secs: Option<u64>,
) -> Result<Value, String> {
    let per_account = timeout_secs.unwrap_or(25).clamp(1, 120);
    let mut args: Vec<String> = vec!["show".into()];
    if let Some(name) = name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        args.push(name.to_string());
    }
    args.push("--json".into());
    let timeout = if local {
        args.push("--local".into());
        Duration::from_secs(20)
    } else {
        args.push("--timeout".into());
        args.push(per_account.to_string());
        Duration::from_secs(per_account + 30)
    };
    let out = run_cli(&args, timeout)?;
    let stdout = out.stdout.trim();
    if stdout.is_empty() {
        return Err(cli_error(&out));
    }
    serde_json::from_str::<Value>(stdout)
        .map_err(|error| format!("无法解析 codex-account 输出：{error}；{}", cli_error(&out)))
}

/// Save the current `$CODEX_HOME/auth.json` login as a named profile.
#[tauri::command]
pub fn cli_profiles_save(name: String, replace: bool) -> Result<String, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("请填写账号名称。".to_string());
    }
    let mut args: Vec<String> = vec!["save".into(), name];
    if replace {
        args.push("--replace".into());
    }
    let out = run_cli(&args, Duration::from_secs(60))?;
    if out.success {
        Ok(out.stdout.trim().to_string())
    } else {
        Err(cli_error(&out))
    }
}

/// Switch the live Codex login to a saved profile.
#[tauri::command]
pub fn cli_profiles_use(name: String) -> Result<String, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("请指定账号名称。".to_string());
    }
    let args: Vec<String> = vec!["use".into(), name];
    let out = run_cli(&args, Duration::from_secs(90))?;
    if out.success {
        // The CLI just replaced ~/.codex/auth.json. Keep this app's own account
        // store in sync so the main window and tray show the right active
        // account instead of the previous one.
        let _ = super::account::reconcile_active_account_with_live_auth();
        Ok(out.stdout.trim().to_string())
    } else {
        Err(cli_error(&out))
    }
}

/// Delete a saved profile (the live login is left untouched).
#[tauri::command]
pub fn cli_profiles_remove(name: String) -> Result<String, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("请指定账号名称。".to_string());
    }
    let args: Vec<String> = vec!["remove".into(), name];
    let out = run_cli(&args, Duration::from_secs(30))?;
    if out.success {
        Ok(out.stdout.trim().to_string())
    } else {
        Err(cli_error(&out))
    }
}

/// Export all saved profiles, one named profile, or the current login.
#[tauri::command]
pub fn cli_profiles_export(
    name: Option<String>,
    all: bool,
    path: String,
    replace: bool,
) -> Result<String, String> {
    let path = path.trim().to_string();
    if path.is_empty() {
        return Err("请指定导出文件路径。".to_string());
    }
    let mut args: Vec<String> = vec!["export".into()];
    if all {
        args.push("--all".into());
    } else if let Some(name) = name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        args.push(name.to_string());
    }
    args.push("-o".into());
    args.push(path);
    if replace {
        args.push("--replace".into());
    }
    let out = run_cli(&args, Duration::from_secs(60))?;
    if out.success {
        Ok(out.stdout.trim().to_string())
    } else {
        Err(cli_error(&out))
    }
}

/// Import a profile bundle (or a raw auth.json with `name`). Never switches.
#[tauri::command]
pub fn cli_profiles_import(
    path: String,
    name: Option<String>,
    replace: bool,
) -> Result<String, String> {
    let path = path.trim().to_string();
    if path.is_empty() {
        return Err("请指定要导入的文件路径。".to_string());
    }
    let mut args: Vec<String> = vec!["import".into(), path];
    if let Some(name) = name.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
        args.push("--name".into());
        args.push(name.to_string());
    }
    if replace {
        args.push("--replace".into());
    }
    let out = run_cli(&args, Duration::from_secs(60))?;
    if out.success {
        Ok(out.stdout.trim().to_string())
    } else {
        Err(cli_error(&out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_credentials_store_mode() {
        let dir = std::env::temp_dir().join(format!(
            "codex-account-store-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(detect_store_mode(&dir), "file");

        std::fs::write(
            dir.join("config.toml"),
            "model = \"gpt-5\"\ncli_auth_credentials_store = \"keyring\" # comment\n",
        )
        .unwrap();
        assert_eq!(detect_store_mode(&dir), "keyring");

        std::fs::write(
            dir.join("config.toml"),
            "cli_auth_credentials_store = 'file'\n",
        )
        .unwrap();
        assert_eq!(detect_store_mode(&dir), "file");

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn strips_cli_error_prefix() {
        let out = CliOutput {
            success: false,
            stdout: String::new(),
            stderr: "错误：账号不存在：x\n".into(),
        };
        assert_eq!(cli_error(&out), "账号不存在：x");
    }

    #[test]
    fn accepts_only_python_311_and_newer() {
        assert!(python_version_ok("Python 3.11.9"));
        assert!(python_version_ok("Python 3.13.12\r\n"));
        assert!(python_version_ok("Python 3.12.0a7"));
        assert!(python_version_ok("Python 4.0.0"));
        assert!(!python_version_ok("Python 3.10.11"));
        assert!(!python_version_ok("Python 2.7.18"));
        assert!(!python_version_ok("Python 3"));
        assert!(!python_version_ok(""));
    }
}
