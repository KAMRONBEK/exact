//! The stage of a development session stays between builds, so a build writes only what changed.
use super::{fs, BTreeMap, BTreeSet, BuildError, Path, PathBuf, Snapshot, StageCache, Stager};

pub(super) struct Stage {
    pub(super) dir: tempfile::TempDir,
    pub(super) files: BTreeMap<PathBuf, [u8; 32]>,
}

impl StageCache {
    /// Start the next stage from `snapshot`, whose sources are as `files` says.
    pub(crate) fn keep(&mut self, snapshot: Snapshot, files: BTreeMap<PathBuf, [u8; 32]>) {
        let dir = snapshot.dir;
        self.last = Some(Stage { dir, files });
    }
}

impl Stager<'_> {
    /// Write a source whose digest is recorded, unless the kept stage has it.
    pub(super) fn write(&self, rel: &Path, dest: &Path, bytes: &[u8]) -> std::io::Result<()> {
        let digest = self.digests.as_ref().and_then(|files| files.get(rel));
        // A system can clear its folder for temporary files while `exact dev` runs.
        let there = || fs::metadata(dest).is_ok_and(|meta| meta.len() == bytes.len() as u64);
        if digest.is_some() && digest == self.staged_before.get(rel) && there() {
            return Ok(());
        }
        fs::create_dir_all(dest.parent().expect("a file in the stage"))?;
        fs::write(dest, bytes)
    }

    /// Keep a stage that an earlier build left when a source is refused with `error`. Drop it where
    /// a file operation failed, which the stage itself can cause, and where a name is new to it,
    /// which a file system can take for one that it has.
    pub(super) fn keep_refused(&mut self, dir: tempfile::TempDir, error: BuildError) -> BuildError {
        let mut files = std::mem::take(&mut self.staged_before);
        if let (Some(cache), Some(staged)) = (&mut self.cache, &self.digests) {
            let fits = staged.keys().all(|name| files.contains_key(name));
            for (name, digest) in &mut files {
                if staged.get(name).is_some_and(|new| new != digest) {
                    // No contents have this digest, so the next build writes the file.
                    *digest = [0; 32];
                }
            }
            if fits && !files.is_empty() && error.code != crate::IO_ERROR {
                cache.last = Some(Stage { dir, files });
            }
        }
        error
    }
}

/// Leave only `files` and the checker's record. A resolver would find the others. Refuse a stage
/// without an entry for each name: where case does not tell names apart, a write of `word.ts`
/// keeps the entry `Word.ts`.
pub(super) fn remove_others(
    stage: &Path,
    files: &BTreeMap<PathBuf, [u8; 32]>,
) -> std::io::Result<()> {
    let record = Path::new(crate::check::CHECK_RECORD);
    let mut missing: BTreeSet<&Path> = files.keys().flat_map(|file| file.ancestors()).collect();
    missing.remove(Path::new(""));
    let mut folders = vec![PathBuf::new()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(stage.join(&folder))? {
            let entry = entry?;
            let rel = folder.join(entry.file_name());
            let is_folder = entry.file_type()?.is_dir();
            if missing.remove(rel.as_path()) || rel == record {
                if is_folder {
                    folders.push(rel);
                }
            } else if is_folder {
                fs::remove_dir_all(entry.path())?;
            } else {
                fs::remove_file(entry.path())?;
            }
        }
    }
    match missing.first() {
        Some(path) => Err(std::io::Error::other(format!(
            "the stage has no {}",
            path.display()
        ))),
        None => Ok(()),
    }
}

/// Where names differ only for a reader, a write of `word.ts` keeps the entry `Word.ts`.
#[test]
fn a_stage_with_another_spelling_of_a_name_is_refused() {
    let stage = tempfile::tempdir().unwrap();
    for name in ["app.ts", "Word.ts"] {
        fs::write(stage.path().join(name), "").unwrap();
    }
    let files = |names: [&str; 2]| names.map(|name| (name.into(), [0; 32])).into();
    assert!(remove_others(stage.path(), &files(["app.ts", "Word.ts"])).is_ok());
    assert!(remove_others(stage.path(), &files(["app.ts", "word.ts"])).is_err());
}

/// A source that staging refuses says nothing about the kept stage. Its other files stay, and so
/// does the checker's record.
#[test]
fn a_refused_source_keeps_the_stage_for_the_repair() {
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| fs::write(dir.path().join(name), text).unwrap();
    let mut cache = StageCache::default();
    let [one, two] = ["1", "2"].map(|n| format!("import './word';\nexport const n = {n};\n"));
    let word = "export const word = 'one';\n";
    write("app.ts", &one);
    write("word.ts", word);
    let first = super::stage_cached(dir.path(), "app.ts", None, None, Some(&mut cache)).unwrap();
    let path = first.path().to_owned();
    let files = first.digests.clone();
    cache.keep(first, files);
    let mut stage = || super::stage_cached(dir.path(), "app.ts", None, None, Some(&mut cache));
    for _ in 0..2 {
        write("app.ts", &two);
        write(
            "word.ts",
            "export const = ;\n//# sourceMappingURL=word.js.map\n",
        );
        let error = stage().unwrap_err();
        assert!(error.message.contains("source map"), "{error}");
    }
    // Undo both edits. The refused builds have written the one in `app.ts` into the stage.
    write("app.ts", &one);
    write("word.ts", word);
    let repaired = stage().unwrap();
    assert_eq!(repaired.path(), path);
    for (name, text) in [("app.ts", one.as_str()), ("word.ts", word)] {
        assert_eq!(fs::read_to_string(path.join(name)).unwrap(), text);
    }
}
