//! Async host-call dispatch helpers split out of `boundary_abi.rs`.

use crate::boundary::{HostError, HostValue};
use crate::grant::GrantSet;
use crate::host_opcodes;

pub(super) fn prepare_image_args(
    args: &[HostValue],
    state: &crate::task::RuntimeState,
    grants: std::sync::Arc<GrantSet>,
    task_id: u64,
) -> Result<crate::stdlib::fs_image::ImageJob, HostError> {
    // Exact patch 9a (exact2 LLP 1133.019 D17): one JSON value of options,
    // which the codec reads. `transformImage` is (from, to, options);
    // `compressImage` may add its edit after its type.
    let options = |value: Option<&HostValue>| match value {
        None | Some(HostValue::Undefined | HostValue::Null) => Ok(None),
        Some(HostValue::Str(json)) if json.len() <= 4096 => Ok(Some(json.as_str().into())),
        Some(_) => Err(HostError::InvalidArgument(
            "image options must be one JSON string of at most 4096 bytes".into(),
        )),
    };
    if let (Some(HostValue::Str(from)), Some(HostValue::Str(to)), Some(HostValue::Str(_))) =
        (args.first(), args.get(1), args.get(2))
    {
        return state.prepare_image(
            task_id,
            grants,
            from,
            to,
            crate::stdlib::fs_image::ImageRequest {
                options: options(args.get(2))?,
                transform: true,
                ..Default::default()
            },
        );
    }
    // Exact patch 9 (exact2 LLP 1069.002 A1.12): `maxBytes` may be
    // undefined or null, a call with a `quality` and no byte target.
    let (
        Some(HostValue::Str(from)),
        Some(HostValue::Str(to)),
        Some(HostValue::Number(dimension)),
        Some(bytes @ (HostValue::Number(_) | HostValue::Undefined | HostValue::Null)),
    ) = (args.first(), args.get(1), args.get(2), args.get(3))
    else {
        return Err(HostError::InvalidArgument(
            "compressImage expects from, to, maxDimension, maxBytes".into(),
        ));
    };
    let bytes = match bytes {
        HostValue::Number(n) => Some(*n),
        _ => None,
    };
    // Exact patch 9 (exact2 LLP 1069.002 A1.11): an optional media type last.
    let format = match args.get(4) {
        None => crate::stdlib::fs_image::ImageFormat::Jpeg,
        Some(HostValue::Str(t)) if t == "image/jpeg" => crate::stdlib::fs_image::ImageFormat::Jpeg,
        Some(HostValue::Str(t)) if t == "image/png" => crate::stdlib::fs_image::ImageFormat::Png,
        Some(_) => {
            return Err(HostError::InvalidArgument(
                "compressImage type must be image/jpeg or image/png".into(),
            ))
        }
    };
    if !dimension.is_finite()
        || dimension.fract() != 0.0
        || *dimension <= 0.0
        || *dimension > u32::MAX as f64
        || bytes.is_some_and(|n| {
            !n.is_finite() || n.fract() != 0.0 || n <= 0.0 || n > 9_007_199_254_740_991.0
        })
    {
        return Err(HostError::InvalidArgument("invalid image bounds".into()));
    }
    state.prepare_image(
        task_id,
        grants,
        from,
        to,
        crate::stdlib::fs_image::ImageRequest {
            max_dimension: *dimension as u32,
            max_bytes: bytes.map(|n| n as u64),
            format,
            options: options(args.get(5))?,
            transform: false,
        },
    )
}

