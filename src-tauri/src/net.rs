//! HTTP client construction with operating-system proxy awareness.
//!
//! `reqwest::Client::new()` only reads proxy settings from environment
//! variables. Desktop users normally configure a proxy through the operating
//! system (macOS Network settings, Windows Internet Options, Clash/v2ray
//! "system proxy"), so every outbound request in this app is built through
//! this module instead. Environment variables still win when they are set.

use reqwest::{Client, ClientBuilder, NoProxy, Proxy};

/// Proxy settings resolved from the operating system.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SystemProxySettings {
    pub http_proxy: Option<String>,
    pub https_proxy: Option<String>,
    pub socks_proxy: Option<String>,
    /// Hosts that should bypass the proxy (NO_PROXY syntax).
    pub exceptions: Vec<String>,
}

impl SystemProxySettings {
    fn has_any(&self) -> bool {
        self.http_proxy.is_some() || self.https_proxy.is_some() || self.socks_proxy.is_some()
    }

    fn https_target(&self) -> Option<&str> {
        self.https_proxy
            .as_deref()
            .or(self.socks_proxy.as_deref())
            .or(self.http_proxy.as_deref())
    }

    fn http_target(&self) -> Option<&str> {
        self.http_proxy
            .as_deref()
            .or(self.socks_proxy.as_deref())
    }

    fn no_proxy(&self) -> Option<NoProxy> {
        let mut entries: Vec<&str> = self.exceptions.iter().map(String::as_str).collect();
        // Loopback requests must never be sent through a remote proxy.
        entries.extend(["localhost", "127.0.0.1", "::1"]);
        NoProxy::from_string(&entries.join(","))
    }
}

/// Build a `reqwest` client that honours environment proxies first and the
/// operating system proxy configuration otherwise.
pub fn client() -> Client {
    client_builder().build().unwrap_or_else(|_| Client::new())
}

/// Same as [`client`], but returns the builder so callers can add timeouts.
pub fn client_builder() -> ClientBuilder {
    let builder = Client::builder();
    if env_proxy_configured() {
        // reqwest's built-in handling already covers HTTP(S)_PROXY, ALL_PROXY and NO_PROXY.
        return builder;
    }
    match detect_system_proxy() {
        Some(settings) => apply_system_proxy(builder, &settings),
        None => builder,
    }
}

fn env_proxy_configured() -> bool {
    [
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "ALL_PROXY",
        "all_proxy",
    ]
    .iter()
    .any(|key| {
        std::env::var(key)
            .map(|value| !value.trim().is_empty())
            .unwrap_or(false)
    })
}

fn apply_system_proxy(builder: ClientBuilder, settings: &SystemProxySettings) -> ClientBuilder {
    let proxies = build_proxies(settings);
    if proxies.is_empty() {
        return Client::builder();
    }
    proxies.into_iter().fold(builder, |builder, proxy| builder.proxy(proxy))
}

fn build_proxies(settings: &SystemProxySettings) -> Vec<Proxy> {
    let no_proxy = settings.no_proxy();
    let mut proxies = Vec::new();

    if let Some(target) = settings.https_target() {
        let built = if is_socks_proxy(target) {
            Proxy::all(target)
        } else {
            Proxy::https(target)
        };
        if let Ok(proxy) = built {
            proxies.push(proxy.no_proxy(no_proxy.clone()));
        }
    }

    if let Some(target) = settings.http_target() {
        // A SOCKS proxy is registered with `Proxy::all`, which already covers http.
        if !is_socks_proxy(target) {
            if let Ok(proxy) = Proxy::http(target) {
                proxies.push(proxy.no_proxy(no_proxy.clone()));
            }
        }
    }

    proxies
}

fn is_socks_proxy(url: &str) -> bool {
    url.trim().to_ascii_lowercase().starts_with("socks")
}

