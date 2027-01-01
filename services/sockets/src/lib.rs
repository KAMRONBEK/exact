#![forbid(unsafe_code)]
//! Commit-level WebSocket carrier rules shared across hosts for compiled app code (LLP 1279, P11):
//! `net.websocket` grant admission, custom header and subprotocol checks, close-code validation,
//! literal and connect-time resolved-IP SSRF / metadata checks, and the engine-free
//! [`AsyncWebSocketClient`] trait and RFC 6455 wire codec.

pub mod rfc6455;

use exact_grants::policy::APP_PRINCIPAL;
use exact_grants::{is_cloud_metadata, is_local_network, origin_of, Grant, Operation, Origin};
use exact_service_authority::{
    sanitize_summary, BudgetDebit, BudgetLease, CapSecSession, DenialReason, DenialRecord,
};
use std::collections::BTreeSet;
use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::Arc;
use url::Url;

/// Grant suggestion emitted when a granted WebSocket host resolves to a local-network address.
pub const LOCAL_NETWORK_WS_GRANT: &str = "net.websocket local-network";

/// Headers owned by the WebSocket handshake transport (RFC 6455 §4.1).
const FORBIDDEN_WS_HEADERS: [&str; 14] = [
    "connection",
    "content-length",
    "host",
    "keep-alive",
    "proxy-connection",
    "sec-websocket-accept",
    "sec-websocket-extensions",
    "sec-websocket-key",
    "sec-websocket-protocol",
    "sec-websocket-version",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

/// Error returned by WebSocket admission or transport operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SocketError {
    Denied(DenialRecord),
    InvalidInput(String),
    Transport(String),
}

/// Structured WebSocket error kind matching `EXACT_NET_ERR_*` across every host (P11, P15).
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WsErrorKind {
    #[default]
    Other = 0,
    Timeout = 1,
    NoConnection = 2,
    NameNotFound = 3,
    Tls = 4,
    RefusedByGrant = 5,
    Cancelled = 6,
    HttpStatus = 7,
    InvalidInput = 8,
    Protocol = 9,
}

impl WsErrorKind {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Timeout,
            2 => Self::NoConnection,
            3 => Self::NameNotFound,
            4 => Self::Tls,
            5 => Self::RefusedByGrant,
            6 => Self::Cancelled,
            7 => Self::HttpStatus,
            8 => Self::InvalidInput,
            9 => Self::Protocol,
            _ => Self::Other,
        }
    }

    pub fn classify_message(msg: &str) -> Self {
        let lower = msg.to_ascii_lowercase();
        if lower.contains("timed out") || lower.contains("timeout") {
            Self::Timeout
        } else if lower.contains("cancelled")
            || lower.contains("canceled")
            || lower.contains("dropped")
        {
            Self::Cancelled
        } else if lower.contains("denied")
            || lower.contains("outside grants")
            || lower.contains("use wss for")
            || lower.contains("local-network")
        {
            Self::RefusedByGrant
        } else if lower.contains("dns")
            || lower.contains("unknownhost")
            || lower.contains("cannot find host")
            || lower.contains("name not resolved")
            || lower.contains("no such host")
            || lower.contains("name or service not known")
            || lower.contains("nodename nor servname")
        {
            Self::NameNotFound
        } else if lower.contains("tls")
            || lower.contains("ssl")
            || lower.contains("certificate")
            || lower.contains("x509")
        {
            Self::Tls
        } else if lower.contains("connection refused")
            || lower.contains("cannot connect")
            || lower.contains("connection reset")
            || lower.contains("network is unreachable")
            || lower.contains("broken pipe")
            || lower.contains("offline")
        {
            Self::NoConnection
        } else if lower.contains("handshake") || lower.contains("frame") || lower.contains("utf-8")
        {
            Self::Protocol
        } else {
            Self::Other
        }
    }
}

