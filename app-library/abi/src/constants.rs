// Generated from app-library/tables/capabilities.toml (P15). Edit the table, never this file.

pub const VERSION: u32 = 1;

/// Cause of a request that belongs to the library rather than to a single call (LLP 1279.000 D3).
pub const SESSION: u64 = 0;

/// WebAssembly batch and memory limits derived from `capabilities.toml`.
/// Native hosts impose no batch or kept-table limit of Exact's own.
pub mod wasm_limit {
    /// The most records one WebAssembly batch of work holds. More ends the library, so split with EXACT_AGAIN.
    pub const RECORDS: usize = 4096;
    /// The most bytes of records and all views together in one WebAssembly batch.
    pub const BYTES: usize = 16777216;
    /// The most bytes one open WebAssembly library may keep at a time.
    pub const KEPT: usize = 268435456;
}

pub mod export {
    pub const SOURCE: u8 = 1;
    pub const FUNCTION: u8 = 2;
}

pub mod event {
    /// whether an earlier library failed
    pub const OPENED: u8 = 1;
    /// call, source, arguments, places of its views
    pub const CALL: u8 = 2;
    /// call. Nobody waits for it any more
    pub const DROPPED: u8 = 3;
    /// request, status, headers (list of [name, value]), place of the body
    pub const REPLY: u8 = 4;
    /// request, reason, EXACT_NET_ERR_* kind
    pub const REPLY_FAILED: u8 = 5;
    /// handle, whether Exact keeps it
    pub const KEPT: u8 = 6;
    /// wall_secs, wall_nanos, mono_secs, mono_nanos, list of 8 random u32 words for this turn
    pub const CLOCK: u8 = 20;
    /// timer id whose deadline arrived
    pub const TIMER_FIRED: u8 = 21;
    /// life kind (EXACT_LIFE_*), background task id or 0
    pub const LIFE: u8 = 22;
    /// request, ok, task id, optional remaining ms, error code, error message
    pub const LIFE_TASK_RESULT: u8 = 23;
    /// request, ok, optional data view place, metadata value, error code, error message
    pub const SECRET_RESULT: u8 = 24;
    /// request, ok, optional data view place, metadata value, error code, error message
    pub const FILE_RESULT: u8 = 25;
    /// watch id, change kind (EXACT_FILE_CHANGE_*), path
    pub const FILE_CHANGED: u8 = 26;
    /// request, ok, value, error code, error message
    pub const BG_RESULT: u8 = 27;
    /// request, ok, value, view places, error code, error message
    pub const PACKAGE_RESULT: u8 = 60;
    /// sub id, kind (EXACT_PKG_EVENT_*), payload value, view places, error code, error message
    pub const PACKAGE_EVENT: u8 = 61;
    /// request, ok, error code, error message
    pub const PLATFORM_MAIN_RESULT: u8 = 62;
    /// call, credits granted for an every-value stream
    pub const STREAM_DEMAND: u8 = 63;
    /// request, status, headers (list of [name, value])
    pub const HTTP_HEAD: u8 = 30;
    /// request, optional chunk view place, done (bool)
    pub const HTTP_CHUNK: u8 = 31;
    /// request, max_bytes
    pub const HTTP_BODY_WANT: u8 = 32;
    /// request, kind (EXACT_NET_ERR_*), reason
    pub const HTTP_FAILED: u8 = 33;
    /// request, bytes_written
    pub const HTTP_FILE_DONE: u8 = 34;
    /// request, ok, value, error code, error message
    pub const TRANSFER_RESULT: u8 = 35;
    /// transfer_id, event kind (EXACT_TRANSFER_EVENT_*), bytes_done, optional bytes_total, optional status, optional error, response headers, optional response body (base64)
    pub const TRANSFER_EVENT: u8 = 36;
    /// request, direction (0=upload, 1=download), bytes_done, optional bytes_total
    pub const HTTP_PROGRESS: u8 = 37;
    /// socket, protocol, headers (list of [name, value])
    pub const WS_OPENED: u8 = 40;
    /// socket, kind (EXACT_WS_*), optional payload view place. After an uncounted WS_READ, kind 0 carries a sequence of (u8 kind, u32 little-endian byte length, payload)
    pub const WS_MESSAGE: u8 = 41;
    /// socket, seq, ok, reason
    pub const WS_SENT: u8 = 42;
    /// socket, code, reason, clean
    pub const WS_CLOSED: u8 = 43;
    /// socket, kind (EXACT_NET_ERR_*), reason, optional status, headers (list of [name, value])
    pub const WS_FAILED: u8 = 44;
}