fn non_empty(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn format_host_port(host: &str, port: u16) -> String {
    let host = host.trim();
    if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

/// Normalise `host:port`, `[::1]:port` or a full URL into a proxy URL.
fn normalize_proxy_url(value: &str, default_scheme: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    if value.contains("://") {
        return Some(value.to_string());
    }
    Some(format!("{default_scheme}://{value}"))
}

#[cfg(target_os = "macos")]
fn detect_system_proxy() -> Option<SystemProxySettings> {
    let output = std::process::Command::new("/usr/sbin/scutil")
        .arg("--proxy")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    parse_scutil_proxy(&String::from_utf8_lossy(&output.stdout))
}

#[cfg(windows)]
fn detect_system_proxy() -> Option<SystemProxySettings> {
    windows_proxy::detect()
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn detect_system_proxy() -> Option<SystemProxySettings> {
    None
}

/// Parse the output of `scutil --proxy` on macOS.
pub fn parse_scutil_proxy(output: &str) -> Option<SystemProxySettings> {
    let mut http_enable = false;
    let mut http_host = None;
    let mut http_port = None;
    let mut https_enable = false;
    let mut https_host = None;
    let mut https_port = None;
    let mut socks_enable = false;
    let mut socks_host = None;
    let mut socks_port = None;
    let mut exceptions = Vec::new();
    let mut in_exceptions = false;

    for raw_line in output.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if in_exceptions {
            if line == "}" {
                in_exceptions = false;
                continue;
            }
            if let Some((_, value)) = line.split_once(" : ") {
                if let Some(entry) = non_empty(value) {
                    exceptions.push(entry);
                }
            }
            continue;
        }
        if line.starts_with("ExceptionsList") {
            in_exceptions = true;
            continue;
        }
        let Some((key, value)) = line.split_once(" : ") else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        match key {
            "HTTPEnable" => http_enable = value == "1",
            "HTTPProxy" => http_host = non_empty(value),
            "HTTPPort" => http_port = value.parse::<u16>().ok(),
            "HTTPSEnable" => https_enable = value == "1",
            "HTTPSProxy" => https_host = non_empty(value),
            "HTTPSPort" => https_port = value.parse::<u16>().ok(),
            "SOCKSEnable" => socks_enable = value == "1",
            "SOCKSProxy" => socks_host = non_empty(value),
            "SOCKSPort" => socks_port = value.parse::<u16>().ok(),
            _ => {}
        }
    }

    let build = |enabled: bool, host: Option<String>, port: Option<u16>, scheme: &str| {
        if !enabled {
            return None;
        }
        let host = host?;
        let port = port?;
        if port == 0 {
            return None;
        }
        Some(format!("{scheme}://{}", format_host_port(&host, port)))
    };

    let settings = SystemProxySettings {
        http_proxy: build(http_enable, http_host, http_port, "http"),
        https_proxy: build(https_enable, https_host, https_port, "http"),
        socks_proxy: build(socks_enable, socks_host, socks_port, "socks5"),
        exceptions,
    };
    settings.has_any().then_some(settings)
}

/// Parse the Windows `ProxyServer` registry value.
///
/// It is either `host:port` (used for every protocol) or a semicolon-separated
/// list such as `http=127.0.0.1:7890;https=127.0.0.1:7890;socks=127.0.0.1:7891`.
pub fn parse_windows_proxy_server(value: &str) -> SystemProxySettings {
    let value = value.trim();
    if value.is_empty() {
        return SystemProxySettings::default();
    }

    if !value.contains('=') {
        let proxy = normalize_proxy_url(value, "http");
        return SystemProxySettings {
            http_proxy: proxy.clone(),
            https_proxy: proxy,
            socks_proxy: None,
            exceptions: Vec::new(),
        };
    }

    let mut settings = SystemProxySettings::default();
    for part in value.split(';') {
        let Some((scheme, address)) = part.split_once('=') else {
            continue;
        };
        let scheme = scheme.trim().to_ascii_lowercase();
        let address = address.trim();
        if address.is_empty() {
            continue;
        }
        match scheme.as_str() {
            "http" => settings.http_proxy = normalize_proxy_url(address, "http"),
            "https" => settings.https_proxy = normalize_proxy_url(address, "http"),
            "socks" | "socks4" | "socks5" => {
                settings.socks_proxy = normalize_proxy_url(address, "socks5")
            }
            _ => {}
        }
    }
    settings
}

/// Parse the Windows `ProxyOverride` registry value (semicolon-separated).
pub fn parse_windows_proxy_override(value: &str) -> Vec<String> {
    value
        .split(';')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        // `<local>` means "hostnames without a dot"; reqwest's NO_PROXY cannot
        // express that, and OpenAI endpoints always contain a dot.
        .filter(|entry| !entry.eq_ignore_ascii_case("<local>"))
        .map(str::to_string)
        .collect()
}

#[cfg(windows)]
mod windows_proxy {
    use super::*;
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD,
        REG_EXPAND_SZ, REG_SZ,
    };

    const INTERNET_SETTINGS: &str = r"Software\Microsoft\Windows\CurrentVersion\Internet Settings";

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn query_raw(key: HKEY, value_name: &str) -> Option<(u32, Vec<u8>)> {
        let name = wide(value_name);
        let mut kind: u32 = 0;
        let mut size: u32 = 0;
        let status = unsafe {
            RegQueryValueExW(
                key,
                name.as_ptr(),
                std::ptr::null(),
                &mut kind,
                std::ptr::null_mut(),
                &mut size,
            )
        };
        if status != ERROR_SUCCESS || size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        let status = unsafe {
            RegQueryValueExW(
                key,
                name.as_ptr(),
                std::ptr::null(),
                &mut kind,
                data.as_mut_ptr(),
                &mut size,
            )
        };
        if status != ERROR_SUCCESS {
            return None;
        }
        data.truncate(size as usize);
        Some((kind, data))
    }

    fn query_string(key: HKEY, value_name: &str) -> Option<String> {
        let (kind, data) = query_raw(key, value_name)?;
        if kind != REG_SZ && kind != REG_EXPAND_SZ {
            return None;
        }
        let mut units: Vec<u16> = data
            .chunks_exact(2)
            .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
            .collect();
        while units.last() == Some(&0) {
            units.pop();
        }
        Some(String::from_utf16_lossy(&units))
    }

    fn query_dword(key: HKEY, value_name: &str) -> Option<u32> {
        let (kind, data) = query_raw(key, value_name)?;
        if kind != REG_DWORD || data.len() < 4 {
            return None;
        }
        Some(u32::from_le_bytes([data[0], data[1], data[2], data[3]]))
    }

    pub(super) fn detect() -> Option<SystemProxySettings> {
        let subkey = wide(INTERNET_SETTINGS);
        let mut key: HKEY = std::ptr::null_mut();
        let status =
            unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut key) };
        if status != ERROR_SUCCESS {
            return None;
        }

        let result = (|| {
            if query_dword(key, "ProxyEnable")? == 0 {
                return None;
            }
            let server = query_string(key, "ProxyServer")?;
            let mut settings = parse_windows_proxy_server(&server);
            settings.exceptions = query_string(key, "ProxyOverride")
                .map(|value| parse_windows_proxy_override(&value))
                .unwrap_or_default();
            settings.has_any().then_some(settings)
        })();

        unsafe {
            RegCloseKey(key);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCUTIL_HTTP_AND_HTTPS: &str = r#"<dictionary> {
  ExceptionsList : <array> {
    0 : *.local
    1 : 169.254/16
  }
  FTPPassive : 1
  HTTPEnable : 1
  HTTPPort : 7890
  HTTPProxy : 127.0.0.1
  HTTPSEnable : 1
  HTTPSPort : 7890
  HTTPSProxy : 127.0.0.1
  ProxyAutoConfigEnable : 0
  SOCKSEnable : 0
}"#;

    #[test]
    fn parses_macos_http_and_https_proxy_with_exceptions() {
        let settings = parse_scutil_proxy(SCUTIL_HTTP_AND_HTTPS).expect("proxy detected");
        assert_eq!(settings.http_proxy.as_deref(), Some("http://127.0.0.1:7890"));
        assert_eq!(settings.https_proxy.as_deref(), Some("http://127.0.0.1:7890"));
        assert_eq!(settings.socks_proxy, None);
        assert_eq!(settings.exceptions, vec!["*.local", "169.254/16"]);
        assert_eq!(settings.https_target(), Some("http://127.0.0.1:7890"));
    }

    #[test]
    fn macos_disabled_proxies_are_ignored() {
        let output = r#"<dictionary> {
  HTTPEnable : 0
  HTTPPort : 7890
  HTTPProxy : 127.0.0.1
  HTTPSEnable : 0
  HTTPSPort : 7890
  HTTPSProxy : 127.0.0.1
  SOCKSEnable : 0
  SOCKSPort : 7891
  SOCKSProxy : 127.0.0.1
}"#;
        assert_eq!(parse_scutil_proxy(output), None);
    }

    #[test]
    fn macos_socks_only_and_ipv6_host() {
        let output = r#"<dictionary> {
  HTTPEnable : 0
  HTTPSEnable : 0
  SOCKSEnable : 1
  SOCKSPort : 7891
  SOCKSProxy : ::1
}"#;
        let settings = parse_scutil_proxy(output).expect("socks proxy detected");
        assert_eq!(settings.http_proxy, None);
        assert_eq!(settings.https_proxy, None);
        assert_eq!(settings.socks_proxy.as_deref(), Some("socks5://[::1]:7891"));
        assert_eq!(settings.https_target(), Some("socks5://[::1]:7891"));
    }

    #[test]
    fn windows_single_proxy_server_applies_to_both_schemes() {
        let settings = parse_windows_proxy_server("127.0.0.1:7890");
        assert_eq!(settings.http_proxy.as_deref(), Some("http://127.0.0.1:7890"));
        assert_eq!(settings.https_proxy.as_deref(), Some("http://127.0.0.1:7890"));
        assert_eq!(settings.socks_proxy, None);
    }

    #[test]
    fn windows_per_scheme_proxy_server() {
        let settings =
            parse_windows_proxy_server("http=127.0.0.1:7890;https=127.0.0.1:7890;socks=127.0.0.1:7891");
        assert_eq!(settings.http_proxy.as_deref(), Some("http://127.0.0.1:7890"));
        assert_eq!(settings.https_proxy.as_deref(), Some("http://127.0.0.1:7890"));
        assert_eq!(settings.socks_proxy.as_deref(), Some("socks5://127.0.0.1:7891"));
    }

    #[test]
    fn windows_proxy_override_drops_local_marker() {
        let entries = parse_windows_proxy_override("localhost;127.*;10.*;*.local;<local>;");
        assert_eq!(entries, vec!["localhost", "127.*", "10.*", "*.local"]);
    }

    #[test]
    fn system_proxy_produces_reqwest_proxies_for_https_and_http() {
        let settings = parse_scutil_proxy(SCUTIL_HTTP_AND_HTTPS).unwrap();
        let proxies = build_proxies(&settings);
        assert_eq!(proxies.len(), 2);
    }

    #[test]
    fn socks_proxy_is_registered_once_for_all_schemes() {
        let settings = SystemProxySettings {
            socks_proxy: Some("socks5://127.0.0.1:7891".into()),
            ..SystemProxySettings::default()
        };
        assert_eq!(build_proxies(&settings).len(), 1);
    }
}
