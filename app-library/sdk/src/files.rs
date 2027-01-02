//! App directories, bundled assets, user-picked file/folder handles kept across launches,
//! OS path watchers, and OPFS-compatible private files (LLP 1279 step 5).
//!
//! Native code uses `std::fs` directly inside the paths returned by [`dirs`] and [`open_picked`],
//! running blocking I/O off the turn thread with [`crate::blocking`].

use crate::{abi, runtime, value::Value, Error};
use std::cell::Cell;
use std::future::poll_fn;
use std::path::{Path, PathBuf};

/// The app's standard directories on this host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dirs {
    pub data: PathBuf,
    pub caches: PathBuf,
    pub temp: PathBuf,
    pub shared: Option<PathBuf>,
    pub assets: Option<PathBuf>,
}

impl Dirs {
    /// The private data path for a module such as `local/item-code`. Create it before
    /// the first write. All providers in one app run with that app's authority.
    pub fn module_dir(&self, package: &str) -> Result<PathBuf, Error> {
        let invalid = || Error::code("E_MODULE", "Pass local/name or @exact/name");
        let (scope, slug) = package.split_once('/').ok_or_else(invalid)?;
        if !slug.split('-').all(|word| {
            let mut bytes = word.bytes();
            bytes.next().is_some_and(|b| b.is_ascii_lowercase())
                && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        }) {
            return Err(invalid());
        }
        // Local data also has a public app:/data/modules/<name>/ address.
        let root = self.data.join("modules");
        match scope {
            "local" => Ok(root.join(slug)),
            "@exact" => Ok(root.join(package)),
            _ => Err(invalid()),
        }
    }
}

/// Returns the app's native folders (`data`, `caches`, `temp`, optional `shared` and `assets`).
/// Refused on the web where browsers have no native filesystem paths (use [`private`] instead).
pub async fn dirs() -> Result<Dirs, Error> {
    let (_, meta) =
        runtime::current(|rt| rt.file_op(abi::file_action::DIRS, String::new(), None, Value::Unit))
            .await?;
    let Value::List(mut items) = meta else {
        return Err(Error::code("E_PROTOCOL", "invalid dirs reply"));
    };
    if items.len() != 5 {
        return Err(Error::code("E_PROTOCOL", "invalid dirs reply length"));
    }
    let opt_path = |v: Option<Value>| -> Result<Option<PathBuf>, Error> {
        match v {
            Some(Value::Option(Some(inner))) => match *inner {
                Value::Text(s) => Ok(Some(PathBuf::from(s))),
                _ => Err(Error::code("E_PROTOCOL", "invalid optional path")),
            },
            Some(Value::Option(None)) => Ok(None),
            _ => Err(Error::code("E_PROTOCOL", "missing optional path")),
        }
    };
    let req_path = |v: Option<Value>| -> Result<PathBuf, Error> {
        match v {
            Some(Value::Text(s)) => Ok(PathBuf::from(s)),
            _ => Err(Error::code("E_PROTOCOL", "missing folder path")),
        }
    };
    let assets = opt_path(items.pop())?;
    let shared = opt_path(items.pop())?;
    let temp = req_path(items.pop())?;
    let caches = req_path(items.pop())?;
    let data = req_path(items.pop())?;
    Ok(Dirs {
        data,
        caches,
        temp,
        shared,
        assets,
    })
}

/// Reads a bundled read-only asset at relative `path`.
pub async fn asset(path: &str) -> Result<Vec<u8>, Error> {
    let (data, _) = runtime::current(|rt| {
        rt.file_op(abi::file_action::ASSET, path.to_owned(), None, Value::Unit)
    })
    .await?;
    Ok(data.unwrap_or_default())
}

/// Reads a bundled read-only UTF-8 asset at relative `path`.
pub async fn asset_string(path: &str) -> Result<String, Error> {
    let bytes = asset(path).await?;
    String::from_utf8(bytes).map_err(|e| Error::code("E_UTF8", e.to_string()))
}

/// Options for the platform file/folder picker ([`pick`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PickOptions {
    pub directory: bool,
    pub multiple: bool,
    pub writable: bool,
    pub types: Vec<String>,
}

/// A picked file or folder whose `token` can be stored and reopened across launches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picked {
    pub token: String,
    pub name: String,
    pub is_dir: bool,
    pub path: Option<PathBuf>,
}