pub mod work {
    /// call, value
    pub const ANSWER: u8 = 1;
    /// call, code, message
    pub const FAIL: u8 = 2;
    /// call (or EXACT_SESSION), request, method, url, headers (list of [name, value]), place of the body or none, timeout in ms or none (0 means no limit)
    pub const SEND: u8 = 3;
    /// a handle from this turn's events
    pub const KEEP: u8 = 4;
    /// handle, once however often it was kept
    pub const RELEASE: u8 = 5;
    /// another turn, after the events that wait
    pub const AGAIN: u8 = 6;
    /// close this library, and open a new one at the next call. Of the same batch, only answers and failures still count
    pub const REOPEN: u8 = 7;
    /// call, place of the table
    pub const ANSWER_VIEW: u8 = 8;
    /// call, handle of a table Exact holds
    pub const ANSWER_HANDLE: u8 = 9;
    /// call (or EXACT_SESSION), timer id, delay seconds, delay nanoseconds (0..999999999)
    pub const TIMER_SET: u8 = 20;
    /// timer id to cancel
    pub const TIMER_CLEAR: u8 = 21;
    /// call (or EXACT_SESSION), request, task name
    pub const LIFE_BEGIN_TASK: u8 = 22;
    /// task id returned by EXACT_LIFE_TASK_RESULT
    pub const LIFE_END_TASK: u8 = 23;
    /// call (or EXACT_SESSION), request, action (EXACT_SECRET_*), key, optional data view place, options list
    pub const SECRET: u8 = 24;
    /// call (or EXACT_SESSION), request, action (EXACT_FILE_*), arg, optional data view place, extra value
    pub const FILE: u8 = 25;
    /// call (or EXACT_SESSION), request, action (EXACT_BG_*), task id, extra value
    pub const BG: u8 = 27;
    /// call (or EXACT_SESSION), request, package, operation, args value, view places
    pub const PACKAGE_CALL: u8 = 60;
    /// call (or EXACT_SESSION), sub id, package, event or stream name, args value, view places
    pub const PACKAGE_SUBSCRIBE: u8 = 61;
    /// sub id to cancel
    pub const PACKAGE_UNSUBSCRIBE: u8 = 62;
    /// call (or EXACT_SESSION), request, closure view place
    pub const PLATFORM_MAIN: u8 = 63;
    /// call, kind (EXACT_STREAM_*), capacity
    pub const STREAM_OPEN: u8 = 64;
    /// call, value
    pub const STREAM_EMIT: u8 = 65;
    /// call, view place, is_bytes
    pub const STREAM_EMIT_VIEW: u8 = 66;
    /// call, kept handle, is_bytes
    pub const STREAM_EMIT_HANDLE: u8 = 67;
    /// call
    pub const STREAM_END: u8 = 68;
    /// list of resource source names (empty refreshes all sources owned by this library)
    pub const REFRESH: u8 = 69;
    /// call (or EXACT_SESSION), request, method, url, headers (list of [name, value]), body_spec, response_spec, timeout in ms or none (0 means no limit), report_progress (bool)
    pub const HTTP_OPEN: u8 = 30;
    /// request to pull the next response chunk
    pub const HTTP_READ: u8 = 31;
    /// request, optional chunk view place, eof (bool)
    pub const HTTP_BODY_CHUNK: u8 = 32;
    /// request to cancel
    pub const HTTP_CANCEL: u8 = 33;
    /// call (or EXACT_SESSION), request, action (EXACT_TRANSFER_*), transfer id, extra value
    pub const TRANSFER: u8 = 34;
    /// call (or EXACT_SESSION), socket, url, headers (list of [name, value]), protocols (list of text)
    pub const WS_CONNECT: u8 = 40;
    /// socket, seq, kind (EXACT_WS_*), optional payload view place
    pub const WS_SEND: u8 = 41;
    /// socket, optional message count (omit for one read of complete messages)
    pub const WS_READ: u8 = 42;
    /// socket, code, reason
    pub const WS_CLOSE: u8 = 43;
}

