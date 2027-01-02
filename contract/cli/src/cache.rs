//! Front-end and plan caches for a single session (LLP 1243.003 D2, D4).
//!
//! Caches strictly **pure, context-independent** per-file artifacts keyed by SHA-256 of
//! exact file bytes (never mtime alone):
//! - `FileUnitCache`: raw parsed `Arc<contract_syntax::File>` (normalized to `source_id = 0`
//!   and remapped via `File::remap_source_id` on load) + `Arc<FileRefSummary>`.
//! - `ParsedDesignCache`: parsed `Arc<exact_forma::Design>` keyed by SHA-256 of `.forma` bytes.
//! - `DataCache`: raw UTF-8 `Arc<str>` for static `data ... from "..."` files keyed by
//!   `(canonical_path, sha256(bytes))`.
//! - `Scripts`: the imports, exports, grants and native calls of each TypeScript file that
//!   `app.ts` reaches. A file is read again unless its size, its times and its identity are as they
//!   were, and parsed again only if its text changed. It is dropped after eight walks that did
//!   not reach it, and no number of files limits it.
//! - Elsewhere, bounded LRU eviction (`MAX_CACHE_ENTRIES = 1,024`) so long-running `exact dev` and
//!   `exact dev-preflight` sessions keep bounded memory with zero process-wide state (`P12`).
//!
//! The session also keeps one plan and the inputs needed to validate it.

use contract_syntax::{scope::FileRefSummary, File};
use exact_forma as forma;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Lowering inputs supplied alongside the merged program.
#[derive(PartialEq)]
pub(crate) struct LoweredKey {
    pub(crate) strings: Option<Arc<contract_types::strings::Strings>>,
    pub(crate) asset_root: Option<PathBuf>,
    pub(crate) manifest: Option<serde_json::Value>,
    pub(crate) capture: contract_lower::CaptureSites,
    pub(crate) profile: contract_lower::Profile,
    pub(crate) tier: contract_lower::ComponentTier,
    pub(crate) host: Option<String>,
    pub(crate) web_target: bool,
    pub(crate) web_mounted_references: bool,
    pub(crate) spaced_views: bool,
    pub(crate) declared_views: std::collections::BTreeMap<String, contract_lower::DeclaredView>,
}

/// Compare the program by reference so a hit never clones the syntax tree.
pub(crate) struct Lowered {
    pub(crate) file: File,
    pub(crate) key: LoweredKey,
    pub(crate) reads: contract_lower::LowerReads,
    pub(crate) plan: exact_plan::Plan,
    pub(crate) sites: Option<contract_lower::Sites>,
    pub(crate) icon_paths: Vec<PathBuf>,
}

/// Maximum retained entries per cache map before LRU eviction (`LLP 1243.003` D2).
pub const MAX_CACHE_ENTRIES: usize = 1_024;

/// Cached pure parsed file unit (normalized at `source_id = 0`).
#[derive(Clone)]
pub(crate) struct CachedFileUnit {
    pub(crate) file: Arc<File>,
    pub(crate) summary: Arc<FileRefSummary>,
}

/// Content-addressed LRU cache entry tagged with a monotonic access tick.
struct Entry<V> {
    value: V,
    last_used: u64,
}

type FileKey = (PathBuf, [u8; 32]);

/// Entries evicted before their first lookup in this source traversal.
#[derive(Default)]
pub(crate) struct FileLoad {
    before: u64,
    evicted: HashMap<FileKey, CachedFileUnit>,
}

/// Session cache counters for observability and W10 checks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CacheStats {
    /// Number of `.contract` files served from the content-addressed parse cache.
    pub file_hits: u64,
    /// Number of `.contract` files parsed from source text.
    pub file_misses: u64,
    /// Number of `.forma` designs served from the content-addressed design parse cache.
    pub design_hits: u64,
    /// Number of `.forma` designs parsed from source text.
    pub design_misses: u64,
    /// Number of static `data` files served from the content-addressed data cache.
    pub data_hits: u64,
    /// Number of static `data` files decoded fresh.
    pub data_misses: u64,
    /// Number of builds that reused the last lowered plan.
    pub plan_hits: u64,
    /// Number of TypeScript files read for the imports of `app.ts`.
    pub script_reads: u64,
    /// Number of those files that were parsed.
    pub script_parses: u64,
}

