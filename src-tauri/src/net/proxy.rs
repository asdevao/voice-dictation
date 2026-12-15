//! HTTP CONNECT proxy resolution shared by the streaming ASR WebSocket and the
//! LLM HTTP client.
//!
//! Resolution order for a target `host:port`:
//! 1. loopback targets always connect directly;
//! 2. `NO_PROXY` / `no_proxy` entries matching the target disable proxying;
//! 3. `HTTPS_PROXY` / `https_proxy` (secure targets) or `HTTP_PROXY` /
//!    `http_proxy`, then `ALL_PROXY` / `all_proxy`;
//! 4. on Windows, the current-user Internet settings read through
//!    `WinHttpGetIEProxyConfigForCurrentUser` (static proxy and bypass list
//!    only; PAC scripts and auto-detection are not evaluated).
//!
//! No proxy address is ever hard-coded: every value comes from the environment
//! or from the operating system.

use std::fmt;
use std::net::IpAddr;
use std::time::Duration;

use base64::Engine as _;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// Timeout for the TCP connection to a target or proxy server.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// Timeout for the proxy `CONNECT` handshake.
pub const PROXY_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_RESPONSE_HEAD_BYTES: usize = 16 * 1024;

/// Where a proxy configuration was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProxySource {
    /// Environment variables (`HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY`, ...).
    Env,
    /// Operating system settings (Windows Internet options).
    System,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxyCredentials {
    pub username: String,
    pub password: String,
}

/// A static HTTP proxy server used through `CONNECT` tunnels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxyConfig {
    /// Proxy host without scheme or port (IPv6 literals are stored without brackets).
    pub host: String,
    pub port: u16,
    pub credentials: Option<ProxyCredentials>,
    pub source: ProxySource,
}

impl ProxyConfig {
    /// `http://host:port` form accepted by HTTP clients.
    pub fn http_url(&self) -> String {
        format!("http://{}", authority(&self.host, self.port))
    }
}

/// Failure of the `CONNECT` handshake with the proxy server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProxyConnectError {
    /// The proxy answered with a non-2xx status line.
    Status { code: u16, reason: String },
    /// The connection closed before a complete response head arrived.
    Incomplete,
    /// The first line of the response is not an HTTP status line.
    InvalidResponse(String),
}

impl fmt::Display for ProxyConnectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Status { code, reason } => {
                write!(f, "Proxy CONNECT rejected with HTTP {code} {reason}")
            }
            Self::Incomplete => f.write_str("Proxy closed the connection during CONNECT"),
            Self::InvalidResponse(line) => write!(f, "Invalid proxy CONNECT response: {line}"),
        }
    }
}

impl std::error::Error for ProxyConnectError {}

/// Outcome of the environment-variable step of proxy resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnvProxy {
    /// No proxy variable is set: the operating system settings decide.
    Unset,
    /// The target is loopback or listed in `NO_PROXY` / `no_proxy`: connect directly.
    Bypassed,
    /// A proxy variable is set; `None` inside means the value has an unsupported
    /// scheme (SOCKS) and the caller connects directly.
    Proxy(Option<ProxyConfig>),
}

/// Reads `name` from the process environment; unset or blank values are ignored.
fn env_lookup(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// Resolves the proxy for a `ws://`/`http://` (`secure = false`) or `wss://`/`https://`
/// (`secure = true`) target, using the process environment and the system settings.
pub fn resolve_proxy(host: &str, port: u16, secure: bool) -> Option<ProxyConfig> {
    resolve_proxy_with(&env_lookup, host, port, secure)
}

/// Same as [`resolve_proxy`], with an injectable environment lookup (used by tests).
pub fn resolve_proxy_with(
    lookup: &(dyn Fn(&str) -> Option<String> + Sync),
    host: &str,
    port: u16,
    secure: bool,
) -> Option<ProxyConfig> {
    match env_proxy_with(lookup, host, port, secure) {
        EnvProxy::Unset => system_proxy(host, port, secure),
        EnvProxy::Bypassed => None,
        EnvProxy::Proxy(proxy) => proxy,
    }
}

/// Environment step only (never reads operating system settings).
pub fn env_proxy_with(
    lookup: &(dyn Fn(&str) -> Option<String> + Sync),
    host: &str,
    port: u16,
    secure: bool,
) -> EnvProxy {
    if is_loopback_host(host) {
        return EnvProxy::Bypassed;
    }
    // A blank variable counts as unset, whatever the lookup returns.
    let value = |name: &str| {
        lookup(name)
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    };
    let primary = if secure {
        value("HTTPS_PROXY").or_else(|| value("https_proxy"))
    } else {
        value("HTTP_PROXY").or_else(|| value("http_proxy"))
    };
    let Some(raw) = primary.or_else(|| value("ALL_PROXY").or_else(|| value("all_proxy"))) else {
        return EnvProxy::Unset;
    };
    if is_bypassed(&value, host, port) {
        return EnvProxy::Bypassed;
    }
    EnvProxy::Proxy(normalize_proxy_url(&raw, ProxySource::Env))
}

fn is_bypassed(lookup: &(dyn Fn(&str) -> Option<String> + Sync), host: &str, port: u16) -> bool {
    lookup("NO_PROXY")
        .or_else(|| lookup("no_proxy"))
        .is_some_and(|list| is_no_proxy(host, port, &list))
}

/// `true` when `host` is `localhost` or a loopback IP literal.
pub fn is_loopback_host(host: &str) -> bool {
    let host = normalize_host(host);
    if host == "localhost" || host.ends_with(".localhost") {
        return true;
    }
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(addr)) => addr.is_loopback(),
        Ok(IpAddr::V6(addr)) => addr.is_loopback(),
        Err(_) => false,
    }
}

