//! What the transport of `exact:http` links, by what the bundle of an app asks for.

pub const APP_HTTP_STUB: &str = "@inline(__always) func installIbexHTTP(_ worker: UnsafeMutableRawPointer) -> UnsafeMutableRawPointer? { worker }\n";
pub const APP_HTTP_HEADER: &str = "bool exact_http_sender_install(void *, void *(*)(const uint8_t *, size_t, const uint8_t *, size_t, const void *, bool (*)(const void *, uint8_t, uint16_t, const uint8_t *, size_t)), void (*)(void *, bool));\n";

pub const LIBRARY_HTTP_STUB: &str = "@inline(__always) func installLibraryHTTP(_ worker: UnsafeMutableRawPointer) -> Bool { true }\n";
pub const LIBRARY_TRANSFERS_STUB: &str =
    "@inline(__always) func makeLibraryTransferHooks() -> ExactLibraryTransferHooks? { nil }\n";
pub const LIBRARY_TRANSFER_WAKE_HEADER: &str = "\
int32_t exact_library_transfer_wake(const void *, const ExactLibraryHttpHooks *, const ExactLibraryTransferHooks *, const uint8_t *, size_t, const uint8_t *, size_t, uint64_t);\n";
pub(super) fn background_session_delegate(out: &mut String, transfers: bool, modules: bool) {
    if !transfers && !modules {
        return;
    }
    out.push_str(
        r#"extension AppDelegate {
  func application(
    _ application: UIApplication,
    handleEventsForBackgroundURLSession identifier: String,
    completionHandler: @escaping () -> Void
  ) {
"#,
    );
    if transfers {
        out.push_str(r#"    if identifier == defaultLibraryTransferIdentifier() {
      _ = exactHandleLibraryTransferEvents(self, identifier: identifier, completionHandler: completionHandler)
      return
    }
"#);
    }
    if modules {
        out.push_str(
            r#"    var available = true
    var pending: (() -> Void)? = completionHandler
    let claim: @MainActor () -> (@MainActor () -> Void)? = {
      guard available else { return nil }
      available = false
      return {
        let finish = pending
        pending = nil
        finish?()
      }
    }
    NotificationCenter.default.post(
      name: .init("ExactBackgroundURLSession"), object: identifier, userInfo: ["claim": claim])
    claim()?()
"#,
        );
    } else {
        out.push_str("    completionHandler()\n");
    }
    out.push_str("  }\n}\n");
}

pub const LIBRARY_TRANSFER_EVENTS: &str = "\
import Foundation\n\
func exactHandleLibraryTransferEvents(_ owner: AnyObject, identifier: String, completionHandler: @escaping () -> Void) -> () -> Void {\n\
    exactHandleLibraryBackgroundURLSession(\n\
      owner,\n\
      identifier: identifier,\n\
      completionHandler: completionHandler,\n\
      wakeLibrary: { sessionId, _, done in\n\
        DispatchQueue.global(qos: .utility).async {\n\
          defer { done() }\n\
          guard let libs = loadAppCodeLibraries(), var tHooks = makeLibraryTransferHooks() else { return }\n\
          var hHooks = makeLibraryHttpHooks()\n\
          let dataDir = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first?.path ?? NSTemporaryDirectory()\n\
          let idBytes = Array(sessionId.utf8)\n\
          let dataBytes = Array(dataDir.utf8)\n\
          withUnsafePointer(to: &hHooks) { hPtr in\n\
            withUnsafePointer(to: &tHooks) { tPtr in\n\
              idBytes.withUnsafeBufferPointer { idBuf in\n\
                dataBytes.withUnsafeBufferPointer { dataBuf in\n\
                  _ = exact_library_transfer_wake(libs, hPtr, tPtr, idBuf.baseAddress, idBuf.count, dataBuf.baseAddress, dataBuf.count, 25_000)\n\
                }\n\
              }\n\
            }\n\
          }\n\
        }\n\
      }\n\
    )\n\
}\n";
pub const LIBRARY_HTTP_HEADER: &str = "\
typedef struct ExactLibraryHttpHooks {\n\
  void *(*open)(void *, void (*)(void *, uint64_t, uint8_t, uint16_t, const uint8_t *, size_t, uint64_t), void (*)(void *));\n\
  void (*start)(void *, uint64_t, const uint8_t *, size_t, uint8_t, const uint8_t *, size_t, uint64_t, int64_t, uint8_t, const uint8_t *, size_t, uint8_t, uint64_t);\n\
  void (*read_next)(void *, uint64_t);\n\
  void (*push_body)(void *, uint64_t, const uint8_t *, size_t, bool);\n\
  void (*cancel)(void *, uint64_t);\n\
  void (*close)(void *);\n\
} ExactLibraryHttpHooks;\n\
typedef struct ExactLibraryTransferHooks {\n\
  void *(*open)(const uint8_t *, size_t, const uint8_t *, size_t, void *, void (*)(void *, const uint8_t *, size_t), void (*)(void *));\n\
  void (*start)(void *, const uint8_t *, size_t, void *, void (*)(void *, bool, const uint8_t *, size_t));\n\
  void (*list)(void *, void *, void (*)(void *, bool, const uint8_t *, size_t));\n\
  void (*status)(void *, const uint8_t *, size_t, void *, void (*)(void *, bool, const uint8_t *, size_t));\n\
  bool (*cancel)(void *, const uint8_t *, size_t);\n\
  bool (*forget)(void *, const uint8_t *, size_t);\n\
  void (*close)(void *);\n\
} ExactLibraryTransferHooks;\n\
bool exact_library_http_install(void *, const ExactLibraryHttpHooks *, const ExactLibraryTransferHooks *, const uint8_t *, size_t, const uint8_t *, size_t);\n";

pub const LIBRARY_SOCKETS_STUB: &str = "@inline(__always) func installLibrarySockets(_ worker: UnsafeMutableRawPointer) -> Bool { true }\n";
pub const LIBRARY_SOCKETS_HEADER: &str = "\
typedef struct ExactLibrarySocketsHooks {\n\
  void *(*open)(void *, void (*)(void *, uint64_t, uint8_t, uint64_t, uint16_t, const uint8_t *, size_t, const uint8_t *, size_t), void (*)(void *));\n\
  void (*connect)(void *, uint64_t, const uint8_t *, size_t);\n\
  void (*send)(void *, uint64_t, uint64_t, uint8_t, const uint8_t *, size_t);\n\
  void (*read)(void *, uint64_t, uint32_t);\n\
  void (*close_socket)(void *, uint64_t, uint16_t, const uint8_t *, size_t);\n\
  void (*drop_socket)(void *, uint64_t);\n\
  void (*close_pool)(void *);\n\
} ExactLibrarySocketsHooks;\n\
bool exact_library_sockets_install(void *, const ExactLibrarySocketsHooks *);\n";

pub const LIBRARY_SERVICES_STUB: &str = "\
@inline(__always) func installLibraryServices(_ worker: UnsafeMutableRawPointer, _ presenter: AnyObject?) -> AnyObject? { NSNull() }\n\
@inline(__always) func closeLibraryServices(_ services: AnyObject?) {}\n";

pub const LIBRARY_STREAMS_STUB: &str = "\
@inline(__always) func makeLibraryStreamPacer(_ presenter: AnyObject?) -> AnyObject? { nil }\n\
@inline(__always) func scheduleLibraryStreamFrame(_ pacer: AnyObject?, _ worker: UnsafeMutableRawPointer, _ flush: @escaping @MainActor () -> Bool) {}\n\
@inline(__always) func cancelLibraryStreamFrame(_ pacer: AnyObject?) {}\n\
@inline(__always) func pumpLibraryStreamFrame(_ worker: UnsafeMutableRawPointer, _ session: UnsafeMutableRawPointer) -> Bool { true }\n\
@inline(__always) func hasPendingLibraryLatestStream(_ worker: UnsafeMutableRawPointer) -> Bool { false }\n";

pub fn library_streams_header(collection: bool) -> &'static str {
    if collection {
        "bool exact_mac_calls_has_pending_latest(void *);\n\
         bool exact_origin_app_calls_pump_frame(void *, void *) __attribute__((swift_name(\"exact_mac_calls_pump_frame(_:_:)\")));\n"
    } else {
        "bool exact_mac_calls_has_pending_latest(void *);\n\
         bool exact_mac_calls_pump_frame(void *, void *);\n"
    }
}

