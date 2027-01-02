//! Service usage detection and pre-build grant/setting checks for compiled app code
//! (`app.rs`, `app.c`, `app.cpp`, `app.zig`, `app.lsr`, `app.blood`, `app.swift`, `app.kt`)
//! (`LLP 1279 step 5`, `P9`).

use crate::{
    code_text::{compiled_code, is_ident_byte, CodeText},
    keeps_secrets, opens_sockets, sends, sources, Host, Language,
};
use std::{collections::BTreeSet, path::Path, sync::LazyLock};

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

    /// The `--cfg` of each service, which turns on its part of a phone's or Mac's core.
    fn switches(self) -> [(&'static str, bool); 10] {
        [
            ("exact_app_timers", self.timers),
            ("exact_app_life", self.life),
            ("exact_app_library_secrets", self.secrets),
            ("exact_app_files", self.files),
            ("exact_app_background", self.background),
            ("exact_app_packages", self.packages),
            ("exact_app_platform", self.platform),
            ("exact_app_streams", self.streams),
            ("exact_app_refresh", self.refresh),
            ("exact_app_sockets", self.sockets),
        ]
    }

    pub fn cfgs(self) -> impl Iterator<Item = &'static str> {
        self.switches()
            .into_iter()
            .filter_map(|(name, needed)| needed.then_some(name))
    }

    /// Ends the name of the folder of a core with these services. It is a number, because a
    /// folder's name is at most 255 bytes long and has many other parts.
    pub fn folder_suffix(self) -> String {
        let bits = self
            .switches()
            .iter()
            .rev()
            .fold(0, |bits, (_, needed)| bits * 2 + u32::from(*needed));
        if bits == 0 {
            String::new()
        } else {
            format!("-services{bits:x}")
        }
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

/// How an app names one part of the kit in each language.
struct Names {
    /// In Rust, C, Swift and Kotlin, and through the C interface in the others.
    any: &'static [&'static str],
    /// After `exact::` in C++.
    cpp: &'static [&'static str],
    /// After `exact.` in Zig.
    zig: &'static [&'static str],
    /// How the kit's functions begin in Laser S and Blood, which have no modules in a module.
    flat: &'static [&'static str],
}

impl Names {
    fn in_code(&self, code: &[CodeText]) -> bool {
        code.iter().any(|code| self.in_text(code))
    }

    fn in_text(&self, code: &CodeText) -> bool {
        let text = &code.text;
        let after = |root: &str, names: &[&str]| {
            names
                .iter()
                .any(|name| has_code_pattern(text, &format!("{root}{name}")))
        };
        match code.language {
            Language::Laser => calls_kit(text, "", self.flat),
            Language::Blood => calls_kit(text, "exact.", self.flat),
            Language::Zig => after("", self.any) || after("exact.", self.zig),
            Language::C | Language::Cpp => {
                after("", self.any)
                    || after("exact::", self.cpp)
                    || (text.contains("using namespace exact;") && after("", self.cpp))
            }
            _ => after("", self.any),
        }
    }
}

/// Every function of the Laser S and Blood kits. Their names have no module in front, so only a
/// name that the kit has counts as a use of it.
static FLAT_NAMES: LazyLock<BTreeSet<&'static str>> = LazyLock::new(|| {
    [
        include_str!("../../laser/exact_app.lsr"),
        include_str!("../../blood/exact_app.blood"),
        include_str!("../../blood/exact_net.blood"),
    ]
    .into_iter()
    .flat_map(str::lines)
    .filter_map(|line| {
        line.strip_prefix("pub ")
            .unwrap_or(line)
            .strip_prefix("fn ")
    })
    .filter_map(|rest| rest.split('(').next())
    .collect()
});

fn calls_kit(text: &str, root: &str, starts: &[&str]) -> bool {
    FLAT_NAMES
        .iter()
        .filter(|name| starts.iter().any(|start| name.starts_with(start)))
        .any(|name| has_code_pattern(text, &format!("{root}{name}")))
}