/// Caches owned by one [`crate::CompileSession`] (`P12`).
#[derive(Default)]
pub struct SessionCache {
    tick: u64,
    files: HashMap<FileKey, Entry<CachedFileUnit>>,
    designs: HashMap<[u8; 32], Entry<Arc<forma::Design>>>,
    data: HashMap<(PathBuf, [u8; 32]), Entry<Arc<str>>>,
    pub(crate) lowered: Option<Arc<Lowered>>,
    #[cfg(feature = "ts-imports")]
    pub(crate) scripts: crate::sources::scripts::Scripts,
    stats: CacheStats,
}

impl crate::CompileSession {
    /// Let go of the last lowered plan. Its next compile lowers again.
    pub fn forget_plan(&mut self) {
        self.cache.lowered = None;
    }

    /// How many plans this session holds: the last one, and the one it was pruned from.
    pub fn kept_plans(&self) -> usize {
        let sites = |last: &Arc<Lowered>| last.sites.as_ref().is_some_and(|s| s.unpruned.is_some());
        (self.cache.lowered.as_ref()).map_or(0, |last| 1 + usize::from(sites(last)))
    }

    /// A web build collects warnings, so it cannot use an earlier lowered plan.
    /// Keep the most recent parses that fit and report their authored view nodes.
    pub fn trim_for_web_publication(&mut self) -> usize {
        const LIMIT: usize = 16_384;
        self.cache.lowered = None;
        let files = &mut self.cache.files;
        let mut recent: Vec<_> = files.values().collect();
        recent.sort_unstable_by_key(|entry| std::cmp::Reverse(entry.last_used));
        let mut remaining = LIMIT;
        let mut discard = std::collections::HashSet::new();
        for entry in recent {
            let file = &entry.value.file;
            let nodes = file
                .components
                .iter()
                .chain(&file.members)
                .flat_map(|component| contract_syntax::Node::walk(&component.view))
                .take(remaining + 1)
                .count();
            if nodes > remaining {
                discard.insert(entry.last_used);
            } else {
                remaining -= nodes;
            }
        }
        files.retain(|_, entry| !discard.contains(&entry.last_used));
        LIMIT - remaining
    }
}

impl SessionCache {
    /// Snapshot of hit/miss counters for this session.
    pub fn stats(&self) -> CacheStats {
        CacheStats {
            #[cfg(feature = "ts-imports")]
            script_reads: self.scripts.reads,
            #[cfg(feature = "ts-imports")]
            script_parses: self.scripts.parses,
            ..self.stats
        }
    }

    /// Reset hit/miss counters (useful between warm-edit benchmark turns).
    pub fn reset_stats(&mut self) {
        self.stats = CacheStats::default();
        #[cfg(feature = "ts-imports")]
        {
            self.scripts.reads = 0;
            self.scripts.parses = 0;
        }
    }

    /// A cache that holds only this one's lowered plan, for a compile that can be dropped.
    pub(crate) fn fork_lowered(&self) -> Self {
        Self {
            lowered: self.lowered.clone(),
            ..Self::default()
        }
    }

    /// Take the plan and the plan hits of a [`fork`](Self::fork_lowered) whose compile counts.
    pub(crate) fn adopt_lowered(&mut self, fork: Self) {
        self.lowered = fork.lowered;
        self.stats.plan_hits += fork.stats.plan_hits;
    }

    /// Clear all cached entries.
    pub fn clear(&mut self) {
        self.files.clear();
        self.designs.clear();
        self.data.clear();
        self.lowered = None;
        #[cfg(feature = "ts-imports")]
        self.scripts.clear();
    }