/// Structured failure delivered by [`WsEvent::Failed`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WsFailure {
    pub kind: WsErrorKind,
    pub message: String,
    pub status: Option<u16>,
    pub headers: Vec<(String, String)>,
}

impl WsFailure {
    pub fn new(kind: WsErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            status: None,
            headers: Vec::new(),
        }
    }

    pub fn classified(message: impl Into<String>) -> Self {
        let message = message.into();
        let kind = WsErrorKind::classify_message(&message);
        Self {
            kind,
            message,
            status: None,
            headers: Vec::new(),
        }
    }

    pub fn http_status(
        status: u16,
        headers: Vec<(String, String)>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            kind: WsErrorKind::HttpStatus,
            message: message.into(),
            status: Some(status),
            headers,
        }
    }
}

impl From<String> for WsFailure {
    fn from(message: String) -> Self {
        Self::classified(message)
    }
}

impl From<&str> for WsFailure {
    fn from(message: &str) -> Self {
        Self::classified(message)
    }
}

impl SocketError {
    pub fn kind(&self) -> WsErrorKind {
        match self {
            Self::Denied(_) => WsErrorKind::RefusedByGrant,
            Self::InvalidInput(_) => WsErrorKind::InvalidInput,
            Self::Transport(msg) => WsErrorKind::classify_message(msg),
        }
    }

    pub fn to_failure(&self) -> WsFailure {
        WsFailure::new(self.kind(), self.user_message())
    }

    pub fn user_message(&self) -> String {
        match self {
            Self::Denied(d) => {
                if let Some(grant) = &d.suggested_minimal_grant {
                    format!(
                        "{} (denied: {}; add `{grant}` to app.json)",
                        d.operation_summary, d.cap
                    )
                } else {
                    format!("{} (denied: {})", d.operation_summary, d.cap)
                }
            }
            Self::InvalidInput(msg) | Self::Transport(msg) => msg.clone(),
        }
    }
}

impl fmt::Display for SocketError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.user_message())
    }
}

impl std::error::Error for SocketError {}

/// Wire kind of a WebSocket message or control frame exposed to app code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WsMessageKind {
    Text,
    Binary,
    Ping,
    Pong,
}

/// One WebSocket message or control frame crossing the boundary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WsFrame {
    pub kind: WsMessageKind,
    pub payload: Vec<u8>,
}

/// Admitted outbound WebSocket handshake parameters handed to an [`AsyncWebSocketClient`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SocketOpenRequest {
    pub url: String,
    pub origin: Origin,
    pub headers: Vec<(String, String)>,
    pub protocols: Vec<String>,
}

/// Server handshake details reported once a WebSocket upgrades cleanly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WsOpened {
    pub protocol: String,
    pub headers: Vec<(String, String)>,
}

/// Asynchronous events delivered by an [`AsyncWebSocketClient`] for one socket.
///
/// `Closed` or `Failed` is delivered at most once, and is always the last event for that socket.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WsEvent {
    Opened(WsOpened),
    Message(WsFrame),
    /// Complete messages from one transport read, in wire order.
    Messages(Vec<WsFrame>),
    /// One read of complete messages for a library that accepts the packed representation.
    Packed(Vec<u8>),
    Sent {
        seq: u64,
        ok: bool,
        reason: String,
    },
    Closed {
        code: u16,
        reason: String,
        clean: bool,
    },
    Failed(WsFailure),
}

