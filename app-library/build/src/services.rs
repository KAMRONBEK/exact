//! Service usage detection and pre-build grant/setting checks for compiled app code
//! (`app.rs`, `app.c`, `app.cpp`, `app.zig`, `app.lsr`, `app.blood`, `app.swift`, `app.kt`, `app.aln`)
//! (`LLP 1279 step 5`, `P9`).

use crate::{
    capabilities, detect_all, keeps_secrets, opens_sockets, sends, sources, Host, Language,
};
use std::{fs, path::Path};

/// Which host services compiled app code uses, so apps without them link zero bytes (P9).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ServicesNeed {
    pub timers: bool,
    pub life: bool,
    pub secrets: bool,
    pub files: bool,
    pub background: bool,
    pub packages: bool,
    pub platform: bool,
    pub streams: bool,
    pub refresh: bool,
    pub sockets: bool,
    pub transfers: bool,
}

impl ServicesNeed {
    /// True when any Step 5a host service (`LibraryServices`) is needed.
    /// WebSockets (`sockets`) are gated independently so WebSocket-only apps do not link
    /// timers/secrets/files/background host code (P9).
    pub const fn any(self) -> bool {
        self.timers
            || self.life
            || self.secrets
            || self.files
            || self.background
            || self.packages
            || self.platform
            || self.streams
            || self.refresh
    }

    /// The services needed, as the Mac host's list of linked capabilities names them.
    pub fn names(self) -> impl Iterator<Item = &'static str> {
        [
            ("core.app_timers", self.timers),
            ("core.app_life", self.life),
            ("core.app_library_secrets", self.secrets),
            ("core.app_files", self.files),
            ("core.app_background", self.background),
            ("core.app_sockets", self.sockets),
            ("core.app_transfers", self.transfers),
            ("core.app_packages", self.packages),
            ("core.app_platform", self.platform),
            ("core.app_streams", self.streams),
            ("core.app_refresh", self.refresh),
        ]
        .into_iter()
        .filter_map(|(name, needed)| needed.then_some(name))
    }
}