/// The delegating ops. `fetch` joins this list once the adapter is proven.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub(super) enum AsyncOp {
    /// Echo the first argument back after leaving the thread. Exists so the
    /// ordering contract can be tested without a network in the way.
    Echo = host_opcodes::async_ops::ECHO,
    /// `fetch`. Resolves with a response handle, never with a serialized body.
    Fetch = host_opcodes::async_ops::FETCH,
    ReadBody = host_opcodes::async_ops::READ_BODY,
    /// `fs`, one op per method. Delegating and capability-bearing, so it leaves
    /// the JavaScript thread like fetch does — LLP 0059.000 §3.11 has no
    /// synchronous variants on purpose.
    FsReadFile = host_opcodes::async_ops::FS_READ_FILE,
    FsWriteFile = host_opcodes::async_ops::FS_WRITE_FILE,
    FsAppendFile = host_opcodes::async_ops::FS_APPEND_FILE,
    FsReadDir = host_opcodes::async_ops::FS_READ_DIR,
    FsMkdir = host_opcodes::async_ops::FS_MKDIR,
    FsRemove = host_opcodes::async_ops::FS_REMOVE,
    FsStat = host_opcodes::async_ops::FS_STAT,
    FsRename = host_opcodes::async_ops::FS_RENAME,
    FsCopyFile = host_opcodes::async_ops::FS_COPY_FILE,
    FsRealpath = host_opcodes::async_ops::FS_REALPATH,
    FsAtomicWriteFile = host_opcodes::async_ops::FS_ATOMIC_WRITE_FILE,
    FsCompressImage = host_opcodes::async_ops::FS_COMPRESS_IMAGE,
    FsLstat = host_opcodes::async_ops::FS_LSTAT,
    FsReadlink = host_opcodes::async_ops::FS_READLINK,
    FsAccess = host_opcodes::async_ops::FS_ACCESS,
    FsChmod = host_opcodes::async_ops::FS_CHMOD,
    FsSymlink = host_opcodes::async_ops::FS_SYMLINK,
    FsDigest = host_opcodes::async_ops::FS_DIGEST,
    FsFlock = host_opcodes::async_ops::FS_FLOCK,
    FsUnlock = host_opcodes::async_ops::FS_UNLOCK,
    FsReadRange = host_opcodes::async_ops::FS_READ_RANGE,
    SqliteOpen = host_opcodes::sqlite_async::OPEN,
    SqlitePrepare = host_opcodes::sqlite_async::PREPARE,
    SqliteExecute = host_opcodes::sqlite_async::EXECUTE,
    SqliteQuery = host_opcodes::sqlite_async::QUERY,
    SqliteStatementExecute = host_opcodes::sqlite_async::STATEMENT_EXECUTE,
    SqliteStatementQuery = host_opcodes::sqlite_async::STATEMENT_QUERY,
    SqliteTransaction = host_opcodes::sqlite_async::TRANSACTION,
    SqliteClose = host_opcodes::sqlite_async::CLOSE,
    SqliteStatementClose = host_opcodes::sqlite_async::STATEMENT_CLOSE,
}

