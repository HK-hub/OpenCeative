//! Web 访问安全：URL 校验、私有/保留 IP 分类与防止 DNS rebinding 的解析器。

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::{ClientBuilder, Url};

use super::types::WebFetchError;

/// 单个 URL 允许的最大字符数。
pub const MAX_URL_LENGTH: usize = 2_048;
pub(super) const BLOCKED_ADDRESS_MARKER: &str = "OPEN_CREATIVE_BLOCKED_ADDRESS";
const BLOCKED_HOST_SUFFIXES: [&str; 3] = [".localhost", ".local", ".internal"];

/// 校验 URL 可安全用于公网抓取；仅接受无内嵌凭据的 http/https 公网地址。
pub fn validate_public_url(raw: &str) -> Result<(), WebFetchError> {
    parse_public_url(raw).map(|_| ())
}

pub(super) fn parse_public_url(raw: &str) -> Result<Url, WebFetchError> {
    if raw.len() > MAX_URL_LENGTH {
        return Err(WebFetchError::UrlTooLong(raw.len()));
    }
    let url = Url::parse(raw).map_err(|error| WebFetchError::InvalidUrl(error.to_string()))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(WebFetchError::UnsupportedScheme(url.scheme().to_owned()));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(WebFetchError::InvalidUrl(
            "URL 不得包含用户名或密码".to_owned(),
        ));
    }
    let host = url
        .host_str()
        .ok_or_else(|| WebFetchError::InvalidUrl("URL 缺少主机名".to_owned()))?;
    let host = host
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
        .unwrap_or(host);
    validate_host(host)?;
    Ok(url)
}

fn validate_host(host: &str) -> Result<(), WebFetchError> {
    if let Ok(ip) = host.parse::<IpAddr>() {
        return if is_public_ip(ip) {
            Ok(())
        } else {
            Err(WebFetchError::BlockedAddress(host.to_owned()))
        };
    }
    if is_blocked_host(host) {
        return Err(WebFetchError::BlockedHost(host.to_owned()));
    }
    Ok(())
}

fn is_blocked_host(host: &str) -> bool {
    let normalized = host.trim_end_matches('.').to_ascii_lowercase();
    if normalized.is_empty() || normalized == "localhost" {
        return true;
    }
    if BLOCKED_HOST_SUFFIXES
        .iter()
        .any(|suffix| normalized.ends_with(suffix))
    {
        return true;
    }
    !normalized.contains('.') && !normalized.contains(':')
}

/// 判断 IP 是否属于可公开访问的地址；私有、回环、链路本地、保留与组播均返回 false。
pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ipv4) => is_public_ipv4(ipv4),
        IpAddr::V6(ipv6) => is_public_ipv6(ipv6),
    }
}

fn is_public_ipv4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    if a == 0 || a == 10 || a == 127 || a >= 224 {
        return false;
    }
    if a == 100 && (64..=127).contains(&b) {
        return false;
    }
    if a == 169 && b == 254 {
        return false;
    }
    if a == 172 && (16..=31).contains(&b) {
        return false;
    }
    if a == 192 && b == 168 {
        return false;
    }
    if a == 192 && b == 0 && (c == 0 || c == 2) {
        return false;
    }
    if a == 192 && b == 88 && c == 99 {
        return false;
    }
    if a == 198 && (b == 18 || b == 19) {
        return false;
    }
    if a == 198 && b == 51 && c == 100 {
        return false;
    }
    if a == 203 && b == 0 && c == 113 {
        return false;
    }
    true
}

fn is_public_ipv6(ip: Ipv6Addr) -> bool {
    if ip.is_unspecified() || ip.is_loopback() || ip.is_multicast() {
        return false;
    }
    if let Some(mapped) = ip.to_ipv4_mapped() {
        return is_public_ipv4(mapped);
    }
    let segments = ip.segments();
    if segments[0] == 0 {
        return false;
    }
    if (segments[0] & 0xfe00) == 0xfc00 {
        return false;
    }
    if (segments[0] & 0xffc0) == 0xfe80 || (segments[0] & 0xffc0) == 0xfec0 {
        return false;
    }
    if segments[0] == 0x0100 && segments[1] == 0 && segments[2] == 0 && segments[3] == 0 {
        return false;
    }
    if segments[0] == 0x2001
        && (segments[1] == 0x0000
            || segments[1] == 0x0002
            || segments[1] == 0x0db8
            || (0x0010..=0x002f).contains(&segments[1]))
    {
        return false;
    }
    if segments[0] == 0x0064 && segments[1] == 0xff9b && segments[2] == 0 && segments[3] == 0 {
        return is_public_ipv4(embedded_ipv4(segments[6], segments[7]));
    }
    if segments[0] == 0x2002 {
        return is_public_ipv4(embedded_ipv4(segments[1], segments[2]));
    }
    true
}

fn embedded_ipv4(high: u16, low: u16) -> Ipv4Addr {
    Ipv4Addr::new((high >> 8) as u8, high as u8, (low >> 8) as u8, low as u8)
}

/// 仅允许解析出公网地址的 reqwest DNS 解析器，防止 DNS rebinding。
#[derive(Debug, Default, Clone, Copy)]
pub(super) struct PublicOnlyResolver;

/// 创建禁用自动重定向与环境代理、带公网 DNS 校验的安全客户端构造器。
///
/// 环境代理会把目标 URL 交给代理服务器解析，从而绕过本地 SSRF 校验；
/// 需要代理时由调用方通过 `with_client` 注入显式配置的 `reqwest::Client`。
pub(super) fn public_client_builder() -> ClientBuilder {
    ClientBuilder::new()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .dns_resolver(Arc::new(PublicOnlyResolver))
}

impl Resolve for PublicOnlyResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let host_for_error = host.clone();
            if let Ok(ip) = host.parse::<IpAddr>() {
                if !is_public_ip(ip) {
                    return Err(blocked_address_error(&host_for_error, ip));
                }
                return Ok(Box::new(std::iter::once(SocketAddr::new(ip, 0))) as Addrs);
            }
            if is_blocked_host(&host) {
                return Err(Box::new(BlockedHostError(host)) as BoxError);
            }
            let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), 0))
                .await
                .map_err(|error| Box::new(error) as BoxError)?
                .collect();
            if addrs.is_empty() {
                return Err(Box::new(BlockedHostError(host)) as BoxError);
            }
            for addr in &addrs {
                if !is_public_ip(addr.ip()) {
                    return Err(blocked_address_error(&host, addr.ip()));
                }
            }
            Ok(Box::new(addrs.into_iter()) as Addrs)
        })
    }
}

type BoxError = Box<dyn std::error::Error + Send + Sync>;

#[derive(Debug, thiserror::Error)]
#[error("{BLOCKED_ADDRESS_MARKER}: {host} -> {address}")]
struct BlockedAddressError {
    host: String,
    address: IpAddr,
}

#[derive(Debug, thiserror::Error)]
#[error("blocked internal host: {0}")]
struct BlockedHostError(String);

fn blocked_address_error(host: &str, address: IpAddr) -> BoxError {
    Box::new(BlockedAddressError {
        host: host.to_owned(),
        address,
    })
}