impl WsEvent {
    /// Android and Apple pass a sequence of (kind, little-endian byte count, payload).
    /// A malformed batch is refused before any of its frames reach the reader.
    pub fn decode_messages(mut bytes: &[u8]) -> Self {
        fn next(bytes: &mut &[u8]) -> Option<WsFrame> {
            let (&kind, rest) = bytes.split_first()?;
            let kind = match kind {
                1 => WsMessageKind::Text,
                2 => WsMessageKind::Binary,
                4 => WsMessageKind::Pong,
                _ => return None,
            };
            let (len, rest) = rest.split_first_chunk()?;
            let (data, rest) = rest.split_at_checked(u32::from_le_bytes(*len) as usize)?;
            *bytes = rest;
            Some(WsFrame {
                kind,
                payload: data.to_vec(),
            })
        }
        let mut frames = Vec::new();
        loop {
            let Some(frame) = next(&mut bytes) else {
                return Self::Failed(WsFailure::new(
                    WsErrorKind::Protocol,
                    "invalid WebSocket message batch",
                ));
            };
            frames.push(frame);
            if bytes.is_empty() {
                return Self::Messages(frames);
            }
        }
    }
}

/// Event sink for one WebSocket connection. May be called from any transport thread.
pub type OnWsEvent = Arc<dyn Fn(WsEvent) + Send + Sync>;

/// One library opening's asynchronous WebSocket client (P12: no process-wide mutable state).
///
/// Dropping the client closes every open socket and releases its worker/pool resources.
/// A reader grants either individual messages or one transport read at a time. No
/// further read starts while the application still holds the last batch.
pub trait AsyncWebSocketClient: Send + Sync {
    /// Start an outbound WebSocket handshake for `id` (unique within this client).
    fn connect(&self, id: u64, req: SocketOpenRequest, on_event: OnWsEvent);

    /// Send one frame (`Text`, `Binary`, or `Ping`) with caller sequence `seq`.
    /// Must invoke `on_event(WsEvent::Sent { seq, ok, reason })` once handed to the transport or
    /// rejected.
    fn send(&self, id: u64, seq: u64, frame: WsFrame);

    /// Grant `credits` more incoming message permits for `id`.
    fn read(&self, id: u64, credits: u32);

    /// Deliver the first nonempty group of complete messages. Never wait to fill it.
    fn read_batch(&self, id: u64);

    /// Initiate the RFC 6455 closing handshake with validated `(code, reason)`.
    fn close(&self, id: u64, code: u16, reason: String);

    /// Abort and tear down `id` immediately without waiting for a closing handshake.
    fn drop_socket(&self, id: u64);
}

/// An admitted WebSocket handshake holding its authority budget lease.
pub struct AdmittedSocket {
    pub request: SocketOpenRequest,
    lease: BudgetLease,
}

impl AdmittedSocket {
    pub fn lease(&self) -> &BudgetLease {
        &self.lease
    }

    pub fn into_parts(self) -> (SocketOpenRequest, BudgetLease) {
        (self.request, self.lease)
    }
}

/// Validate RFC 9110 header syntax and forbid WebSocket transport-owned handshake headers.
pub fn check_ws_headers(headers: &[(String, String)]) -> Result<(), SocketError> {
    for (name, value) in headers {
        let token = is_http_token(name);
        if !token || value.bytes().any(|b| b.is_ascii_control() && b != b'\t') {
            return Err(SocketError::InvalidInput(format!(
                "invalid WebSocket header {name:?}"
            )));
        }
        let lower = name.to_ascii_lowercase();
        if FORBIDDEN_WS_HEADERS.contains(&lower.as_str()) {
            return Err(SocketError::InvalidInput(format!(
                "the transport sets the `{lower}` WebSocket header"
            )));
        }
    }
    Ok(())
}

/// Validate RFC 6455 subprotocol tokens (non-empty HTTP tokens, no duplicates).
pub fn check_ws_protocols(protocols: &[String]) -> Result<(), SocketError> {
    let mut seen = BTreeSet::new();
    for proto in protocols {
        if !is_http_token(proto) {
            return Err(SocketError::InvalidInput(format!(
                "invalid WebSocket subprotocol {proto:?}"
            )));
        }
        if !seen.insert(proto.as_str()) {
            return Err(SocketError::InvalidInput(format!(
                "duplicate WebSocket subprotocol {proto:?}"
            )));
        }
    }
    Ok(())
}

