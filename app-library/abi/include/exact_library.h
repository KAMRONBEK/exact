/* The interface between Exact and a library of an app's code (LLP 1279 D1).
 *
 * A batch is one list in the plan's value encoding, and each record in it is a list that starts
 * with a number from the enums below. Every number in the encoding is little-endian. */
#ifndef EXACT_LIBRARY_H
#define EXACT_LIBRARY_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct {
    const uint8_t *data;
    size_t length;
} exact_bytes;

typedef struct {
    uint64_t handle; /* 0 in work: Exact copies; nonzero in work: Exact borrows until drop_view(handle) */
    exact_bytes bytes;
} exact_view;

typedef struct {
    exact_bytes records;
    const exact_view *views;
    size_t view_count;
} exact_batch;

typedef struct {
    uint64_t opening; /* never used twice for one context */
    void *context;    /* valid until the process ends */
    /* Any thread can call it at any time. The turn that follows sees what the thread wrote. */
    void (*wake)(void *context, uint64_t opening);
} exact_host;

typedef struct {
    uint32_t version; /* EXACT_LIBRARY_VERSION */
    uint32_t size;    /* sizeof(exact_library) */
    exact_bytes exports;          /* a list of [kind, name, digest of the types] */
    const void *const *functions; /* the direct ones, in the order of exports */
    size_t function_count;
    void *(*open)(const exact_host *host);
    int32_t (*turn)(void *app, const exact_batch *events, exact_batch *work);
    void (*release)(void *app);
    void (*close)(void *app);
    /* Called from any thread, also after close, once for each work view with a nonzero handle:
     * twice for a handle that two views carry. Null when the library only gives handle 0. */
    void (*drop_view)(uint64_t handle);
} exact_library;

/* What a language needs from the system. Null except on Android. Valid until the process ends. */
typedef struct {
    void *java_vm;      /* JavaVM * */
    void *class_loader; /* a global reference to the app's own */
} exact_platform;

/* The one function that a library exports, as exact_library_<name>. */
typedef const exact_library *exact_library_entry(const exact_platform *platform);

/* One argument slot passed by address to a synchronous direct function (LLP 1279 D1). */
typedef union {
    exact_view view;
    exact_bytes bytes;
    double number;
    uint8_t boolean;
} exact_direct_arg;

/* Calling convention of build-generated direct functions (0 = ok, non-zero = exception). */
typedef int32_t (*exact_direct_fn)(const exact_direct_arg *args, void *out);

/* Borrowed host handles passed to an exact_main_fn callback running on the host's main thread.
 * Every handle pointer in this struct is valid ONLY while exact_main_fn is executing; never retain,
 * copy out, or use any handle after the callback returns. */
typedef struct {
    uint32_t size;          /* sizeof(exact_platform_handles) */
    uint32_t platform_kind; /* EXACT_PLATFORM_* */
    /* Android: JavaVM *, class loader jobject, Application jobject, current Activity jobject (or NULL). */
    void *java_vm;
    void *class_loader;
    void *android_application;
    void *android_activity;
    /* iOS: unretained UIWindowScene *, UIWindow *, UIViewController * (NULL when absent). */
    void *ios_window_scene;
    void *ios_window;
    void *ios_view_controller;
    /* macOS: unretained NSWindow * (NULL when absent). */
    void *macos_window;
    /* Windows: HWND (NULL when absent). */
    void *windows_hwnd;
    /* Linux: GtkWindow * (NULL when absent). */
    void *linux_gtk_window;
    /* watchOS: borrowed WKApplication and WKInterfaceDevice. */
    void *watchos_application;
    void *watchos_device;
} exact_platform_handles;

/* Callback executed on the host's main thread. Borrowed handles in `handles` expire on return. */
typedef void (*exact_main_fn)(void *user_data, const exact_platform_handles *handles);
/* Destructor invoked once if the main-thread request is cancelled or refused before `run` executes. */
typedef void (*exact_main_drop_fn)(void *user_data);

/* Payload carried inside the handle-0 view of an EXACT_PLATFORM_MAIN work record. */
typedef struct {
    exact_main_fn run;
    exact_main_drop_fn drop_ctx;
    void *user_data;
} exact_main_closure;

/* BEGIN GENERATED FROM app-library/tables/capabilities.toml (P15) */
#define EXACT_LIBRARY_VERSION 1
#define EXACT_SESSION 0 /* Cause of a request that belongs to the library rather than to a single call (LLP 1279.000 D3). */