impl AsyncOp {
    pub(super) fn from_u32(value: u32) -> Option<Self> {
        match value {
            host_opcodes::async_ops::ECHO => Some(AsyncOp::Echo),
            host_opcodes::async_ops::FETCH => Some(AsyncOp::Fetch),
            host_opcodes::async_ops::READ_BODY => Some(AsyncOp::ReadBody),
            host_opcodes::async_ops::FS_READ_FILE => Some(AsyncOp::FsReadFile),
            host_opcodes::async_ops::FS_WRITE_FILE => Some(AsyncOp::FsWriteFile),
            host_opcodes::async_ops::FS_APPEND_FILE => Some(AsyncOp::FsAppendFile),
            host_opcodes::async_ops::FS_READ_DIR => Some(AsyncOp::FsReadDir),
            host_opcodes::async_ops::FS_MKDIR => Some(AsyncOp::FsMkdir),
            host_opcodes::async_ops::FS_REMOVE => Some(AsyncOp::FsRemove),
            host_opcodes::async_ops::FS_STAT => Some(AsyncOp::FsStat),
            host_opcodes::async_ops::FS_RENAME => Some(AsyncOp::FsRename),
            host_opcodes::async_ops::FS_COPY_FILE => Some(AsyncOp::FsCopyFile),
            host_opcodes::async_ops::FS_REALPATH => Some(AsyncOp::FsRealpath),
            host_opcodes::async_ops::FS_ATOMIC_WRITE_FILE => Some(AsyncOp::FsAtomicWriteFile),
            host_opcodes::async_ops::FS_COMPRESS_IMAGE => Some(AsyncOp::FsCompressImage),
            host_opcodes::async_ops::FS_LSTAT => Some(AsyncOp::FsLstat),
            host_opcodes::async_ops::FS_READLINK => Some(AsyncOp::FsReadlink),
            host_opcodes::async_ops::FS_ACCESS => Some(AsyncOp::FsAccess),
            host_opcodes::async_ops::FS_CHMOD => Some(AsyncOp::FsChmod),
            host_opcodes::async_ops::FS_SYMLINK => Some(AsyncOp::FsSymlink),
            host_opcodes::async_ops::FS_DIGEST => Some(AsyncOp::FsDigest),
            host_opcodes::async_ops::FS_FLOCK => Some(AsyncOp::FsFlock),
            host_opcodes::async_ops::FS_UNLOCK => Some(AsyncOp::FsUnlock),
            host_opcodes::async_ops::FS_READ_RANGE => Some(AsyncOp::FsReadRange),
            host_opcodes::sqlite_async::OPEN => Some(AsyncOp::SqliteOpen),
            host_opcodes::sqlite_async::PREPARE => Some(AsyncOp::SqlitePrepare),
            host_opcodes::sqlite_async::EXECUTE => Some(AsyncOp::SqliteExecute),
            host_opcodes::sqlite_async::QUERY => Some(AsyncOp::SqliteQuery),
            host_opcodes::sqlite_async::STATEMENT_EXECUTE => Some(AsyncOp::SqliteStatementExecute),
            host_opcodes::sqlite_async::STATEMENT_QUERY => Some(AsyncOp::SqliteStatementQuery),
            host_opcodes::sqlite_async::TRANSACTION => Some(AsyncOp::SqliteTransaction),
            host_opcodes::sqlite_async::CLOSE => Some(AsyncOp::SqliteClose),
            host_opcodes::sqlite_async::STATEMENT_CLOSE => Some(AsyncOp::SqliteStatementClose),
            _ => None,
        }
    }
}

pub(super) fn valid_handle(n: f64) -> Result<u64, HostError> {
    if n.fract() == 0.0 && (1.0..=9_007_199_254_740_991.0).contains(&n) {
        Ok(n as u64)
    } else {
        Err(HostError::InvalidArgument("invalid handle".into()))
    }
}

pub(super) fn snapshot_fetch_headers(
    args: &[HostValue],
    state: &crate::task::RuntimeState,
) -> Result<Option<crate::stdlib::fetch::Headers>, HostError> {
    use crate::stdlib::fetch::{is_valid_name, is_valid_value};

    match args.get(4) {
        None | Some(HostValue::Undefined) => Ok(None),
        Some(HostValue::Number(handle)) => {
            let handle = valid_handle(*handle)
                .map_err(|_| HostError::InvalidArgument("fetch expects a headers handle".into()))?;
            state
                .with_headers(handle, |headers| {
                    for (name, value) in headers.entries() {
                        if !is_valid_name(name) || !is_valid_value(value) {
                            return Err(HostError::InvalidArgument(
                                "fetch headers contain an invalid name or value".into(),
                            ));
                        }
                    }
                    Ok(headers.clone())
                })
                .ok_or_else(|| HostError::InvalidArgument("unknown fetch headers handle".into()))?
                .map(Some)
        }
        _ => Err(HostError::InvalidArgument(
            "fetch expects a headers handle".into(),
        )),
    }
}