/// Validate an application-chosen WebSocket close code and UTF-8 reason (RFC 6455 §7.4 / WHATWG).
pub fn validate_close(code: u16, reason: &str) -> Result<(), SocketError> {
    if code != 1000 && !(3000..=4999).contains(&code) {
        return Err(SocketError::InvalidInput(format!(
            "WebSocket close code must be 1000 or in 3000..=4999 (got {code})"
        )));
    }
    if reason.len() > 123 {
        return Err(SocketError::InvalidInput(format!(
            "WebSocket close reason exceeds 123 UTF-8 bytes (got {})",
            reason.len()
        )));
    }
    Ok(())
}

/// Admit an outbound WebSocket connection against `net.websocket` grants, header/subprotocol
/// syntax, literal private/metadata IP checks, and plain `ws://` local-network rules.
pub fn admit_websocket(
    session: &CapSecSession,
    principal: &str,
    url: &str,
    headers: Vec<(String, String)>,
    protocols: Vec<String>,
) -> Result<AdmittedSocket, SocketError> {
    check_ws_headers(&headers)?;
    check_ws_protocols(&protocols)?;
    let (origin, normalized_url) = parse_ws_origin(url)?;
    let epoch = session.session_epoch();
    let op = Operation::WebSocket {
        origin: origin.clone(),
    };
    let debit = BudgetDebit {
        calls: 1,
        request_bytes: header_bytes(&headers) as u64,
        response_bytes: 0,
        bytes_out: header_bytes(&headers) as u64,
        hold_concurrency: true,
    };
    let lease = session
        .authorize_at_epoch(principal, &op, debit, Some(epoch))
        .map_err(SocketError::Denied)?;
    check_ws_host_without_dns(session, principal, &origin)?;
    Ok(AdmittedSocket {
        request: SocketOpenRequest {
            url: normalized_url,
            origin,
            headers,
            protocols,
        },
        lease,
    })
}

/// Validate connect-time resolved IPs for a WebSocket against cloud-metadata and local-network
/// grants, returning the preferred address.
pub fn check_ws_resolved_ips(
    session: &CapSecSession,
    principal: &str,
    origin: &Origin,
    ips: &[IpAddr],
) -> Result<IpAddr, SocketError> {
    if ips.is_empty() {
        return Err(SocketError::Transport(
            "DNS resolution returned no addresses".into(),
        ));
    }
    for &ip in ips {
        if let Err(suggested_minimal_grant) = check_ws_resolved_ip(session, principal, origin, ip) {
            let denial = DenialRecord {
                turn_id: session.turn_id(),
                principal: principal.to_string(),
                cap: "net.websocket".into(),
                operation_summary: sanitize_summary(&format!(
                    "resolved-ip blocked {} -> {ip}",
                    origin.host
                )),
                reason: DenialReason::OutsideGrant,
                untrusted: true,
                suggested_minimal_grant,
            };
            session.emit_denial(&denial);
            return Err(SocketError::Denied(denial));
        }
    }
    choose_ws_address(origin, ips)
}

fn check_ws_host_without_dns(
    session: &CapSecSession,
    principal: &str,
    origin: &Origin,
) -> Result<(), SocketError> {
    let bare = origin.host.trim_matches(['[', ']']);
    let is_localhost_name = {
        let name = bare.trim_end_matches('.');
        name.eq_ignore_ascii_case("localhost")
            || (name.len() > ".localhost".len()
                && name[name.len() - ".localhost".len()..].eq_ignore_ascii_case(".localhost"))
    };
    if is_localhost_name {
        // Explicit `net.websocket ws://localhost:<port>` (or `wss://localhost:<port>`) was already
        // authorized by `session.authorize_at_epoch` against the exact `origin`, so do not reject
        // it when only `localhost` (and not `127.0.0.1`) is listed in `app.json`.
        return Ok(());
    }
    if let Ok(ip) = bare.parse::<IpAddr>() {
        check_ws_resolved_ips(session, principal, origin, &[ip])?;
        return Ok(());
    }
    if origin.scheme == "ws" && !is_local_network(&origin.host, true) {
        return Err(SocketError::Transport(format!(
            "Use WSS for {}. Plain WS needs a local name and a local address",
            origin.host
        )));
    }
    Ok(())
}

