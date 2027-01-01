//! A lease and atomic, flushed records in one private folder.
use crate::Records;
use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub struct Store {
    folder: PathBuf,
    _lease: File,
    locked: bool,
    never_renamed: BTreeSet<String>,
    changed: BTreeSet<String>,
}
impl Store {
    pub fn open(folder: impl AsRef<Path>) -> io::Result<Self> {
        let folder = folder.as_ref().to_owned();
        let mut directories = fs::DirBuilder::new();
        directories.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            directories.mode(0o700);
        }
        let mut missing = Vec::new();
        let mut ancestor = folder.as_path();
        while !ancestor.as_os_str().is_empty() && !ancestor.exists() {
            missing.push(ancestor.to_owned());
            let Some(parent) = ancestor.parent() else {
                break;
            };
            ancestor = parent;
        }
        directories.create(&folder)?;
        for directory in missing.into_iter().rev() {
            sync_directory(
                directory
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .unwrap_or(Path::new(".")),
            )?;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if fs::metadata(&folder)?.permissions().mode() & 0o077 != 0 {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "make the kept operations folder private (0700)",
                ));
            }
        }
        let lease = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(folder.join("lock"))?;
        let locked = lease.try_lock().is_ok();
        Ok(Self {
            folder,
            _lease: lease,
            locked,
            never_renamed: BTreeSet::new(),
            changed: BTreeSet::new(),
        })
    }
    fn path(&self, id: &str) -> io::Result<PathBuf> {
        if !self.locked {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        if !id_name(id) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let path = self.folder.join(id);
        match fs::read_to_string(&path) {
            Ok(text) if exact_kept::decode(&text).is_none_or(|r| r.id != id) => {
                Err(io::Error::other("unreadable kept record"))
            }
            Ok(_) => Ok(path),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(path),
            Err(e) => Err(e),
        }
    }
    fn flush_folder(&self) -> io::Result<()> {
        sync_directory(&self.folder)
    }
}
fn sync_directory(path: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // A directory needs backup semantics; FlushFileBuffers needs write access.
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x02000000;
        OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)?
            .sync_all()
    }
    #[cfg(not(windows))]
    File::open(path)?.sync_all()
}
fn id_name(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit() && !b.is_ascii_uppercase()
            }
        })
        && id.as_bytes()[14] == b'7'
        && matches!(id.as_bytes()[19], b'8' | b'9' | b'a' | b'b')
}
fn full_flush(file: &File) -> io::Result<()> {
    #[cfg(target_vendor = "apple")]
    return rustix::fs::fcntl_fullfsync(file).map_err(Into::into);
    #[cfg(not(target_vendor = "apple"))]
    file.sync_all()
}
impl Store {
    fn load_synced(
        &mut self,
        sync: impl FnOnce(&Self) -> io::Result<()>,
    ) -> io::Result<Vec<(String, String)>> {
        if !self.locked {
            self.locked = self._lease.try_lock().is_ok();
        }
        if !self.locked {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        sync(self)?;
        let mut records = Vec::new();
        for entry in fs::read_dir(&self.folder)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if !id_name(&name) {
                continue;
            }
            let bytes = fs::read(entry.path())?;
            records.push((name, String::from_utf8_lossy(&bytes).into_owned()));
        }
        records.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(records)
    }
    fn save_synced(
        &mut self,
        id: &str,
        text: &str,
        sync: impl FnOnce(&Self) -> io::Result<()>,
    ) -> io::Result<()> {
        let to = self.path(id)?;
        if exact_kept::decode(text).is_none_or(|r| r.id != id) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if !to.exists() && !self.changed.contains(id) {
            self.never_renamed.insert(id.into());
        }
        let stage = self.folder.join(format!("{id}.stage"));
        let mut options = OpenOptions::new();
        match fs::remove_file(&stage) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&stage)?;
        file.write_all(text.as_bytes())?;
        full_flush(&file)?;
        drop(file);
        fs::rename(stage, to)?;
        self.never_renamed.remove(id);
        self.changed.insert(id.into());
        sync(self)
    }
    fn remove_synced(
        &mut self,
        id: &str,
        sync: impl FnOnce(&Self) -> io::Result<()>,
    ) -> io::Result<()> {
        let path = self.path(id)?;
        if self.never_renamed.contains(id) {
            return Ok(());
        }
        match fs::remove_file(path) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        self.changed.insert(id.into());
        sync(self)
    }
}
impl Records for Store {
    fn load(&mut self) -> io::Result<Vec<(String, String)>> {
        self.load_synced(Self::flush_folder)
    }
    fn save(&mut self, id: &str, text: &str) -> io::Result<()> {
        self.save_synced(id, text, Self::flush_folder)
    }
    fn remove(&mut self, id: &str) -> io::Result<()> {
        self.remove_synced(id, Self::flush_folder)
    }
    fn random(&mut self) -> io::Result<[u8; 16]> {
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).map_err(|e| io::Error::other(e.to_string()))?;
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests;

#[cfg(all(test, windows))]
#[test]
fn windows_directory_sync_replacement_and_removal() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("app/state/operations");
    let mut store = Store::open(&folder).unwrap();
    assert!(store.load().unwrap().is_empty());
    let id = crate::uuid(1_800_000_000_000, [7; 16]);
    let mut record = exact_kept::Record::new(
        id.clone(),
        "bought".into(),
        "".into(),
        1_800_000_000_000,
        1_800_000_300_000,
        "request".into(),
    );
    store.save(&id, &exact_kept::encode(&record)).unwrap();
    record.may_have = true;
    let text = exact_kept::encode(&record);
    store.save(&id, &text).unwrap();
    drop(store);
    let mut store = Store::open(folder).unwrap();
    assert_eq!(store.load().unwrap(), [(id.clone(), text)]);
    store.remove(&id).unwrap();
    store.remove(&id).unwrap();
    assert!(store.load().unwrap().is_empty());
}
