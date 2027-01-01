use super::*;
use alloc::format;
use core::net::{Ipv4Addr, Ipv6Addr};

/// The server address `text` without a last slash, if a request can go to it: `https`, a host, an
/// optional port and path, and nothing else.
pub fn server_address(text: &str) -> Option<&str> {
    let text = text.strip_suffix('/').unwrap_or(text);
    let rest = text.strip_prefix("https://")?;
    let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let end = match authority.starts_with('[') {
        true => authority.find(']')? + 1,
        false => authority.find(':').unwrap_or(authority.len()),
    };
    let (host, port) = authority.split_at(end);
    let host = match host.strip_prefix('[') {
        Some(six) => six.strip_suffix(']')?.parse::<Ipv6Addr>().is_ok(),
        None => named_host(host),
    };
    let port = match port.strip_prefix(':') {
        Some(port) => {
            port.len() <= 5
                && port.bytes().all(|b| b.is_ascii_digit())
                && port.parse::<core::num::NonZeroU16>().is_ok()
        }
        None => port.is_empty(),
    };
    let segment = |s: &str| !s.is_empty() && !dot_segment(s) && path_chars(s);
    (host && port && (path.is_empty() || path[1..].split('/').all(segment))).then_some(text)
}

fn path_chars(s: &str) -> bool {
    let mut bytes = s.bytes();
    while let Some(b) = bytes.next() {
        if b == b'%' {
            if !(0..2).all(|_| bytes.next().is_some_and(|b| b.is_ascii_hexdigit())) {
                return false;
            }
        } else if !b.is_ascii_alphanumeric() && !b"-._~!$&'()*+,;=:@".contains(&b) {
            return false;
        }
    }
    true
}

/// Browsers remove whole path segments of one or two dots, even when encoded.
fn dot_segment(s: &str) -> bool {
    fn dot(s: &str) -> Option<&str> {
        s.strip_prefix('.')
            .or_else(|| s.strip_prefix("%2e"))
            .or_else(|| s.strip_prefix("%2E"))
    }
    dot(s).is_some_and(|rest| rest.is_empty() || dot(rest) == Some(""))
}

/// Whether `host` is a name or a whole IPv4 address. A host whose last label is a number is an
/// address (<https://url.spec.whatwg.org/#ends-in-a-number-checker>).
fn named_host(host: &str) -> bool {
    let named = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-');
    let name = host.strip_suffix('.').unwrap_or(host);
    // IDNA validation is outside the address grammar of a native product.
    if name.split('.').any(|label| {
        label.is_empty()
            || label
                .get(..4)
                .is_some_and(|p| p.eq_ignore_ascii_case("xn--"))
    }) {
        return false;
    }
    let last = name.rsplit('.').next().unwrap_or_default();
    let hex = last.strip_prefix("0x").or(last.strip_prefix("0X"));
    let number = match hex {
        Some(hex) => hex.bytes().all(|b| b.is_ascii_hexdigit()),
        None => !last.is_empty() && last.bytes().all(|b| b.is_ascii_digit()),
    };
    match number {
        true => host.parse::<Ipv4Addr>().is_ok(),
        false => host.bytes().all(named),
    }
}

/// The origin that the address `url` starts with.
pub fn address_origin(url: &str) -> &str {
    let host = url.find("://").map_or(0, |at| at + 3);
    let end = url[host..].find('/').map_or(url.len(), |at| host + at);
    &url[..end]
}

/// Why a request with a wrong server address in parameter `name` is not sent.
pub fn not_a_server(name: &str) -> String {
    format!("`{name}` is not the address of a server, such as https://example.com")
}

impl Plan {
    /// What `origin` holds for a source whose argument names the server. It is also the grant.
    pub const ANY_HTTPS_ORIGIN: &'static str = "https:";

    /// The parameter of `row` that holds the address of its server, if the URL starts with one.
    pub fn fetch_server(&self, row: &FetchesRow) -> Option<&str> {
        let rest = self.str(row.url).strip_prefix('{')?;
        rest.split_once('}').map(|(name, _)| name)
    }

    /// The argument that names the server, before address validation.
    pub fn server_value<'a>(
        &self,
        row: &FetchesRow,
        name: &str,
        args: &'a [Value],
    ) -> Option<&'a str> {
        let at = self
            .fetch_parts(row.params)
            .position(|(key, _)| key == name)?;
        args.get(at)?.as_str()
    }

    /// Resolve the first placeholder separately so later URL errors keep their own cause.
    pub fn server_argument<'a>(
        &self,
        row: &FetchesRow,
        name: &str,
        args: &'a [Value],
    ) -> Result<&'a str, String> {
        self.server_value(row, name, args)
            .and_then(server_address)
            .ok_or_else(|| not_a_server(name))
    }

    /// The server of `row` as a message names it: its origin, or the parameter that holds it.
    pub fn fetch_place(&self, row: &FetchesRow) -> &str {
        self.fetch_server(row).unwrap_or(self.str(row.origin))
    }

    /// Whether a JSON body carries parameter `name` of `row`. One that only a
    /// header names, such as a login token, is sent in that header alone.
    pub fn fetch_body_carries(&self, row: &FetchesRow, name: &str) -> bool {
        let names = |template: &str| {
            template
                .split('{')
                .skip(1)
                .any(|part| part.split_once('}').is_some_and(|(found, _)| found == name))
        };
        self.str(row.body) != "json"
            || names(self.str(row.url))
            || !self.fetch_parts(row.headers).any(|(_, value)| names(value))
    }
}