#ifdef __wasm__
#define EXACT_WASM_RECORDS 4096 /* The most records one WebAssembly batch of work holds. More ends the library, so split with EXACT_AGAIN. */
#define EXACT_WASM_BYTES 16777216 /* The most bytes of records and all views together in one WebAssembly batch. */
#define EXACT_WASM_KEPT_BYTES 268435456 /* The most bytes one open WebAssembly library may keep at a time. */
#endif

enum {
    EXACT_EXPORT_SOURCE = 1,
    EXACT_EXPORT_FUNCTION = 2
};

enum {
    EXACT_OPENED = 1, /* whether an earlier library failed */
    EXACT_CALL = 2, /* call, source, arguments, places of its views */
    EXACT_DROPPED = 3, /* call. Nobody waits for it any more */
    EXACT_REPLY = 4, /* request, status, headers (list of [name, value]), place of the body */
    EXACT_REPLY_FAILED = 5, /* request, reason, EXACT_NET_ERR_* kind */
    EXACT_KEPT = 6, /* handle, whether Exact keeps it */
    EXACT_CLOCK = 20, /* wall_secs, wall_nanos, mono_secs, mono_nanos, list of 8 random u32 words for this turn */
    EXACT_TIMER_FIRED = 21, /* timer id whose deadline arrived */
    EXACT_LIFE = 22, /* life kind (EXACT_LIFE_*), background task id or 0 */
    EXACT_LIFE_TASK_RESULT = 23, /* request, ok, task id, optional remaining ms, error code, error message */
    EXACT_SECRET_RESULT = 24, /* request, ok, optional data view place, metadata value, error code, error message */
    EXACT_FILE_RESULT = 25, /* request, ok, optional data view place, metadata value, error code, error message */
    EXACT_FILE_CHANGED = 26, /* watch id, change kind (EXACT_FILE_CHANGE_*), path */
    EXACT_BG_RESULT = 27, /* request, ok, value, error code, error message */
    EXACT_PACKAGE_RESULT = 60, /* request, ok, value, view places, error code, error message */
    EXACT_PACKAGE_EVENT = 61, /* sub id, kind (EXACT_PKG_EVENT_*), payload value, view places, error code, error message */
    EXACT_PLATFORM_MAIN_RESULT = 62, /* request, ok, error code, error message */
    EXACT_STREAM_DEMAND = 63, /* call, credits granted for an every-value stream */
    EXACT_HTTP_HEAD = 30, /* request, status, headers (list of [name, value]) */
    EXACT_HTTP_CHUNK = 31, /* request, optional chunk view place, done (bool) */
    EXACT_HTTP_BODY_WANT = 32, /* request, max_bytes */
    EXACT_HTTP_FAILED = 33, /* request, kind (EXACT_NET_ERR_*), reason */
    EXACT_HTTP_FILE_DONE = 34, /* request, bytes_written */
    EXACT_TRANSFER_RESULT = 35, /* request, ok, value, error code, error message */
    EXACT_TRANSFER_EVENT = 36, /* transfer_id, event kind (EXACT_TRANSFER_EVENT_*), bytes_done, optional bytes_total, optional status, optional error, response headers, optional response body (base64) */
    EXACT_HTTP_PROGRESS = 37, /* request, direction (0=upload, 1=download), bytes_done, optional bytes_total */
    EXACT_WS_OPENED = 40, /* socket, protocol, headers (list of [name, value]) */
    EXACT_WS_MESSAGE = 41, /* socket, kind (EXACT_WS_*), optional payload view place. After an uncounted WS_READ, kind 0 carries a sequence of (u8 kind, u32 little-endian byte length, payload) */
    EXACT_WS_SENT = 42, /* socket, seq, ok, reason */
    EXACT_WS_CLOSED = 43, /* socket, code, reason, clean */
    EXACT_WS_FAILED = 44 /* socket, kind (EXACT_NET_ERR_*), reason, optional status, headers (list of [name, value]) */
};