pub const LIBRARY_BG_OP_STUB: &str = "\
@inline(__always) func exactLibraryBackgroundOp(_ host: AnyObject?, _ action: UInt8, _ taskId: String, _ kind: String, _ source: String, _ earliestMs: Int64, _ reqNet: Bool, _ reqPower: Bool) -> String? { \"Add background_tasks to app.json to schedule background work\" }\n";

/// Emits the Swift expression calling `exact_library_background_run` with the exact optional
/// network hooks linked into the app (`P9`, `P11`): HTTP + optional transfers (when `library_http`,
/// with `makeLibraryTransferHooks()` returning `nil` via stub when transfers are unused) and
/// WebSockets (only when `library_sockets`).
pub fn emit_library_background_run_call(
    library_http: bool,
    library_sockets: bool,
    prefix_args: &str,
    suffix_args: &str,
) -> String {
    match (library_http, library_sockets) {
        (true, true) => format!(
            "      var httpHooks = makeLibraryHttpHooks()\n\
             \x20     var socketsHooks = makeLibrarySocketsHooks()\n\
             \x20     return exactWithAppleFolders(appGroupId: exactLibraryAppGroupId()) {{ folders in\n\
             \x20       withUnsafePointer(to: &httpHooks) {{ httpPtr in\n\
             \x20         withUnsafePointer(to: &socketsHooks) {{ socketsPtr in\n\
             \x20           let runWithTransfers: (UnsafeRawPointer?) -> Int32 = {{ transferPtr in\n\
             \x20             exact_library_background_run(\n\
             \x20               {prefix_args},\n\
             \x20               UnsafeRawPointer(httpPtr), transferPtr, UnsafeRawPointer(socketsPtr),\n\
             \x20               {suffix_args})\n\
             \x20           }}\n\
             \x20           if var transferHooks = makeLibraryTransferHooks() {{\n\
             \x20             return withUnsafePointer(to: &transferHooks) {{ runWithTransfers(UnsafeRawPointer($0)) }}\n\
             \x20           }}\n\
             \x20           return runWithTransfers(nil)\n\
             \x20         }}\n\
             \x20       }}\n\
             \x20     }}"
        ),
        (true, false) => format!(
            "      var httpHooks = makeLibraryHttpHooks()\n\
             \x20     return exactWithAppleFolders(appGroupId: exactLibraryAppGroupId()) {{ folders in\n\
             \x20       withUnsafePointer(to: &httpHooks) {{ httpPtr in\n\
             \x20         let runWithTransfers: (UnsafeRawPointer?) -> Int32 = {{ transferPtr in\n\
             \x20           exact_library_background_run(\n\
             \x20             {prefix_args},\n\
             \x20             UnsafeRawPointer(httpPtr), transferPtr, nil,\n\
             \x20             {suffix_args})\n\
             \x20         }}\n\
             \x20         if var transferHooks = makeLibraryTransferHooks() {{\n\
             \x20           return withUnsafePointer(to: &transferHooks) {{ runWithTransfers(UnsafeRawPointer($0)) }}\n\
             \x20         }}\n\
             \x20         return runWithTransfers(nil)\n\
             \x20       }}\n\
             \x20     }}"
        ),
        (false, true) => format!(
            "      var socketsHooks = makeLibrarySocketsHooks()\n\
             \x20     return exactWithAppleFolders(appGroupId: exactLibraryAppGroupId()) {{ folders in\n\
             \x20       withUnsafePointer(to: &socketsHooks) {{ socketsPtr in\n\
             \x20         exact_library_background_run(\n\
             \x20           {prefix_args},\n\
             \x20           nil, nil, UnsafeRawPointer(socketsPtr),\n\
             \x20           {suffix_args})\n\
             \x20       }}\n\
             \x20     }}"
        ),
        (false, false) => format!(
            "      return exactWithAppleFolders(appGroupId: exactLibraryAppGroupId()) {{ folders in\n\
             \x20       exact_library_background_run(\n\
             \x20         {prefix_args},\n\
             \x20         nil, nil, nil,\n\
             \x20         {suffix_args})\n\
             \x20     }}"
        ),
    }
}

