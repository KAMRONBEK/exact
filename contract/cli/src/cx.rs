//! Explicit per-compilation runtime context for `contract/cli` (`LLP 1243.003` D1, `P12`).
//!
//! Replaces the former `workspace_policy::ACTIVE_POLICY`, `retained::PROGRAM`, and
//! `sources/overlays::{DESIGN_TEXT, CONTRACT_TEXT}` thread-locals with explicit borrowed state
//! threaded through source loading, resolution, and lowering.

use crate::cache::{FileLoad, SessionCache};
use crate::lowered::CheckedSelection;
use crate::retained::RetentionState;
use crate::workspace_policy::ActivePolicy;
use crate::CompileError;
use contract_syntax::File;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};
use std::{fs, io};

/// Explicit per-compile context carrying overlays, workspace containment policy,
/// Layer 1 incremental cache, and optional design-server retention state.
#[derive(Default)]
pub(crate) struct CompileCx<'a> {
    pub(crate) contract_overlays: BTreeMap<PathBuf, Arc<str>>,
    pub(crate) design_overlay: Option<(PathBuf, Arc<str>)>,
    pub(crate) preview: Option<String>,
    /// The reader names the declarations as they are written
    /// ([`contract_syntax::normalize_authored`]).
    pub(crate) as_written: bool,
    /// The app whose design an entry that is not `app.contract` takes.
    pub(crate) design_app: Option<PathBuf>,
    pub(crate) policy: Option<ActivePolicy>,
    pub(crate) cache: Option<&'a mut SessionCache>,
    pub(crate) retention: Option<RetentionState>,
    pub(crate) authored_test: bool,
    /// The program runs without a host. Unless `page_target` names a platform, it answers as the
    /// web on every machine.
    pub(crate) hostless: bool,
    /// See the same field of [`crate::CompileSession`].
    pub(crate) spaced_views: bool,
    pub(crate) page_target: Option<String>,
    /// The plan is stored as its host reads it, not as a later step of the build changes it.
    pub(crate) publishing: bool,
    /// While the whole program is compiled: the program for `page_target` alone, which takes the
    /// types that the other arms settle.
    pub(crate) selected: Option<Box<File>>,
    /// Takes `selected` as soon as it has those types, for the thread that compiles it while the
    /// rest of the whole program is compiled.
    pub(crate) selected_ready: Option<mpsc::SyncSender<Box<File>>>,
    /// How many programs for a target came from that thread.
    #[cfg(test)]
    pub(crate) overlapped: usize,
    /// Compile the two programs one after the other.
    #[cfg(test)]
    pub(crate) serial: bool,
    /// The selection of the language check that this admission follows.
    pub(crate) checked: Option<CheckedSelection>,
    /// See the same fields of [`crate::CompileSession`].
    pub(crate) refuse_whole: bool,
    pub(crate) took_whole: bool,
    /// The warnings of that admission's program for its target.
    pub(crate) target_warnings: Vec<CompileError>,
    pub(crate) verification_entry: Option<PathBuf>,
    pub(crate) observed_paths: Option<&'a mut Vec<PathBuf>>,
    pub(crate) signatures: Option<Box<crate::edits::SignatureEdits>>,
    pub(crate) diagnostic_sources: Option<BTreeMap<PathBuf, Arc<str>>>,
}

impl<'a> CompileCx<'a> {
    /// Empty context with no overlays, policy, cache, or retention state.
    pub(crate) fn empty() -> Self {
        Self::default()
    }