pub mod tag {
    /// f64
    pub const NUMBER: u8 = 0;
    /// u8
    pub const BOOL: u8 = 1;
    /// u32 length, UTF-8
    pub const TEXT: u8 = 2;
    pub const UNIT: u8 = 3;
    pub const NONE: u8 = 4;
    /// a value
    pub const SOME: u8 = 5;
    /// u32 count, values
    pub const LIST: u8 = 6;
    /// u32 count, values
    pub const RECORD: u8 = 7;
}

pub mod life_kind {
    /// the app returned to the foreground
    pub const FOREGROUND: u8 = 1;
    /// the app moved to the background
    pub const BACKGROUND: u8 = 2;
    /// the system asked the app to release memory
    pub const MEMORY_WARNING: u8 = 3;
    /// the system is about to end a background task begun with EXACT_LIFE_BEGIN_TASK
    pub const TASK_EXPIRING: u8 = 4;
}

pub mod secret_action {
    /// read secret bytes by key
    pub const READ: u8 = 1;
    /// write secret bytes by key
    pub const WRITE: u8 = 2;
    /// delete a secret by key
    pub const DELETE: u8 = 3;
    /// create a hardware-backed asymmetric key pair
    pub const KEY_MAKE: u8 = 4;
    /// export the public key bytes and backing info
    pub const KEY_PUBLIC: u8 = 5;
    /// sign message bytes with the hardware key
    pub const KEY_SIGN: u8 = 6;
    /// decrypt ECIES ciphertext with the hardware key
    pub const KEY_DECRYPT: u8 = 7;
    /// derive a shared secret with a peer public key via ECDH
    pub const KEY_AGREE: u8 = 8;
    /// delete a hardware key by tag
    pub const KEY_DELETE: u8 = 9;
}

pub mod secret_accessible {
    /// available after first unlock; never leaves this device
    pub const AFTER_FIRST_UNLOCK_THIS_DEVICE_ONLY: u8 = 0;
    /// available after first unlock; may migrate in backups
    pub const AFTER_FIRST_UNLOCK: u8 = 1;
    /// available only while unlocked; never leaves this device
    pub const WHEN_UNLOCKED_THIS_DEVICE_ONLY: u8 = 2;
    /// available only while unlocked; may migrate in backups
    pub const WHEN_UNLOCKED: u8 = 3;
    /// requires a device passcode; never leaves this device
    pub const WHEN_PASSCODE_SET_THIS_DEVICE_ONLY: u8 = 4;
}

pub mod secret_unlock {
    /// no user authentication prompt
    pub const NONE: u8 = 0;
    /// biometry or device passcode
    pub const USER_PRESENCE: u8 = 1;
    /// any enrolled biometry
    pub const BIOMETRY_ANY: u8 = 2;
    /// current enrolled biometry set only
    pub const BIOMETRY_CURRENT_SET: u8 = 3;
    /// device passcode or PIN
    pub const DEVICE_PASSCODE: u8 = 4;
}

pub mod file_action {
    /// query app folder paths (data, caches, temp, shared, assets)
    pub const DIRS: u8 = 1;
    /// read a bundled read-only asset by relative path
    pub const ASSET: u8 = 2;
    /// ask the system picker for files or folders and return persisted tokens
    pub const PICK: u8 = 3;
    /// activate a persisted picked token into a usable path or detached file descriptor
    pub const OPEN_PICKED: u8 = 4;
    /// release an active picked handle
    pub const CLOSE_PICKED: u8 = 5;
    /// watch a file or folder for OS change notifications
    pub const WATCH_START: u8 = 6;
    /// stop an active file watcher
    pub const WATCH_STOP: u8 = 7;
    /// read a file from app-private storage (OPFS on web, data dir on native)
    pub const PRIVATE_READ: u8 = 8;
    /// write a file in app-private storage
    pub const PRIVATE_WRITE: u8 = 9;
    /// remove a file in app-private storage
    pub const PRIVATE_REMOVE: u8 = 10;
    /// list names in an app-private directory
    pub const PRIVATE_LIST: u8 = 11;
}

pub mod file_change {
    /// entry created
    pub const CREATED: u8 = 1;
    /// entry modified
    pub const MODIFIED: u8 = 2;
    /// entry removed
    pub const REMOVED: u8 = 3;
    /// entry renamed
    pub const RENAMED: u8 = 4;
    /// watcher overflowed; caller should rescan
    pub const RESCAN: u8 = 5;
}