enum {
    EXACT_ANSWER = 1, /* call, value */
    EXACT_FAIL = 2, /* call, code, message */
    EXACT_SEND = 3, /* call (or EXACT_SESSION), request, method, url, headers (list of [name, value]), place of the body or none, timeout in ms or none (0 means no limit) */
    EXACT_KEEP = 4, /* a handle from this turn's events */
    EXACT_RELEASE = 5, /* handle, once however often it was kept */
    EXACT_AGAIN = 6, /* another turn, after the events that wait */
    EXACT_REOPEN = 7, /* close this library, and open a new one at the next call. Of the same batch, only answers and failures still count */
    EXACT_ANSWER_VIEW = 8, /* call, place of the table */
    EXACT_ANSWER_HANDLE = 9, /* call, handle of a table Exact holds */
    EXACT_TIMER_SET = 20, /* call (or EXACT_SESSION), timer id, delay seconds, delay nanoseconds (0..999999999) */
    EXACT_TIMER_CLEAR = 21, /* timer id to cancel */
    EXACT_LIFE_BEGIN_TASK = 22, /* call (or EXACT_SESSION), request, task name */
    EXACT_LIFE_END_TASK = 23, /* task id returned by EXACT_LIFE_TASK_RESULT */
    EXACT_SECRET = 24, /* call (or EXACT_SESSION), request, action (EXACT_SECRET_*), key, optional data view place, options list */
    EXACT_FILE = 25, /* call (or EXACT_SESSION), request, action (EXACT_FILE_*), arg, optional data view place, extra value */
    EXACT_BG = 27, /* call (or EXACT_SESSION), request, action (EXACT_BG_*), task id, extra value */
    EXACT_PACKAGE_CALL = 60, /* call (or EXACT_SESSION), request, package, operation, args value, view places */
    EXACT_PACKAGE_SUBSCRIBE = 61, /* call (or EXACT_SESSION), sub id, package, event or stream name, args value, view places */
    EXACT_PACKAGE_UNSUBSCRIBE = 62, /* sub id to cancel */
    EXACT_PLATFORM_MAIN = 63, /* call (or EXACT_SESSION), request, closure view place */
    EXACT_STREAM_OPEN = 64, /* call, kind (EXACT_STREAM_*), capacity */
    EXACT_STREAM_EMIT = 65, /* call, value */
    EXACT_STREAM_EMIT_VIEW = 66, /* call, view place, is_bytes */
    EXACT_STREAM_EMIT_HANDLE = 67, /* call, kept handle, is_bytes */
    EXACT_STREAM_END = 68, /* call */
    EXACT_REFRESH = 69, /* list of resource source names (empty refreshes all sources owned by this library) */
    EXACT_HTTP_OPEN = 30, /* call (or EXACT_SESSION), request, method, url, headers (list of [name, value]), body_spec, response_spec, timeout in ms or none (0 means no limit), report_progress (bool) */
    EXACT_HTTP_READ = 31, /* request to pull the next response chunk */
    EXACT_HTTP_BODY_CHUNK = 32, /* request, optional chunk view place, eof (bool) */
    EXACT_HTTP_CANCEL = 33, /* request to cancel */
    EXACT_TRANSFER = 34, /* call (or EXACT_SESSION), request, action (EXACT_TRANSFER_*), transfer id, extra value */
    EXACT_WS_CONNECT = 40, /* call (or EXACT_SESSION), socket, url, headers (list of [name, value]), protocols (list of text) */
    EXACT_WS_SEND = 41, /* socket, seq, kind (EXACT_WS_*), optional payload view place */
    EXACT_WS_READ = 42, /* socket, optional message count (omit for one read of complete messages) */
    EXACT_WS_CLOSE = 43 /* socket, code, reason */
};

enum {
    EXACT_NUMBER = 0, /* f64 */
    EXACT_BOOL = 1, /* u8 */
    EXACT_TEXT = 2, /* u32 length, UTF-8 */
    EXACT_UNIT = 3,
    EXACT_NONE = 4,
    EXACT_SOME = 5, /* a value */
    EXACT_LIST = 6, /* u32 count, values */
    EXACT_RECORD = 7 /* u32 count, values */
};

enum {
    EXACT_LIFE_FOREGROUND = 1, /* the app returned to the foreground */
    EXACT_LIFE_BACKGROUND = 2, /* the app moved to the background */
    EXACT_LIFE_MEMORY_WARNING = 3, /* the system asked the app to release memory */
    EXACT_LIFE_TASK_EXPIRING = 4 /* the system is about to end a background task begun with EXACT_LIFE_BEGIN_TASK */
};

