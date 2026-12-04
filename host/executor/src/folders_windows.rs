//! Windows storage roots without enabling child processes or home: (LLP 1173 D4).
use crate::scratch_home::ScratchHome;
use ibex2::stdlib::fs::{
    copy_io_error, KnownFolder, KnownFolderResolver, Roots, WindowsAgentFolders,
};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};

pub(super) struct DriveRoots {
    pub(super) roots: Roots,
    _scratch: Option<Arc<ScratchFolders>>,
}

struct ScratchFolders {
    // Cleared before `_home` drops so no lookup starts after retirement and an
    // in-flight lookup never delays or prevents cleanup.
    slot: Arc<Mutex<Option<Arc<io::Result<WindowsAgentFolders>>>>>,
    _home: Option<ScratchHome>,
}

impl Drop for ScratchFolders {
    fn drop(&mut self) {
        let folders = self
            .slot
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        drop(folders);
    }
}

pub(super) fn from_env(temp: impl FnOnce() -> PathBuf) -> DriveRoots {
    let supplied = if std::env::var("EXACT_AGENT").as_deref() == Ok("1") {
        match std::env::var_os("EXACT_AGENT_HOME") {
            Some(home) => Some(PathBuf::from(home)),
            None => return scratch(&temp()),
        }
    } else {
        None
    };
    DriveRoots {
        roots: roots(supplied),
        _scratch: None,
    }
}

fn scratch(parent: &Path) -> DriveRoots {
    // Replacement executors share the drive's home while both are alive.
    static LIVE: Mutex<Weak<ScratchFolders>> = Mutex::new(Weak::new());
    let mut live = LIVE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let scratch = live.upgrade().unwrap_or_else(|| {
        let (home, folders) = match ScratchHome::new(parent) {
            Ok(home) => {
                let folders = WindowsAgentFolders::new(home.path());
                (Some(home), folders)
            }
            Err(error) => (None, Err(error)),
        };
        let scratch = Arc::new(ScratchFolders {
            slot: Arc::new(Mutex::new(Some(Arc::new(folders)))),
            _home: home,
        });
        *live = Arc::downgrade(&scratch);
        scratch
    });
    // The global resolver and any in-flight lookup hold only the folder slot,
    // never the scratch-home cleanup guard.
    let slot = Arc::clone(&scratch.slot);
    DriveRoots {
        roots: Roots {
            known_folder: Some(Arc::new(move |name| {
                let folders = slot
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .clone()
                    .ok_or_else(|| {
                        io::Error::new(io::ErrorKind::NotFound, "the agent scratch home has closed")
                    })?;
                resolve(&folders, name)
            })),
            ..Default::default()
        },
        _scratch: Some(scratch),
    }
}

fn roots(agent_home: Option<PathBuf>) -> Roots {
    let resolve: KnownFolderResolver = match agent_home {
        Some(home) => {
            let folders = WindowsAgentFolders::new(&home);
            Arc::new(move |name| resolve(&folders, name))
        }
        None => Arc::new(|name| exact_data::known_folders::windows_storage(name).map(Into::into)),
    };
    Roots {
        known_folder: Some(resolve),
        ..Default::default()
    }
}

fn resolve(folders: &io::Result<WindowsAgentFolders>, name: &str) -> io::Result<KnownFolder> {
    folders.as_ref().map_err(copy_io_error)?.resolve(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_roots_remain_inside_the_drives_home() {
        let home =
            std::env::temp_dir().join(format!("exact-windows-folders-{}", std::process::id()));
        let roots = roots(Some(home.clone()));
        assert!(roots.home.is_none());
        assert!(roots.bundle.is_none());
        let resolve = roots.known_folder.unwrap();
        for name in [
            "desktop",
            "documents",
            "downloads",
            "music",
            "pictures",
            "videos",
            "screenshots",
        ] {
            let folder = resolve(name).unwrap();
            assert!(folder
                .path
                .starts_with(std::fs::canonicalize(&home).unwrap()));
            assert!(folder.directory.unwrap().metadata().unwrap().is_dir());
        }
        assert!(home.join("Pictures/Screenshots").is_dir());
        drop(resolve);
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn in_flight_lookup_does_not_prevent_scratch_home_cleanup() {
        struct TempBase(PathBuf);
        impl Drop for TempBase {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }

        let base = TempBase(std::env::temp_dir().join(format!(
            "exact-windows-scratch-ownership-{}",
            ibex2::stdlib::crypto::random_uuid().unwrap()
        )));
        std::fs::create_dir(&base.0).unwrap();

        let drive = scratch(&base.0);
        let weak_guard = Arc::downgrade(drive._scratch.as_ref().unwrap());
        let held_lookup = drive
            ._scratch
            .as_ref()
            .unwrap()
            .slot
            .lock()
            .unwrap()
            .clone()
            .unwrap();
        let resolve = drive.roots.known_folder.clone().unwrap();
        let home = resolve("screenshots")
            .unwrap()
            .path
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .to_owned();

        // Dropping the last drive retires the cleanup guard immediately even
        // while a worker still holds a cloned folder resolver.
        drop(drive);
        assert!(weak_guard.upgrade().is_none());
        assert_eq!(
            resolve("screenshots")
                .err()
                .expect("retired resolver must fail")
                .kind(),
            io::ErrorKind::NotFound
        );
        drop(held_lookup);
        assert!(!home.exists());

        // Without an in-flight lookup, dropping the drive removes its home cleanly.
        let clean = scratch(&base.0);
        let clean_home = (clean.roots.known_folder.as_ref().unwrap())("screenshots")
            .unwrap()
            .path
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .to_owned();
        drop(clean);
        assert!(!clean_home.exists());

        // A temp path that cannot host a directory does not panic startup; the
        // creation error surfaces on folder use and leaves the path untouched.
        let blocked = base.0.join("not-a-directory");
        std::fs::write(&blocked, b"file").unwrap();
        let failed = scratch(&blocked);
        assert!(failed._scratch.as_ref().unwrap()._home.is_none());
        assert!((failed.roots.known_folder.as_ref().unwrap())("screenshots").is_err());
        drop(failed);
        assert_eq!(std::fs::read(&blocked).unwrap(), b"file");
    }
}