pub(crate) fn strip_comments_and_strings_for(source: &str, nested_block_comments: bool) -> String {
    let bytes = source.as_bytes();
    let mut out = String::with_capacity(source.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'/' && i + 1 < bytes.len() {
            if bytes[i + 1] == b'/' {
                i += 2;
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            if bytes[i + 1] == b'*' {
                i += 2;
                let mut depth = 1usize;
                while i + 1 < bytes.len() && depth > 0 {
                    if nested_block_comments && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                        depth += 1;
                        i += 2;
                    } else if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                        depth -= 1;
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                out.push(' ');
                continue;
            }
        }
        // Rust raw strings: r"...", r#"..."#, br"...", br#"..."#, cr"...", cr#"..."#
        if bytes[i] == b'r'
            && i + 1 < bytes.len()
            && (bytes[i + 1] == b'"' || bytes[i + 1] == b'#')
            && (i == 0
                || !is_ident_byte(bytes[i - 1])
                || (matches!(bytes[i - 1], b'b' | b'c')
                    && (i == 1 || !is_ident_byte(bytes[i - 2]))))
        {
            let mut hashes = 0usize;
            let mut j = i + 1;
            while j < bytes.len() && bytes[j] == b'#' {
                hashes += 1;
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'"' {
                j += 1;
                while j < bytes.len() {
                    if bytes[j] == b'"'
                        && j + hashes < bytes.len()
                        && bytes[j + 1..=j + hashes].iter().all(|&b| b == b'#')
                    {
                        j += 1 + hashes;
                        break;
                    }
                    j += 1;
                }
                out.push(' ');
                i = j;
                continue;
            }
        }
        // Swift / Kotlin triple-quoted strings: """ ... """
        if bytes[i] == b'"' && i + 2 < bytes.len() && bytes[i + 1] == b'"' && bytes[i + 2] == b'"' {
            i += 3;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                } else if i + 2 < bytes.len()
                    && bytes[i] == b'"'
                    && bytes[i + 1] == b'"'
                    && bytes[i + 2] == b'"'
                {
                    i += 3;
                    break;
                } else {
                    i += 1;
                }
            }
            out.push(' ');
            continue;
        }
        if bytes[i] == b'"' {
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                } else if bytes[i] == b'"' {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
            out.push(' ');
            continue;
        }
        // Single-quoted character literals ('x', '\n', '\"') without mistaking Rust lifetimes ('a).
        if bytes[i] == b'\'' {
            if i + 2 < bytes.len() && bytes[i + 1] != b'\\' && bytes[i + 2] == b'\'' {
                out.push(' ');
                i += 3;
                continue;
            }
            if i + 3 < bytes.len() && bytes[i + 1] == b'\\' && bytes[i + 3] == b'\'' {
                out.push(' ');
                i += 4;
                continue;
            }
        }
        let ch = source[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Checks whether `needle` occurs in `haystack` with identifier boundaries at both ends where
/// `needle` starts or ends with an identifier character.
fn has_code_pattern(haystack: &str, needle: &str) -> bool {
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() || h.len() < n.len() {
        return false;
    }
    let check_start = is_ident_byte(n[0]);
    // A trailing `_` denotes an identifier prefix (such as `exact_secret_` or `EXACT_FILE_`).
    let check_end = is_ident_byte(n[n.len() - 1]) && n[n.len() - 1] != b'_';
    let mut start = 0;
    while let Some(rel) = haystack[start..].find(needle) {
        let pos = start + rel;
        let start_ok = !check_start || pos == 0 || !is_ident_byte(h[pos - 1]);
        let end = pos + n.len();
        let end_ok = !check_end || end == h.len() || !is_ident_byte(h[end]);
        if start_ok && end_ok {
            return true;
        }
        start = pos + 1;
    }
    false
}

fn has_any(haystack: &str, needles: &[&str]) -> bool {
    needles
        .iter()
        .any(|needle| has_code_pattern(haystack, needle))
}

pub(crate) fn collect_rust_sources(dir: &Path, root: &Path, out: &mut String) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if dir != root || name == "src" {
                if !matches!(name, "target" | ".exact" | "node_modules" | ".git") {
                    collect_rust_sources(&path, root, out);
                }
            }
            continue;
        }
        if path.extension().and_then(|s| s.to_str()) != Some("rs") {
            continue;
        }
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if dir == root && matches!(name, "app.rs" | "build.rs" | "store.rs") {
            continue;
        }
        if let Ok(text) = fs::read_to_string(&path) {
            out.push('\n');
            out.push_str(&strip_comments_and_strings_for(&text, true));
        }
    }
}

pub(crate) fn collect_c_sources(dir: &Path, root: &Path, out: &mut String) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if dir != root || name == "src" {
                if !matches!(name, "target" | ".exact" | "node_modules" | ".git") {
                    collect_c_sources(&path, root, out);
                }
            }
            continue;
        }
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
        if !matches!(ext, "c" | "h" | "cc" | "cpp" | "hpp") {
            continue;
        }
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if dir == root
            && matches!(
                name,
                "app.c" | "app.cpp" | "exact_types.h" | "exact_types.hpp"
            )
        {
            continue;
        }
        if let Ok(text) = fs::read_to_string(&path) {
            out.push('\n');
            out.push_str(&strip_comments_and_strings_for(&text, false));
        }
    }
}