enum {
    EXACT_SECRET_READ = 1, /* read secret bytes by key */
    EXACT_SECRET_WRITE = 2, /* write secret bytes by key */
    EXACT_SECRET_DELETE = 3, /* delete a secret by key */
    EXACT_SECRET_KEY_MAKE = 4, /* create a hardware-backed asymmetric key pair */
    EXACT_SECRET_KEY_PUBLIC = 5, /* export the public key bytes and backing info */
    EXACT_SECRET_KEY_SIGN = 6, /* sign message bytes with the hardware key */
    EXACT_SECRET_KEY_DECRYPT = 7, /* decrypt ECIES ciphertext with the hardware key */
    EXACT_SECRET_KEY_AGREE = 8, /* derive a shared secret with a peer public key via ECDH */
    EXACT_SECRET_KEY_DELETE = 9 /* delete a hardware key by tag */
};

enum {
    EXACT_SECRET_AFTER_FIRST_UNLOCK_THIS_DEVICE_ONLY = 0, /* available after first unlock; never leaves this device */
    EXACT_SECRET_AFTER_FIRST_UNLOCK = 1, /* available after first unlock; may migrate in backups */
    EXACT_SECRET_WHEN_UNLOCKED_THIS_DEVICE_ONLY = 2, /* available only while unlocked; never leaves this device */
    EXACT_SECRET_WHEN_UNLOCKED = 3, /* available only while unlocked; may migrate in backups */
    EXACT_SECRET_WHEN_PASSCODE_SET_THIS_DEVICE_ONLY = 4 /* requires a device passcode; never leaves this device */
};

enum {
    EXACT_SECRET_UNLOCK_NONE = 0, /* no user authentication prompt */
    EXACT_SECRET_UNLOCK_USER_PRESENCE = 1, /* biometry or device passcode */
    EXACT_SECRET_UNLOCK_BIOMETRY_ANY = 2, /* any enrolled biometry */
    EXACT_SECRET_UNLOCK_BIOMETRY_CURRENT_SET = 3, /* current enrolled biometry set only */
    EXACT_SECRET_UNLOCK_DEVICE_PASSCODE = 4 /* device passcode or PIN */
};

enum {
    EXACT_FILE_DIRS = 1, /* query app folder paths (data, caches, temp, shared, assets) */
    EXACT_FILE_ASSET = 2, /* read a bundled read-only asset by relative path */
    EXACT_FILE_PICK = 3, /* ask the system picker for files or folders and return persisted tokens */
    EXACT_FILE_OPEN_PICKED = 4, /* activate a persisted picked token into a usable path or detached file descriptor */
    EXACT_FILE_CLOSE_PICKED = 5, /* release an active picked handle */
    EXACT_FILE_WATCH_START = 6, /* watch a file or folder for OS change notifications */
    EXACT_FILE_WATCH_STOP = 7, /* stop an active file watcher */
    EXACT_FILE_PRIVATE_READ = 8, /* read a file from app-private storage (OPFS on web, data dir on native) */
    EXACT_FILE_PRIVATE_WRITE = 9, /* write a file in app-private storage */
    EXACT_FILE_PRIVATE_REMOVE = 10, /* remove a file in app-private storage */
    EXACT_FILE_PRIVATE_LIST = 11 /* list names in an app-private directory */
};

enum {
    EXACT_FILE_CHANGE_CREATED = 1, /* entry created */
    EXACT_FILE_CHANGE_MODIFIED = 2, /* entry modified */
    EXACT_FILE_CHANGE_REMOVED = 3, /* entry removed */
    EXACT_FILE_CHANGE_RENAMED = 4, /* entry renamed */
    EXACT_FILE_CHANGE_RESCAN = 5 /* watcher overflowed; caller should rescan */
};

enum {
    EXACT_BG_AVAILABILITY = 1, /* query host background work availability and lifetime */
    EXACT_BG_REGISTER = 2, /* register a recurring background refresh or processing task */
    EXACT_BG_REQUEST = 3, /* request one-shot execution of a declared background task */
    EXACT_BG_UNREGISTER = 4 /* cancel and unregister a scheduled background task */
};

enum {
    EXACT_PKG_EVENT_ITEM = 1, /* one package event or stream item arrived */
    EXACT_PKG_EVENT_END = 2, /* package event or stream ended cleanly */
    EXACT_PKG_EVENT_ERROR = 3 /* package event or stream ended with an error */
};