pub(super) fn run_async(
    op: AsyncOp,
    args: &[HostValue],
    fetch_headers: Option<crate::stdlib::fetch::Headers>,
    state: &crate::task::RuntimeState,
    grants: &GrantSet,
) -> Result<HostValue, HostError> {
    if (host_opcodes::sqlite_async::OPEN..=host_opcodes::sqlite_async::STATEMENT_CLOSE)
        .contains(&(op as u32))
    {
        return crate::sqlite_abi::run(op as u32, args, state, grants);
    }
    if op == AsyncOp::FsUnlock {
        return unlock(args, state);
    }
    if op == AsyncOp::FsFlock {
        let taken = run_fs(
            crate::stdlib::fs::FsOp::Flock,
            args,
            grants,
            state.app_directories(),
            state.documents(),
            state.storage_limits(),
        )?;
        return held(taken, state);
    }
    if let Some(fs_op) = fs_op_for(op) {
        return run_fs(
            fs_op,
            args,
            grants,
            state.app_directories(),
            state.documents(),
            state.storage_limits(),
        );
    }
    match op {
        AsyncOp::Fetch => {
            use crate::stdlib::fetch::{RedirectMode, Request};
            let url = match args.first() {
                Some(HostValue::Str(url)) => url.clone(),
                _ => return Err(HostError::InvalidArgument("fetch expects a URL".into())),
            };
            let mut request = Request::get(&url);
            if let Some(HostValue::Str(method)) = args.get(1) {
                if !method.is_empty() {
                    request.method = method.to_ascii_uppercase();
                }
            }
            if let Some(HostValue::Bytes(body)) = args.get(2) {
                request.body = Some(body.clone());
            }
            if let Some(HostValue::Str(mode)) = args.get(3) {
                request.redirect = match mode.as_str() {
                    "manual" => RedirectMode::Manual,
                    "error" => RedirectMode::Error,
                    _ => RedirectMode::Follow,
                };
            }
            // @ref LLP 0059.000#35-fetch--delegating-capability-bearing — the JS-thread boundary snapshots handle-backed headers before scheduling
            if let Some(headers) = fetch_headers {
                request.headers = headers;
            }
            let control = match args.get(5) {
                None | Some(HostValue::Undefined) => crate::stdlib::abort::AbortController::new(),
                Some(HostValue::Number(n)) => state
                    .control(valid_handle(*n)?)
                    .ok_or_else(|| HostError::InvalidArgument("unknown fetch control".into()))?,
                _ => {
                    return Err(HostError::InvalidArgument(
                        "fetch control handle expected".into(),
                    ))
                }
            };
            let response = crate::stdlib::fetch::fetch_stream(
                state.transport(),
                grants,
                request,
                &control.signal(),
            )?;
            Ok(HostValue::Number(state.store_response(
                response,
                control,
                match args.get(5) {
                    Some(HostValue::Number(n)) => Some(*n as u64),
                    _ => None,
                },
            ) as f64))
        }
        AsyncOp::ReadBody => match args.first() {
            Some(HostValue::Number(n)) => state.read_response(valid_handle(*n)?),
            _ => Err(HostError::InvalidArgument(
                "response handle expected".into(),
            )),
        },
        AsyncOp::Echo => {
            let text = match args.first() {
                Some(HostValue::Str(text)) => text.clone(),
                _ => return Err(HostError::InvalidArgument("echo expects a string".into())),
            };
            // A deliberate marker: an argument of "fail" rejects, so the
            // rejection path is exercised by the same op.
            if text == "fail" {
                return Err(HostError::Failed("echo was asked to fail".into()));
            }
            Ok(HostValue::Str(text))
        }
        _ => unreachable!("fs ops returned above, via fs_op_for"),
    }
}