fn check_ws_resolved_ip(
    session: &CapSecSession,
    principal: &str,
    req_origin: &Origin,
    ip: IpAddr,
) -> Result<(), Option<String>> {
    if is_globally_routable_ip(ip) {
        return Ok(());
    }
    if is_disallowed_metadata_ip(ip) {
        return Err(None);
    }
    let ip_host = host_of(ip);
    let ip_origin = Origin::new(&req_origin.scheme, &ip_host, req_origin.port);
    let session_grant = session.session_grant_snapshot();
    let app_grants = &session.policy().policy().app;
    let pkg_grants = session.policy().grants_for_principal(principal);
    let admits_ip = |grants: &exact_grants::GrantSet| {
        grants.iter().any(|g| match g {
            Grant::WebSocket(o) => {
                o == &ip_origin
                    || (ip.is_loopback() && o == req_origin && {
                        let n = req_origin.host.trim_end_matches('.');
                        n.eq_ignore_ascii_case("localhost")
                            || (n.len() > ".localhost".len()
                                && n[n.len() - ".localhost".len()..]
                                    .eq_ignore_ascii_case(".localhost"))
                    })
            }
            Grant::WebSocketLocalNetwork { loopback } => {
                matches!(ip_origin.scheme.as_str(), "ws" | "wss")
                    && is_local_network(&ip_host, *loopback)
            }
            _ => false,
        })
    };
    if !admits_ip(app_grants) {
        return Err(
            (principal == APP_PRINCIPAL && needs_local_network(req_origin, ip))
                .then(|| LOCAL_NETWORK_WS_GRANT.into()),
        );
    }
    if !admits_ip(pkg_grants) || !admits_ip(&session_grant) {
        return Err(None);
    }
    Ok(())
}

fn choose_ws_address(origin: &Origin, ips: &[IpAddr]) -> Result<IpAddr, SocketError> {
    let place = |host: &str| is_local_network(host, true).then(|| is_local_network(host, false));
    let named = place(&origin.host);
    let allowed =
        |ip: &&IpAddr| origin.scheme != "ws" || named.is_some() && named == place(&host_of(**ip));
    let link = |ip: &&IpAddr| matches!(ip, IpAddr::V6(v6) if v6.is_unicast_link_local());
    let ip = ips.iter().filter(allowed).min_by_key(link);
    ip.copied().ok_or_else(|| {
        SocketError::Transport(format!(
            "Use WSS for {} at {}. Plain WS needs a local name and a local address",
            origin.host, ips[0]
        ))
    })
}

fn needs_local_network(origin: &Origin, ip: IpAddr) -> bool {
    is_local_network(&host_of(ip), false)
        && (origin.scheme != "ws" || is_local_network(&origin.host, false))
}

fn parse_ws_origin(url: &str) -> Result<(Origin, String), SocketError> {
    let parsed_url =
        Url::parse(url).map_err(|e| SocketError::InvalidInput(format!("bad URL: {e}")))?;
    if !parsed_url.username().is_empty() || parsed_url.password().is_some() {
        return Err(SocketError::InvalidInput(
            "URL must not contain userinfo".into(),
        ));
    }
    let parsed = origin_of(url).map_err(|e| SocketError::InvalidInput(format!("bad URL: {e}")))?;
    if !matches!(parsed.scheme.as_str(), "ws" | "wss") {
        return Err(SocketError::InvalidInput(
            "WebSocket requires ws or wss URL".into(),
        ));
    }
    Ok((parsed, parsed_url.into()))
}

fn is_http_token(s: &str) -> bool {
    !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}