fn uses_http_code(code: &[CodeText]) -> bool {
    Names {
        any: &[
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
            "exact_http_open(",
            "exact_http_read(",
            "exact_http_body_chunk(",
            "exact_http_cancel(",
            "exact_transfer_",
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
        cpp: &["http", "transfers"],
        zig: &["http", "transfers"],
        flat: &["http_", "transfer_"],
    }
    .in_code(code)
}

fn uses_sockets_code(code: &[CodeText]) -> bool {
    Names {
        any: &[
            "exact_app::socket",
            "socket::connect(",
            "exact_ws_",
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
        cpp: &["socket"],
        zig: &["ws"],
        flat: &["ws_"],
    }
    .in_code(code)
}

fn uses_background_transfer_code(code: &[CodeText]) -> bool {
    Names {
        any: &[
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
            "exact_transfer_",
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
        cpp: &["transfers", "http::background_", "http::transfer_events"],
        zig: &["transfers"],
        flat: &["transfer_"],
    }
    .in_code(code)
}

fn uses_timers_code(code: &[CodeText]) -> bool {
    Names {
        any: &[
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
        cpp: &[
            "sleep",
            "sleep_ms",
            "timeout",
            "timeout_ms",
            "now_ms",
            "mono_ns",
            "Instant",
            "random_bytes",
        ],
        zig: &["timers", "nowMs", "monoNs", "randomBytes"],
        flat: &["timer_", "clock_", "random_"],
    }
    .in_code(code)
}

fn uses_life_code(code: &[CodeText]) -> bool {
    Names {
        any: &[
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
        cpp: &["life"],
        zig: &["life"],
        flat: &["life_"],
    }
    .in_code(code)
}

fn uses_secrets_code(code: &[CodeText]) -> bool {
    Names {
        any: &[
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
        cpp: &["secrets"],
        zig: &["secrets"],
        flat: &["secret_"],
    }
    .in_code(code)
}

/// Only turns can cross a browser worker boundary. Direct calls are synchronous.
pub fn uses_blocking(folder: &Path, language: Language) -> bool {
    let code = crate::code_text::library_code(
        &folder.join(language.file_name()),
        language,
        "wasm32-unknown-unknown",
    );
    Names {
        any: &["blocking", "exact_blocking", "exact_app_blocking"],
        cpp: &["blocking"],
        zig: &["blocking"],
        flat: &["blocking"],
    }
    .in_code(&code)
}

fn uses_files_code(code: &[CodeText]) -> bool {
    Names {
        any: &[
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
        cpp: &["files"],
        zig: &["files"],
        flat: &["file_"],
    }
    .in_code(code)
}

fn uses_background_api(code: &[CodeText]) -> bool {
    Names {
        any: &[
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
        cpp: &["background"],
        zig: &["background"],
        flat: &["bg_"],
    }
    .in_code(code)
}

fn uses_packages_code(code: &[CodeText]) -> bool {
    Names {
        any: &[
            "exact_packages::",
            "exact_packages.",
            "exact.packages.",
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
            "WORK_PACKAGE_CALL",
            "WORK_PACKAGE_SUBSCRIBE",
            "(import exact_packages",
            "(pkg-",
        ],
        cpp: &["packages"],
        zig: &["packages"],
        flat: &["pkg_"],
    }
    .in_code(code)
}

fn uses_platform_code(code: &[CodeText]) -> bool {
    Names {
        any: &[
            "exact_app::platform",
            "platform::main_thread(",
            "exact_platform_main_thread(",
            "EXACT_PLATFORM_MAIN",
            "Platform.mainThread",
            "WORK_PLATFORM_MAIN",
            "(platform-main",
            "(def exact-main",
        ],
        cpp: &["platform"],
        zig: &["platform"],
        flat: &["platform_"],
    }
    .in_code(code)
}

fn uses_streams_code(code: &[CodeText]) -> bool {
    Names {
        any: &[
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
        cpp: &["Stream", "EveryStream"],
        zig: &["stream"],
        flat: &["stream_"],
    }
    .in_code(code)
}

fn uses_refresh_code(code: &[CodeText]) -> bool {
    Names {
        any: &[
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
            "exact_on_wake(",
            "exact_refresher_",
            "exact_refresh(",
            "exact_refresh_all(",
            "exact_refresh_many(",
            "EXACT_REFRESH",
            "WORK_REFRESH",
            "(refresh ",
            "(refresh-many",
            "(refresh-all",
        ],
        cpp: &[
            "refresh",
            "refresh_all",
            "refresh_many",
            "refresher",
            "Refresher",
            "on_wake",
        ],
        zig: &[
            "refresh",
            "refreshMany",
            "refreshAll",
            "Refresher",
            "onWake",
        ],
        flat: &["refresh", "on_wake_"],
    }
    .in_code(code)
}

fn schedules_background_tasks(code: &[CodeText]) -> bool {
    Names {
        any: &[
            "background::register(",
            "background::request(",
            "Background.register(",
            "Background.request(",
            "EXACT_BG_REGISTER",
            "EXACT_BG_REQUEST",
            "exact_bg_send(",
            "exact_bg_register(",
            "BG_REGISTER",
            "BG_REQUEST",
            "(bg-register",
            "(bg-request",
        ],
        cpp: &["background::register_task", "background::request"],
        zig: &["background.register", "background.request"],
        flat: &["bg_register", "bg_request"],
    }
    .in_code(code)
}

fn exports_manifest_background_handler(
    app: &Path,
    manifest: &serde_json::Value,
    host: Host,
) -> bool {
    let Some(rows) = manifest["background_tasks"].as_array() else {
        return false;
    };
    if rows.is_empty() {
        return false;
    }
    let Ok(exported) = sources(app, host) else {
        return false;
    };
    rows.iter().any(|row| {
        row["handler"]
            .as_str()
            .is_some_and(|handler| exported.iter().any(|name| name == handler))
    })
}

fn uses_biometric_unlock(code: &[CodeText]) -> bool {
    Names {
        any: &[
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
        cpp: &[],
        zig: &[],
        flat: &[],
    }
    .in_code(code)
}

fn uses_keychain_access_group(code: &[CodeText]) -> bool {
    Names {
        any: &[
            ".access_group(",
            "accessGroup:",
            "accessGroup =",
            "EXACT_SECRET_ACCESS_GROUP",
        ],
        cpp: &[],
        zig: &[],
        flat: &[],
    }
    .in_code(code)
}

const DIRS: [&str; 4] = [
    "files::dirs(",
    "Files.dirs(",
    "EXACT_FILE_DIRS",
    "files.dirs(",
];

fn uses_shared_app_group_dir(code: &[CodeText]) -> bool {
    code.iter().any(|code| {
        code.text.contains("EXACT_FILE_DIRS_SHARED")
            || (code.text.match_indices(".shared"))
                .any(|(at, field)| reads_shared_dir(&code.text, at, at + field.len()))
    })
}

/// Whether the field `shared` between `at` and `end` is one of the answer of `dirs()`, and not of
/// a value of the app's own: it follows the call, a name that the call is assigned to, or `dirs`.
fn reads_shared_dir(text: &str, at: usize, end: usize) -> bool {
    if text[end..].starts_with(|c: char| c == '_' || c.is_alphanumeric()) {
        return false;
    }
    let calls = |text: &str| DIRS.iter().any(|call| has_code_pattern(text, call));
    let before = text[..at].trim_end();
    if before
        .rsplit([';', '{', '}', '='])
        .next()
        .is_some_and(calls)
    {
        return true;
    }
    let name = before
        .trim_end_matches(['?', '!'])
        .rsplit(|c: char| c != '_' && !c.is_alphanumeric())
        .next()
        .unwrap_or("");
    let assigned = |part: &str| {
        let sides: Vec<_> = part.split('=').collect();
        let names = |side: &str| has_code_pattern(side.lines().last().unwrap_or(""), name);
        (sides.windows(2)).any(|pair| names(pair[0]) && calls(pair[1]))
    };
    name.to_ascii_lowercase().ends_with("dirs") || text.split([';', '{', '}']).any(assigned)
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
pub fn services_need(app: &Path, manifest: &serde_json::Value, host: Host) -> ServicesNeed {
    let code = compiled_code(app, host, Some(manifest));
    service_flags(app, manifest, host, &code, uses_streams_code(&code))
}

/// Only methods in the host dispatch plan open typed streams. Callback libraries
/// open streams explicitly, so their own service calls still select the adapter.
pub fn services_for_plan(
    app: &Path,
    manifest: &serde_json::Value,
    plan: &exact_plan::Plan,
    target: &str,
) -> Result<ServicesNeed, String> {
    let host = Host::from_triple(target);
    let code = compiled_code(app, host, Some(manifest));
    let (typed, fallback) = delivery(app, plan, target, &code)?;
    let streams = typed.is_some()
        || fallback
        || code.iter().any(|file| {
            matches!(
                file.language,
                Language::C | Language::Zig | Language::Laser | Language::Blood
            ) && uses_streams_code(std::slice::from_ref(file))
        });
    Ok(service_flags(app, manifest, host, &code, streams))
}

/// Name the first typed stream the target dispatches. A callback source can
/// choose to open a stream at run time, so its signature cannot answer this.
pub fn active_stream<'a>(
    app: &Path,
    plan: &'a exact_plan::Plan,
    target: &str,
) -> Result<Option<&'a str>, String> {
    Ok(delivery(
        app,
        plan,
        target,
        &compiled_code(app, Host::from_triple(target), None),
    )?
    .0)
}

// Only a named sender justifies refusing an account collection. When lookup
// fails, keep frame delivery for any stream operation in the library.
fn delivery<'a>(
    app: &Path,
    plan: &'a exact_plan::Plan,
    target: &str,
    code: &[CodeText],
) -> Result<(Option<&'a str>, bool), String> {
    let mut fallback = false;
    for (lang, path) in crate::detect_for_target(app, target)? {
        let Some(decl) = crate::streams::typed_exports(&path, lang, target)? else {
            continue;
        };
        for row in plan.app_sources() {
            let name = plan.str(row.name);
            if !decl.sources.iter().any(|s| s == name) {
                continue;
            }
            match decl.stream_sources.get(name) {
                Some(Some(_)) => return Ok((Some(name), true)),
                Some(None) => continue,
                None => {}
            }
            let local = name.rsplit('.').next().unwrap();
            let method = match lang {
                Language::Cpp => crate::codegen_cpp::cpp_ident(local),
                Language::Rust => crate::rust_naming::field_name(local),
                _ => local.to_owned(),
            };
            for file in code
                .iter()
                .filter(|f| f.language == lang && Some(f.folder.as_path()) == path.parent())
            {
                fallback |= uses_streams_code(std::slice::from_ref(file));
                for (i, _) in file.text.match_indices(&method) {
                    if i > 0 && is_ident_byte(file.text.as_bytes()[i - 1]) {
                        continue;
                    }
                    let Some(args) = file.text[i + method.len()..].trim_start().strip_prefix('(')
                    else {
                        continue;
                    };
                    let Some((args, _)) = args.split_once(')') else {
                        continue;
                    };
                    if args
                        .split(|c: char| !c.is_alphanumeric() && c != '_')
                        .any(|word| matches!(word, "Stream" | "EveryStream"))
                    {
                        return Ok((Some(name), true));
                    }
                    // A C++ abbreviated template can accept the sender without naming it.
                    fallback |= lang == Language::Cpp && has_code_pattern(args, "auto");
                }
            }
        }
    }
    Ok((None, fallback))
}

fn service_flags(
    app: &Path,
    manifest: &serde_json::Value,
    host: Host,
    code: &[CodeText],
    streams: bool,
) -> ServicesNeed {
    if code.is_empty() {
        return ServicesNeed::default();
    }
    let background =
        uses_background_api(code) || exports_manifest_background_handler(app, manifest, host);
    let packages =
        uses_packages_code(code) || !crate::codegen_packages::package_refs(code).is_empty();
    ServicesNeed {
        timers: uses_timers_code(code),
        life: uses_life_code(code),
        secrets: uses_secrets_code(code),
        files: uses_files_code(code),
        background,
        packages,
        platform: uses_platform_code(code),
        streams,
        refresh: uses_refresh_code(code),
        sockets: uses_sockets_code(code),
        transfers: uses_background_transfer_code(code),
    }
}

/// Checks that `app.json` declares every grant and host setting required by the services used in
/// compiled app code, naming the missing grant or setting before any build starts.
pub fn check_service_grants(
    app: &Path,
    manifest: &serde_json::Value,
    host: Host,
) -> Result<(), String> {
    let code = compiled_code(app, host, Some(manifest));

    if uses_http_code(&code) && !sends(manifest) {
        return Err(
            "Compiled app code uses HTTP requests, which require a `net.fetch` grant in app.json (for example, `\"grants\": [\"net.fetch https://api.example.com\"]`)."
                .into(),
        );
    }

    if uses_sockets_code(&code) {
        if !opens_sockets(manifest) {
            return Err(
                "Compiled app code uses WebSockets, which require a `net.websocket` grant in app.json (for example, `\"grants\": [\"net.websocket wss://api.example.com\"]`)."
                    .into(),
            );
        }
    }

    let uses_secrets = uses_secrets_code(&code);
    if uses_secrets {
        if !keeps_secrets(manifest) {
            return Err(
                "Compiled app code uses secrets or hardware keys, which require a `secret.keep` grant in app.json (for example, `\"grants\": [\"secret.keep api.token\"]`)."
                    .into(),
            );
        }
        if host == Host::Ios
            && uses_biometric_unlock(&code)
            && !has_non_empty_string(manifest, "/apple/permissions/NSFaceIDUsageDescription")
        {
            return Err(
                "Compiled app code uses biometric secret unlock on iOS, which requires `apple.permissions.NSFaceIDUsageDescription` in app.json."
                    .into(),
            );
        }
        if host == Host::Ios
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
        if host == Host::Ios && !has_non_empty_array(manifest, "/host/ios/appGroups") {
            return Err(
                "Compiled app code reads `dirs.shared` on iOS, which requires `host.ios.appGroups` in app.json."
                    .into(),
            );
        }
        if host == Host::Macos && !has_non_empty_array(manifest, "/host/macos/appGroups") {
            return Err(
                "Compiled app code reads `dirs.shared` on macOS, which requires `host.macos.appGroups` in app.json."
                    .into(),
            );
        }
    }

    let uses_bg = uses_background_api(&code);
    if uses_bg {
        if !has_background_grant(manifest) {
            return Err(
                "Compiled app code uses background work, which requires the `\"background.sync\"` grant in app.json."
                    .into(),
            );
        }
        if matches!(host, Host::Ios | Host::Android)
            && schedules_background_tasks(&code)
            && !has_non_empty_array(manifest, "/background_tasks")
        {
            return Err(
                "Compiled app code schedules background work, which requires a `background_tasks` entry in app.json declaring each task id, kind, and handler."
                    .into(),
            );
        }
    }

    Ok(())
}

#[cfg(test)]
#[path = "services_tests.rs"]
mod tests;
