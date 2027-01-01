//! The public addresses of the editor and its previews (LLP 1199 D4).

use std::{
    collections::BTreeSet,
    io,
    net::{Ipv4Addr, SocketAddr, TcpListener},
};

/// A valid HTTP URL can have a host that cannot appear in frame-src or frame-ancestors.
pub(super) fn check_policy_hosts(
    public: Option<&str>,
    preview: Option<&str>,
) -> Result<(), String> {
    for (name, value) in [
        ("EXACT_DEV_PUBLIC_URL", public),
        ("EXACT_DEV_PREVIEW_URL", preview),
    ] {
        let Some(value) = value else { continue };
        let url = url::Url::parse(value).map_err(|e| format!("Invalid {name}: {e}"))?;
        let host = url.host_str().unwrap_or_default();
        if matches!(url.host(), Some(url::Host::Ipv6(_))) {
            return Err(format!(
                "Change the address `{host}` in {name} to a hostname or an IPv4 address because Content Security Policy cannot match an IPv6 address."
            ));
        }
        if let Some(ch) = host
            .chars()
            .find(|c| !c.is_ascii_alphanumeric() && !".-".contains(*c))
        {
            return Err(format!(
                "Change the hostname `{host}` in {name} because Content Security Policy cannot match a hostname containing `{ch}`."
            ));
        }
    }
    Ok(())
}

pub(super) fn address_variable(name: &str) -> Result<Option<String>, String> {
    match std::env::var(name) {
        Ok(value) => Ok(Some(value)),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(std::env::VarError::NotUnicode(_)) => Err(format!(
            "Set {name} to a UTF-8 URL or unset it to use loopback."
        )),
    }
}

pub(super) fn preview_origin_for(
    public_url: &str,
    value: Option<&str>,
) -> Result<Option<String>, String> {
    let Some(value) = value.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    let origin = url::Url::parse(value)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https"))
        .map(|url| (url.origin().ascii_serialization(), url))
        .filter(|(origin, url)| {
            url.as_str().strip_suffix('/') == Some(origin) && !value.chars().any(char::is_control)
        })
        .map(|(origin, _)| origin)
        .ok_or("Set EXACT_DEV_PREVIEW_URL to an HTTP or HTTPS origin, such as https://stories.example.com, or unset it.")?;
    let page = url::Url::parse(public_url).map(|url| url.origin().ascii_serialization());
    if page.is_ok_and(|page| page == origin) {
        return Err("Set EXACT_DEV_PREVIEW_URL to an origin other than the page's.".into());
    }
    Ok(Some(origin))
}

pub(super) fn public_url_for(port: u16, override_url: Option<&str>) -> Result<String, String> {
    let Some(value) = override_url.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(format!("http://127.0.0.1:{port}/"));
    };
    url::Url::parse(value)
        .ok()
        .filter(|url| {
            matches!(url.scheme(), "http" | "https") && !value.chars().any(char::is_control)
        })
        .map(String::from)
        .ok_or_else(|| {
            "Set EXACT_DEV_PUBLIC_URL to an HTTP or HTTPS URL, or unset it to use loopback.".into()
        })
}

pub(super) fn lan_hosts() -> Result<BTreeSet<String>, String> {
    let interfaces = if_addrs::get_if_addrs()
        .map_err(|e| format!("cannot list LAN addresses: {e}. Retry without --lan."))?;
    Ok(interfaces
        .into_iter()
        .map(|interface| interface.ip())
        .filter(|ip| super::lan_ip(*ip))
        .map(|ip| ip.to_string())
        .collect())
}

/// A proxy can rewrite Host. Choose the parents once, before serving any frames.
pub(super) fn editor_origins(bound: SocketAddr, public_url: &str) -> Result<String, String> {
    let public = url::Url::parse(public_url).map_err(|e| e.to_string())?;
    let mut hosts = vec!["localhost".to_owned(), "127.0.0.1".to_owned()];
    if bound.ip().is_unspecified() {
        hosts.extend(lan_hosts()?);
    }
    let port = match bound.port() {
        80 => String::new(),
        port => format!(":{port}"),
    };
    let mut origins: Vec<_> = hosts
        .into_iter()
        .map(|host| format!("http://{host}{port}"))
        .collect();
    let public = public.origin().ascii_serialization();
    if !origins.contains(&public) {
        origins.push(public);
    }
    Ok(origins.join(" "))
}

pub(super) fn bind_port(address: Ipv4Addr, port: u16) -> io::Result<TcpListener> {
    TcpListener::bind((address, checked_port(address, port)?))
}

pub(super) fn checked_port(address: Ipv4Addr, port: u16) -> io::Result<u16> {
    // On macOS a wildcard bind can succeed while another listener receives
    // the requests for localhost on that port.
    if address.is_unspecified() {
        return Ok(TcpListener::bind((Ipv4Addr::LOCALHOST, port))?
            .local_addr()?
            .port());
    }
    Ok(port)
}

pub(super) fn bind_range(address: Ipv4Addr, from: u16, to: u16) -> Result<TcpListener, String> {
    let mut last = None;
    for port in from..=to {
        match bind_port(address, port) {
            Ok(listener) => return Ok(listener),
            Err(err) => last = Some(err),
        }
    }
    Err(format!(
        "no free port on {address} in {from}..={to}: {}",
        last.map_or_else(|| "unavailable".into(), |e| e.to_string())
    ))
}
