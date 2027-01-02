//! The stage of a development session stays between builds, so a build writes only what changed.
use super::{
    fs, scan_module, Allocator, BTreeMap, BTreeSet, BuildError, CachedModule, Cow, Digest,
    ModuleRefs, Path, PathBuf, Sha256, Snapshot, SourceType, StageCache, Stager,
    MAX_STAGE_CACHE_ENTRIES,
};
use exact_filesystem::Stamp;
use std::time::SystemTime;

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

// The system can clear temporary files while the preview runs.
fn present(dest: &Path, len: u64) -> bool {
    fs::metadata(dest).is_ok_and(|copy| copy.is_file() && copy.len() == len)
}

impl Stager<'_> {
    /// Resolve the name and check its root on every walk. A stamp can spare the read only
    /// when the private stage still has the copy that went with the scan.
    pub(super) fn cached_file(
        &mut self,
        rel: &Path,
        path: PathBuf,
        dest: &Path,
        ty: Option<SourceType>,
    ) -> Result<Option<ModuleRefs>, BuildError> {
        let cache = self.cache.as_mut().unwrap();
        let digests = self.digests.as_mut().unwrap();
        let now = SystemTime::now();
        #[cfg(test)]
        let now = cache.now.unwrap_or(now);
        let settled = || Stamp::settled(&path, now).ok().flatten();
        let stamp = settled();
        let previous = cache.modules.get(&path).filter(|m| m.ty == ty);
        if let Some(hit) = previous {
            if stamp.is_some()
                && stamp == hit.stamp
                && self.staged_before.get(rel) == Some(&hit.cleaned)
                && present(dest, hit.staged_len)
            {
                #[cfg(any(test, feature = "watch-counts"))]
                if ty.is_some() {
                    cache.hits += 1;
                }
                digests.insert(rel.to_owned(), hit.cleaned);
                self.work.bytes = self.work.bytes.saturating_add(hit.staged_len);
                return Ok(hit.refs.clone());
            }
        }
        #[cfg(test)]
        {
            cache.reads += 1;
        }
        let bytes = fs::read(&path)?;
        let stamp = stamp.filter(|stamp| settled().as_ref() == Some(stamp));
        let raw: [u8; 32] = Sha256::digest(&bytes).into();
        let mut normalized = false;
        let (bytes, refs) = if let Some(ty) = ty {
            let mut text = String::from_utf8(bytes)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
            // Saved source map offsets refer to the text after imports are bound.
            normalized = bind_imports(&mut text);
            let refs = if let Some(refs) = previous
                .filter(|m| m.raw == raw)
                .and_then(|m| m.refs.as_ref())
            {
                #[cfg(any(test, feature = "watch-counts"))]
                {
                    cache.hits += 1;
                }
                refs.strip_maps(&mut text);
                refs.clone()
            } else {
                #[cfg(test)]
                {
                    cache.misses += 1;
                }
                self.arena.reset();
                scan_module(&self.arena, &mut text, ty)?
            };
            normalized |= refs.prepare_declarations(rel, &mut text);
            (text.into_bytes(), Some(refs))
        } else {
            (bytes, None)
        };
        let cleaned = if normalized || refs.as_ref().is_some_and(|r| !r.map_markers.is_empty()) {
            Sha256::digest(&bytes).into()
        } else {
            raw
        };
        if cache.modules.len() >= MAX_STAGE_CACHE_ENTRIES && !cache.modules.contains_key(&path) {
            cache.modules.clear();
        }
        cache.modules.insert(
            path,
            CachedModule {
                ty,
                stamp,
                raw,
                cleaned,
                staged_len: bytes.len() as u64,
                refs: refs.clone(),
            },
        );
        digests.insert(rel.to_owned(), cleaned);
        self.write(rel, dest, &bytes)?;
        self.work.account(bytes.len());
        Ok(refs)
    }

    /// Write a source whose digest is recorded, unless the kept stage has it.
    pub(super) fn write(&self, rel: &Path, dest: &Path, bytes: &[u8]) -> std::io::Result<()> {
        let digest = self.digests.as_ref().and_then(|files| files.get(rel));
        if digest.is_some()
            && digest == self.staged_before.get(rel)
            && present(dest, bytes.len() as u64)
        {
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

pub(crate) fn strip_map_directives(text: &str, ty: SourceType) -> Result<String, BuildError> {
    let mut text = text.to_owned();
    scan_module(&Allocator::default(), &mut text, ty)?;
    Ok(text)
}

pub(super) fn bind_imports(text: &mut String) -> bool {
    if let Cow::Owned(bound) = crate::direct::module_imports(text) {
        *text = bound;
        return true;
    }
    false
}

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

#[test]
fn a_save_opens_and_parses_only_the_changed_module() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut entry = String::new();
    for i in 0..300 {
        entry.push_str(&format!("import './m{i}';\n"));
        fs::write(root.join(format!("m{i}.ts")), "export const n = 1;").unwrap();
    }
    fs::write(root.join("app.ts"), entry).unwrap();
    let mut cache = StageCache::default();
    cache.now = Some(std::time::SystemTime::now() + std::time::Duration::from_secs(60));
    let mut stage = || {
        let mut snapshot =
            super::stage_cached(root, "app.ts", None, None, Some(&mut cache)).unwrap();
        let files = std::mem::take(&mut snapshot.digests);
        let path = snapshot.path().join("m7.ts");
        cache.keep(snapshot, files);
        (
            std::mem::take(&mut cache.reads),
            std::mem::take(&mut cache.misses),
            path,
        )
    };
    let (reads, parses, dest) = stage();
    assert_eq!((reads, parses), (301, 301));
    let changed = root.join("m7.ts");
    let before = changed.metadata().unwrap().modified().unwrap();
    let replace = root.join("new");
    fs::write(&replace, "export const n = 2;").unwrap();
    fs::File::options()
        .write(true)
        .open(&replace)
        .unwrap()
        .set_modified(before)
        .unwrap();
    fs::rename(replace, changed).unwrap();
    assert_eq!(stage(), (1, 1, dest.clone()));
    assert_eq!(fs::read_to_string(&dest).unwrap(), "export const n = 2;");
    fs::remove_file(&dest).unwrap();
    assert_eq!(stage(), (1, 0, dest.clone()));
    assert_eq!(fs::read_to_string(dest).unwrap(), "export const n = 2;");
}

#[test]
fn cached_module_imports_keep_the_staged_names_and_digest() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("app.ts"),
        "import { score } from 'exact:app/local/deck';\n//# sourceMappingURL=app.map\n",
    )
    .unwrap();
    let mut cache = StageCache::default();
    cache.now = Some(SystemTime::now() + std::time::Duration::from_secs(60));
    for (reads, remove) in [(1, false), (0, true), (1, false)] {
        let stage =
            super::stage_cached(dir.path(), "app.ts", None, None, Some(&mut cache)).unwrap();
        let dest = stage.path().join("app.ts");
        let text = fs::read_to_string(&dest).unwrap();
        assert!(text.contains("$local$deck$score as score"), "{text}");
        assert!(!text.contains("//# sourceMappingURL"));
        let files = stage.digests.clone();
        let digest: [u8; 32] = Sha256::digest(text).into();
        assert_eq!(files[Path::new("app.ts")], digest);
        assert_eq!(std::mem::take(&mut cache.reads), reads);
        cache.keep(stage, files);
        if remove {
            fs::remove_file(dest).unwrap();
        }
    }
}