fn fs_op_for(op: AsyncOp) -> Option<crate::stdlib::fs::FsOp> {
    use crate::stdlib::fs::FsOp;
    Some(match op {
        AsyncOp::FsReadFile => FsOp::ReadFile,
        AsyncOp::FsWriteFile => FsOp::WriteFile,
        AsyncOp::FsAppendFile => FsOp::AppendFile,
        AsyncOp::FsReadDir => FsOp::ReadDir,
        AsyncOp::FsMkdir => FsOp::Mkdir,
        AsyncOp::FsRemove => FsOp::Remove,
        AsyncOp::FsStat => FsOp::Stat,
        AsyncOp::FsRename => FsOp::Rename,
        AsyncOp::FsCopyFile => FsOp::CopyFile,
        AsyncOp::FsRealpath => FsOp::Realpath,
        AsyncOp::FsAtomicWriteFile => FsOp::AtomicWriteFile,
        AsyncOp::FsLstat => FsOp::Lstat,
        AsyncOp::FsReadlink => FsOp::Readlink,
        AsyncOp::FsAccess => FsOp::Access,
        AsyncOp::FsChmod => FsOp::Chmod,
        AsyncOp::FsSymlink => FsOp::Symlink,
        AsyncOp::FsDigest => FsOp::Digest,
        AsyncOp::FsFlock => FsOp::Flock,
        AsyncOp::FsUnlock => FsOp::Unlock,
        AsyncOp::FsReadRange => FsOp::ReadRange,
        _ => return None,
    })
}

/// A lock `flock` took moves to the runtime that asked (exact2 LLP 1133.007
/// D6a): its handle there is the one the code gets.
fn held(taken: HostValue, state: &crate::task::RuntimeState) -> Result<HostValue, HostError> {
    let HostValue::Str(transfer) = taken else {
        return Err(HostError::Failed("flock: no lock".into()));
    };
    let file = crate::stdlib::fs_more::take(&transfer)
        .ok_or_else(|| HostError::Failed("flock: the lock was lost".into()))?;
    let mut locks = state.file_locks.lock().unwrap_or_else(|e| e.into_inner());
    locks.0 += 1;
    let handle = locks.0;
    locks.1.insert(handle, file);
    Ok(HostValue::Str(handle.to_string()))
}

/// Release one of this runtime's locks; another runtime's handle names none.
fn unlock(args: &[HostValue], state: &crate::task::RuntimeState) -> Result<HostValue, HostError> {
    let handle = match args.first() {
        Some(HostValue::Str(h)) => h.parse::<u64>().ok(),
        Some(HostValue::Number(n)) => Some(*n as u64),
        _ => None,
    };
    let mut locks = state.file_locks.lock().unwrap_or_else(|e| e.into_inner());
    match handle.and_then(|h| locks.1.remove(&h)) {
        Some(_) => Ok(HostValue::Undefined),
        None => Err(HostError::Failed("unlock: no lock with that handle".into())),
    }
}

fn safe_non_negative_int(value: Option<&HostValue>, label: &str) -> Result<u64, HostError> {
    let Some(HostValue::Number(n)) = value else {
        return Err(HostError::InvalidArgument(format!(
            "readRange expects a non-negative safe integer {label}"
        )));
    };
    if !n.is_finite()
        || *n < 0.0
        || n.fract() != 0.0
        || *n > crate::stdlib::fs::MAX_READ_POSITION as f64
    {
        return Err(HostError::InvalidArgument(format!(
            "readRange expects a non-negative safe integer {label}"
        )));
    }
    Ok(*n as u64)
}

fn safe_signed_int(value: Option<&HostValue>, label: &str) -> Result<i64, HostError> {
    let Some(HostValue::Number(n)) = value else {
        return Err(HostError::InvalidArgument(format!(
            "readRange expects a safe integer {label}"
        )));
    };
    let max = crate::stdlib::fs::MAX_READ_POSITION as f64;
    if !n.is_finite() || n.fract() != 0.0 || !(-max..=max).contains(n) {
        return Err(HostError::InvalidArgument(format!(
            "readRange expects a safe integer {label}"
        )));
    }
    Ok(*n as i64)
}

