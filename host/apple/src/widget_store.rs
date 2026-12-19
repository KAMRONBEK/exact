//! The app moves its private store before the first shared snapshot (LLP 1126).
use super::{Store, STATE, WATCH_SCOPE};
use crate::picker;
use ibex2::kv::{self, FileStore, KvStore};
use std::fs::{self, File};
use std::io::{self, Error, ErrorKind};
use std::path::{Path, PathBuf};

pub(super) fn adopt(app: &str, group: &Path, writer: &str) -> io::Result<()> {
    let ready = group.join("widget-store-ready");
    if std::env::var_os("EXACT_AGENT").is_some() || ready.try_exists()? {
        return Ok(());
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or_else(|| Error::other("app storage needs an absolute HOME"))?;
    let data = |root| {
        picker::app_dirs_in(app, root)
            .map_err(|e| Error::other(format!("{e:?}")))?
            .map(|([data, ..], _)| data)
            .ok_or_else(|| Error::other("missing app data directory"))
    };
    let old = data(None)?;
    let new = data(Some(group.to_owned()))?;
    // The default kv store uses the process identity. Files and preferences
    // use the install identity, which can differ from the baked app id.
    let support = home
        .join("Library/Application Support")
        .join(ibex2::secrets::app_identity());
    let private = support.join("kv");
    for (path, base) in [(&private, home.as_path()), (&old, &home), (&new, group)] {
        if picker::first_link_below(path, base)
            .map_err(|(_, e)| e)?
            .is_some()
        {
            return Err(Error::other("symbolic link in app storage path"));
        }
    }
    // Launch preloads and the first boot can both arrive here. Keep the
    // lock private so suspension never leaves a lock in the App Group.
    fs::create_dir_all(&support)?;
    let lock = File::open(&support)?;
    lock.lock()?;
    if ready.try_exists()? {
        return Ok(());
    }
    fs::create_dir_all(group)?;
    let destination = fs::canonicalize(group)?;
    if destination == fs::canonicalize(&home)? || destination == fs::canonicalize(&support)? {
        return Err(Error::other(
            "the App Group must be separate from private storage",
        ));
    }
    let kv = group.join("kv");
    let shared = FileStore::new(&kv);
    move_keys(&private, &shared)?;
    move_data(&old, &new, &group.join(".widget-store-file"), true)?;
    let install = crate::install_id(app);
    for (name, value) in crate::defaults::read(&install, Store::STATE) {
        let key = &name[Store::STATE.len()..];
        insert(&shared, STATE, key, value.as_bytes())?;
        crate::defaults::write(&install, &name, None).map_err(Error::other)?;
    }
    // A previous launch may have moved the last value but failed to
    // invalidate the extension's cached timeline. Retry that step too.
    if (kv.try_exists()? || new.try_exists()?)
        && !super::publish_widget_change(group.to_owned(), writer.to_owned())
    {
        return Err(Error::other("could not invalidate widget timelines"));
    }
    File::create_new(ready)?;
    Ok(())
}

fn kv_error(error: ibex2::boundary::HostError) -> Error {
    Error::other(error.to_string())
}

// Only the owning app writes the store. The extension can read each key
// as soon as FileStore publishes its complete value.
fn insert(store: &FileStore, scope: &str, key: &str, bytes: &[u8]) -> io::Result<()> {
    if store.get(scope, key).map_err(kv_error)?.is_some() {
        return Ok(());
    }
    store.set(scope, key, bytes).map_err(kv_error)
}

fn move_keys(root: &Path, shared: &FileStore) -> io::Result<()> {
    if !root.try_exists()? {
        return Ok(());
    }
    let private = FileStore::new(root);
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(scope) = name.to_str().filter(|s| kv::is_valid_scope(s)) else {
            continue;
        };
        if !entry.file_type()?.is_dir() {
            continue;
        }
        for key in private.keys(scope).map_err(kv_error)? {
            // The phone's format floor stays private across widget changes.
            if scope == WATCH_SCOPE && key == "floor" {
                continue;
            }
            if let Some(value) = private.get(scope, &key).map_err(kv_error)? {
                insert(shared, scope, &key, &value)?;
                private.delete(scope, &key).map_err(kv_error)?;
            }
        }
    }
    Ok(())
}

fn move_data(old: &Path, new: &Path, temporary: &Path, root: bool) -> io::Result<()> {
    if !old.try_exists()? {
        return Ok(());
    }
    fs::create_dir_all(new)?;
    if !fs::symlink_metadata(new)?.is_dir() {
        return Err(Error::other("expected a directory in shared app data"));
    }
    for entry in fs::read_dir(old)? {
        let entry = entry?;
        let name = entry.file_name();
        if root && name.eq_ignore_ascii_case(".exact-staging") {
            continue;
        }
        let from = entry.path();
        let to = new.join(name);
        let kind = entry.file_type()?;
        if kind.is_dir() {
            move_data(&from, &to, temporary, false)?;
        } else if kind.is_file() {
            move_file(&from, &to, temporary)?;
        }
    }
    Ok(())
}

fn move_file(from: &Path, to: &Path, temporary: &Path) -> io::Result<()> {
    // Stage outside app:/data. A retry can unlink a crash leftover
    // without truncating the file it may already be linked to.
    match fs::remove_file(temporary) {
        Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    if !to.try_exists()? {
        fs::copy(from, temporary)?;
        File::open(temporary)?.sync_all()?;
        match fs::hard_link(temporary, to) {
            Err(e) if e.kind() != ErrorKind::AlreadyExists => return Err(e),
            _ => {}
        }
        fs::remove_file(temporary)?;
    }
    if !fs::symlink_metadata(to)?.is_file() {
        return Err(Error::other("expected a regular file in shared app data"));
    }
    // A later failure must not restore a file the app then deletes.
    File::open(to.parent().unwrap())?.sync_all()?;
    fs::remove_file(from)
}

#[cfg(test)]
#[path = "widget_store_tests.rs"]
mod widget_store_tests;