pub const LIBRARY_SERVICES_HEADER: &str = "\
typedef struct ExactAppleServicesHooks {\n\
  void (*release_host)(void *);\n\
  bool (*begin_task)(void *, const uint8_t *, size_t, void *, void (*)(void *, bool, uint64_t), uint64_t *, int64_t *);\n\
  void (*end_task)(void *, uint64_t);\n\
  const void *(*make_la_context)(void *, uint64_t, uint64_t, uint8_t, const uint8_t *, size_t);\n\
  void (*cancel_la)(void *, uint64_t, uint64_t);\n\
  void (*pick_files)(void *, uint64_t, uint64_t, bool, bool, bool, const uint8_t *, size_t, void *, void (*)(void *, bool, const uint8_t *, size_t));\n\
  void (*cancel_pick)(void *, uint64_t, uint64_t);\n\
  bool (*open_picked)(void *, const uint8_t *, size_t, bool, uint64_t *, void *, void (*)(void *, bool, const uint8_t *, size_t));\n\
  void (*release_picked)(void *, uint64_t);\n\
  bool (*bg_op)(void *, uint8_t, const uint8_t *, size_t, const uint8_t *, size_t, const uint8_t *, size_t, int64_t, bool, bool, void *, void (*)(void *, bool, const uint8_t *, size_t));\n\
  void (*platform_main)(void *, void *, void (*)(void *, uint8_t, const void *, const void *, const void *, const void *), void (*)(void *), void *, void (*)(void *, bool, const uint8_t *, size_t));\n\
} ExactAppleServicesHooks;\n\
typedef struct ExactAppleFolders {\n\
  const uint8_t *data; size_t data_len;\n\
  const uint8_t *caches; size_t caches_len;\n\
  const uint8_t *temp; size_t temp_len;\n\
  const uint8_t *shared; size_t shared_len;\n\
  const uint8_t *assets; size_t assets_len;\n\
} ExactAppleFolders;\n\
void *exact_library_services_install(void *, void *, const ExactAppleServicesHooks *, const ExactAppleFolders *, const uint8_t *, size_t);\n\
void exact_library_push_life(void *, uint8_t, uint64_t);\n\
void exact_library_life_free(void *);\n\
int32_t exact_library_background_run(const uint8_t *, size_t, const void *, const uint8_t *, size_t, const uint8_t *, size_t, uint64_t, void *, const ExactAppleFolders *, const uint8_t *, size_t, const void *, const void *, const void *, void *, void (*)(void *, const uint8_t *, size_t));\n\
void *exact_library_background_cancel_new(void);\n\
void exact_library_background_cancel_trigger(void *);\n\
void exact_library_background_cancel_free(void *);\n";