    pub(crate) fn reuse_lowered(&mut self, file: &File, key: &LoweredKey) -> Option<&Lowered> {
        let last = self.lowered.as_deref()?;
        if last.key != *key
            || last.file != *file
            || !last
                .reads
                .reusable(key.asset_root.as_deref(), key.manifest.as_ref())
        {
            return None;
        }
        self.stats.plan_hits += 1;
        Some(last)
    }

    fn next_tick(&mut self) -> u64 {
        self.tick = self.tick.wrapping_add(1);
        self.tick
    }

    pub(crate) fn file_load(&self) -> FileLoad {
        FileLoad {
            before: self.tick,
            ..FileLoad::default()
        }
    }

    /// Parse `src` cleanly using the Layer 1 content-addressed `FileUnitCache`, remapping
    /// spans to `source_id`. Files with syntax errors bypass the cache so partial recovery
    /// diagnostics remain identical to a cold parse.
    pub(crate) fn parse_unit(
        &mut self,
        load: &mut FileLoad,
        path: &Path,
        src: &str,
        source_id: u32,
    ) -> Result<(File, Arc<FileRefSummary>), contract_syntax::Partial> {
        let hash = sha256_bytes(src.as_bytes());
        let key = (path.to_owned(), hash);
        let cached = if let Some(entry) = self.files.get_mut(&key) {
            self.tick = self.tick.wrapping_add(1);
            entry.last_used = self.tick;
            Some(entry.value.clone())
        } else if let Some(cached) = load.evicted.remove(&key) {
            self.remember_file(load, key.clone(), cached.clone());
            Some(cached)
        } else {
            None
        };
        if let Some(cached) = cached {
            self.stats.file_hits += 1;
            let mut file = (*cached.file).clone();
            if source_id != 0 {
                file.remap_source_id(source_id);
            }
            return Ok((file, cached.summary));
        }
        self.stats.file_misses += 1;
        // Parse normalized at source_id = 0 for clean hits, or parse directly at `source_id`
        // if partial errors occur so diagnostic source_ids stay exact.
        match contract_syntax::parse_source_partial_raw(src, 0) {
            Ok(parsed) => {
                let summary = Arc::new(contract_syntax::scope::summary(&parsed));
                let cached = CachedFileUnit {
                    file: Arc::new(parsed.clone()),
                    summary: Arc::clone(&summary),
                };
                self.remember_file(load, key, cached);
                let mut file = parsed;
                if source_id != 0 {
                    file.remap_source_id(source_id);
                }
                Ok((file, summary))
            }
            Err(mut partial) => {
                if source_id != 0 {
                    for err in &mut partial.errors {
                        err.span.source_id = source_id;
                    }
                    if let Some(file) = &mut partial.file {
                        file.remap_source_id(source_id);
                    }
                }
                Err(partial)
            }
        }
    }

    fn remember_file(&mut self, load: &mut FileLoad, key: FileKey, value: CachedFileUnit) {
        if self.files.len() == MAX_CACHE_ENTRIES {
            if let Some((old_key, old)) = evict_lru(&mut self.files) {
                if old.last_used <= load.before {
                    load.evicted.insert(old_key, old.value);
                }
            }
        }
        let last_used = self.next_tick();
        self.files.insert(key, Entry { value, last_used });
    }

    /// Parse a `.forma` design text using the content-addressed `ParsedDesignCache`.
    pub fn parse_design(
        &mut self,
        text: &str,
    ) -> Result<Arc<forma::Design>, Vec<forma::Diagnostic>> {
        let hash = sha256_bytes(text.as_bytes());
        if let Some(entry) = self.designs.get_mut(&hash) {
            self.tick = self.tick.wrapping_add(1);
            entry.last_used = self.tick;
            self.stats.design_hits += 1;
            return Ok(Arc::clone(&entry.value));
        }
        self.stats.design_misses += 1;
        let design = Arc::new(forma::parse(text)?);
        if self.designs.len() >= MAX_CACHE_ENTRIES {
            evict_lru(&mut self.designs);
        }
        let tick = self.next_tick();
        self.designs.insert(
            hash,
            Entry {
                value: Arc::clone(&design),
                last_used: tick,
            },
        );
        Ok(design)
    }