/// Matches a `NO_PROXY` list (`,` or `;` separated) against a target.
///
/// Supported entries: `*`, `<local>` (host names without a dot), `example.com`
/// (exact match or sub-domain), `.example.com` / `*.example.com` (sub-domain
/// only), `example.com:443` (host + port), `10.0.0.*` / `10.` style prefixes and
/// exact IP literals.
pub fn is_no_proxy(host: &str, port: u16, no_proxy: &str) -> bool {
    let host = normalize_host(host);
    if host.is_empty() {
        return false;
    }
    no_proxy
        .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .any(|entry| no_proxy_entry_matches(entry, &host, port))
}

fn no_proxy_entry_matches(entry: &str, host: &str, port: u16) -> bool {
    if entry == "*" {
        return true;
    }
    if entry.eq_ignore_ascii_case("<local>") {
        return !host.contains('.');
    }
    let entry = match entry.find("://") {
        Some(index) => &entry[index + 3..],
        None => entry,
    };
    let (rule_host, rule_port) = split_host_port(entry);
    let rule_host = normalize_host(rule_host);
    if rule_host.is_empty() {
        return false;
    }
    if rule_port.is_some_and(|rule_port| rule_port != port) {
        return false;
    }
    if let Some(suffix) = rule_host.strip_prefix("*.") {
        return host != suffix && host.ends_with(&format!(".{suffix}"));
    }
    if let Some(suffix) = rule_host.strip_prefix('.') {
        return host != suffix && host.ends_with(&format!(".{suffix}"));
    }
    if let Some(prefix) = rule_host.strip_suffix('*') {
        return host.starts_with(prefix);
    }
    host == rule_host || host.ends_with(&format!(".{rule_host}"))
}

fn normalize_host(host: &str) -> String {
    host.trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
        .to_ascii_lowercase()
}

/// Splits `host[:port]`, `[v6]:port` or a bare IPv6 literal into host and port.
fn split_host_port(value: &str) -> (&str, Option<u16>) {
    let value = value.trim();
    if let Some(rest) = value.strip_prefix('[') {
        if let Some(end) = rest.find(']') {
            let port = rest[end + 1..]
                .strip_prefix(':')
                .and_then(|port| port.trim().parse().ok());
            return (&rest[..end], port);
        }
    }
    match value.rfind(':') {
        Some(index) if !value[..index].contains(':') => match value[index + 1..].trim().parse() {
            Ok(port) => (&value[..index], Some(port)),
            Err(_) => (value, None),
        },
        _ => (value, None),
    }
}

