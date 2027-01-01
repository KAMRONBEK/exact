//! Generated from app-library/tables/capabilities.toml (P15). Edit the table, never this file.

pub const LIBRARY_VERSION: u32 = 1;
pub const SESSION: u64 = 0;
pub const WASM_LIMIT_RECORDS: usize = 4096;
pub const WASM_LIMIT_BYTES: usize = 16777216;
pub const WASM_LIMIT_KEPT: usize = 268435456;

pub const EXPORT_SOURCE: u8 = 1;
pub const EXPORT_FUNCTION: u8 = 2;

pub const EVENT_OPENED: u8 = 1;
pub const EVENT_CALL: u8 = 2;
pub const EVENT_DROPPED: u8 = 3;
pub const EVENT_REPLY: u8 = 4;
pub const EVENT_REPLY_FAILED: u8 = 5;
pub const EVENT_KEPT: u8 = 6;
pub const EVENT_CLOCK: u8 = 20;
pub const EVENT_TIMER_FIRED: u8 = 21;
pub const EVENT_LIFE: u8 = 22;
pub const EVENT_LIFE_TASK_RESULT: u8 = 23;
pub const EVENT_SECRET_RESULT: u8 = 24;
pub const EVENT_FILE_RESULT: u8 = 25;
pub const EVENT_FILE_CHANGED: u8 = 26;
pub const EVENT_BG_RESULT: u8 = 27;
pub const EVENT_PACKAGE_RESULT: u8 = 60;
pub const EVENT_PACKAGE_EVENT: u8 = 61;
pub const EVENT_PLATFORM_MAIN_RESULT: u8 = 62;
pub const EVENT_STREAM_DEMAND: u8 = 63;
pub const EVENT_HTTP_HEAD: u8 = 30;
pub const EVENT_HTTP_CHUNK: u8 = 31;
pub const EVENT_HTTP_BODY_WANT: u8 = 32;
pub const EVENT_HTTP_FAILED: u8 = 33;
pub const EVENT_HTTP_FILE_DONE: u8 = 34;
pub const EVENT_TRANSFER_RESULT: u8 = 35;
pub const EVENT_TRANSFER_EVENT: u8 = 36;
pub const EVENT_HTTP_PROGRESS: u8 = 37;
pub const EVENT_WS_OPENED: u8 = 40;
pub const EVENT_WS_MESSAGE: u8 = 41;
pub const EVENT_WS_SENT: u8 = 42;
pub const EVENT_WS_CLOSED: u8 = 43;
pub const EVENT_WS_FAILED: u8 = 44;

pub const WORK_ANSWER: u8 = 1;
pub const WORK_FAIL: u8 = 2;
pub const WORK_SEND: u8 = 3;
pub const WORK_KEEP: u8 = 4;
pub const WORK_RELEASE: u8 = 5;
pub const WORK_AGAIN: u8 = 6;
pub const WORK_REOPEN: u8 = 7;
pub const WORK_ANSWER_VIEW: u8 = 8;
pub const WORK_ANSWER_HANDLE: u8 = 9;
pub const WORK_TIMER_SET: u8 = 20;
pub const WORK_TIMER_CLEAR: u8 = 21;
pub const WORK_LIFE_BEGIN_TASK: u8 = 22;
pub const WORK_LIFE_END_TASK: u8 = 23;
pub const WORK_SECRET: u8 = 24;
pub const WORK_FILE: u8 = 25;
pub const WORK_BG: u8 = 27;
pub const WORK_PACKAGE_CALL: u8 = 60;
pub const WORK_PACKAGE_SUBSCRIBE: u8 = 61;
pub const WORK_PACKAGE_UNSUBSCRIBE: u8 = 62;
pub const WORK_PLATFORM_MAIN: u8 = 63;
pub const WORK_STREAM_OPEN: u8 = 64;
pub const WORK_STREAM_EMIT: u8 = 65;
pub const WORK_STREAM_EMIT_VIEW: u8 = 66;
pub const WORK_STREAM_EMIT_HANDLE: u8 = 67;
pub const WORK_STREAM_END: u8 = 68;
pub const WORK_REFRESH: u8 = 69;
pub const WORK_HTTP_OPEN: u8 = 30;
pub const WORK_HTTP_READ: u8 = 31;
pub const WORK_HTTP_BODY_CHUNK: u8 = 32;
pub const WORK_HTTP_CANCEL: u8 = 33;
pub const WORK_TRANSFER: u8 = 34;
pub const WORK_WS_CONNECT: u8 = 40;
pub const WORK_WS_SEND: u8 = 41;
pub const WORK_WS_READ: u8 = 42;
pub const WORK_WS_CLOSE: u8 = 43;

pub const TAG_NUMBER: u8 = 0;
pub const TAG_BOOL: u8 = 1;
pub const TAG_TEXT: u8 = 2;
pub const TAG_UNIT: u8 = 3;
pub const TAG_NONE: u8 = 4;
pub const TAG_SOME: u8 = 5;
pub const TAG_LIST: u8 = 6;
pub const TAG_RECORD: u8 = 7;

pub const LIFE_FOREGROUND: u8 = 1;
pub const LIFE_BACKGROUND: u8 = 2;
pub const LIFE_MEMORY_WARNING: u8 = 3;
pub const LIFE_TASK_EXPIRING: u8 = 4;