pub(super) const WAKE_HTTP_HEADER: &str = "void *exact_wake_http_install(void *, const uint8_t *, size_t, void *(*)(const uint8_t *, size_t, const uint8_t *, size_t, const void *, bool (*)(const void *, uint8_t, uint16_t, const uint8_t *, size_t)), void (*)(void *, bool));\n\
void exact_wake_http_cancel(void *);\n\
void exact_wake_http_free(void *);\n";

/// Only data actors can read a response without a file destination.
pub fn http_reader_link(actor: bool) -> &'static str {
    if actor {
        "@inline(__always) func ibexReadsBody(_ head: [String]) -> Bool { head.first == \"stream\" }\n"
    } else {
        "@inline(__always) func ibexReadsBody(_ head: [String]) -> Bool { false }\n"
    }
}

pub fn app_http(ibc: Option<&[u8]>) -> bool {
    ibc.is_some_and(|bytes| exact_js_ibex::fetch_grants(bytes).is_ok_and(|lines| !lines.is_empty()))
}

pub fn app_direct(ibc: Option<&[u8]>) -> bool {
    ibc.is_some_and(|bytes| exact_js_ibex::has_direct_trailer(bytes).unwrap_or(false))
}

/// `HttpSender.swift` calls the installer. An app that sends no file gets the empty one.
pub const APP_UPLOAD_STUB: &str =
    "@inline(__always) func installIbexUpload(_ worker: UnsafeMutableRawPointer) {}\n";