    /// The inputs of this compile without its caches and results, for a compile on another
    /// thread.
    pub(crate) fn inputs(&self) -> CompileCx<'static> {
        CompileCx {
            contract_overlays: self.contract_overlays.clone(),
            design_overlay: self.design_overlay.clone(),
            preview: self.preview.clone(),
            design_app: self.design_app.clone(),
            policy: self.policy.clone(),
            authored_test: self.authored_test,
            hostless: self.hostless,
            spaced_views: self.spaced_views,
            page_target: self.page_target.clone(),
            publishing: self.publishing,
            verification_entry: self.verification_entry.clone(),
            ..CompileCx::default()
        }
    }

    /// Look up an overlaid Contract source text by canonical or raw key.
    pub(crate) fn held_contract_text(&self, key: &Path) -> Option<String> {
        self.contract_overlays.get(key).map(|s| s.to_string())
    }

    /// Look up an overlaid Contract source text by path (canonicalizing if needed).
    pub(crate) fn contract_text(&self, path: &Path) -> Option<String> {
        let key = contract_key(path);
        self.held_contract_text(&key)
            .or_else(|| self.held_contract_text(path))
    }

    /// Whether `path` has an active design overlay.
    pub(crate) fn has_design_overlay(&self, path: &Path) -> bool {
        let key = design_key(path);
        self.design_overlay.as_ref().is_some_and(|(p, _)| *p == key)
    }

    /// Look up the overlaid `.forma` design text for `path`.
    pub(crate) fn design_text(&self, path: &Path) -> Option<String> {
        let key = design_key(path);
        let (held, text) = self.design_overlay.as_ref()?;
        (*held == key).then(|| text.to_string())
    }

    /// Update the active design overlay text for `path` during replay.
    pub(crate) fn advance_design_text(&mut self, path: &Path, text: impl Into<Arc<str>>) {
        let key = design_key(path);
        let (_, previous) = self
            .design_overlay
            .as_mut()
            .filter(|(p, _)| *p == key)
            .expect("replay holds the current design text");
        *previous = text.into();
    }

    /// Whether `app` is currently inside a verification-capture design edit.
    pub(crate) fn is_verification_edit(&self, app: &Path) -> bool {
        self.verification_entry.as_deref() == Some(app)
    }

    /// Try to parse `src` through the session's content-addressed Layer 1 cache.
    pub(crate) fn try_parse_cached(
        &mut self,
        load: &mut FileLoad,
        path: &Path,
        src: &str,
        source_id: u32,
    ) -> Option<Result<(File, Arc<contract_syntax::scope::FileRefSummary>), contract_syntax::Partial>>
    {
        let cache = self.cache.as_deref_mut()?;
        Some(cache.parse_unit(load, path, src, source_id))
    }

    /// Intern static data file bytes through the session's Layer 1 cache if present.
    pub(crate) fn intern_cached_data_bytes(
        &mut self,
        canonical_path: &Path,
        bytes: Vec<u8>,
    ) -> Result<Arc<str>, std::string::FromUtf8Error> {
        if let Some(cache) = self.cache.as_deref_mut() {
            cache.intern_data_bytes(&canonical_path.to_path_buf(), bytes)
        } else {
            String::from_utf8(bytes).map(Arc::from)
        }
    }

    /// The TypeScript files that the session knows. Give them back with
    /// [`keep_scripts`](Self::keep_scripts) after the walk.
    #[cfg(feature = "ts-imports")]
    pub(crate) fn take_scripts(&mut self) -> crate::sources::scripts::Scripts {
        let cache = self.cache.as_deref_mut();
        cache.map_or_else(Default::default, |cache| std::mem::take(&mut cache.scripts))
    }

    #[cfg(feature = "ts-imports")]
    pub(crate) fn keep_scripts(&mut self, scripts: crate::sources::scripts::Scripts) {
        if let Some(cache) = self.cache.as_deref_mut() {
            cache.scripts = scripts;
        }
    }

    /// Returns the active [`WorkspacePolicy`] root, if any.
    pub(crate) fn policy_root(&self) -> Option<&Path> {
        self.policy.as_ref().map(|p| p.root.as_path())
    }
}

pub(crate) fn contract_key(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            if let Some(key) = missing_file_key(path) {
                return key;
            }
        }
        path.to_path_buf()
    })
}

/// An unsaved file can have a canonical identity when its parent exists.
/// A dangling symlink is still a named filesystem entry.
pub(crate) fn missing_file_key(path: &Path) -> Option<PathBuf> {
    if fs::symlink_metadata(path).err()?.kind() != io::ErrorKind::NotFound {
        return None;
    }
    let name = path.file_name()?;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .canonicalize()
        .ok()?;
    parent.is_dir().then(|| parent.join(name))
}

pub(crate) fn design_key(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| {
        path.parent()
            .zip(path.file_name())
            .and_then(|(dir, name)| dir.canonicalize().ok().map(|dir| dir.join(name)))
            .unwrap_or_else(|| path.to_owned())
    })
}