pub const SECRET_READ: u8 = 1;
pub const SECRET_WRITE: u8 = 2;
pub const SECRET_DELETE: u8 = 3;
pub const SECRET_KEY_MAKE: u8 = 4;
pub const SECRET_KEY_PUBLIC: u8 = 5;
pub const SECRET_KEY_SIGN: u8 = 6;
pub const SECRET_KEY_DECRYPT: u8 = 7;
pub const SECRET_KEY_AGREE: u8 = 8;
pub const SECRET_KEY_DELETE: u8 = 9;

pub const SECRET_ACCESSIBLE_AFTER_FIRST_UNLOCK_THIS_DEVICE_ONLY: u8 = 0;
pub const SECRET_ACCESSIBLE_AFTER_FIRST_UNLOCK: u8 = 1;
pub const SECRET_ACCESSIBLE_WHEN_UNLOCKED_THIS_DEVICE_ONLY: u8 = 2;
pub const SECRET_ACCESSIBLE_WHEN_UNLOCKED: u8 = 3;
pub const SECRET_ACCESSIBLE_WHEN_PASSCODE_SET_THIS_DEVICE_ONLY: u8 = 4;

pub const SECRET_UNLOCK_NONE: u8 = 0;
pub const SECRET_UNLOCK_USER_PRESENCE: u8 = 1;
pub const SECRET_UNLOCK_BIOMETRY_ANY: u8 = 2;
pub const SECRET_UNLOCK_BIOMETRY_CURRENT_SET: u8 = 3;
pub const SECRET_UNLOCK_DEVICE_PASSCODE: u8 = 4;

pub const FILE_DIRS: u8 = 1;
pub const FILE_ASSET: u8 = 2;
pub const FILE_PICK: u8 = 3;
pub const FILE_OPEN_PICKED: u8 = 4;
pub const FILE_CLOSE_PICKED: u8 = 5;
pub const FILE_WATCH_START: u8 = 6;
pub const FILE_WATCH_STOP: u8 = 7;
pub const FILE_PRIVATE_READ: u8 = 8;
pub const FILE_PRIVATE_WRITE: u8 = 9;
pub const FILE_PRIVATE_REMOVE: u8 = 10;
pub const FILE_PRIVATE_LIST: u8 = 11;

pub const FILE_CHANGE_CREATED: u8 = 1;
pub const FILE_CHANGE_MODIFIED: u8 = 2;
pub const FILE_CHANGE_REMOVED: u8 = 3;
pub const FILE_CHANGE_RENAMED: u8 = 4;
pub const FILE_CHANGE_RESCAN: u8 = 5;

pub const BG_AVAILABILITY: u8 = 1;
pub const BG_REGISTER: u8 = 2;
pub const BG_REQUEST: u8 = 3;
pub const BG_UNREGISTER: u8 = 4;

pub const PKG_EVENT_ITEM: u8 = 1;
pub const PKG_EVENT_END: u8 = 2;
pub const PKG_EVENT_ERROR: u8 = 3;

pub const PLATFORM_HOSTLESS: u8 = 0;
pub const PLATFORM_IOS: u8 = 1;
pub const PLATFORM_MACOS: u8 = 2;
pub const PLATFORM_ANDROID: u8 = 3;
pub const PLATFORM_WINDOWS: u8 = 4;
pub const PLATFORM_LINUX: u8 = 5;
pub const PLATFORM_WEB: u8 = 6;
pub const PLATFORM_WATCHOS: u8 = 7;

pub const STREAM_LATEST: u8 = 1;
pub const STREAM_EVERY: u8 = 2;

pub const HTTP_BODY_NONE: u8 = 0;
pub const HTTP_BODY_BYTES: u8 = 1;
pub const HTTP_BODY_STREAM: u8 = 2;
pub const HTTP_BODY_FILE: u8 = 3;

pub const HTTP_RESPONSE_STREAM: u8 = 0;
pub const HTTP_RESPONSE_FILE: u8 = 1;

pub const TRANSFER_START_DOWNLOAD: u8 = 1;
pub const TRANSFER_START_UPLOAD: u8 = 2;
pub const TRANSFER_LIST: u8 = 3;
pub const TRANSFER_CANCEL: u8 = 4;
pub const TRANSFER_STATUS: u8 = 5;
pub const TRANSFER_FORGET: u8 = 6;

pub const NET_ERR_OTHER: u8 = 0;
pub const NET_ERR_TIMEOUT: u8 = 1;
pub const NET_ERR_NO_CONNECTION: u8 = 2;
pub const NET_ERR_NAME_NOT_FOUND: u8 = 3;
pub const NET_ERR_TLS: u8 = 4;
pub const NET_ERR_REFUSED_BY_GRANT: u8 = 5;
pub const NET_ERR_CANCELLED: u8 = 6;
pub const NET_ERR_HTTP_STATUS: u8 = 7;
pub const NET_ERR_INVALID_INPUT: u8 = 8;
pub const NET_ERR_PROTOCOL: u8 = 9;
pub const NET_ERR_UNSENT: u8 = 10;

pub const TRANSFER_EVENT_PROGRESS: u8 = 1;
pub const TRANSFER_EVENT_COMPLETED: u8 = 2;
pub const TRANSFER_EVENT_FAILED: u8 = 3;
pub const TRANSFER_EVENT_CANCELLED: u8 = 4;

pub const WS_TEXT: u8 = 1;
pub const WS_BINARY: u8 = 2;
pub const WS_PING: u8 = 3;
pub const WS_PONG: u8 = 4;