pub const APP_UPLOAD_HEADER: &str = "void exact_http_upload_install(void *, int32_t (*)(const uint8_t *, size_t), void *(*)(const uint8_t *, size_t, int32_t, uint64_t, uint64_t, const void *, bool (*)(const void *, uint8_t, uint16_t, const uint8_t *, size_t)));\n";

/// The same for an app that saves no reply in a file.
pub const APP_DOWNLOAD_STUB: &str =
    "@inline(__always) func installIbexDownload(_ worker: UnsafeMutableRawPointer) {}\n";
pub const APP_DOWNLOAD_HEADER: &str = "void exact_http_download_install(void *, const uint8_t *, size_t, void *(*)(const uint8_t *, size_t, const uint8_t *, size_t, const void *, bool (*)(const void *, uint8_t, uint16_t, const uint8_t *, size_t)));\n";

/// The TypeScript build keeps an `fs.read` line only for a bundle that names `exactBodyFrom`.
pub fn app_upload(ibc: Option<&[u8]>) -> bool {
    names_files(ibc, "fs.read ")
}

/// It keeps an `fs.write` line only for one that names `exactBodyTo`.
pub fn app_download(ibc: Option<&[u8]>) -> bool {
    names_files(ibc, "fs.write ")
}

/// The empty installer of an app whose actor opens no WebSocket.
pub const APP_SOCKET_STUB: &str =
    "@inline(__always) func installIbexSockets(_ worker: UnsafeMutableRawPointer) {}\n";
pub const APP_SOCKET_HEADER: &str = "void exact_actor_socket_install(void *, void *(*)(const uint8_t *, size_t, const void *, void (*)(const void *, uint8_t, uint16_t, const uint8_t *, size_t)), void (*)(void *, uint8_t, uint16_t, const uint8_t *, size_t));\n";

/// The TypeScript build keeps a `net.websocket` line only for an actor that names `WebSocket`. A
/// precompiled `app.ibc` can have one in an app whose `actor` names no source.
pub fn app_socket(ibc: Option<&[u8]>, actor: &[String]) -> bool {
    !actor.is_empty()
        && ibc.is_some_and(|bytes| {
            exact_js_ibex::socket_grants(bytes).is_ok_and(|lines| !lines.is_empty())
        })
}

fn names_files(ibc: Option<&[u8]>, grant: &str) -> bool {
    ibc.is_some_and(|bytes| {
        exact_js_ibex::fetch_grants(bytes)
            .is_ok_and(|lines| lines.iter().any(|line| line.starts_with(grant)))
    })
}