enum {
    EXACT_PLATFORM_HOSTLESS = 0, /* hostless exact test session */
    EXACT_PLATFORM_IOS = 1, /* iOS UIKit host */
    EXACT_PLATFORM_MACOS = 2, /* macOS AppKit host */
    EXACT_PLATFORM_ANDROID = 3, /* Android Activity or Application host */
    EXACT_PLATFORM_WINDOWS = 4, /* Windows Win32 host */
    EXACT_PLATFORM_LINUX = 5, /* Linux GTK4 host */
    EXACT_PLATFORM_WEB = 6, /* Web browser host */
    EXACT_PLATFORM_WATCHOS = 7 /* watchOS host */
};

enum {
    EXACT_STREAM_LATEST = 1, /* latest-value stream coalesced to display frames without backpressure */
    EXACT_STREAM_EVERY = 2 /* every-value lossless stream with explicit consumer demand */
};

enum {
    EXACT_HTTP_BODY_NONE = 0, /* no request body */
    EXACT_HTTP_BODY_BYTES = 1, /* single in-memory view body */
    EXACT_HTTP_BODY_STREAM = 2, /* incremental body pushed with EXACT_HTTP_BODY_CHUNK */
    EXACT_HTTP_BODY_FILE = 3 /* direct upload from a file path and byte range */
};

enum {
    EXACT_HTTP_RESPONSE_STREAM = 0, /* deliver response body chunks to the library on demand */
    EXACT_HTTP_RESPONSE_FILE = 1 /* write 2xx response body straight to a staged file path */
};

enum {
    EXACT_TRANSFER_START_DOWNLOAD = 1, /* start a background download to a file path */
    EXACT_TRANSFER_START_UPLOAD = 2, /* start a background upload from a file path */
    EXACT_TRANSFER_LIST = 3, /* list active and recently finished background transfers */
    EXACT_TRANSFER_CANCEL = 4, /* cancel an active background transfer */
    EXACT_TRANSFER_STATUS = 5, /* query the current status of one background transfer */
    EXACT_TRANSFER_FORGET = 6 /* remove a finished background transfer record and its persisted reply */
};

enum {
    EXACT_NET_ERR_OTHER = 0, /* unclassified network or transfer error */
    EXACT_NET_ERR_TIMEOUT = 1, /* idle, total, connect, or close handshake timeout */
    EXACT_NET_ERR_NO_CONNECTION = 2, /* connection refused, reset, offline, or unreachable peer */
    EXACT_NET_ERR_NAME_NOT_FOUND = 3, /* DNS name resolution failed */
    EXACT_NET_ERR_TLS = 4, /* TLS certificate, trust, or handshake error */
    EXACT_NET_ERR_REFUSED_BY_GRANT = 5, /* outside app.json grants, local-network/metadata refusal, or non-local plain HTTP/WS */
    EXACT_NET_ERR_CANCELLED = 6, /* cancelled by the author, call drop, or library close */
    EXACT_NET_ERR_HTTP_STATUS = 7, /* HTTP status refusal (e.g. WebSocket handshake 401/503 or non-2xx background transfer) */
    EXACT_NET_ERR_INVALID_INPUT = 8, /* malformed URL, forbidden header, invalid close code/reason, or invalid file range */
    EXACT_NET_ERR_PROTOCOL = 9, /* malformed HTTP/WebSocket framing, invalid UTF-8 from peer, or redirect/size limit */
    EXACT_NET_ERR_UNSENT = 10 /* proof that no server has the request, or that the only one refused it with 401 */
};

enum {
    EXACT_TRANSFER_EVENT_PROGRESS = 1, /* bytes transferred updated */
    EXACT_TRANSFER_EVENT_COMPLETED = 2, /* transfer finished with an HTTP status */
    EXACT_TRANSFER_EVENT_FAILED = 3, /* transfer failed */
    EXACT_TRANSFER_EVENT_CANCELLED = 4 /* transfer was cancelled */
};

enum {
    EXACT_WS_TEXT = 1, /* UTF-8 text WebSocket message */
    EXACT_WS_BINARY = 2, /* binary WebSocket message */
    EXACT_WS_PING = 3, /* WebSocket ping frame */
    EXACT_WS_PONG = 4 /* WebSocket pong frame */
};
/* END GENERATED */

#ifdef __cplusplus
}
#endif

#endif
