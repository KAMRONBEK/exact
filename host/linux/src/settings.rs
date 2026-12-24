//! Keep each persisted root state in a file of its own (LLP 1231.000 D4, LLP 1172.009 E3).
use exact_core_plan::RootSettings;
use exact_plan::{Plan, SlotsId, Value};
use exact_plan_observe::{decode, encode, PERSIST_LIMIT};
use std::{
    fs::{self, DirBuilder, File},
    io::{self, ErrorKind, Read},
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    sync::Arc,
};

pub(crate) type Store = Arc<dyn RootSettings>;

struct Files {
    dir: PathBuf,
    /// Held until the process ends. Without it, the settings are only read.
    lease: Option<File>,
}

/// The store for a plan that persists root state, below the app's data directory.
/// An app that cannot keep its settings still opens.
pub(crate) fn open(plan: &Plan, data: Result<PathBuf, String>) -> Option<Store> {
    if !plan.root_settings_required() {
        return None;
    }
    let report = |error: &String| eprintln!("This app cannot save its settings: {error}");
    let dir = data.inspect_err(report).ok()?.join("settings");
    let lease = lease(&dir).inspect_err(report).ok();
    Some(Arc::new(Files { dir, lease }))
}

/// A second copy of the app would write over values that it has not read.
fn lease(dir: &Path) -> Result<File, String> {
    let take = || {
        DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
        let lock = File::create(dir.join("lock"))?;
        lock.try_lock()?;
        Ok(lock)
    };
    take().map_err(|e: io::Error| match e.kind() {
        ErrorKind::WouldBlock => "another copy of it is open".into(),
        _ => format!("{}: {e}", dir.display()),
    })
}

impl Files {
    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{name}.json"))
    }

    /// Read at most one byte past the limit, so a damaged file cannot fill memory.
    fn read(&self, name: &str) -> io::Result<Vec<u8>> {
        let mut text = Vec::new();
        File::open(self.path(name))?
            .take(PERSIST_LIMIT as u64 + 1)
            .read_to_end(&mut text)?;
        Ok(text)
    }

    /// A reader sees the previous value or the new one, never part of either.
    fn write(&self, name: &str, text: &str) -> io::Result<()> {
        let next = self.dir.join(format!("{name}.new"));
        fs::write(&next, text)?;
        fs::rename(next, self.path(name))
    }
}

impl RootSettings for Files {
    fn load(&self, plan: &Plan, id: SlotsId) -> Option<Value> {
        let slot = plan.slot(id);
        let name = plan.str(slot.name);
        match self.read(name) {
            Ok(text) if text.len() <= PERSIST_LIMIT => decode(plan, slot.ty, &text),
            Err(error) if error.kind() != ErrorKind::NotFound => {
                eprintln!("Could not read the saved {name}: {error}");
                None
            }
            _ => None,
        }
    }

    fn save(&self, plan: &Plan, id: SlotsId, value: &Value) {
        let mut text = String::new();
        encode(value, &mut text);
        if self.lease.is_none() || text.len() > PERSIST_LIMIT {
            return;
        }
        let name = plan.str(plan.slot(id).name);
        if let Err(error) = self.write(name, &text) {
            eprintln!("Could not save {name}: {error}");
        }
    }
}

#[cfg(test)]
mod tests;