/// `host:port` for HTTP headers; IPv6 literals are bracketed.
pub fn authority(host: &str, port: u16) -> String {
    if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

/// Normalises a proxy URL such as `http://user:pass@proxy.local:8080/` or a bare
/// `proxy.local:8080`. Returns `None` for empty values and unsupported schemes
/// (SOCKS): the caller then connects directly.
pub fn normalize_proxy_url(raw: &str, source: ProxySource) -> Option<ProxyConfig> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    let mut rest = raw;
    let mut scheme: std::borrow::Cow<'_, str> = std::borrow::Cow::Borrowed("http");
    if let Some(index) = rest.find("://") {
        scheme = rest[..index].trim().to_ascii_lowercase().into();
        rest = &rest[index + 3..];
    }
    if matches!(
        scheme.as_ref(),
        "socks" | "socks4" | "socks4a" | "socks5" | "socks5h"
    ) {
        tracing::warn!(scheme = %scheme, "SOCKS proxies are not supported; connecting directly");
        return None;
    }
    if scheme != "http" && scheme != "https" {
        tracing::warn!(scheme = %scheme, "Unsupported proxy scheme; connecting directly");
        return None;
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    rest = &rest[..end];
    let (userinfo, host_port) = match rest.rfind('@') {
        Some(index) => (Some(&rest[..index]), &rest[index + 1..]),
        None => (None, rest),
    };
    let credentials = userinfo.and_then(|userinfo| {
        let (user, password) = match userinfo.find(':') {
            Some(index) => (&userinfo[..index], &userinfo[index + 1..]),
            None => (userinfo, ""),
        };
        let username = percent_decode(user);
        if username.is_empty() {
            None
        } else {
            Some(ProxyCredentials {
                username,
                password: percent_decode(password),
            })
        }
    });
    let (host, port) = split_host_port(host_port);
    let host = host.trim();
    if host.is_empty() {
        return None;
    }
    let port = port.unwrap_or(if scheme == "https" { 443 } else { 80 });
    Some(ProxyConfig {
        host: host.to_string(),
        port,
        credentials,
        source,
    })
}

fn percent_decode(input: &str) -> String {
    fn hex(byte: u8) -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        }
    }
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let (Some(high), Some(low)) = (hex(bytes[index + 1]), hex(bytes[index + 2])) {
                out.push(high << 4 | low);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn system_proxy(host: &str, port: u16, secure: bool) -> Option<ProxyConfig> {
    select_system_proxy(read_windows_system_proxy().as_ref(), host, port, secure)
}

/// Applies static Windows Internet settings (`settings` = `None` when the
/// current user has no static proxy) to a target.
pub(crate) fn select_system_proxy(
    settings: Option<&WindowsProxyConfig>,
    host: &str,
    port: u16,
    secure: bool,
) -> Option<ProxyConfig> {
    let settings = settings?;
    if settings
        .bypass
        .as_deref()
        .is_some_and(|list| is_no_proxy(host, port, list))
    {
        return None;
    }
    let raw = pick_from_proxy_list(&settings.static_proxy, secure)?;
    normalize_proxy_url(&raw, ProxySource::System)
}

/// Picks the server for `secure` from a WinHTTP style list (`http=a:80;https=b:443`)
/// or from a single server value.
fn pick_from_proxy_list(list: &str, secure: bool) -> Option<String> {
    let list = list.trim();
    if list.is_empty() {
        return None;
    }
    if !list.contains('=') {
        return Some(list.to_string());
    }
    let wanted = if secure { "https" } else { "http" };
    let mut fallback: Option<String> = None;
    for part in list
        .split(';')
        .map(str::trim)
        .filter(|part| !part.is_empty())
    {
        let Some((protocol, value)) = part.split_once('=') else {
            continue;
        };
        let protocol = protocol.trim().to_ascii_lowercase();
        if !matches!(protocol.as_str(), "http" | "https") {
            continue;
        }
        if protocol == wanted {
            return Some(value.trim().to_string());
        }
        fallback.get_or_insert_with(|| value.trim().to_string());
    }
    fallback
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WindowsProxyConfig {
    static_proxy: String,
    bypass: Option<String>,
}

#[cfg(windows)]
fn read_windows_system_proxy() -> Option<WindowsProxyConfig> {
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::{GlobalFree, HGLOBAL};
    use windows::Win32::Networking::WinHttp::{
        WinHttpGetIEProxyConfigForCurrentUser, WINHTTP_CURRENT_USER_IE_PROXY_CONFIG,
    };

    fn take_string(ptr: PWSTR) -> String {
        if ptr.is_null() {
            String::new()
        } else {
            // SAFETY: WinHTTP returned a valid null-terminated UTF-16 string.
            unsafe { PCWSTR(ptr.0).to_string() }.unwrap_or_default()
        }
    }

    // SAFETY: `config` is a valid zero-initialised out-pointer for the duration of the call.
    let mut config = WINHTTP_CURRENT_USER_IE_PROXY_CONFIG::default();
    let fetched = unsafe { WinHttpGetIEProxyConfigForCurrentUser(&mut config) }.is_ok();
    let auto_config = take_string(config.lpszAutoConfigUrl);
    let static_proxy = take_string(config.lpszProxy);
    let bypass = take_string(config.lpszProxyBypass);
    let auto_detect = config.fAutoDetect.as_bool();
    for ptr in [
        config.lpszAutoConfigUrl,
        config.lpszProxy,
        config.lpszProxyBypass,
    ] {
        if !ptr.is_null() {
            // SAFETY: WinHTTP allocates these strings with GlobalAlloc and documents that the
            // caller releases them with GlobalFree.
            let _ = unsafe { GlobalFree(Some(HGLOBAL(ptr.0.cast()))) };
        }
    }
    if !fetched {
        return None;
    }
    if auto_detect || !auto_config.trim().is_empty() {
        tracing::warn!(
            "System proxy uses PAC/auto-detect, which is not evaluated; only the static proxy settings are used"
        );
    }
    Some(WindowsProxyConfig {
        static_proxy,
        bypass: (!bypass.trim().is_empty()).then_some(bypass),
    })
}

#[cfg(not(windows))]
fn read_windows_system_proxy() -> Option<WindowsProxyConfig> {
    None
}

/// `Basic` credentials header value for `Proxy-Authorization`.
pub fn encode_basic_auth(username: &str, password: &str) -> String {
    base64::engine::general_purpose::STANDARD.encode(format!("{username}:{password}"))
}

/// Formats the `CONNECT` request line and headers (terminated by an empty line).
pub fn format_connect_request(
    host: &str,
    port: u16,
    credentials: Option<&ProxyCredentials>,
) -> String {
    let target = authority(host, port);
    let mut request = format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\n");
    if let Some(credentials) = credentials {
        let token = encode_basic_auth(&credentials.username, &credentials.password);
        request.push_str(&format!("Proxy-Authorization: Basic {token}\r\n"));
    }
    request.push_str("\r\n");
    request
}

/// Validates the response head of a `CONNECT` request and returns the status code.
pub fn parse_connect_response(head: &str) -> Result<u16, ProxyConnectError> {
    let line = head.lines().next().unwrap_or("").trim();
    if line.is_empty() {
        return Err(ProxyConnectError::Incomplete);
    }
    let mut parts = line.split_whitespace();
    let version = parts.next().unwrap_or("");
    if !version.starts_with("HTTP/") {
        return Err(ProxyConnectError::InvalidResponse(line.to_string()));
    }
    let Some(code) = parts.next().and_then(|code| code.parse::<u16>().ok()) else {
        return Err(ProxyConnectError::InvalidResponse(line.to_string()));
    };
    if (200..300).contains(&code) {
        Ok(code)
    } else {
        // The reason phrase is everything after the status code.
        Err(ProxyConnectError::Status {
            code,
            reason: parts.collect::<Vec<_>>().join(" "),
        })
    }
}

async fn connect_direct(host: &str, port: u16) -> std::io::Result<TcpStream> {
    let stream = tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect((host, port)))
        .await
        .map_err(|_| {
            std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                format!("Timed out connecting to {}", authority(host, port)),
            )
        })??;
    let _ = stream.set_nodelay(true);
    Ok(stream)
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// Connects to `host:port`, tunnelling through a proxy when one is configured.
/// `secure` selects the `https`/`wss` proxy rules.
pub async fn connect_tcp_with_scheme(
    host: &str,
    port: u16,
    secure: bool,
) -> std::io::Result<TcpStream> {
    connect_tcp_with_resolver(host, port, secure, &env_lookup).await
}

/// Same as [`connect_tcp_with_scheme`], preferring the secure-target rules.
pub async fn connect_tcp_maybe_proxy(host: &str, port: u16) -> std::io::Result<TcpStream> {
    connect_tcp_with_scheme(host, port, true).await
}

/// Same as [`connect_tcp_with_scheme`], with an injectable environment lookup.
pub async fn connect_tcp_with_resolver(
    host: &str,
    port: u16,
    secure: bool,
    lookup: &(dyn Fn(&str) -> Option<String> + Sync),
) -> std::io::Result<TcpStream> {
    match resolve_proxy_with(lookup, host, port, secure) {
        Some(proxy) => connect_via_proxy(&proxy, host, port).await,
        None => connect_direct(host, port).await,
    }
}

/// Opens an HTTP `CONNECT host:port` tunnel through `proxy` and validates the
/// `200` response. The returned stream is ready for TLS or WebSocket traffic.
pub async fn connect_via_proxy(
    proxy: &ProxyConfig,
    host: &str,
    port: u16,
) -> std::io::Result<TcpStream> {
    let mut stream = connect_direct(&proxy.host, proxy.port).await?;
    let request = format_connect_request(host, port, proxy.credentials.as_ref());
    let handshake = async {
        stream.write_all(request.as_bytes()).await?;
        stream.flush().await?;
        let mut head: Vec<u8> = Vec::with_capacity(512);
        let mut chunk = [0u8; 1024];
        loop {
            let read = stream.read(&mut chunk).await?;
            if read == 0 {
                break;
            }
            head.extend_from_slice(&chunk[..read]);
            if let Some(end) = find_subslice(&head, b"\r\n\r\n") {
                head.truncate(end + 4);
                break;
            }
            if head.len() > MAX_RESPONSE_HEAD_BYTES {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "Proxy CONNECT response head is too large",
                ));
            }
        }
        parse_connect_response(&String::from_utf8_lossy(&head))
            .map_err(|err| std::io::Error::other(err.to_string()))?;
        Ok::<(), std::io::Error>(())
    };
    tokio::time::timeout(PROXY_HANDSHAKE_TIMEOUT, handshake)
        .await
        .map_err(|_| {
            std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "Timed out waiting for the proxy CONNECT response",
            )
        })??;
    let _ = stream.set_nodelay(true);
    Ok(stream)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn lookup_from(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        move |name: &str| map.get(name).cloned()
    }

    /// Environment step only, so the assertions never depend on the proxy
    /// settings of the machine running the tests.
    fn env_proxy(
        lookup: &(dyn Fn(&str) -> Option<String> + Sync),
        host: &str,
        port: u16,
        secure: bool,
    ) -> Option<ProxyConfig> {
        match env_proxy_with(lookup, host, port, secure) {
            EnvProxy::Proxy(proxy) => proxy,
            EnvProxy::Unset | EnvProxy::Bypassed => None,
        }
    }

    #[test]
    fn static_system_proxy_settings_select_the_matching_protocol() {
        let settings = WindowsProxyConfig {
            static_proxy: "http=a:80;https=b:443".to_string(),
            bypass: Some("<local>;*.corp.example".to_string()),
        };
        assert_eq!(
            select_system_proxy(None, "www.example.com", 443, true),
            None
        );
        assert_eq!(
            select_system_proxy(Some(&settings), "www.example.com", 443, false)
                .unwrap()
                .host,
            "a"
        );
        let secure = select_system_proxy(Some(&settings), "www.example.com", 443, true).unwrap();
        assert_eq!(
            (secure.host.as_str(), secure.port, secure.source),
            ("b", 443, ProxySource::System)
        );
        assert_eq!(
            select_system_proxy(Some(&settings), "intranet", 80, false),
            None
        );
        assert_eq!(
            select_system_proxy(Some(&settings), "mail.corp.example", 443, true),
            None
        );

        let direct = WindowsProxyConfig {
            static_proxy: String::new(),
            bypass: None,
        };
        assert_eq!(
            select_system_proxy(Some(&direct), "www.example.com", 443, true),
            None
        );
    }

    #[test]
    fn normalizes_proxy_urls() {
        let plain = normalize_proxy_url("http://proxy.local:8080", ProxySource::Env).unwrap();
        assert_eq!(plain.host, "proxy.local");
        assert_eq!(plain.port, 8080);
        assert_eq!(plain.credentials, None);

        let with_user =
            normalize_proxy_url("https://user:pw@10.0.0.1:3128", ProxySource::System).unwrap();
        assert_eq!(with_user.host, "10.0.0.1");
        assert_eq!(with_user.port, 3128);
        assert_eq!(with_user.source, ProxySource::System);
        assert_eq!(
            with_user.credentials,
            Some(ProxyCredentials {
                username: "user".to_string(),
                password: "pw".to_string(),
            })
        );

        let no_scheme = normalize_proxy_url("  proxy.corp:3128/ ", ProxySource::Env).unwrap();
        assert_eq!(no_scheme.host, "proxy.corp");
        assert_eq!(no_scheme.port, 3128);

        let default_port = normalize_proxy_url("http://proxy.corp", ProxySource::Env).unwrap();
        assert_eq!(default_port.port, 80);
        let secure_default = normalize_proxy_url("https://proxy.corp/", ProxySource::Env).unwrap();
        assert_eq!(secure_default.port, 443);

        let v6 = normalize_proxy_url("http://[::1]:8080", ProxySource::Env).unwrap();
        assert_eq!(v6.host, "::1");
        assert_eq!(v6.port, 8080);
        assert_eq!(v6.http_url(), "http://[::1]:8080");

        let encoded = normalize_proxy_url("http://us%20er:p%40ss@proxy:1", ProxySource::Env)
            .unwrap()
            .credentials
            .unwrap();
        assert_eq!(encoded.username, "us er");
        assert_eq!(encoded.password, "p@ss");
    }

    #[test]
    fn rejects_empty_and_unsupported_proxy_urls() {
        assert_eq!(normalize_proxy_url("", ProxySource::Env), None);
        assert_eq!(normalize_proxy_url("   ", ProxySource::Env), None);
        assert_eq!(
            normalize_proxy_url("socks5://proxy:1080", ProxySource::Env),
            None
        );
        assert_eq!(
            normalize_proxy_url("ftp://proxy:21", ProxySource::Env),
            None
        );
        assert_eq!(normalize_proxy_url("http://", ProxySource::Env), None);
    }

    #[test]
    fn secure_targets_prefer_https_proxy_then_all_proxy() {
        let lookup = lookup_from(&[
            ("HTTPS_PROXY", "https://secure.proxy:3129"),
            ("HTTP_PROXY", "http://plain.proxy:3128"),
        ]);
        let secure = env_proxy(&lookup, "asr.example.com", 443, true).unwrap();
        assert_eq!(secure.host, "secure.proxy");
        let plain = env_proxy(&lookup, "asr.example.com", 443, false).unwrap();
        assert_eq!(plain.host, "plain.proxy");

        let lower = lookup_from(&[("https_proxy", "http://lower.proxy:8080")]);
        assert_eq!(
            env_proxy(&lower, "asr.example.com", 443, true)
                .unwrap()
                .host,
            "lower.proxy"
        );

        let all = lookup_from(&[
            ("HTTP_PROXY", "http://plain.proxy:3128"),
            ("ALL_PROXY", "http://any.proxy:9000"),
        ]);
        assert_eq!(
            env_proxy(&all, "asr.example.com", 443, true).unwrap().host,
            "any.proxy"
        );
        assert_eq!(
            env_proxy(&all, "asr.example.com", 443, false).unwrap().host,
            "plain.proxy"
        );

        let blank = lookup_from(&[("HTTPS_PROXY", "   ")]);
        assert_eq!(
            env_proxy_with(&blank, "asr.example.com", 443, true),
            EnvProxy::Unset
        );
        assert_eq!(
            env_proxy_with(&lookup_from(&[]), "asr.example.com", 443, true),
            EnvProxy::Unset
        );
        assert_eq!(
            env_proxy_with(&lookup_from(&[]), "localhost", 443, true),
            EnvProxy::Bypassed
        );
        assert_eq!(
            env_proxy_with(&wildcard_like(), "example.com", 443, true),
            EnvProxy::Bypassed
        );
        assert_eq!(
            env_proxy_with(&socks_only(), "example.com", 443, true),
            EnvProxy::Proxy(None)
        );
    }

    fn wildcard_like() -> impl Fn(&str) -> Option<String> {
        lookup_from(&[("HTTPS_PROXY", "http://proxy:8080"), ("NO_PROXY", "*")])
    }

    fn socks_only() -> impl Fn(&str) -> Option<String> {
        lookup_from(&[("ALL_PROXY", "socks5://proxy:1080")])
    }

    #[test]
    fn loopback_targets_never_use_a_proxy() {
        let lookup = lookup_from(&[("HTTPS_PROXY", "http://proxy:8080")]);
        for host in ["127.0.0.1", "localhost", "[::1]", "example.localhost"] {
            assert!(is_loopback_host(host), "{host} should be loopback");
            assert_eq!(env_proxy(&lookup, host, 443, true), None);
        }
        assert!(!is_loopback_host("example.com"));
        assert_eq!(
            env_proxy(&lookup, "example.com", 443, true).unwrap().host,
            "proxy"
        );
    }

    #[test]
    fn no_proxy_entries_are_honoured() {
        let wildcard = lookup_from(&[("HTTPS_PROXY", "http://proxy:8080"), ("NO_PROXY", "*")]);
        assert_eq!(env_proxy(&wildcard, "example.com", 443, true), None);

        let list = lookup_from(&[
            ("HTTPS_PROXY", "http://proxy:8080"),
            (
                "no_proxy",
                "<local>, .internal.example, corp.example:8443, 10.0.0.*,exact.host",
            ),
        ]);
        assert_eq!(env_proxy(&list, "localhost", 443, true), None);
        assert_eq!(env_proxy(&list, "intranet", 443, true), None);
        assert_eq!(env_proxy(&list, "svc.internal.example", 443, true), None);
        assert_eq!(
            env_proxy(&list, "corp.example", 8443, true),
            None,
            "host:port entry matches only the listed port"
        );
        assert_eq!(
            env_proxy(&list, "corp.example", 443, true).unwrap().host,
            "proxy",
            "other ports still use the proxy"
        );
        assert_eq!(env_proxy(&list, "10.0.0.27", 443, true), None);
        assert_eq!(env_proxy(&list, "exact.host", 443, true), None);
        assert_eq!(
            env_proxy(&list, "public.example", 443, true).unwrap().host,
            "proxy"
        );

        assert!(is_no_proxy("Example.COM", 443, "example.com"));
        assert!(is_no_proxy("api.example.com", 443, "example.com"));
        assert!(!is_no_proxy("notexample.com", 443, "example.com"));
        assert!(is_no_proxy("a.example.com", 443, "*.example.com"));
        assert!(!is_no_proxy("example.com", 443, ".example.com"));
        assert!(is_no_proxy("10.0.0.5", 443, "10.0.0.5"));
        assert!(!is_no_proxy("10.0.0.6", 443, "10.0.0.5"));
        assert!(!is_no_proxy("example.com", 443, ""));
        assert!(is_no_proxy("[::1]", 443, "::1"));
    }

    #[test]
    fn winhttp_proxy_lists_select_the_matching_protocol() {
        assert_eq!(
            pick_from_proxy_list("http=a:80;https=b:443", true).as_deref(),
            Some("b:443")
        );
        assert_eq!(
            pick_from_proxy_list("http=a:80;https=b:443", false).as_deref(),
            Some("a:80")
        );
        assert_eq!(
            pick_from_proxy_list("https=b:443", false).as_deref(),
            Some("b:443"),
            "falls back to the only static server"
        );
        assert_eq!(pick_from_proxy_list("socks=c:1080", true), None);
        assert_eq!(
            pick_from_proxy_list("single.proxy:8080", true).as_deref(),
            Some("single.proxy:8080")
        );
        assert_eq!(pick_from_proxy_list("", true), None);
    }

    #[test]
    fn formats_connect_requests() {
        let plain = format_connect_request("asr.example.com", 443, None);
        assert_eq!(
            plain,
            "CONNECT asr.example.com:443 HTTP/1.1\r\nHost: asr.example.com:443\r\n\r\n"
        );
        let credentials = ProxyCredentials {
            username: "alice".to_string(),
            password: "s3cret".to_string(),
        };
        let with_auth = format_connect_request("asr.example.com", 443, Some(&credentials));
        assert!(with_auth.starts_with("CONNECT asr.example.com:443 HTTP/1.1\r\n"));
        let expected = encode_basic_auth("alice", "s3cret");
        assert!(with_auth.contains(&format!("Proxy-Authorization: Basic {expected}\r\n")));
        assert!(with_auth.ends_with("\r\n\r\n"));
        assert_eq!(
            format_connect_request("::1", 8080, None),
            "CONNECT [::1]:8080 HTTP/1.1\r\nHost: [::1]:8080\r\n\r\n"
        );
    }

    #[test]
    fn parses_connect_responses() {
        assert_eq!(
            parse_connect_response("HTTP/1.1 200 Connection established\r\n\r\n"),
            Ok(200)
        );
        assert_eq!(
            parse_connect_response("HTTP/1.0 200 OK\r\nProxy-Agent: x\r\n\r\n"),
            Ok(200)
        );
        assert_eq!(
            parse_connect_response("HTTP/1.1 407 Proxy Authentication Required\r\n\r\n"),
            Err(ProxyConnectError::Status {
                code: 407,
                reason: "Proxy Authentication Required".to_string(),
            })
        );
        assert_eq!(
            parse_connect_response("HTTP/1.1 502 Bad Gateway\r\n\r\n"),
            Err(ProxyConnectError::Status {
                code: 502,
                reason: "Bad Gateway".to_string(),
            })
        );
        assert_eq!(
            parse_connect_response(""),
            Err(ProxyConnectError::Incomplete)
        );
        assert_eq!(
            parse_connect_response("garbage\r\n\r\n"),
            Err(ProxyConnectError::InvalidResponse("garbage".to_string()))
        );
        assert_eq!(
            parse_connect_response("HTTP/1.1 not-a-code\r\n\r\n"),
            Err(ProxyConnectError::InvalidResponse(
                "HTTP/1.1 not-a-code".to_string()
            ))
        );
    }

    /// Accepts one connection, records the request head, answers with `response`
    /// and then echoes every byte back until the client closes.
    async fn spawn_mock_proxy(
        response: &'static str,
    ) -> (std::net::SocketAddr, tokio::task::JoinHandle<String>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buffer = Vec::new();
            let mut chunk = [0u8; 1024];
            loop {
                let read = socket.read(&mut chunk).await.unwrap();
                if read == 0 {
                    break;
                }
                buffer.extend_from_slice(&chunk[..read]);
                if find_subslice(&buffer, b"\r\n\r\n").is_some() {
                    break;
                }
            }
            socket.write_all(response.as_bytes()).await.unwrap();
            socket.flush().await.unwrap();
            let mut echoed = Vec::new();
            loop {
                let read = socket.read(&mut chunk).await.unwrap();
                if read == 0 {
                    break;
                }
                echoed.extend_from_slice(&chunk[..read]);
                socket.write_all(&chunk[..read]).await.unwrap();
                socket.flush().await.unwrap();
            }
            String::from_utf8_lossy(&buffer).into_owned()
        });
        (addr, task)
    }

    #[tokio::test]
    async fn tunnels_through_a_mock_proxy_with_credentials() {
        const OK: &str = "HTTP/1.1 200 Connection established\r\n\r\n";
        let (addr, task) = spawn_mock_proxy(OK).await;
        let proxy = ProxyConfig {
            host: addr.ip().to_string(),
            port: addr.port(),
            credentials: Some(ProxyCredentials {
                username: "alice".to_string(),
                password: "s3cret".to_string(),
            }),
            source: ProxySource::Env,
        };

        let mut stream = connect_via_proxy(&proxy, "target.example", 443)
            .await
            .unwrap();
        stream.write_all(b"ping").await.unwrap();
        stream.flush().await.unwrap();
        let mut echoed = [0u8; 4];
        stream.read_exact(&mut echoed).await.unwrap();
        assert_eq!(&echoed, b"ping");
        drop(stream);

        let request = task.await.unwrap();
        assert!(request.starts_with("CONNECT target.example:443 HTTP/1.1\r\n"));
        assert!(request.contains("Host: target.example:443\r\n"));
        assert!(request.contains(&format!(
            "Proxy-Authorization: Basic {}\r\n",
            encode_basic_auth("alice", "s3cret")
        )));
        assert!(request.ends_with("\r\n\r\n"));
    }

    #[tokio::test]
    async fn reports_proxy_rejection() {
        let (addr, task) = spawn_mock_proxy("HTTP/1.1 502 Bad Gateway\r\n\r\n").await;
        let proxy = ProxyConfig {
            host: addr.ip().to_string(),
            port: addr.port(),
            credentials: None,
            source: ProxySource::Env,
        };
        let error = connect_via_proxy(&proxy, "target.example", 443)
            .await
            .expect_err("the proxy rejects the tunnel");
        assert!(error.to_string().contains("502"), "{error}");
        task.await.unwrap();
    }

    #[tokio::test]
    async fn resolver_connects_directly_or_through_the_env_proxy() {
        const OK: &str = "HTTP/1.1 200 Connection established\r\n\r\n";
        let (addr, task) = spawn_mock_proxy(OK).await;

        // A public host with HTTPS_PROXY pointing at the mock proxy goes through the tunnel.
        let proxy_url = format!("http://127.0.0.1:{}", addr.port());
        let lookup = lookup_from(&[("HTTPS_PROXY", proxy_url.as_str())]);
        let mut stream = connect_tcp_with_resolver("target.example", 443, true, &lookup)
            .await
            .unwrap();
        stream.write_all(b"hello").await.unwrap();
        stream.flush().await.unwrap();
        let mut echoed = [0u8; 5];
        stream.read_exact(&mut echoed).await.unwrap();
        assert_eq!(&echoed, b"hello");
        drop(stream);
        assert!(task
            .await
            .unwrap()
            .starts_with("CONNECT target.example:443 HTTP/1.1\r\n"));

        // NO_PROXY for the target connects directly: the mock proxy (fresh instance) is never used.
        let lookup = lookup_from(&[
            ("HTTPS_PROXY", proxy_url.as_str()),
            ("NO_PROXY", "target.example"),
        ]);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let direct_addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buffer = [0u8; 6];
            socket.read_exact(&mut buffer).await.unwrap();
            buffer
        });
        let mut direct = connect_tcp_with_resolver(
            &direct_addr.ip().to_string(),
            direct_addr.port(),
            true,
            &lookup,
        )
        .await
        .unwrap();
        direct.write_all(b"direct").await.unwrap();
        direct.flush().await.unwrap();
        drop(direct);
        assert_eq!(server.await.unwrap().as_slice(), b"direct");
    }
}