fn read_range_argument(args: &[HostValue]) -> Result<Vec<u8>, HostError> {
    let position = safe_non_negative_int(args.get(1), "position")?;
    let length = safe_non_negative_int(args.get(2), "length")?;
    match (args.get(3), args.get(4)) {
        (None | Some(HostValue::Undefined), None | Some(HostValue::Undefined)) => {
            Ok(format!("{position} {length}").into_bytes())
        }
        (Some(modified), Some(size)) => {
            let modified = safe_signed_int(Some(modified), "expect.modifiedMs")?;
            let size = safe_non_negative_int(Some(size), "expect.size")?;
            Ok(format!("{position} {length} {modified} {size}").into_bytes())
        }
        _ => Err(HostError::InvalidArgument(
            "readRange expects both expect.modifiedMs and expect.size".into(),
        )),
    }
}

/// Normalize, admit, then act — in that order, always.
///
/// Normalizing after the check would let `/data/../etc/passwd` pass a `/data`
/// grant, which is the whole reason the order is stated rather than implied.
pub(super) fn run_fs(
    op: crate::stdlib::fs::FsOp,
    args: &[HostValue],
    grants: &GrantSet,
    directories: Option<&crate::stdlib::app_fs::AppDirectories>,
    documents: Option<&crate::stdlib::fs::Documents>,
    limits: crate::stdlib::fs::ResultLimits,
) -> Result<HostValue, HostError> {
    use crate::stdlib::fs::{run_with_limits, FsOp, FsResult};

    let path_arg = |index: usize| -> Result<&str, HostError> {
        match args.get(index) {
            Some(HostValue::Str(text)) => Ok(text),
            _ => Err(HostError::InvalidArgument("fs expects a path".into())),
        }
    };

    let path = path_arg(0)?;
    let destination = if op.takes_second_path() {
        Some(path_arg(1)?)
    } else {
        None
    };

    // Data is the second argument for single-path writes; D6a's take theirs
    // as text: a mode, a link's target, an algorithm, a lock's timeout. A
    // link names its target first, as Node's `symlink(target, path)`.
    let takes = matches!(op, FsOp::Access | FsOp::Chmod | FsOp::Digest | FsOp::Flock);
    let argument: Option<Vec<u8>> = match (op, args.get(1)) {
        (FsOp::ReadRange, _) => Some(read_range_argument(args)?),
        (FsOp::Symlink, _) => Some(path.as_bytes().to_vec()),
        (_, Some(HostValue::Number(n))) if takes => Some(format!("{n}").into_bytes()),
        (_, Some(HostValue::Str(text))) if takes => Some(text.clone().into_bytes()),
        _ => None,
    };
    let path = match op {
        FsOp::Symlink => path_arg(1)?,
        _ => path,
    };
    let data = match (op, args.get(1)) {
        (FsOp::ReadRange, _) => argument.as_deref(),
        (_, Some(HostValue::Bytes(bytes))) => Some(bytes.as_slice()),
        _ => argument.as_deref(),
    };

    if matches!(
        op,
        FsOp::WriteFile | FsOp::AppendFile | FsOp::AtomicWriteFile
    ) && data.is_none()
    {
        return Err(HostError::InvalidArgument(
            "fs writes require an ArrayBuffer or typed array".into(),
        ));
    }

    Ok(
        match run_with_limits(
            grants,
            directories,
            documents,
            limits,
            op,
            path,
            destination,
            data,
        )? {
            FsResult::Done => HostValue::Undefined,
            FsResult::Bytes(bytes) => HostValue::Bytes(bytes),
            FsResult::Text(text) => HostValue::Str(text),
            // NUL cannot occur in a filename; newlines can. The JSI adapter
            // turns this flat record into an array without a document codec.
            FsResult::Names(names) => HostValue::Str(names.join("\0")),
            FsResult::Stat(stat) => HostValue::Str(format!(
                "{}\t{}\t{}\t{}\t{}\t{}",
                stat.size,
                u8::from(stat.is_file),
                u8::from(stat.is_directory),
                stat.modified_ms,
                stat.mode,
                u8::from(stat.is_symlink)
            )),
        },
    )
}