/// Prompts the user to pick files or folders and returns persistent tokens.
pub async fn pick(options: &PickOptions) -> Result<Vec<Picked>, Error> {
    let extra = Value::List(vec![
        Value::Bool(options.directory),
        Value::Bool(options.multiple),
        Value::List(options.types.iter().cloned().map(Value::Text).collect()),
        Value::Bool(options.writable),
    ]);
    let (_, meta) =
        runtime::current(|rt| rt.file_op(abi::file_action::PICK, String::new(), None, extra))
            .await?;
    let Value::List(rows) = meta else {
        return Err(Error::code("E_PROTOCOL", "invalid pick reply"));
    };
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let Value::List(mut fields) = row else {
            return Err(Error::code("E_PROTOCOL", "invalid picked item"));
        };
        if fields.len() != 4 {
            return Err(Error::code("E_PROTOCOL", "invalid picked item length"));
        }
        let path = match fields.pop() {
            Some(Value::Option(Some(inner))) => match *inner {
                Value::Text(s) => Some(PathBuf::from(s)),
                _ => None,
            },
            _ => None,
        };
        let is_dir = matches!(fields.pop(), Some(Value::Bool(true)));
        let name = match fields.pop() {
            Some(Value::Text(s)) => s,
            _ => String::new(),
        };
        let token = match fields.pop() {
            Some(Value::Text(s)) => s,
            _ => String::new(),
        };
        out.push(Picked {
            token,
            name,
            is_dir,
            path,
        });
    }
    Ok(out)
}

/// Active OS access lease for a picked file or folder (security-scoped URL on Apple, detached fd
/// on Android). Dropping the handle automatically releases the OS lease.
pub struct PickedHandle {
    lease_id: u64,
    pub path: Option<PathBuf>,
    pub fd: Option<i32>,
    closed: Cell<bool>,
}

impl PickedHandle {
    pub fn close(self) {
        self.release_once();
    }

    fn release_once(&self) {
        if !self.closed.replace(true) && self.lease_id != 0 {
            let lease_id = self.lease_id;
            runtime::try_current(|rt| rt.close_picked_lease(lease_id));
        }
    }
}

impl Drop for PickedHandle {
    fn drop(&mut self) {
        self.release_once();
    }
}

/// Activates a persisted picked `token` so native code can open its `path` with `std::fs` (Apple /
/// desktop / `exact test`) or wrap `fd` with `File::from_raw_fd` (Android SAF).
pub async fn open_picked(token: &str, writable: bool) -> Result<PickedHandle, Error> {
    let (_, meta) = runtime::current(|rt| {
        rt.file_op(
            abi::file_action::OPEN_PICKED,
            token.to_owned(),
            None,
            Value::Bool(writable),
        )
    })
    .await?;
    let Value::List(mut fields) = meta else {
        return Err(Error::code("E_PROTOCOL", "invalid open_picked reply"));
    };
    if fields.len() != 3 {
        return Err(Error::code("E_PROTOCOL", "invalid open_picked length"));
    }
    let fd = match fields.pop() {
        Some(Value::Option(Some(inner))) => match *inner {
            Value::Number(n) => Some(n as i32),
            _ => None,
        },
        _ => None,
    };
    let path = match fields.pop() {
        Some(Value::Option(Some(inner))) => match *inner {
            Value::Text(s) => Some(PathBuf::from(s)),
            _ => None,
        },
        _ => None,
    };
    let lease_id = match fields.pop() {
        Some(Value::Number(n)) if n >= 0.0 => n as u64,
        _ => 0,
    };
    Ok(PickedHandle {
        lease_id,
        path,
        fd,
        closed: Cell::new(false),
    })
}

/// Kind of filesystem change emitted by [`Watcher`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    Created,
    Modified,
    Removed,
    Renamed,
    Rescan,
}

impl ChangeKind {
    pub(crate) fn from_wire(code: u8) -> Option<Self> {
        match code {
            abi::file_change::CREATED => Some(Self::Created),
            abi::file_change::MODIFIED => Some(Self::Modified),
            abi::file_change::REMOVED => Some(Self::Removed),
            abi::file_change::RENAMED => Some(Self::Renamed),
            abi::file_change::RESCAN => Some(Self::Rescan),
            _ => None,
        }
    }
}

/// One filesystem change delivered by [`Watcher::next`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub kind: ChangeKind,
    pub path: PathBuf,
}

/// Active OS path watcher. Dropping the watcher stops it on the host.
pub struct Watcher {
    watch_id: u64,
}

