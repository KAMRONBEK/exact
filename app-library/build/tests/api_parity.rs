//! Parity check comparing C++, Zig, Laser S, and Blood SDK surfaces against every public
//! function in `app-library/c/exact_services.h` and `app-library/c/exact_net.h` (LLP 1279 D).
//!
//! Fails whenever a C service or network function has neither a real language-level form nor an
//! explicit documented reason (never "author's own .c file"), or whenever a loopback-only socket
//! helper leaks into the Laser S or Blood kits.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}

/// Extracts every public (non-`_`-suffixed) `static inline` `exact_*` function from a C header.
fn parse_public_c_functions(header_src: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    let bytes = header_src.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let Some(rel) = header_src[i..].find("static inline ") else {
            break;
        };
        let start = i + rel + "static inline ".len();
        // Scan up to the first `(` (skipping newlines and return type tokens).
        let Some(paren_rel) = header_src[start..].find('(') else {
            break;
        };
        let head = header_src[start..start + paren_rel].trim_end();
        // Take the last identifier token before `(`.
        let name: String = head
            .chars()
            .rev()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        if name.starts_with("exact_") && !name.ends_with('_') && seen.insert(name.clone()) {
            out.push(name);
        }
        i = start + paren_rel + 1;
    }
    out
}

fn read_all(paths: &[&str]) -> String {
    let root = repo_root();
    let mut combined = String::new();
    for p in paths {
        let full = root.join(p);
        let text = fs::read_to_string(&full)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", full.display()));
        combined.push_str(&text);
        combined.push('\n');
    }
    combined
}

fn contains_ident(haystack: &str, ident: &str) -> bool {
    let mut pos = 0usize;
    while let Some(rel) = haystack[pos..].find(ident) {
        let start = pos + rel;
        let end = start + ident.len();
        let before_ok = start == 0
            || !haystack.as_bytes()[start - 1].is_ascii_alphanumeric()
                && haystack.as_bytes()[start - 1] != b'_';
        let after_ok = end == haystack.len()
            || !haystack.as_bytes()[end].is_ascii_alphanumeric()
                && haystack.as_bytes()[end] != b'_';
        if before_ok && after_ok {
            return true;
        }
        pos = start + 1;
    }
    false
}

