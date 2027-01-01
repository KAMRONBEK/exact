//! Which of a build's lookups the walk of the app's folder does not cover. A resolver asks for
//! many names of a module that no file has, and every look would ask for each of them again.

use super::listed;
use std::{
    collections::{BTreeMap, HashMap},
    ffi::OsString,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

/// Leave out each path where the walk finds a file, or would find a file or link that a person adds.
pub(in crate::ops::dev) fn unwalked(
    root: &Path,
    data_dir: Option<&Path>,
    paths: impl IntoIterator<Item = PathBuf>,
) -> Vec<PathBuf> {
    let mut folders = Folders {
        root,
        data_dir,
        read: HashMap::from([(root.to_owned(), others(root))]),
    };
    let mut paths: Vec<_> = paths.into_iter().collect();
    // The walk does not report a folder, so a name without an extension stays. Of a folder such as
    // `v1.0` a build uses only the files, which the walk reports.
    paths.retain(|path| path.extension().is_none() || !folders.cover(path));
    paths
}

/// The entries of a folder that are no regular file, and whether each is a folder.
type Others = BTreeMap<OsString, bool>;

struct Folders<'a> {
    root: &'a Path,
    data_dir: Option<&'a Path>,
    /// `None` for a folder that the walk does not read.
    read: HashMap<PathBuf, Option<Others>>,
}

impl Folders<'_> {
    fn cover(&mut self, path: &Path) -> bool {
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
            return false;
        };
        let others = self.others(parent);
        name.to_str().is_some_and(listed) && others.is_some_and(|all| !all.contains_key(name))
    }

    fn others(&mut self, folder: &Path) -> Option<&Others> {
        if !self.read.contains_key(folder) {
            let reads = folder.starts_with(self.root)
                && Some(folder) != self.data_dir
                && self.reaches(folder);
            let all = reads.then(|| others(folder)).flatten();
            self.read.insert(folder.to_owned(), all);
        }
        self.read[folder].as_ref()
    }

    /// Whether the walk goes from the folder above into `folder`, which can be missing.
    fn reaches(&mut self, folder: &Path) -> bool {
        let (Some(parent), Some(name)) = (folder.parent(), folder.file_name()) else {
            return false;
        };
        let above = self.others(parent);
        name.to_str().is_some_and(listed)
            && above.is_some_and(|all| all.get(name).copied().unwrap_or(true))
    }
}

fn others(folder: &Path) -> Option<Others> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Some(Others::new()),
        Err(_) => return None,
    };
    let mut others = Others::new();
    for entry in entries.flatten() {
        let ty = entry.file_type().ok()?;
        if !ty.is_file() {
            others.insert(entry.file_name(), ty.is_dir());
        }
    }
    Some(others)
}