impl Watcher {
    /// Awaits the next change notification for the watched path.
    pub async fn next(&mut self) -> Option<Change> {
        let watch_id = self.watch_id;
        poll_fn(|cx| runtime::current(|rt| rt.poll_watch(watch_id, cx))).await
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        let watch_id = self.watch_id;
        runtime::try_current(|rt| rt.stop_watch(watch_id));
    }
}

/// Watches `path` for OS filesystem changes (`FSEvents`/kqueue on Apple, `inotify` on Linux/Android).
pub async fn watch(path: impl AsRef<Path>, recursive: bool) -> Result<Watcher, Error> {
    let arg = path.as_ref().to_string_lossy().into_owned();
    let (_, meta) = runtime::current(|rt| {
        rt.file_op(
            abi::file_action::WATCH_START,
            arg,
            None,
            Value::Bool(recursive),
        )
    })
    .await?;
    let watch_id = match meta {
        Value::Number(n) if n > 0.0 => n as u64,
        _ => return Err(Error::code("E_PROTOCOL", "invalid watch id")),
    };
    runtime::current(|rt| rt.register_watch(watch_id));
    Ok(Watcher { watch_id })
}

/// Cross-platform app-private file storage backed by OPFS on the web and `dirs.data` on native
/// hosts and `exact test`.
pub mod private {
    use crate::{abi, runtime, value::Value, Error};

    pub async fn read(path: &str) -> Result<Option<Vec<u8>>, Error> {
        let (data, meta) = runtime::current(|rt| {
            rt.file_op(
                abi::file_action::PRIVATE_READ,
                path.to_owned(),
                None,
                Value::Unit,
            )
        })
        .await?;
        if matches!(meta, Value::Bool(true)) {
            Ok(Some(data.unwrap_or_default()))
        } else {
            Ok(None)
        }
    }

    pub async fn read_string(path: &str) -> Result<Option<String>, Error> {
        match read(path).await? {
            Some(bytes) => String::from_utf8(bytes)
                .map(Some)
                .map_err(|e| Error::code("E_UTF8", e.to_string())),
            None => Ok(None),
        }
    }

    pub async fn write(path: &str, data: impl AsRef<[u8]>) -> Result<(), Error> {
        let _ = runtime::current(|rt| {
            rt.file_op(
                abi::file_action::PRIVATE_WRITE,
                path.to_owned(),
                Some(data.as_ref().to_vec()),
                Value::Unit,
            )
        })
        .await?;
        Ok(())
    }

    pub async fn remove(path: &str) -> Result<(), Error> {
        let _ = runtime::current(|rt| {
            rt.file_op(
                abi::file_action::PRIVATE_REMOVE,
                path.to_owned(),
                None,
                Value::Unit,
            )
        })
        .await?;
        Ok(())
    }

    pub async fn list(dir: &str) -> Result<Vec<String>, Error> {
        let (_, meta) = runtime::current(|rt| {
            rt.file_op(
                abi::file_action::PRIVATE_LIST,
                dir.to_owned(),
                None,
                Value::Unit,
            )
        })
        .await?;
        let Value::List(items) = meta else {
            return Err(Error::code("E_PROTOCOL", "invalid private_list reply"));
        };
        items
            .into_iter()
            .map(|v| match v {
                Value::Text(s) => Ok(s),
                _ => Err(Error::code("E_PROTOCOL", "invalid entry name")),
            })
            .collect()
    }
}

#[cfg(test)]
mod module_tests {
    use super::*;

    #[test]
    fn module_folders_are_distinct_children_of_app_data() {
        let dirs = Dirs {
            data: "app".into(),
            caches: "cache".into(),
            temp: "temp".into(),
            shared: None,
            assets: None,
        };
        for (name, path) in [
            ("local/stock", "stock"),
            ("@exact/stock", "@exact/stock"),
            ("local/item-code", "item-code"),
        ] {
            assert_eq!(
                dirs.module_dir(name).unwrap(),
                dirs.data.join("modules").join(path)
            );
        }
        for bad in [
            "local/../stock",
            "@exact//stock",
            "other/stock",
            "local/-stock",
            "",
            ".",
            "..",
            "-stock",
            "stock-",
            "1",
            "a-2",
            "a--b",
            "stock/notes",
            "a\\b",
            "/notes",
            "c:notes",
        ] {
            assert!(dirs.module_dir(bad).is_err(), "{bad}");
        }
    }
}