enum Coverage {
    /// Wrapped in the language SDK: `(c_backing_ident, lang_public_symbol)`.
    Wrapped(&'static str, &'static str),
    /// Documented non-gap reason (e.g. covered by a drop-safe superset or C-internal wire decoder).
    Reason(&'static str),
}

fn check_language_parity(
    lang: &str,
    c_fns: &[String],
    c_bridge_src: &str,
    lang_sdk_src: &str,
    map: &BTreeMap<&'static str, Coverage>,
    required_lang_symbols: &[(&'static str, &'static str)],
) -> Vec<String> {
    let mut errors = Vec::new();
    for c_fn in c_fns {
        match map.get(c_fn.as_str()) {
            None => errors.push(format!("{lang}: C function `{c_fn}` has no parity entry")),
            Some(Coverage::Reason(why)) => {
                assert!(
                    !why.is_empty() && !why.to_lowercase().contains(".c file"),
                    "{lang}: invalid exemption reason for `{c_fn}`: {why}"
                );
            }
            Some(Coverage::Wrapped(c_backing, lang_sym)) => {
                if !contains_ident(c_bridge_src, c_backing) {
                    errors.push(format!(
                        "{lang}: `{c_fn}` expected C backing `{c_backing}` in bridge/headers"
                    ));
                }
                if !contains_ident(lang_sdk_src, lang_sym) {
                    errors.push(format!(
                        "{lang}: `{c_fn}` expected public language symbol `{lang_sym}`"
                    ));
                }
            }
        }
    }
    for (desc, sym) in required_lang_symbols {
        if !contains_ident(lang_sdk_src, sym) {
            errors.push(format!(
                "{lang}: missing required capability `{desc}` (expected symbol `{sym}`)"
            ));
        }
    }
    errors
}

#[test]
fn all_four_languages_cover_every_c_service_and_network_function() {
    let root = repo_root();
    let svc_h = fs::read_to_string(root.join("app-library/c/exact_services.h")).unwrap();
    let net_h = fs::read_to_string(root.join("app-library/c/exact_net.h")).unwrap();
    let mut c_fns = parse_public_c_functions(&svc_h);
    c_fns.extend(parse_public_c_functions(&net_h));
    assert!(
        c_fns.len() >= 70,
        "expected >= 70 public C functions in exact_services.h + exact_net.h, parsed {}",
        c_fns.len()
    );

    let mut all_errors = Vec::new();

    // --- C++20 ---
    let cpp_sdk = read_all(&[
        "app-library/cpp/exact_app.hpp",
        "app-library/cpp/exact_wait.hpp",
        "app-library/cpp/exact_services.hpp",
        "app-library/cpp/exact_streams.hpp",
        "app-library/cpp/exact_net.hpp",
        "app-library/cpp/exact_ws.hpp",
    ]);
    let cpp_map: BTreeMap<&str, Coverage> = BTreeMap::from([
        ("exact_clock", Coverage::Wrapped("exact_now_ms", "now_ms")),
        ("exact_now_ms", Coverage::Wrapped("exact_now_ms", "now_ms")),
        ("exact_mono_ns", Coverage::Wrapped("exact_mono_ns", "mono_ns")),
        ("exact_random_bytes", Coverage::Wrapped("exact_random_bytes", "random_bytes")),
        ("exact_life_state", Coverage::Wrapped("exact_life_state", "state")),
        ("exact_life_on_event_with_drop", Coverage::Wrapped("exact_life_on_event_with_drop", "events")),
        ("exact_life_on_event", Coverage::Reason("drop-safe superset exact_life_on_event_with_drop backs exact::life::events")),
        ("exact_file_on_change_with_drop", Coverage::Wrapped("exact_file_on_change_with_drop", "Watcher")),
        ("exact_file_on_change", Coverage::Reason("drop-safe superset exact_file_on_change_with_drop backs exact::files::watch")),
        ("exact_timer_set_rt", Coverage::Wrapped("exact_timer_set_rt", "sleep")),
        ("exact_timer_set", Coverage::Reason("exact_timer_set_rt is the superset used by exact::sleep and exact::timeout")),
        ("exact_timer_clear", Coverage::Wrapped("exact_timer_clear", "SleepAwaitable")),
        ("exact_life_begin_task", Coverage::Wrapped("exact_life_begin_task", "begin_background_task")),
        ("exact_life_end_task", Coverage::Wrapped("exact_life_end_task", "BackgroundTask")),
        ("exact_secret_send", Coverage::Wrapped("exact_secret_send", "read_with")),
        ("exact_file_send", Coverage::Wrapped("exact_file_send", "pick")),
        ("exact_bg_send", Coverage::Wrapped("exact_bg_send", "availability")),
        ("exact_secret_opts_write", Coverage::Wrapped("exact_secret_opts_write", "Options")),
        ("exact_bg_register", Coverage::Wrapped("exact_bg_register", "register_task")),
        ("exact_bg_request", Coverage::Wrapped("exact_bg_request", "request")),
        ("exact_bg_decode_availability", Coverage::Wrapped("exact_bg_decode_availability", "Availability")),
        ("exact_file_decode_dirs", Coverage::Wrapped("exact_file_decode_dirs", "Dirs")),
        ("exact_svc_meta_bool", Coverage::Wrapped("exact_svc_meta_bool", "read")),
        ("exact_svc_meta_is_none", Coverage::Wrapped("exact_svc_meta_is_none", "public_key")),
        ("exact_svc_meta_first_str", Coverage::Reason("C++ decodes the full metadata string list in exact::files::private_files::list")),
        ("exact_pkg_resolve_bytes", Coverage::Wrapped("exact_pkg_resolve_bytes", "resolve_bytes")),
        ("exact_package_call", Coverage::Wrapped("exact_package_call", "call")),
        ("exact_package_subscribe", Coverage::Wrapped("exact_package_subscribe", "subscribe")),
        ("exact_package_unsubscribe", Coverage::Wrapped("exact_package_unsubscribe", "Subscription")),
        ("exact_platform_main_thread", Coverage::Wrapped("exact_platform_main_thread", "main_thread")),
        ("exact_stream_open", Coverage::Wrapped("exact_stream_open", "EveryStream")),
        ("exact_stream_on_demand", Coverage::Wrapped("exact_stream_on_demand", "EveryStream")),
        ("exact_stream_emit", Coverage::Wrapped("exact_stream_emit", "StreamHandle")),
        ("exact_stream_emit_table", Coverage::Wrapped("exact_stream_emit_table", "StreamHandle")),
        ("exact_stream_emit_bytes", Coverage::Wrapped("exact_stream_emit_bytes", "Bytes")),
        ("exact_stream_end", Coverage::Wrapped("exact_stream_end", "StreamHandle")),
        ("exact_refresh_many", Coverage::Wrapped("exact_refresh_many", "refresh_many")),
        ("exact_refresh", Coverage::Wrapped("exact_refresh", "refresh")),
        ("exact_refresh_all", Coverage::Wrapped("exact_refresh_all", "refresh_all")),
        ("exact_refresher_new", Coverage::Wrapped("exact_refresher_new", "Refresher")),
        ("exact_refresher_clone", Coverage::Wrapped("exact_refresher_clone", "Refresher")),
        ("exact_refresher_free", Coverage::Wrapped("exact_refresher_free", "Refresher")),
        ("exact_refresher_refresh", Coverage::Wrapped("exact_refresher_refresh", "Refresher")),
        ("exact_refresher_refresh_many", Coverage::Wrapped("exact_refresher_refresh_many", "Refresher")),
        ("exact_refresher_refresh_all", Coverage::Wrapped("exact_refresher_refresh_all", "Refresher")),
        ("exact_refresher_wake", Coverage::Wrapped("exact_refresher_wake", "wake")),
        ("exact_on_wake", Coverage::Wrapped("exact_on_wake", "on_wake")),
        ("exact_off_wake", Coverage::Wrapped("exact_off_wake", "on_wake")),
        ("exact_net_error_kind_name", Coverage::Wrapped("exact_net_error_kind_name", "kind_name")),
        ("exact_http_error_code", Coverage::Wrapped("exact_http_error_code", "NetErrorKind")),
        ("exact_ws_error_code", Coverage::Wrapped("exact_ws_error_code", "NetErrorKind")),
        ("exact_transfer_error_kind", Coverage::Wrapped("exact_transfer_error_kind", "NetErrorKind")),
        ("exact_transfer_error_code", Coverage::Wrapped("exact_transfer_error_code", "NetErrorKind")),
        ("exact_headers_find", Coverage::Reason("C++ Reply/StreamReply/Error/Socket expose vector<Header> with native case-insensitive header()")),
        ("exact_http_reply_header", Coverage::Reason("C++ Reply::header performs case-insensitive lookup over Reply::headers")),
        ("exact_ws_error_header", Coverage::Reason("C++ Error::header performs case-insensitive lookup over Error::headers")),
        ("exact_http_send_with_drop", Coverage::Reason("C++ HttpAwaitable calls exact_http_send_impl_ directly with drop callback")),
        ("exact_http_send", Coverage::Reason("C++ Request::send calls exact_http_send_impl_ with drop callback")),
        ("exact_http_spawn", Coverage::Reason("C++ exact::spawn(Request::send()) runs session-scoped HTTP requests")),
        ("exact_http_open", Coverage::Wrapped("exact_http_open", "StreamReply")),
        ("exact_http_read", Coverage::Wrapped("exact_http_read", "StreamReply")),
        ("exact_http_body_chunk", Coverage::Wrapped("exact_http_body_chunk", "BodySender")),
        ("exact_http_cancel", Coverage::Wrapped("exact_http_cancel", "StreamReply")),
        ("exact_transfer_start", Coverage::Wrapped("exact_transfer_start", "TransferBuilder")),
        ("exact_transfer_list", Coverage::Wrapped("exact_transfer_list", "background_transfers")),
        ("exact_transfer_status", Coverage::Wrapped("exact_transfer_status", "background_transfer")),
        ("exact_transfer_cancel", Coverage::Wrapped("exact_transfer_cancel", "cancel_background_transfer")),
        ("exact_transfer_forget_cb", Coverage::Wrapped("exact_transfer_forget_cb", "forget_background_transfer")),
        ("exact_transfer_forget", Coverage::Reason("exact_transfer_forget_cb is the awaitable superset used by forget_background_transfer")),
        ("exact_transfer_on_event", Coverage::Wrapped("exact_transfer_on_event", "TransferEvents")),
        ("exact_transfer_off_event", Coverage::Wrapped("exact_transfer_off_event", "TransferEvents")),
        ("exact_ws_connect", Coverage::Wrapped("exact_ws_connect", "connect")),
        ("exact_ws_send", Coverage::Wrapped("exact_ws_send", "send_text")),
        ("exact_ws_read", Coverage::Wrapped("exact_ws_read", "recv")),
        ("exact_ws_close", Coverage::Wrapped("exact_ws_close", "close")),
        ("exact_ws_drop", Coverage::Wrapped("exact_ws_drop", "Socket")),
        ("exact_http_read_progress_event", Coverage::Reason("internal C wire decoder invoked by exact_net.h before firing on_progress")),
        ("exact_http_read_failed_event", Coverage::Reason("internal C wire decoder invoked by exact_net.h before firing on_failed")),
        ("exact_ws_read_failed_event", Coverage::Reason("internal C wire decoder invoked by exact_net.h before firing on_failed")),
        ("exact_transfer_decode_info", Coverage::Wrapped("exact_transfer_decode_info", "TransferInfo")),
        ("exact_transfer_decode_opt_info", Coverage::Wrapped("exact_transfer_decode_opt_info", "TransferInfo")),
    ]);
    all_errors.extend(check_language_parity(
        "C++",
        &c_fns,
        &cpp_sdk,
        &cpp_sdk,
        &cpp_map,
        &[
            ("life events stream", "LifeEvents"),
            ("file watcher", "Watcher"),
            ("file picker", "open_picked"),
            ("foreground HTTP progress", "on_progress"),
            ("streamed body length", "has_stream_len_"),
            ("thread-safe Refresher", "exact_refresher_new"),
        ],
    ));

    // --- Zig ---
    let zig_bridge = read_all(&["app-library/zig/exact_zig_bridge.c"]);
    let zig_sdk = read_all(&[
        "app-library/zig/exact_app.zig",
        "app-library/zig/exact_net.zig",
        "app-library/zig/exact_services.zig",
    ]);
    let zig_map: BTreeMap<&str, Coverage> = BTreeMap::from([
        ("exact_clock", Coverage::Wrapped("exact_now_ms", "nowMs")),
        ("exact_now_ms", Coverage::Wrapped("exact_now_ms", "nowMs")),
        ("exact_mono_ns", Coverage::Wrapped("exact_mono_ns", "monoNs")),
        ("exact_random_bytes", Coverage::Wrapped("exact_random_bytes", "randomBytes")),
        ("exact_life_state", Coverage::Wrapped("exact_life_state", "state")),
        ("exact_life_on_event_with_drop", Coverage::Wrapped("exact_life_on_event_with_drop", "onEvent")),
        ("exact_life_on_event", Coverage::Reason("drop-safe superset exact_life_on_event_with_drop backs exact.life.onEvent")),
        ("exact_file_on_change_with_drop", Coverage::Wrapped("exact_file_on_change_with_drop", "onChange")),
        ("exact_file_on_change", Coverage::Reason("drop-safe superset exact_file_on_change_with_drop backs exact.files.onChange")),
        ("exact_timer_set_rt", Coverage::Wrapped("exact_timer_set_rt", "setSession")),
        ("exact_timer_set", Coverage::Reason("exact_timer_set_rt backs both exact.timers.set and exact.timers.setSession")),
        ("exact_timer_clear", Coverage::Wrapped("exact_timer_clear", "clear")),
        ("exact_life_begin_task", Coverage::Wrapped("exact_life_begin_task", "beginBackgroundTask")),
        ("exact_life_end_task", Coverage::Wrapped("exact_life_end_task", "endBackgroundTask")),
        ("exact_secret_send", Coverage::Wrapped("exact_secret_send", "send")),
        ("exact_file_send", Coverage::Wrapped("exact_file_send", "pick")),
        ("exact_bg_send", Coverage::Wrapped("exact_bg_send", "availability")),
        ("exact_secret_opts_write", Coverage::Wrapped("exact_secret_opts_write", "Options")),
        ("exact_bg_register", Coverage::Wrapped("exact_bg_register", "register")),
        ("exact_bg_request", Coverage::Wrapped("exact_bg_request", "request")),
        ("exact_bg_decode_availability", Coverage::Wrapped("exact_bg_decode_availability", "decodeAvailability")),
        ("exact_file_decode_dirs", Coverage::Wrapped("exact_file_decode_dirs", "decodeDirs")),
        ("exact_svc_meta_bool", Coverage::Wrapped("exact_svc_meta_bool", "metaBool")),
        ("exact_svc_meta_is_none", Coverage::Wrapped("exact_svc_meta_is_none", "metaIsNone")),
        ("exact_svc_meta_first_str", Coverage::Wrapped("exact_svc_meta_first_str", "metaFirstStr")),
        ("exact_pkg_resolve_bytes", Coverage::Wrapped("exact_pkg_resolve_bytes", "resolveBytes")),
        ("exact_package_call", Coverage::Wrapped("exact_package_call", "call")),
        ("exact_package_subscribe", Coverage::Wrapped("exact_package_subscribe", "subscribe")),
        ("exact_package_unsubscribe", Coverage::Wrapped("exact_package_unsubscribe", "unsubscribe")),
        ("exact_platform_main_thread", Coverage::Wrapped("exact_platform_main_thread", "mainThread")),
        ("exact_stream_open", Coverage::Wrapped("exact_stream_open", "openEvery")),
        ("exact_stream_on_demand", Coverage::Wrapped("exact_stream_on_demand", "onDemand")),
        ("exact_stream_emit", Coverage::Wrapped("exact_stream_emit", "emit")),
        ("exact_stream_emit_table", Coverage::Wrapped("exact_stream_emit_table", "emit")),
        ("exact_stream_emit_bytes", Coverage::Wrapped("exact_stream_emit_bytes", "emitBytes")),
        ("exact_stream_end", Coverage::Wrapped("exact_stream_end", "end")),
        ("exact_refresh_many", Coverage::Wrapped("exact_refresh_many", "refreshMany")),
        ("exact_refresh", Coverage::Wrapped("exact_refresh", "refresh")),
        ("exact_refresh_all", Coverage::Wrapped("exact_refresh_all", "refreshAll")),
        ("exact_refresher_new", Coverage::Wrapped("exact_refresher_new", "Refresher")),
        ("exact_refresher_clone", Coverage::Wrapped("exact_refresher_clone", "Refresher")),
        ("exact_refresher_free", Coverage::Wrapped("exact_refresher_free", "Refresher")),
        ("exact_refresher_refresh", Coverage::Wrapped("exact_refresher_refresh", "Refresher")),
        ("exact_refresher_refresh_many", Coverage::Wrapped("exact_refresher_refresh_many", "Refresher")),
        ("exact_refresher_refresh_all", Coverage::Wrapped("exact_refresher_refresh_all", "Refresher")),
        ("exact_refresher_wake", Coverage::Wrapped("exact_refresher_wake", "wake")),
        ("exact_on_wake", Coverage::Wrapped("exact_on_wake", "onWake")),
        ("exact_off_wake", Coverage::Wrapped("exact_off_wake", "offWake")),
        ("exact_net_error_kind_name", Coverage::Wrapped("exact_net_error_kind_name", "ErrorKind")),
        ("exact_http_error_code", Coverage::Wrapped("exact_http_error_code", "HttpError")),
        ("exact_ws_error_code", Coverage::Wrapped("exact_ws_error_code", "WsError")),
        ("exact_transfer_error_kind", Coverage::Wrapped("exact_transfer_error_kind", "errorKind")),
        ("exact_transfer_error_code", Coverage::Wrapped("exact_transfer_error_code", "errorCode")),
        ("exact_headers_find", Coverage::Reason("Zig HttpReply/WsError/TransferInfo/TransferEvent expose []const Header with native header() lookup")),
        ("exact_http_reply_header", Coverage::Reason("Zig HttpReply.header performs case-insensitive lookup over headers")),
        ("exact_ws_error_header", Coverage::Reason("Zig WsError.header performs case-insensitive lookup over headers")),
        ("exact_http_send_with_drop", Coverage::Reason("Zig exact_zig_http_send invokes exact_http_send_impl_ with drop callback")),
        ("exact_http_send", Coverage::Reason("Zig HttpRequest.send invokes exact_zig_http_send -> exact_http_send_impl_")),
        ("exact_http_spawn", Coverage::Reason("Zig HttpRequest.spawn invokes exact_zig_http_send with EXACT_SESSION")),
        ("exact_http_open", Coverage::Wrapped("exact_http_open", "openRequest")),
        ("exact_http_read", Coverage::Wrapped("exact_http_read", "httpRead")),
        ("exact_http_body_chunk", Coverage::Wrapped("exact_http_body_chunk", "httpBodyChunk")),
        ("exact_http_cancel", Coverage::Wrapped("exact_http_cancel", "httpCancel")),
        ("exact_transfer_start", Coverage::Wrapped("exact_transfer_start", "TransferStartOpts")),
        ("exact_transfer_list", Coverage::Wrapped("exact_transfer_list", "list")),
        ("exact_transfer_status", Coverage::Wrapped("exact_transfer_status", "status")),
        ("exact_transfer_cancel", Coverage::Wrapped("exact_transfer_cancel", "cancel")),
        ("exact_transfer_forget_cb", Coverage::Wrapped("exact_transfer_forget_cb", "forget")),
        ("exact_transfer_forget", Coverage::Reason("exact_transfer_forget_cb is the superset used by exact.transfers.forget")),
        ("exact_transfer_on_event", Coverage::Wrapped("exact_transfer_on_event", "onEvent")),
        ("exact_transfer_off_event", Coverage::Wrapped("exact_transfer_off_event", "offEvent")),
        ("exact_ws_connect", Coverage::Wrapped("exact_ws_connect", "connect")),
        ("exact_ws_send", Coverage::Wrapped("exact_ws_send", "sendText")),
        ("exact_ws_read", Coverage::Wrapped("exact_ws_read", "read")),
        ("exact_ws_close", Coverage::Wrapped("exact_ws_close", "close")),
        ("exact_ws_drop", Coverage::Wrapped("exact_ws_drop", "drop")),
        ("exact_http_read_progress_event", Coverage::Reason("internal C wire decoder invoked by exact_net.h before firing on_progress")),
        ("exact_http_read_failed_event", Coverage::Reason("internal C wire decoder invoked by exact_net.h before firing on_failed")),
        ("exact_ws_read_failed_event", Coverage::Reason("internal C wire decoder invoked by exact_net.h before firing on_failed")),
        ("exact_transfer_decode_info", Coverage::Wrapped("exact_transfer_decode_info", "decodeInfo")),
        ("exact_transfer_decode_opt_info", Coverage::Wrapped("exact_transfer_decode_opt_info", "decodeOptInfo")),
    ]);
    all_errors.extend(check_language_parity(
        "Zig",
        &c_fns,
        &zig_bridge,
        &zig_sdk,
        &zig_map,
        &[
            ("background upload", "startUpload"),
            (
                "background transfer opts (headers/method)",
                "TransferStartOpts",
            ),
            ("transfer info/event body_b64 & headers", "body_b64"),
            ("refreshMany", "refreshMany"),
            ("thread-safe Refresher", "Refresher"),
            ("file watchStart", "watchStart"),
            ("file pick", "openPicked"),
            ("stream onDemand", "onDemand"),
            ("life onEvent", "exact_zig_life_on_event"),
        ],
    ));

    // --- Laser S ---
    let laser_bridge = read_all(&[
        "app-library/laser/exact_laser_bridge.h",
        "app-library/laser/exact_laser_services.h",
        "app-library/laser/exact_laser_net.h",
    ]);
    let laser_sdk = read_all(&["app-library/laser/exact_app.lsr"]);
    let laser_map: BTreeMap<&str, Coverage> = BTreeMap::from([
        (
            "exact_clock",
            Coverage::Wrapped("exact_now_ms", "clock_now_ms"),
        ),
        (
            "exact_now_ms",
            Coverage::Wrapped("exact_now_ms", "clock_now_ms"),
        ),
        (
            "exact_mono_ns",
            Coverage::Wrapped("exact_mono_ns", "clock_mono_ns"),
        ),
        (
            "exact_random_bytes",
            Coverage::Wrapped("exact_random_bytes", "random_bytes"),
        ),
        (
            "exact_life_state",
            Coverage::Wrapped("exact_life_state", "life_state"),
        ),
        (
            "exact_life_on_event_with_drop",
            Coverage::Wrapped("exact_life_on_event_with_drop", "life_on_event"),
        ),
        (
            "exact_life_on_event",
            Coverage::Reason(
                "drop-safe superset exact_life_on_event_with_drop backs life_on_event",
            ),
        ),
        (
            "exact_file_on_change_with_drop",
            Coverage::Wrapped("exact_file_on_change_with_drop", "file_on_change"),
        ),
        (
            "exact_file_on_change",
            Coverage::Reason(
                "drop-safe superset exact_file_on_change_with_drop backs file_on_change",
            ),
        ),
        (
            "exact_timer_set_rt",
            Coverage::Wrapped("exact_timer_set_rt", "timer_set_session"),
        ),
        (
            "exact_timer_set",
            Coverage::Wrapped("exact_timer_set", "timer_set"),
        ),
        (
            "exact_timer_clear",
            Coverage::Wrapped("exact_timer_clear", "timer_clear"),
        ),
        (
            "exact_life_begin_task",
            Coverage::Wrapped("exact_life_begin_task", "life_begin_task"),
        ),
        (
            "exact_life_end_task",
            Coverage::Wrapped("exact_life_end_task", "life_end_task"),
        ),
        (
            "exact_secret_send",
            Coverage::Wrapped("exact_secret_send", "secret_read"),
        ),
        (
            "exact_file_send",
            Coverage::Wrapped("exact_file_send", "file_pick"),
        ),
        (
            "exact_bg_send",
            Coverage::Wrapped("exact_bg_send", "bg_availability"),
        ),
        (
            "exact_secret_opts_write",
            Coverage::Wrapped("exact_secret_opts_write", "secret_write_opts"),
        ),
        (
            "exact_bg_register",
            Coverage::Wrapped("exact_bg_register", "bg_register"),
        ),
        (
            "exact_bg_request",
            Coverage::Wrapped("exact_bg_request", "bg_request"),
        ),
        (
            "exact_bg_decode_availability",
            Coverage::Wrapped("exact_bg_decode_availability", "bg_avail_reason"),
        ),
        (
            "exact_file_decode_dirs",
            Coverage::Wrapped("exact_file_decode_dirs", "file_dirs_field"),
        ),
        (
            "exact_svc_meta_bool",
            Coverage::Wrapped("exact_svc_meta_bool", "svc_meta_bool"),
        ),
        (
            "exact_svc_meta_is_none",
            Coverage::Wrapped("exact_svc_meta_is_none", "svc_meta_is_none"),
        ),
        (
            "exact_svc_meta_first_str",
            Coverage::Wrapped("exact_svc_meta_first_str", "svc_meta_first_str"),
        ),
        (
            "exact_pkg_resolve_bytes",
            Coverage::Wrapped("exact_pkg_resolve_bytes", "pkg_resolve_bytes"),
        ),
        (
            "exact_package_call",
            Coverage::Wrapped("exact_package_call", "pkg_call"),
        ),
        (
            "exact_package_subscribe",
            Coverage::Wrapped("exact_package_subscribe", "pkg_subscribe"),
        ),
        (
            "exact_package_unsubscribe",
            Coverage::Wrapped("exact_package_unsubscribe", "exact_lsr_pkg_unsubscribe"),
        ),
        (
            "exact_platform_main_thread",
            Coverage::Wrapped("exact_platform_main_thread", "platform_main_thread"),
        ),
        (
            "exact_stream_open",
            Coverage::Wrapped("exact_stream_open", "stream_open_every"),
        ),
        (
            "exact_stream_on_demand",
            Coverage::Wrapped("exact_stream_on_demand", "stream_on_demand"),
        ),
        (
            "exact_stream_emit",
            Coverage::Wrapped("exact_stream_emit", "stream_emit_raw"),
        ),
        (
            "exact_stream_emit_table",
            Coverage::Wrapped("exact_stream_emit_table", "stream_emit_table_handle"),
        ),
        (
            "exact_stream_emit_bytes",
            Coverage::Wrapped("exact_stream_emit_bytes", "stream_emit_bytes"),
        ),
        (
            "exact_stream_end",
            Coverage::Wrapped("exact_stream_end", "stream_end"),
        ),
        (
            "exact_refresh_many",
            Coverage::Wrapped("exact_refresh_many", "refresh_many"),
        ),
        (
            "exact_refresh",
            Coverage::Wrapped("exact_refresh", "refresh"),
        ),
        (
            "exact_refresh_all",
            Coverage::Wrapped("exact_refresh_all", "refresh_all"),
        ),
        (
            "exact_refresher_new",
            Coverage::Wrapped("exact_refresher_new", "refresher_new"),
        ),
        (
            "exact_refresher_clone",
            Coverage::Wrapped("exact_refresher_clone", "refresher_clone"),
        ),
        (
            "exact_refresher_free",
            Coverage::Wrapped("exact_refresher_free", "refresher_free"),
        ),
        (
            "exact_refresher_refresh",
            Coverage::Wrapped("exact_refresher_refresh", "refresher_refresh"),
        ),
        (
            "exact_refresher_refresh_many",
            Coverage::Wrapped("exact_refresher_refresh_many", "refresher_refresh_many"),
        ),
        (
            "exact_refresher_refresh_all",
            Coverage::Wrapped("exact_refresher_refresh_all", "refresher_refresh_all"),
        ),
        (
            "exact_refresher_wake",
            Coverage::Wrapped("exact_refresher_wake", "refresher_wake"),
        ),
        (
            "exact_on_wake",
            Coverage::Wrapped("exact_on_wake", "on_wake_register"),
        ),
        (
            "exact_off_wake",
            Coverage::Wrapped("exact_off_wake", "on_wake_remove"),
        ),
        (
            "exact_net_error_kind_name",
            Coverage::Wrapped("exact_net_error_kind_name", "net_error_kind_name"),
        ),
        (
            "exact_http_error_code",
            Coverage::Wrapped("exact_http_error_code", "http_error_code"),
        ),
        (
            "exact_ws_error_code",
            Coverage::Wrapped("exact_ws_error_code", "ws_error_code"),
        ),
        (
            "exact_transfer_error_kind",
            Coverage::Wrapped("exact_transfer_error_kind", "transfer_error_kind"),
        ),
        (
            "exact_transfer_error_code",
            Coverage::Wrapped("exact_transfer_error_code", "transfer_error_code"),
        ),
        (
            "exact_headers_find",
            Coverage::Wrapped("exact_headers_find", "http_stream_header"),
        ),
        (
            "exact_http_reply_header",
            Coverage::Wrapped("exact_http_reply_header", "header"),
        ),
        (
            "exact_ws_error_header",
            Coverage::Wrapped("exact_ws_error_header", "ws_error_header"),
        ),
        (
            "exact_http_send_with_drop",
            Coverage::Wrapped("exact_http_send_with_drop", "send"),
        ),
        (
            "exact_http_send",
            Coverage::Reason("drop-safe superset exact_http_send_with_drop backs HttpReq.send"),
        ),
        (
            "exact_http_spawn",
            Coverage::Wrapped("exact_http_spawn", "spawn"),
        ),
        (
            "exact_http_open",
            Coverage::Wrapped("exact_http_open", "http_open_stream"),
        ),
        (
            "exact_http_read",
            Coverage::Wrapped("exact_http_read", "http_read"),
        ),
        (
            "exact_http_body_chunk",
            Coverage::Wrapped("exact_http_body_chunk", "http_body_chunk"),
        ),
        (
            "exact_http_cancel",
            Coverage::Wrapped("exact_http_cancel", "http_cancel"),
        ),
        (
            "exact_transfer_start",
            Coverage::Wrapped("exact_transfer_start", "transfer_user_initiated"),
        ),
        (
            "exact_transfer_list",
            Coverage::Wrapped("exact_transfer_list", "transfer_list"),
        ),
        (
            "exact_transfer_status",
            Coverage::Wrapped("exact_transfer_status", "transfer_status"),
        ),
        (
            "exact_transfer_cancel",
            Coverage::Wrapped("exact_transfer_cancel", "transfer_cancel"),
        ),
        (
            "exact_transfer_forget_cb",
            Coverage::Wrapped("exact_transfer_forget_cb", "transfer_forget"),
        ),
        (
            "exact_transfer_forget",
            Coverage::Reason("exact_transfer_forget_cb is the superset used by transfer_forget"),
        ),
        (
            "exact_transfer_on_event",
            Coverage::Wrapped("exact_transfer_on_event", "transfer_on_event"),
        ),
        (
            "exact_transfer_off_event",
            Coverage::Wrapped("exact_transfer_off_event", "transfer_off_event"),
        ),
        (
            "exact_ws_connect",
            Coverage::Wrapped("exact_ws_connect", "ws_connect_req"),
        ),
        (
            "exact_ws_send",
            Coverage::Wrapped("exact_ws_send", "ws_send_text"),
        ),
        (
            "exact_ws_read",
            Coverage::Wrapped("exact_ws_read", "ws_read"),
        ),
        (
            "exact_ws_close",
            Coverage::Wrapped("exact_ws_close", "ws_close"),
        ),
        (
            "exact_ws_drop",
            Coverage::Wrapped("exact_ws_drop", "ws_drop"),
        ),
        (
            "exact_http_read_progress_event",
            Coverage::Reason(
                "internal C wire decoder invoked by exact_net.h before firing on_progress",
            ),
        ),
        (
            "exact_http_read_failed_event",
            Coverage::Reason(
                "internal C wire decoder invoked by exact_net.h before firing on_failed",
            ),
        ),
        (
            "exact_ws_read_failed_event",
            Coverage::Reason(
                "internal C wire decoder invoked by exact_net.h before firing on_failed",
            ),
        ),
        (
            "exact_transfer_decode_info",
            Coverage::Wrapped("exact_transfer_decode_info", "transfer_info_id"),
        ),
        (
            "exact_transfer_decode_opt_info",
            Coverage::Wrapped("exact_transfer_decode_opt_info", "transfer_opt_state"),
        ),
    ]);
    all_errors.extend(check_language_parity(
        "Laser S",
        &c_fns,
        &laser_bridge,
        &laser_sdk,
        &laser_map,
        &[
            ("ws handshake headers & multi-protocol", "ws_new"),
            ("ws opened socket headers", "ws_open_header"),
            ("transfer start upload", "transfer_start_upload"),
            ("transfer builder headers/method", "transfer_new"),
            ("transfer event has_status", "transfer_ev_has_status"),
            ("transfer event body_b64", "transfer_ev_body_b64"),
            ("file watch start", "file_watch_start"),
            ("file picker", "file_pick"),
            ("file open_picked", "file_open_picked"),
            ("bg_request", "bg_request"),
            ("stream_on_demand", "stream_on_demand"),
            ("refresh_many", "refresh_many"),
            ("http progress option", "http_open_progress"),
            ("http stream length", "http_open_body_stream_len"),
            ("secrets opts write/delete/keys", "secret_key_make_opts"),
            ("platform handles record", "PlatformHandles"),
        ],
    ));

    // --- Blood ---
    let blood_bridge = read_all(&[
        "app-library/blood/exact_blood_bridge.h",
        "app-library/blood/exact_blood_services.h",
        "app-library/blood/exact_blood_net.h",
    ]);
    let blood_sdk = read_all(&[
        "app-library/blood/exact_app.blood",
        "app-library/blood/exact_net.blood",
    ]);
    let blood_map: BTreeMap<&str, Coverage> = BTreeMap::from([
        (
            "exact_clock",
            Coverage::Wrapped("exact_now_ms", "clock_now_ms"),
        ),
        (
            "exact_now_ms",
            Coverage::Wrapped("exact_now_ms", "clock_now_ms"),
        ),
        (
            "exact_mono_ns",
            Coverage::Wrapped("exact_mono_ns", "clock_mono_ns"),
        ),
        (
            "exact_random_bytes",
            Coverage::Wrapped("exact_random_bytes", "random_bytes"),
        ),
        (
            "exact_life_state",
            Coverage::Wrapped("exact_life_state", "life_state"),
        ),
        (
            "exact_life_on_event_with_drop",
            Coverage::Wrapped("exact_life_on_event_with_drop", "life_on_event"),
        ),
        (
            "exact_life_on_event",
            Coverage::Reason(
                "drop-safe superset exact_life_on_event_with_drop backs life_on_event",
            ),
        ),
        (
            "exact_file_on_change_with_drop",
            Coverage::Wrapped("exact_file_on_change_with_drop", "file_on_change"),
        ),
        (
            "exact_file_on_change",
            Coverage::Reason(
                "drop-safe superset exact_file_on_change_with_drop backs file_on_change",
            ),
        ),
        (
            "exact_timer_set_rt",
            Coverage::Wrapped("exact_timer_set_rt", "timer_set_session"),
        ),
        (
            "exact_timer_set",
            Coverage::Wrapped("exact_timer_set", "timer_set"),
        ),
        (
            "exact_timer_clear",
            Coverage::Wrapped("exact_timer_clear", "timer_clear"),
        ),
        (
            "exact_life_begin_task",
            Coverage::Wrapped("exact_life_begin_task", "life_begin_task"),
        ),
        (
            "exact_life_end_task",
            Coverage::Wrapped("exact_life_end_task", "life_end_task"),
        ),
        (
            "exact_secret_send",
            Coverage::Wrapped("exact_secret_send", "secret_read"),
        ),
        (
            "exact_file_send",
            Coverage::Wrapped("exact_file_send", "file_pick"),
        ),
        (
            "exact_bg_send",
            Coverage::Wrapped("exact_bg_send", "bg_availability"),
        ),
        (
            "exact_secret_opts_write",
            Coverage::Wrapped("exact_secret_opts_write", "secret_write_opts"),
        ),
        (
            "exact_bg_register",
            Coverage::Wrapped("exact_bg_register", "bg_register"),
        ),
        (
            "exact_bg_request",
            Coverage::Wrapped("exact_bg_request", "bg_request"),
        ),
        (
            "exact_bg_decode_availability",
            Coverage::Wrapped("exact_bg_decode_availability", "bg_avail_reason"),
        ),
        (
            "exact_file_decode_dirs",
            Coverage::Wrapped("exact_file_decode_dirs", "file_dirs_field"),
        ),
        (
            "exact_svc_meta_bool",
            Coverage::Wrapped("exact_svc_meta_bool", "svc_meta_bool"),
        ),
        (
            "exact_svc_meta_is_none",
            Coverage::Wrapped("exact_svc_meta_is_none", "svc_meta_is_none"),
        ),
        (
            "exact_svc_meta_first_str",
            Coverage::Wrapped("exact_svc_meta_first_str", "svc_meta_first_str"),
        ),
        (
            "exact_pkg_resolve_bytes",
            Coverage::Wrapped("exact_pkg_resolve_bytes", "pkg_resolve_bytes"),
        ),
        (
            "exact_package_call",
            Coverage::Wrapped("exact_package_call", "pkg_call"),
        ),
        (
            "exact_package_subscribe",
            Coverage::Wrapped("exact_package_subscribe", "pkg_subscribe"),
        ),
        (
            "exact_package_unsubscribe",
            Coverage::Wrapped("exact_package_unsubscribe", "pkg_unsubscribe"),
        ),
        (
            "exact_platform_main_thread",
            Coverage::Wrapped("exact_platform_main_thread", "platform_main_thread"),
        ),
        (
            "exact_stream_open",
            Coverage::Wrapped("exact_stream_open", "stream_open_every"),
        ),
        (
            "exact_stream_on_demand",
            Coverage::Wrapped("exact_stream_on_demand", "stream_on_demand"),
        ),
        (
            "exact_stream_emit",
            Coverage::Wrapped("exact_stream_emit", "stream_emit_raw"),
        ),
        (
            "exact_stream_emit_table",
            Coverage::Wrapped("exact_stream_emit_table", "stream_emit_table_handle"),
        ),
        (
            "exact_stream_emit_bytes",
            Coverage::Wrapped("exact_stream_emit_bytes", "stream_emit_bytes"),
        ),
        (
            "exact_stream_end",
            Coverage::Wrapped("exact_stream_end", "stream_end"),
        ),
        (
            "exact_refresh_many",
            Coverage::Wrapped("exact_refresh_many", "refresh_many"),
        ),
        (
            "exact_refresh",
            Coverage::Wrapped("exact_refresh", "refresh"),
        ),
        (
            "exact_refresh_all",
            Coverage::Wrapped("exact_refresh_all", "refresh_all"),
        ),
        (
            "exact_refresher_new",
            Coverage::Wrapped("exact_refresher_new", "refresher_new"),
        ),
        (
            "exact_refresher_clone",
            Coverage::Wrapped("exact_refresher_clone", "refresher_clone"),
        ),
        (
            "exact_refresher_free",
            Coverage::Wrapped("exact_refresher_free", "refresher_free"),
        ),
        (
            "exact_refresher_refresh",
            Coverage::Wrapped("exact_refresher_refresh", "refresher_refresh"),
        ),
        (
            "exact_refresher_refresh_many",
            Coverage::Wrapped("exact_refresher_refresh_many", "refresher_refresh_many"),
        ),
        (
            "exact_refresher_refresh_all",
            Coverage::Wrapped("exact_refresher_refresh_all", "refresher_refresh_all"),
        ),
        (
            "exact_refresher_wake",
            Coverage::Wrapped("exact_refresher_wake", "refresher_wake"),
        ),
        (
            "exact_on_wake",
            Coverage::Wrapped("exact_on_wake", "on_wake_register"),
        ),
        (
            "exact_off_wake",
            Coverage::Wrapped("exact_off_wake", "on_wake_remove"),
        ),
        (
            "exact_net_error_kind_name",
            Coverage::Wrapped("exact_net_error_kind_name", "net_error_kind_name"),
        ),
        (
            "exact_http_error_code",
            Coverage::Wrapped("exact_http_error_code", "http_error_code"),
        ),
        (
            "exact_ws_error_code",
            Coverage::Wrapped("exact_ws_error_code", "ws_error_code"),
        ),
        (
            "exact_transfer_error_kind",
            Coverage::Wrapped("exact_transfer_error_kind", "transfer_error_kind"),
        ),
        (
            "exact_transfer_error_code",
            Coverage::Wrapped("exact_transfer_error_code", "transfer_error_code"),
        ),
        (
            "exact_headers_find",
            Coverage::Wrapped("exact_headers_find", "http_stream_header"),
        ),
        (
            "exact_http_reply_header",
            Coverage::Wrapped("exact_http_reply_header", "reply_header"),
        ),
        (
            "exact_ws_error_header",
            Coverage::Wrapped("exact_ws_error_header", "ws_error_header"),
        ),
        (
            "exact_http_send_with_drop",
            Coverage::Wrapped("exact_http_send_with_drop", "http_send"),
        ),
        (
            "exact_http_send",
            Coverage::Reason("drop-safe superset exact_http_send_with_drop backs exact.http_send"),
        ),
        (
            "exact_http_spawn",
            Coverage::Wrapped("exact_http_spawn", "http_spawn"),
        ),
        (
            "exact_http_open",
            Coverage::Wrapped("exact_http_open", "http_open_stream"),
        ),
        (
            "exact_http_read",
            Coverage::Wrapped("exact_http_read", "http_read"),
        ),
        (
            "exact_http_body_chunk",
            Coverage::Wrapped("exact_http_body_chunk", "http_body_chunk"),
        ),
        (
            "exact_http_cancel",
            Coverage::Wrapped("exact_http_cancel", "http_cancel"),
        ),
        (
            "exact_transfer_start",
            Coverage::Wrapped("exact_transfer_start", "transfer_user_initiated"),
        ),
        (
            "exact_transfer_list",
            Coverage::Wrapped("exact_transfer_list", "transfer_list"),
        ),
        (
            "exact_transfer_status",
            Coverage::Wrapped("exact_transfer_status", "transfer_status"),
        ),
        (
            "exact_transfer_cancel",
            Coverage::Wrapped("exact_transfer_cancel", "transfer_cancel"),
        ),
        (
            "exact_transfer_forget_cb",
            Coverage::Wrapped("exact_transfer_forget_cb", "transfer_forget"),
        ),
        (
            "exact_transfer_forget",
            Coverage::Reason("exact_transfer_forget_cb is the superset used by transfer_forget"),
        ),
        (
            "exact_transfer_on_event",
            Coverage::Wrapped("exact_transfer_on_event", "transfer_on_event"),
        ),
        (
            "exact_transfer_off_event",
            Coverage::Wrapped("exact_transfer_off_event", "transfer_off_event"),
        ),
        (
            "exact_ws_connect",
            Coverage::Wrapped("exact_ws_connect", "ws_connect_req"),
        ),
        (
            "exact_ws_send",
            Coverage::Wrapped("exact_ws_send", "ws_send_binary"),
        ),
        (
            "exact_ws_read",
            Coverage::Wrapped("exact_ws_read", "ws_read"),
        ),
        (
            "exact_ws_close",
            Coverage::Wrapped("exact_ws_close", "ws_close"),
        ),
        (
            "exact_ws_drop",
            Coverage::Wrapped("exact_ws_drop", "ws_drop"),
        ),
        (
            "exact_http_read_progress_event",
            Coverage::Reason(
                "internal C wire decoder invoked by exact_net.h before firing on_progress",
            ),
        ),
        (
            "exact_http_read_failed_event",
            Coverage::Reason(
                "internal C wire decoder invoked by exact_net.h before firing on_failed",
            ),
        ),
        (
            "exact_ws_read_failed_event",
            Coverage::Reason(
                "internal C wire decoder invoked by exact_net.h before firing on_failed",
            ),
        ),
        (
            "exact_transfer_decode_info",
            Coverage::Wrapped("exact_transfer_decode_info", "transfer_info_id"),
        ),
        (
            "exact_transfer_decode_opt_info",
            Coverage::Wrapped("exact_transfer_decode_opt_info", "transfer_opt_state"),
        ),
    ]);
    all_errors.extend(check_language_parity(
        "Blood",
        &c_fns,
        &blood_bridge,
        &blood_sdk,
        &blood_map,
        &[
            ("ws handshake headers & multi-protocol", "ws_new"),
            ("ws opened socket headers", "ws_open_header"),
            ("ws_send_binary bytes slice", "ws_send_binary"),
            ("http_body_chunk bytes slice", "http_body_chunk"),
            ("stream_emit_bytes bytes slice", "stream_emit_bytes"),
            ("transfer start upload", "transfer_start_upload"),
            ("transfer builder headers/method", "transfer_new"),
            ("transfer event has_status", "transfer_ev_has_status"),
            ("transfer event body_b64", "transfer_ev_body_b64"),
            ("file dirs & asset", "file_dirs"),
            ("file asset", "file_asset"),
            ("file watch start", "file_watch_start"),
            ("file picker", "file_pick"),
            ("file open_picked", "file_open_picked"),
            ("bg_request", "bg_request"),
            ("stream_on_demand", "stream_on_demand"),
            ("refresh_many", "refresh_many"),
            ("http progress option", "http_open_progress"),
            ("http stream length", "http_open_body_stream_len"),
            ("secrets opts write/delete/keys", "secret_key_make_opts"),
            ("platform handles struct", "PlatformHandles"),
        ],
    ));

    // Loopback-only TCP/UDP helpers must not live in the Laser S or Blood kits.
    for forbidden in [
        "exact_lsr_tcp_listen_loopback",
        "exact_lsr_udp_bind_loopback",
        "exact_lsr_sockets_supported",
    ] {
        if contains_ident(&laser_bridge, forbidden) || contains_ident(&laser_sdk, forbidden) {
            all_errors.push(format!(
                "Laser S: loopback-only socket helper `{forbidden}` must be removed from the kit"
            ));
        }
    }
    for forbidden in [
        "exact_bld_tcp_listen_loopback",
        "exact_bld_udp_bind_loopback",
        "exact_bld_sockets_supported",
    ] {
        if contains_ident(&blood_bridge, forbidden) || contains_ident(&blood_sdk, forbidden) {
            all_errors.push(format!(
                "Blood: loopback-only socket helper `{forbidden}` must be removed from the kit"
            ));
        }
    }

    assert!(
        all_errors.is_empty(),
        "C service/network API parity gaps ({}):\n  - {}",
        all_errors.len(),
        all_errors.join("\n  - ")
    );
}