pub(crate) fn strip_alien_comments_and_strings(source: &str) -> String {
    let bytes = source.as_bytes();
    let mut out = String::with_capacity(source.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b';' {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if bytes[i] == b'"' {
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                } else if bytes[i] == b'"' {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
            out.push(' ');
            continue;
        }
        let ch = source[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub(crate) fn collect_alien_sources(app: &Path, out: &mut String) {
    let Ok(entries) = fs::read_dir(app) else {
        return;
    };
    let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if !path.is_file() || path.extension().and_then(|s| s.to_str()) != Some("aln") {
            continue;
        }
        if path.file_name().and_then(|s| s.to_str()) == Some("app.aln") {
            continue;
        }
        if let Ok(text) = fs::read_to_string(&path) {
            out.push('\n');
            out.push_str(&strip_alien_comments_and_strings(&text));
        }
    }
}

pub(crate) fn collect_sibling_sources(app: &Path, ext: &str, skip_name: &str, out: &mut String) {
    let Ok(entries) = fs::read_dir(app) else {
        return;
    };
    let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if !path.is_file() || path.extension().and_then(|s| s.to_str()) != Some(ext) {
            continue;
        }
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if name == skip_name {
            continue;
        }
        if let Ok(text) = fs::read_to_string(&path) {
            out.push('\n');
            out.push_str(&strip_comments_and_strings_for(&text, true));
        }
    }
}

pub(crate) fn collect_manifest_extra_sources(app: &Path, section: &str, out: &mut String) {
    let Ok(raw) = fs::read_to_string(app.join("app.json")) else {
        return;
    };
    let Ok(manifest) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return;
    };
    let Some(sources) = manifest
        .get("code")
        .and_then(|c| c.get(section))
        .and_then(|s| s.get("sources"))
        .and_then(|v| v.as_array())
    else {
        return;
    };
    for entry in sources {
        if let Some(rel) = entry.as_str() {
            let path = app.join(rel);
            if path.is_file() {
                if let Ok(text) = fs::read_to_string(&path) {
                    out.push('\n');
                    out.push_str(&strip_comments_and_strings_for(&text, true));
                }
            }
        }
    }
}

fn compiled_code_text(app: &Path) -> Option<String> {
    let entries = detect_all(app).ok()?;
    if entries.is_empty() {
        return None;
    }
    let mut code = String::new();
    let mut has_rust = false;
    let mut has_c = false;
    let mut has_alien = false;
    let mut has_swift = false;
    let mut has_kotlin = false;
    for (lang, entry) in entries {
        let nested_block = !matches!(lang, Language::C | Language::Cpp);
        if let Ok(raw) = fs::read_to_string(&entry) {
            code.push('\n');
            if lang == Language::Alien {
                code.push_str(&strip_alien_comments_and_strings(&raw));
            } else {
                code.push_str(&strip_comments_and_strings_for(&raw, nested_block));
            }
        }
        match lang {
            Language::Rust => has_rust = true,
            Language::C | Language::Cpp => has_c = true,
            Language::Alien => has_alien = true,
            Language::Swift => has_swift = true,
            Language::Kotlin => has_kotlin = true,
            _ => {}
        }
    }
    if has_rust {
        collect_rust_sources(app, app, &mut code);
    }
    if has_c {
        collect_c_sources(app, app, &mut code);
    }
    if has_alien {
        collect_alien_sources(app, &mut code);
    }
    if has_swift {
        collect_sibling_sources(app, "swift", "app.swift", &mut code);
        collect_manifest_extra_sources(app, "swift", &mut code);
    }
    if has_kotlin {
        collect_sibling_sources(app, "kt", "app.kt", &mut code);
        collect_manifest_extra_sources(app, "kotlin", &mut code);
    }
    Some(code)
}

fn uses_http_code(code: &str) -> bool {
    has_any(
        code,
        &[
            "exact_app::http",
            "http::get(",
            "http::post(",
            "http::put(",
            "http::patch(",
            "http::delete(",
            "http::request(",
            "http::send(",
            "http::background_download(",
            "http::background_upload(",
            "http::background_transfers(",
            "http::background_transfer(",
            "http::cancel_background_transfer(",
            "http::forget_background_transfer(",
            "http::transfer_events(",
            "background_download(",
            "background_upload(",
            "background_transfers(",
            "background_transfer(",
            "cancel_background_transfer(",
            "forget_background_transfer(",
            "transfer_events(",
            "exact_http_get(",
            "exact_http_post(",
            "exact_http_put(",
            "exact_http_patch(",
            "exact_http_delete(",
            "exact_http_request(",
            "exact_http_send(",
            "exact_http_send_with_drop(",
            "exact_http_spawn(",
            "exact_transfer_forget(",
            "exact::http::",
            "EXACT_SEND",
            "EXACT_HTTP_OPEN",
            "EXACT_TRANSFER",
            "Http.Request(",
            "Http.get(",
            "Http.post(",
            "Http.put(",
            "Http.patch(",
            "Http.delete(",
            "Http.request(",
            "Http.send(",
            "Http.backgroundDownload(",
            "Http.backgroundUpload(",
            "Http.backgroundTransfers(",
            "Http.backgroundTransfer(",
            "Http.cancelBackgroundTransfer(",
            "Http.forgetBackgroundTransfer(",
            "Http.transferEvents(",
            "HTTP.Request(",
            "HTTP.get(",
            "HTTP.post(",
            "HTTP.put(",
            "HTTP.patch(",
            "HTTP.delete(",
            "HTTP.request(",
            "HTTP.send(",
            "HTTP.backgroundDownload(",
            "HTTP.backgroundUpload(",
            "HTTP.backgroundTransfers(",
            "HTTP.backgroundTransfer(",
            "HTTP.cancelBackgroundTransfer(",
            "HTTP.forgetBackgroundTransfer(",
            "HTTP.transferEvents(",
            "WORK_HTTP_OPEN",
            "WORK_TRANSFER",
            "Abi.SEND",
            "(http-get",
            "(http-post",
            "(http-put",
            "(http-patch",
            "(http-delete",
            "(http-request",
            "(http-send",
            "(http-open",
            "(http-save-file",
            "(transfer-",
        ],
    )
}

fn uses_sockets_code(code: &str) -> bool {
    has_any(
        code,
        &[
            "exact_app::socket",
            "socket::connect(",
            "Socket.connect(",
            "Socket.open(",
            "EXACT_WS_CONNECT",
            "EXACT_WS_SEND",
            "EXACT_WS_READ",
            "EXACT_WS_CLOSE",
            "WORK_WS_CONNECT",
            "WORK_WS_SEND",
            "WS_CONNECT",
            "(ws-connect",
            "(ws-send",
            "(ws-recv",
            "(ws-close",
        ],
    )
}

fn uses_background_transfer_code(code: &str) -> bool {
    has_any(
        code,
        &[
            "http::background_download(",
            "http::background_upload(",
            "http::background_transfers(",
            "http::background_transfer(",
            "http::cancel_background_transfer(",
            "http::forget_background_transfer(",
            "http::transfer_events(",
            "background_download(",
            "background_upload(",
            "background_transfers(",
            "background_transfer(",
            "cancel_background_transfer(",
            "forget_background_transfer(",
            "transfer_events(",
            "HTTP.backgroundDownload(",
            "HTTP.backgroundUpload(",
            "HTTP.backgroundTransfers(",
            "HTTP.backgroundTransfer(",
            "HTTP.cancelBackgroundTransfer(",
            "HTTP.forgetBackgroundTransfer(",
            "HTTP.transferEvents(",
            "Http.backgroundDownload(",
            "Http.backgroundUpload(",
            "Http.backgroundTransfers(",
            "Http.backgroundTransfer(",
            "Http.cancelBackgroundTransfer(",
            "Http.forgetBackgroundTransfer(",
            "Http.transferEvents(",
            "exact_transfer_forget(",
            "EXACT_TRANSFER",
            "EXACT_TRANSFER_START_DOWNLOAD",
            "EXACT_TRANSFER_START_UPLOAD",
            "EXACT_TRANSFER_FORGET",
            "WORK_TRANSFER",
            "(transfer-download",
            "(transfer-upload",
            "(transfer-list",
            "(transfer-cancel",
            "(transfer-status",
            "(transfer-forget",
            "(transfer-wait",
            "(transfer-subscribe",
            "(transfer-sub-next",
            "(transfer-unsubscribe",
            "(transfer-call",
        ],
    )
}

fn uses_tcp_udp_code(code: &str) -> bool {
    has_any(
        code,
        &[
            "std::net::TcpListener",
            "std::net::TcpStream",
            "std::net::UdpSocket",
            "TcpListener::",
            "TcpStream::",
            "UdpSocket::",
            "AF_INET",
            "AF_INET6",
            "SOCK_STREAM",
            "SOCK_DGRAM",
            "ServerSocket",
            "DatagramSocket",
            "java.net.Socket",
            "SocketChannel",
            "DatagramChannel",
            "NWListener",
            "NWConnection",
        ],
    )
}

fn has_ws_local_network_grant(manifest: &serde_json::Value) -> bool {
    manifest["grants"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|line| {
            line.as_str().is_some_and(|s| {
                let mut parts = s.split_whitespace();
                parts.next() == Some("net.websocket") && parts.next() == Some("local-network")
            })
        })
}

fn uses_timers_code(code: &str) -> bool {
    has_any(
        code,
        &[
            "exact_app::sleep",
            "exact_app::interval",
            "exact_app::timeout",
            "exact_app::now",
            "exact_app::now_ms",
            "exact_app::mono_ns",
            "exact_app::Instant",
            "exact_app::random_bytes",
            "exact_app::random_array",
            "sleep(",
            "sleepMs(",
            "interval(",
            "intervalMs(",
            "timeout(",
            "withTimeout(",
            "withTimeoutMs(",
            "Time.",
            "ExactInstant",
            "now_ms(",
            "nowMs(",
            "nowDuration(",
            "mono_ns(",
            "monoNs(",
            "random_bytes(",
            "random_array(",
            "randomBytes(",
            "EXACT_TIMER_SET",
            "EXACT_TIMER_CLEAR",
            "exact_timer_",
            "exact_clock(",
            "TIMER_SET",
            "TIMER_CLEAR",
            "(sleep ",
            "(clock-now",
        ],
    )
}

fn uses_life_code(code: &str) -> bool {
    has_any(
        code,
        &[
            "exact_app::life",
            "life::",
            "life()",
            "lifeState(",
            "nextLifeEvent(",
            "beginBackgroundTask(",
            "endBackgroundTask(",
            "Life.",
            "EXACT_LIFE",
            "EXACT_LIFE_",
            "exact_life_",
            "LIFE_BEGIN_TASK",
            "LIFE_END_TASK",
            "(life-state",
            "(life-next",
            "(life-subscribe",
            "(life-sub-next",
            "(life-unsubscribe",
            "(life-begin-task",
            "(life-end-task",
        ],
    )
}

fn uses_secrets_code(code: &str) -> bool {
    has_any(
        code,
        &[
            "exact_app::secrets",
            "secrets::",
            "Secrets.",
            "EXACT_SECRET",
            "EXACT_SECRET_",
            "exact_secret_",
            "SECRET_READ",
            "SECRET_WRITE",
            "SECRET_DELETE",
            "SECRET_KEY_",
            "(secret-read",
            "(secret-write",
            "(secret-delete",
            "(secret-call",
        ],
    )
}

fn uses_files_code(code: &str) -> bool {
    has_any(
        code,
        &[
            "exact_app::files",
            "files::",
            "exact_app::blocking",
            "blocking(",
            "Files.",
            "EXACT_FILE",
            "EXACT_FILE_",
            "exact_file_",
            "FILE_DIRS",
            "FILE_ASSET",
            "FILE_PRIVATE",
            "FILE_PICK",
            "FILE_WATCH",
            "(file-dirs",
            "(file-asset",
            "(file-private-",
            "(file-watch-",
            "(file-call",
        ],
    )
}

fn uses_background_api(code: &str) -> bool {
    has_any(
        code,
        &[
            "exact_app::background",
            "background::",
            "Background.",
            "EXACT_BG",
            "EXACT_BG_",
            "exact_bg_",
            "BG_REGISTER",
            "BG_REQUEST",
            "BG_UNREGISTER",
            "BG_AVAILABILITY",
            "(bg-availability",
            "(bg-register",
            "(bg-request",
            "(bg-unregister",
            "(bg-call",
        ],
    )
}

fn uses_packages_code(code: &str) -> bool {
    has_any(
        code,
        &[
            "exact_packages::",
            "exact_app::packages",
            "packages::call(",
            "packages::subscribe(",
            "exact_pkg_",
            "exact_package_call(",
            "exact_package_subscribe(",
            "EXACT_PACKAGE_CALL",
            "EXACT_PACKAGE_SUBSCRIBE",
            "import ExactPackages",
            "ExactPackages.",
            "Packages.call(",
            "Packages.subscribe(",
            "exact.packages.",
            "WORK_PACKAGE_CALL",
            "WORK_PACKAGE_SUBSCRIBE",
            "(import exact_packages",
            "(pkg-",
        ],
    )
}

fn uses_platform_code(code: &str) -> bool {
    has_any(
        code,
        &[
            "exact_app::platform",
            "platform::main_thread(",
            "exact_platform_main_thread(",
            "EXACT_PLATFORM_MAIN",
            "Platform.mainThread",
            "WORK_PLATFORM_MAIN",
            "(platform-main",
            "(def exact-main",
        ],
    )
}

fn uses_streams_code(code: &str) -> bool {
    has_any(
        code,
        &[
            "Stream<",
            "EveryStream<",
            "exact_app::stream",
            "exact_stream_open(",
            "exact_stream_emit",
            "EXACT_STREAM_OPEN",
            "EXACT_STREAM_EMIT",
            "(stream-open-",
            "(stream-send",
            "(stream-end",
            "(stream-keep-open",
            "-stream-send",
        ],
    )
}

fn uses_refresh_code(code: &str) -> bool {
    has_any(
        code,
        &[
            "exact_app::refresh",
            "exact_app::refresh_all",
            "exact_app::refresh_many",
            "exact_app::refresher",
            "exact_app::Refresher",
            "refresh(",
            "refresh_all(",
            "refresh_many(",
            "refreshAll(",
            "refreshMany(",
            "refresher(",
            "Refresher",
            "exact_refresh(",
            "exact_refresh_all(",
            "exact_refresh_many(",
            "EXACT_REFRESH",
            "WORK_REFRESH",
            "(refresh ",
            "(refresh-many",
            "(refresh-all",
        ],
    )
}

fn schedules_background_tasks(code: &str) -> bool {
    has_any(
        code,
        &[
            "background::register(",
            "background::request(",
            "Background.register(",
            "Background.request(",
            "EXACT_BG_REGISTER",
            "EXACT_BG_REQUEST",
            "exact_bg_send(",
            "BG_REGISTER",
            "BG_REQUEST",
            "(bg-register",
            "(bg-request",
        ],
    )
}

fn exports_manifest_background_handler(app: &Path, manifest: &serde_json::Value) -> bool {
    let Some(rows) = manifest["background_tasks"].as_array() else {
        return false;
    };
    if rows.is_empty() {
        return false;
    }
    let Ok(exported) = sources(app) else {
        return false;
    };
    rows.iter().any(|row| {
        row["handler"]
            .as_str()
            .is_some_and(|handler| exported.iter().any(|name| name == handler))
    })
}

fn uses_biometric_unlock(code: &str) -> bool {
    has_any(
        code,
        &[
            "UnlockPolicy::UserPresence",
            "UnlockPolicy::BiometryAny",
            "UnlockPolicy::BiometryCurrentSet",
            "UnlockPolicy.userPresence",
            "UnlockPolicy.biometryAny",
            "UnlockPolicy.biometryCurrentSet",
            ".userPresence",
            ".biometryAny",
            ".biometryCurrentSet",
            "UnlockPolicy.USER_PRESENCE",
            "UnlockPolicy.BIOMETRY_ANY",
            "UnlockPolicy.BIOMETRY_CURRENT_SET",
            "EXACT_SECRET_UNLOCK_USER_PRESENCE",
            "EXACT_SECRET_UNLOCK_BIOMETRY_ANY",
            "EXACT_SECRET_UNLOCK_BIOMETRY_CURRENT_SET",
        ],
    )
}

fn uses_keychain_access_group(code: &str) -> bool {
    has_any(
        code,
        &[
            ".access_group(",
            "accessGroup:",
            "accessGroup =",
            "EXACT_SECRET_ACCESS_GROUP",
        ],
    )
}

fn uses_shared_app_group_dir(code: &str) -> bool {
    has_any(code, &["files::dirs(", "Files.dirs(", "EXACT_FILE_DIRS"]) && code.contains(".shared")
}

fn has_background_grant(manifest: &serde_json::Value) -> bool {
    manifest["grants"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|line| {
            line.as_str().and_then(|s| s.split_whitespace().next()) == Some("background.sync")
        })
}

fn has_non_empty_array(manifest: &serde_json::Value, pointer: &str) -> bool {
    manifest
        .pointer(pointer)
        .and_then(|v| v.as_array())
        .is_some_and(|arr| !arr.is_empty())
}

fn has_non_empty_string(manifest: &serde_json::Value, pointer: &str) -> bool {
    manifest
        .pointer(pointer)
        .and_then(|v| v.as_str())
        .is_some_and(|s| !s.trim().is_empty())
}

/// Detects Step 5a host services needed by compiled app code in `app` with `manifest`.
/// Returns all `false` when no compiled app code exists or when it uses no host services (P9).
pub fn services_need(app: &Path, manifest: &serde_json::Value) -> ServicesNeed {
    let Some(code) = compiled_code_text(app) else {
        return ServicesNeed::default();
    };
    let background =
        uses_background_api(&code) || exports_manifest_background_handler(app, manifest);
    ServicesNeed {
        timers: uses_timers_code(&code),
        life: uses_life_code(&code),
        secrets: uses_secrets_code(&code),
        files: uses_files_code(&code),
        background,
        packages: uses_packages_code(&code),
        platform: uses_platform_code(&code),
        streams: uses_streams_code(&code),
        refresh: uses_refresh_code(&code),
        sockets: uses_sockets_code(&code),
        transfers: uses_background_transfer_code(&code),
    }
}

/// Checks that `app.json` declares every grant and host setting required by the services used in
/// compiled app code, naming the missing grant or setting before any build starts.
pub fn check_service_grants(
    app: &Path,
    manifest: &serde_json::Value,
    host: Option<Host>,
) -> Result<(), String> {
    let Some(code) = compiled_code_text(app) else {
        return Ok(());
    };

    if uses_http_code(&code) && !sends(manifest) {
        return Err(
            "Compiled app code uses HTTP requests, which require a `net.fetch` grant in app.json (for example, `\"grants\": [\"net.fetch https://api.example.com\"]`)."
                .into(),
        );
    }

    if host == Some(Host::Web) && uses_background_transfer_code(&code) {
        return Err(capabilities::host_refusal("web_background_transfer").into());
    }

    if host == Some(Host::Web) && uses_tcp_udp_code(&code) {
        return Err(capabilities::host_refusal("web_tcp_udp").into());
    }

    if uses_sockets_code(&code) {
        if !opens_sockets(manifest) {
            return Err(
                "Compiled app code uses WebSockets, which require a `net.websocket` grant in app.json (for example, `\"grants\": [\"net.websocket wss://api.example.com\"]`)."
                    .into(),
            );
        }
        if host == Some(Host::Web) && has_ws_local_network_grant(manifest) {
            return Err(capabilities::host_refusal("web_ws_local_network").into());
        }
    }

    let uses_secrets = uses_secrets_code(&code);
    if uses_secrets {
        if host == Some(Host::Web) {
            return Err(capabilities::host_refusal("web_secrets").into());
        }
        if !keeps_secrets(manifest) {
            return Err(
                "Compiled app code uses secrets or hardware keys, which require a `secret.keep` grant in app.json (for example, `\"grants\": [\"secret.keep api.token\"]`)."
                    .into(),
            );
        }
        if host == Some(Host::Ios)
            && uses_biometric_unlock(&code)
            && !has_non_empty_string(manifest, "/apple/permissions/NSFaceIDUsageDescription")
        {
            return Err(
                "Compiled app code uses biometric secret unlock on iOS, which requires `apple.permissions.NSFaceIDUsageDescription` in app.json."
                    .into(),
            );
        }
        if host == Some(Host::Ios)
            && uses_keychain_access_group(&code)
            && !has_non_empty_array(manifest, "/host/ios/keychainGroups")
        {
            return Err(
                "Compiled app code uses a shared Keychain access group on iOS, which requires `host.ios.keychainGroups` in app.json."
                    .into(),
            );
        }
    }

    if uses_shared_app_group_dir(&code) {
        if host == Some(Host::Ios) && !has_non_empty_array(manifest, "/host/ios/appGroups") {
            return Err(
                "Compiled app code reads `dirs.shared` on iOS, which requires `host.ios.appGroups` in app.json."
                    .into(),
            );
        }
        if host == Some(Host::Macos) && !has_non_empty_array(manifest, "/host/macos/appGroups") {
            return Err(
                "Compiled app code reads `dirs.shared` on macOS, which requires `host.macos.appGroups` in app.json."
                    .into(),
            );
        }
    }

    let uses_bg = uses_background_api(&code);
    if uses_bg {
        if host == Some(Host::Web) {
            return Err(capabilities::host_refusal("web_background").into());
        }
        if !has_background_grant(manifest) {
            return Err(
                "Compiled app code uses background work, which requires the `\"background.sync\"` grant in app.json."
                    .into(),
            );
        }
        if matches!(host, Some(Host::Ios | Host::Android))
            && schedules_background_tasks(&code)
            && !has_non_empty_array(manifest, "/background_tasks")
        {
            return Err(
                "Compiled app code schedules background work, which requires a `background_tasks` entry in app.json declaring each task id, kind, and handler."
                    .into(),
            );
        }
    }

    if uses_platform_code(&code) && host == Some(Host::Web) {
        return Err(capabilities::host_refusal("web_platform").into());
    }

    Ok(())
}

#[cfg(test)]
#[path = "services_tests.rs"]
mod tests;