fn header_bytes(headers: &[(String, String)]) -> usize {
    headers.iter().fold(0usize, |n, (k, v)| {
        n.saturating_add(k.len()).saturating_add(v.len())
    })
}

fn host_of(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => format!("[{v6}]"),
    }
}

fn is_disallowed_metadata_ip(ip: IpAddr) -> bool {
    const CGNAT_METADATA: Ipv4Addr = Ipv4Addr::new(100, 100, 100, 200);
    let ip_host = match ip {
        IpAddr::V4(v4) => {
            if v4 == CGNAT_METADATA {
                return true;
            }
            v4.to_string()
        }
        IpAddr::V6(v6) => {
            if v6.to_ipv4_mapped() == Some(CGNAT_METADATA)
                || ipv4_compatible_v6(v6) == Some(CGNAT_METADATA)
            {
                return true;
            }
            if let Some(v4) = ipv4_compatible_v6(v6) {
                if is_cloud_metadata(&v4.to_string()) {
                    return true;
                }
            }
            format!("[{v6}]")
        }
    };
    is_cloud_metadata(&ip_host)
}

fn ipv4_compatible_v6(v6: Ipv6Addr) -> Option<Ipv4Addr> {
    let s = v6.segments();
    if s[0..6] == [0; 6] && (s[6] != 0 || s[7] > 1) {
        let o = v6.octets();
        Some(Ipv4Addr::new(o[12], o[13], o[14], o[15]))
    } else {
        None
    }
}

fn is_globally_routable_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_globally_routable_v4(v4),
        IpAddr::V6(v6) => is_globally_routable_v6(v6),
    }
}

fn is_globally_routable_v4(v4: Ipv4Addr) -> bool {
    let [a, b, c, _] = v4.octets();
    if a == 0 {
        return false;
    }
    if v4.is_private()
        || v4.is_loopback()
        || v4.is_link_local()
        || v4.is_multicast()
        || v4.is_broadcast()
        || v4.is_documentation()
        || v4.is_unspecified()
    {
        return false;
    }
    if a == 100 && (64..=127).contains(&b) {
        return false;
    }
    if a == 192 && b == 0 && c == 0 {
        return false;
    }
    if a == 192 && b == 88 && c == 99 {
        return false;
    }
    if a == 198 && matches!(b, 18 | 19) {
        return false;
    }
    if a >= 240 {
        return false;
    }
    true
}

fn is_globally_routable_v6(v6: Ipv6Addr) -> bool {
    if v6.is_unspecified() || v6.is_loopback() || v6.is_multicast() {
        return false;
    }
    if let Some(v4) = v6.to_ipv4_mapped() {
        return is_globally_routable_v4(v4);
    }
    if ipv4_compatible_v6(v6).is_some() {
        return false;
    }
    let s = v6.segments();
    if s[0] == 0x0064 && s[1] == 0xff9b {
        if s[2..6] == [0, 0, 0, 0] {
            let v4 = Ipv4Addr::new((s[6] >> 8) as u8, s[6] as u8, (s[7] >> 8) as u8, s[7] as u8);
            return is_globally_routable_v4(v4);
        }
        if s[2] == 1 {
            return false;
        }
    }
    if s[0] == 0x0100 && s[1] == 0 && s[2] == 0 && s[3] == 0 {
        return false;
    }
    if s[0] == 0x2001 && (s[1] == 0x0db8 || (s[1] == 0x0002 && s[2] == 0) || s[1] < 0x0020) {
        return false;
    }
    if s[0] == 0x2002 {
        return false;
    }
    if s[0] == 0x3fff && s[1] < 0x1000 {
        return false;
    }
    if (s[0] & 0xfe00) == 0xfc00 || (s[0] & 0xffc0) == 0xfe80 || (s[0] & 0xffc0) == 0xfec0 {
        return false;
    }
    (s[0] & 0xe000) == 0x2000
}