    /// Intern UTF-8 static data text by `(canonical_path, sha256(bytes))`, guaranteeing
    /// unchanged-mtime edits with changed content always invalidate the cache (`LLP 1243.003` D2).
    pub(crate) fn intern_data_bytes(
        &mut self,
        canonical_path: &PathBuf,
        bytes: Vec<u8>,
    ) -> Result<Arc<str>, std::string::FromUtf8Error> {
        let hash = sha256_bytes(&bytes);
        let key = (canonical_path.clone(), hash);
        if let Some(entry) = self.data.get_mut(&key) {
            self.tick = self.tick.wrapping_add(1);
            entry.last_used = self.tick;
            self.stats.data_hits += 1;
            return Ok(Arc::clone(&entry.value));
        }
        self.stats.data_misses += 1;
        let text = String::from_utf8(bytes)?;
        let arc: Arc<str> = Arc::from(text);
        if self.data.len() >= MAX_CACHE_ENTRIES {
            evict_lru(&mut self.data);
        }
        let tick = self.next_tick();
        self.data.insert(
            key,
            Entry {
                value: Arc::clone(&arc),
                last_used: tick,
            },
        );
        Ok(arc)
    }
}

fn sha256_bytes(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn evict_lru<K: Eq + std::hash::Hash + Clone, V>(
    map: &mut HashMap<K, Entry<V>>,
) -> Option<(K, Entry<V>)> {
    let oldest = map
        .iter()
        .min_by_key(|(_, entry)| entry.last_used)
        .map(|(k, _)| k.clone())?;
    map.remove_entry(&oldest)
}

#[test]
fn route_detents_reuse_only_the_selected_target() {
    let path = Path::new("app.contract");
    let mut session = crate::CompileSession::new();
    session.set_contract_overlay(
        path,
        r#"routes nav:
  home "/"
  sheet "/sheet" modal detents="389,large" android.detents="50%,large"
component App:
  view:
    text top(nav).name
"#,
    );
    // Hold capture mode and the collection port fixed so only the target changes.
    let android = Some("android");
    for (target, stops, hits) in [
        (android, "50%,large", 0),
        (android, "50%,large", 1),
        (None, "389,large", 1),
        (None, "389,large", 2),
        (android, "50%,large", 2),
    ] {
        let compiled = session.with_cx(|cx| {
            crate::collection::compile_in(
                cx,
                path,
                contract_lower::CaptureSites::Admission,
                false,
                target,
            )
        });
        let crate::PortCompiled::Ordinary(plan, _) = compiled.unwrap() else {
            panic!("expected an ordinary plan");
        };
        assert_eq!(plan.str(plan.routes[1].detents), stops);
        assert_eq!(session.cache_stats().plan_hits, hits);
    }
}

#[test]
fn web_publication_keeps_recent_parses_within_a_view_budget() {
    let mut session = crate::CompileSession::new();
    let mut load = session.cache.file_load();
    let mut remember = |path: &str, nodes| {
        let text = format!(
            "component Screen:\n  view:\n    column:\n{}",
            "      text \"Loading\"\n".repeat(nodes),
        );
        session
            .cache
            .parse_unit(&mut load, Path::new(path), &text, 0)
            .ok()
            .unwrap();
    };
    remember("first.contract", 9_000);
    remember("last.contract", 9_000);
    remember("oversized.contract", 17_000);
    assert_eq!(session.trim_for_web_publication(), 9_001);
    let files = &session.cache.files;
    assert_eq!(files.len(), 1);
    assert!(files
        .keys()
        .any(|(path, _)| path == Path::new("last.contract")));
}
