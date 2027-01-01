//! Keep each persisted root state in a file of its own (LLP 1231.000 D4, LLP 1172.009 E3).
use exact_core_plan::RootSettings;
use exact_plan::{Plan, SlotsId, Value};
use exact_plan_observe::{decode, encode, not_saved, restore_state, save, PERSIST_LIMIT};
use rustix::fs::{openat, renameat, unlinkat, AtFlags, Mode, OFlags};
use std::{
    collections::BTreeMap,
    fs::{DirBuilder, File, TryLockError},
    io::{self, ErrorKind, Read, Write},
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
};

pub(crate) type Store = Arc<Files>;

pub(crate) struct Files {
    settings: bool,
    path: Option<PathBuf>,
    pub(crate) kept: Option<Arc<crate::host::ExactApp>>,
    // The first worker opens the directory. All windows keep the same lease.
    folder: OnceLock<Option<Folder>>,
    // Encoded values that no file holds. The app's windows share them until it closes.
    unsaved: Mutex<BTreeMap<u32, String>>,
}

struct Folder {
    dir: File,
    writable: bool,
}

pub(crate) fn open(plan: &Plan, data: impl FnOnce() -> Result<PathBuf, String>) -> Option<Store> {
    if !plan.root_settings_required() && !plan.has_kept_mutations() {
        return None;
    }
    let settings = plan.root_settings_required();
    let label = if settings { "settings" } else { "operations" };
    let data = data()
        .inspect_err(|e| eprintln!("This app cannot save its {label}: {e}"))
        .ok();
    let kept = plan.has_kept_mutations().then(|| {
        let app = crate::host::ExactApp::new(plan.clone());
        if let Some(folder) = &data {
            app.set_kept_folder(folder.join("operations"));
        } else {
            app.set_kept_store(Box::new(exact_kept_store::Unavailable));
        }
        app
    });
    let path = data.filter(|_| settings).map(|dir| dir.join("settings"));
    Some(Arc::new(Files {
        settings,
        path,
        kept,
        folder: OnceLock::new(),
        unsaved: Mutex::default(),
    }))
}

impl Folder {
    fn open(path: &Path) -> io::Result<Self> {
        DirBuilder::new().recursive(true).mode(0o700).create(path)?;
        let flags = OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let dir = File::from(rustix::fs::open(path, flags, Mode::empty())?);
        if dir.metadata()?.permissions().mode() & 0o077 != 0 {
            return Err(io::Error::other(
                "make the settings directory private (0700)",
            ));
        }
        let writable = match dir.try_lock() {
            Ok(()) => true,
            Err(TryLockError::WouldBlock) => {
                eprintln!("Only the first open copy of this app can save settings.");
                false
            }
            Err(TryLockError::Error(e)) => return Err(e),
        };
        Ok(Self { dir, writable })
    }

    fn read(&self, name: &str) -> io::Result<Vec<u8>> {
        let flags = OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
        let file = File::from(openat(
            &self.dir,
            format!("{name}.json"),
            flags,
            Mode::empty(),
        )?);
        let mut text = Vec::new();
        file.take(PERSIST_LIMIT as u64 + 1).read_to_end(&mut text)?;
        Ok(text)
    }

    fn write(&self, name: &str, text: &str) -> io::Result<()> {
        let next = format!("{name}.new");
        // Discard an interrupted save without following or truncating a link.
        let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC;
        let create = || openat(&self.dir, &next, flags, Mode::RUSR | Mode::WUSR);
        let file = match create() {
            Err(rustix::io::Errno::EXIST) => {
                unlinkat(&self.dir, &next, AtFlags::empty())?;
                create()?
            }
            other => other?,
        };
        File::from(file).write_all(text.as_bytes())?;
        Ok(renameat(
            &self.dir,
            next,
            &self.dir,
            format!("{name}.json"),
        )?)
    }

    fn remove(&self, name: &str) -> io::Result<()> {
        match unlinkat(&self.dir, format!("{name}.json"), AtFlags::empty()) {
            Err(rustix::io::Errno::NOENT) => Ok(()),
            other => Ok(other?),
        }
    }
}

impl Files {
    fn folder(&self) -> Option<&Folder> {
        let path = self.path.as_ref()?;
        self.folder
            .get_or_init(|| {
                Folder::open(path)
                    .inspect_err(|e| eprintln!("Could not open {}: {e}", path.display()))
                    .ok()
            })
            .as_ref()
    }

    pub(crate) fn has_settings(&self) -> bool {
        self.settings
    }
    pub(crate) fn writable(&self) -> bool {
        !self.settings || self.folder().is_some_and(|f| f.writable)
    }
}

impl RootSettings for Files {
    fn load(&self, plan: &Plan, id: SlotsId) -> Option<Value> {
        let slot = plan.slot(id);
        if let Some(text) = self.unsaved.lock().unwrap().get(&id.0) {
            return decode(plan, slot.ty, text.as_bytes());
        }
        let name = plan.str(slot.name);
        match self.folder()?.read(name) {
            Ok(text) => restore_state(plan, id, &text, |why| eprintln!("{why}")),
            Err(error) if error.kind() != ErrorKind::NotFound => {
                eprintln!("Could not read the saved {name}: {error}");
                None
            }
            _ => None,
        }
    }

    fn save(&self, plan: &Plan, id: SlotsId, value: &Value) {
        let slot = plan.slot(id);
        let name = plan.str(slot.name);
        let folder = self.folder().filter(|f| f.writable);
        let kept = folder.is_some_and(|folder| match save(plan, slot.ty, value) {
            None => {
                eprintln!("{}", not_saved(name));
                false
            }
            Some(text) => folder
                .write(name, &text)
                .inspect_err(|e| eprintln!("Could not save {name}: {e}"))
                .is_ok(),
        });
        let mut unsaved = self.unsaved.lock().unwrap();
        if kept {
            unsaved.remove(&id.0);
        } else {
            let mut text = String::new();
            encode(value, &mut text);
            unsaved.insert(id.0, text);
        }
    }

    fn forget(&self, plan: &Plan, id: SlotsId, initial: &Value) {
        let name = plan.str(plan.slot(id).name);
        let folder = self.folder().filter(|f| f.writable);
        if let Some(Err(e)) = folder.map(|folder| folder.remove(name)) {
            eprintln!("Could not forget {name}: {e}");
        }
        let mut text = String::new();
        encode(initial, &mut text);
        self.unsaved.lock().unwrap().insert(id.0, text);
    }
}

#[cfg(test)]
mod tests;