pub mod bg_action {
    /// query host background work availability and lifetime
    pub const AVAILABILITY: u8 = 1;
    /// register a recurring background refresh or processing task
    pub const REGISTER: u8 = 2;
    /// request one-shot execution of a declared background task
    pub const REQUEST: u8 = 3;
    /// cancel and unregister a scheduled background task
    pub const UNREGISTER: u8 = 4;
}

pub mod pkg_event {
    /// one package event or stream item arrived
    pub const ITEM: u8 = 1;
    /// package event or stream ended cleanly
    pub const END: u8 = 2;
    /// package event or stream ended with an error
    pub const ERROR: u8 = 3;
}

pub mod platform_kind {
    /// hostless exact test session
    pub const HOSTLESS: u8 = 0;
    /// iOS UIKit host
    pub const IOS: u8 = 1;
    /// macOS AppKit host
    pub const MACOS: u8 = 2;
    /// Android Activity or Application host
    pub const ANDROID: u8 = 3;
    /// Windows Win32 host
    pub const WINDOWS: u8 = 4;
    /// Linux GTK4 host
    pub const LINUX: u8 = 5;
    /// Web browser host
    pub const WEB: u8 = 6;
    /// watchOS host
    pub const WATCHOS: u8 = 7;
}

pub mod stream_kind {
    /// latest-value stream coalesced to display frames without backpressure
    pub const LATEST: u8 = 1;
    /// every-value lossless stream with explicit consumer demand
    pub const EVERY: u8 = 2;
}

pub mod http_body_kind {
    /// no request body
    pub const NONE: u8 = 0;
    /// single in-memory view body
    pub const BYTES: u8 = 1;
    /// incremental body pushed with EXACT_HTTP_BODY_CHUNK
    pub const STREAM: u8 = 2;
    /// direct upload from a file path and byte range
    pub const FILE: u8 = 3;
}

pub mod http_response_kind {
    /// deliver response body chunks to the library on demand
    pub const STREAM: u8 = 0;
    /// write 2xx response body straight to a staged file path
    pub const FILE: u8 = 1;
}

pub mod transfer_action {
    /// start a background download to a file path
    pub const START_DOWNLOAD: u8 = 1;
    /// start a background upload from a file path
    pub const START_UPLOAD: u8 = 2;
    /// list active and recently finished background transfers
    pub const LIST: u8 = 3;
    /// cancel an active background transfer
    pub const CANCEL: u8 = 4;
    /// query the current status of one background transfer
    pub const STATUS: u8 = 5;
    /// remove a finished background transfer record and its persisted reply
    pub const FORGET: u8 = 6;
}

pub mod net_error_kind {
    /// unclassified network or transfer error
    pub const OTHER: u8 = 0;
    /// idle, total, connect, or close handshake timeout
    pub const TIMEOUT: u8 = 1;
    /// connection refused, reset, offline, or unreachable peer
    pub const NO_CONNECTION: u8 = 2;
    /// DNS name resolution failed
    pub const NAME_NOT_FOUND: u8 = 3;
    /// TLS certificate, trust, or handshake error
    pub const TLS: u8 = 4;
    /// outside app.json grants, local-network/metadata refusal, or non-local plain HTTP/WS
    pub const REFUSED_BY_GRANT: u8 = 5;
    /// cancelled by the author, call drop, or library close
    pub const CANCELLED: u8 = 6;
    /// HTTP status refusal (e.g. WebSocket handshake 401/503 or non-2xx background transfer)
    pub const HTTP_STATUS: u8 = 7;
    /// malformed URL, forbidden header, invalid close code/reason, or invalid file range
    pub const INVALID_INPUT: u8 = 8;
    /// malformed HTTP/WebSocket framing, invalid UTF-8 from peer, or redirect/size limit
    pub const PROTOCOL: u8 = 9;
    /// proof that no server has the request, or that the only one refused it with 401
    pub const UNSENT: u8 = 10;
}

pub mod transfer_event {
    /// bytes transferred updated
    pub const PROGRESS: u8 = 1;
    /// transfer finished with an HTTP status
    pub const COMPLETED: u8 = 2;
    /// transfer failed
    pub const FAILED: u8 = 3;
    /// transfer was cancelled
    pub const CANCELLED: u8 = 4;
}

pub mod ws_kind {
    /// UTF-8 text WebSocket message
    pub const TEXT: u8 = 1;
    /// binary WebSocket message
    pub const BINARY: u8 = 2;
    /// WebSocket ping frame
    pub const PING: u8 = 3;
    /// WebSocket pong frame
    pub const PONG: u8 = 4;
}
