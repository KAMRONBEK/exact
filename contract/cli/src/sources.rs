//! File loading and source identity shared by Contract compilation and navigation.
//! @ref LLP 1017.000 P8; LLP 1035.005 D2/D3; LLP 1091 (module scope).

mod data;
#[cfg(feature = "ts-imports")]
pub(crate) use data::line_span;
mod entry_file;
mod helpers;
mod home;
mod library;
mod load;
mod members;
mod preflight;
pub(crate) use entry_file::{read_entry_source, read_relative, EntrySource};
use helpers::{builtin_types, compiler_call, declarations, unknown, use_error};
pub(crate) use helpers::{described, name_error, unreadable_target};
pub(crate) use members::standalone_members;
pub(crate) use preflight::{
    check_android_images, load_admitted, load_snapshot_entries, load_snapshot_entry,
    preflight_entries, preflight_saved,
};
pub(crate) mod packages;
mod platform;
mod refused;
#[cfg(feature = "ts-imports")]
pub(crate) mod scripts;
mod settings;
pub use settings::environment_settings;
pub(crate) use settings::resolve_test_addresses;
mod static_data;
mod stores;
pub(crate) use static_data::check_text_inputs;
mod tail;
pub(crate) use tail::graph_base_from_compiled;
mod unique_names;
mod uses;
pub use tail::GraphBase;
pub(crate) use uses::{apply as apply_use_lines, use_fixes as collect_use_fixes, UseLine};

pub(crate) use refused::Refused;

use crate::cx::CompileCx;
use crate::resolve::Origin;
use crate::CompileError;
use contract_syntax::scope::{rescope, Elsewhere, Kind, Scope, STATUS_CALLS};
use contract_syntax::{File, NameSpans, Span, UseDecl};
use load::digest;
pub(crate) use load::{load_partial_in, load_partial_with_sources};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
};

/// A file's scope by local name: each name a `use` of the file may write,
/// with every meaning it has there (its namespace and program-unique name).
type ByLocal = HashMap<String, Vec<(Kind, String)>>;

#[cfg(test)]
thread_local! {
    pub(crate) static LOADS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[derive(Clone)]
pub(crate) struct Sources {
    pub(crate) preview: Option<Box<crate::previews::PreviewLaunch>>,
    pub(crate) allow_web_options: bool,
    pub(crate) imports_module_stream: bool,
    /// Compiled for a session that has neither a host nor a target.
    pub(crate) hostless: bool,
    /// The target of a session that runs as a platform without its host.
    pub(crate) tested: Option<String>,
    /// Watch plans share GUI lowering but have their own root and tools.
    pub(crate) watch_entry: bool,
    paths: Vec<PathBuf>,
    /// Where each source came from, by source id (LLP 1091 D10).
    pub(crate) origins: Vec<Origin>,
    /// Every name a `use` brought, resolved, for navigation.
    pub(crate) imports: Vec<Import>,
    /// The plan keeps an event's declared name. Its import uses the program-unique name.
    pub(crate) event_names: Vec<(String, String)>,
    pub(crate) module_aliases: Vec<(String, String)>,
    /// The name in each `members` header and its component's resolved name.
    pub(crate) member_owners: Vec<(Span, String)>,
    /// Every package a `use` reached, by each name it was reached by (one
    /// directory installed under two names is two), in order.
    pub(crate) packages: Vec<Package>,
    /// Every `package.json` a resolution read, refused or not.
    pub(crate) consulted: Vec<PathBuf>,
    /// Each source's text as compiled, its SHA-256 (hex), by source id: the
    /// source map says them, so a reader knows a file has not moved since
    /// (LLP 1122 D5, D6's fail-closed rule).
    pub(crate) digests: Vec<String>,
    /// Each source's home, by source id, as its components' identities
    /// name it (`home`; LLP 1121 D15): the source map says it, so a reader
    /// names a param by its full name from the file it reads it in.
    pub(crate) homes: Vec<Option<String>>,
    /// Each source's text as compiled, by source id: the source map checks
    /// a row's written place against it (LLP 1122 D6), never the disk.
    pub(crate) texts: Vec<std::sync::Arc<str>>,
    pub(crate) manifest: Option<crate::Manifest>,
    pub(crate) fetch_grants: Option<Box<crate::grants::FetchGrants>>,
    pub(crate) manifest_bytes: Vec<u8>,
    pub(crate) api_bases: std::collections::BTreeMap<String, String>,
    pub(crate) package_admission: Vec<crate::module_targets::SavedPackage>,
    pub(crate) linked_locals: std::collections::BTreeSet<String>,
    pub(crate) omitted_exports: Vec<String>,
    pub(crate) omits_secrets: bool,
    /// The listed packages that only the files of other targets use.
    pub(crate) used_elsewhere: std::collections::BTreeSet<String>,
    /// The target that a `use … by platform` line or a desktop's selection chose the program for.
    pub(crate) platform: Option<String>,
    pub(crate) absent_package_designs: HashSet<PathBuf>,
    pub(crate) endorsed: HashMap<usize, Vec<crate::declaration::Endorsed>>,
    pub(crate) admission_importer: PathBuf,
    pub(crate) admission_root: PathBuf,
    pub(crate) admitted_watch: Option<Box<preflight::Loaded>>,
    /// The program without the arms that the page's target never shows, if it has such arms.
    pub(crate) selected: Option<Box<File>>,
    entry_names: HashMap<(Kind, String), String>,
    pub(crate) views: std::collections::BTreeMap<String, crate::package_views::PackageView>,
    #[cfg(test)]
    pub(crate) declaration_opens: usize,
    #[cfg(test)]
    pub(crate) resolve_misses: usize,
    /// The app's selected design, by source id.
    pub(crate) app_design_source: Option<usize>,
    /// The literals a motion token was written into, or that a component's
    /// argument names one in (LLP 1121 D3): what `uses` reports for one.
    pub(crate) motion: Vec<contract_lower::motion::Site>,
    /// Each `var()` whose fallback the loader dropped (LLP 1153 D6): one
    /// warning says them.
    pub(crate) var_fallbacks: Vec<(Span, String)>,
    pub(crate) store_lines: std::sync::Arc<crate::store_lines::StoreLines>,
}

/// One name a `use` brought: where it is written, and the declaration it
/// means, by namespace and program-unique name.
#[derive(Clone)]
pub(crate) struct Import {
    pub(crate) span: Span,
    pub(crate) kind: Kind,
    pub(crate) name: String,
}
impl Sources {
    /// Map each source from where it was captured to where it lives: the
    /// first `(captured, original)` pair whose captured directory holds it
    /// (a bake's stage, and each package mirrored into the stage's
    /// `node_modules`, listed first; LLP 1091 D10).
    /// Each source's path, by source id.
    pub(crate) fn paths(&self) -> &[PathBuf] {
        &self.paths
    }

    pub(crate) fn relocate(&mut self, moves: &[(PathBuf, PathBuf)]) -> Result<(), String> {
        let moves = moves
            .iter()
            .map(|(captured, original)| {
                let canonical = captured.canonicalize().map_err(|e| e.to_string())?;
                Ok((captured, canonical, original))
            })
            .collect::<Result<Vec<_>, String>>()?;
        let paths = self
            .paths
            .iter()
            .zip(&self.origins)
            .map(|(path, origin)| {
                if !path.is_absolute() || matches!(origin, Origin::Builtin | Origin::Pinned(_)) {
                    // An `exact:` module or built-in declaration, outside the app root.
                    return Ok(path.clone());
                }
                moves
                    .iter()
                    .find_map(|(captured, canonical, original)| {
                        path.strip_prefix(captured)
                            .or_else(|_| path.strip_prefix(canonical))
                            .ok()
                            .map(|relative| original.join(relative))
                    })
                    .ok_or_else(|| {
                        format!(
                            "source {} is outside captured root {}",
                            path.display(),
                            moves
                                .last()
                                .map(|(captured, ..)| captured.display().to_string())
                                .unwrap_or_default()
                        )
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
        self.paths = paths;
        Ok(())
    }

    /// Every source's path and the SHA-256 of its text as compiled.
    pub(crate) fn digested(&self) -> impl Iterator<Item = (&Path, &str)> + '_ {
        self.paths
            .iter()
            .map(PathBuf::as_path)
            .zip(self.digests.iter().map(String::as_str))
    }

    /// Source `id`'s home, as its components' identities name it.
    pub(crate) fn home(&self, id: usize) -> Option<&str> {
        self.homes.get(id).and_then(|h| h.as_deref())
    }

    pub(crate) fn path(&self, span: contract_syntax::Span) -> &Path {
        &self.paths[span.source_id as usize]
    }
    pub(crate) fn resolve(&self, mut error: CompileError) -> CompileError {
        self.store_lines.add_to(&mut error);
        // An error or a related location that already names its file is in no source of this
        // graph, such as a TypeScript module.
        error
            .file
            .get_or_insert_with(|| self.path(error.span).into());
        for related in error.related.iter_mut() {
            related
                .file
                .get_or_insert_with(|| self.path(related.span).to_path_buf());
        }
        error
    }
}

/// Check authored component or declaration files without lowering a plan.
pub(crate) fn check_source_types(
    file: &File,
    strings: Option<Arc<contract_types::strings::Strings>>,
) -> Result<
    (contract_types::Types, Option<contract_syntax::Expanded>),
    Vec<contract_types::TypeError>,
> {
    if let Some(shown) = contract_types::stores::beside_a_root(file) {
        let (mut types, _) = check_source_types(&shown, strings)?;
        types.components.clear();
        return Ok((types, None));
    }
    if file.components.is_empty() {
        let shapes = contract_types::check_declarations(file, strings).map_err(|e| vec![e])?;
        if !shapes.refused.is_empty() {
            return Err(shapes.refused);
        }
        let types = contract_types::Types {
            shapes,
            ..Default::default()
        };
        return Ok((types, None));
    }
    contract_syntax::inline::or_shared(file, |file| {
        contract_types::check_all(file, false, contract_lower::tags::style, strings.clone())
            .map(|checked| (checked.types, Some(checked.expanded)))
    })
}

pub(crate) fn load(
    path: &Path,
    src: &str,
    app_root: &Path,
) -> Result<(File, Sources), Vec<CompileError>> {
    let mut cx = CompileCx::empty();
    load_in(&mut cx, path, src, app_root)
}

pub(crate) fn load_in(
    cx: &mut CompileCx<'_>,
    path: &Path,
    src: &str,
    app_root: &Path,
) -> Result<(File, Sources), Vec<CompileError>> {
    let mut refused = Refused::default();
    let loaded = load_partial_in(cx, path, src, app_root, &mut refused);
    refused.join(loaded)
}

/// Every source [`load_partial`] would read, read on past a `use` or
/// `members` line that refuses, and none of them scoped: what navigation
/// reads file by file when the program does not load.
pub(crate) fn read_all_in(
    cx: &mut CompileCx<'_>,
    path: &Path,
    src: &str,
    app_root: &Path,
) -> Sources {
    load::read_units(cx, path, src, app_root).sources
}

impl Loader<'_, '_> {
    /// The program rooted at `path` (canonically `root_key`), loaded and scoped.
    fn finish(
        &mut self,
        path: &Path,
        authored: Result<(), Vec<CompileError>>,
        samples: Option<&mut crate::previews::Samples>,
    ) -> Result<File, Vec<CompileError>> {
        let resolve = |sources: &Sources, all: Vec<CompileError>| {
            all.into_iter()
                .map(|e| sources.resolve(e))
                .collect::<Vec<_>>()
        };
        if let Err(all) = authored.and_then(|()| self.load_inputs()) {
            return Err(resolve(&self.sources, all));
        }
        if self.cx.page_target.as_deref() != Some("web") {
            self.check_collection_count(self.units.iter())?;
        }
        // Each component's `param.` names, as their tokens (LLP 1121 D15),
        // before anything reads a row.
        let mut params_refused: Vec<CompileError> = Vec::new();
        let mut owned = Vec::new();
        for unit in &mut self.units {
            owned.extend(contract_lower::params::owned(&unit.file));
            params_refused.extend(
                contract_lower::params::rewrite(&mut unit.file)
                    .into_iter()
                    .map(CompileError::from),
            );
            // Read by a row, before a motion param is written into it.
            params_refused.extend(
                contract_lower::params::unused(&unit.file)
                    .into_iter()
                    .map(CompileError::from),
            );
        }
        let params: Vec<_> = self
            .units
            .iter()
            .flat_map(|u| contract_lower::params::tokens(&u.file))
            .collect();
        params_refused.extend(
            contract_lower::params::collisions(&params)
                .into_iter()
                .map(CompileError::from),
        );
        if !params_refused.is_empty() {
            return Err(resolve(&self.sources, params_refused));
        }
        // The design, read before scoping: its motion tokens, and the params of
        // those kinds, are written into the views first (`contract_lower::motion`).
        let bindable = self.sources.manifest.as_ref().map_or_else(
            || code_beside(path),
            |manifest| code_beside_manifest(path, &manifest.json),
        );
        let design = design(self.cx, path, &mut self.sources, bindable).map_err(|e| vec![e])?;
        let package_designs = packages::designs(
            self.cx.policy.as_mut(),
            &mut self.sources,
            bindable,
            self.cx.observed_paths.as_deref_mut(),
        )
        .map_err(|e| vec![e])?;
        // The design's components that aren't Contract, and its packages'
        // designs' (stage 12 B1), named and checked as Contract params are
        // (D15).
        if design.is_some() || !package_designs.is_empty() {
            let (mut designed, mut refused) = (Vec::new(), Vec::new());
            for d in design.iter().chain(&package_designs) {
                let (tokens, errors) = contract_lower::params::design_tokens(d);
                designed.extend(tokens);
                refused.extend(errors);
            }
            let all: Vec<_> = params.iter().chain(&designed).cloned().collect();
            refused.extend(contract_lower::params::collisions(&all));
            if !refused.is_empty() {
                return Err(resolve(
                    &self.sources,
                    refused.into_iter().map(CompileError::from).collect(),
                ));
            }
        }
        let identities: Vec<String> = self
            .units
            .iter()
            .flat_map(|u| contract_lower::params::identities(&u.file))
            .collect();
        let (motion, mut vars) = contract_lower::motion::tokens_and_var_tokens(
            design.as_ref().map(|d| d.text.as_str()),
            &package_designs,
            &params,
            &identities,
            self.units.first().and_then(|u| u.file.theme.as_ref()),
        );
        self.motion = motion;
        for unit in &self.units {
            vars.declare_elements(&unit.file);
        }
        self.vars = Some(vars);
        let library = library::read(&self.sources, self.app_root);
        match self.scope(crate::dials::runtime(design.as_ref().map(|d| &*d.text))) {
            Ok((mut file, mut scopes)) => {
                file.library = library.components;
                file.library_packages = library.packages;
                file.design = design;
                file.package_designs = package_designs;
                let written = (samples.is_some() || self.cx.preview.is_some())
                    .then(|| crate::previews::store_source(&file))
                    .flatten();
                self.sources.store_lines = Arc::new(crate::store_lines::StoreLines::of(&file));
                let vars = self.vars.as_ref();
                let mut fallbacks =
                    stores::lift(&mut file, vars).map_err(|all| resolve(&self.sources, all))?;
                let manifest = self.sources.manifest.as_ref();
                let preview = if let Some(name) = &self.cx.preview {
                    let app = manifest.expect("preview admission holds the manifest");
                    let strings =
                        crate::strings::load_tables(self.app_root, app, self.cx.policy.as_mut())?;
                    Some((name, strings))
                } else {
                    None
                };
                let dial_words = crate::dials::named(&self.sources.texts);
                let json = manifest.map(|m| &m.json);
                let target = self.cx.page_target.as_deref();
                let clipboard_target = target.filter(|_| !self.cx.authored_test);
                let finish =
                    |file: &mut File, normalized: Result<(), contract_syntax::SyntaxError>| {
                        normalized.map_err(|e| vec![e.into()])?;
                        let escaped = contract_lower::params::escaped(file, &owned);
                        if !escaped.is_empty() {
                            return Err(escaped.into_iter().map(CompileError::from).collect());
                        }
                        stores::desugar(file, |file| {
                            crate::dials::expand(file, &scopes, dial_words)?;
                            crate::share::name_sends(file, |span| {
                                self.shown(span.source_id as usize)
                            })?;
                            crate::game_sends::name_sends(file);
                            crate::placed::name_kinds(file)?;
                            crate::modules::desugar(file, &scopes, clipboard_target)?;
                            crate::modules::service_types(file, json)?;
                            crate::modules::programs(file, json, target)
                        })?;
                        contract_types::stores::type_injects(file);
                        Ok(())
                    };
                let mut launch = None;
                if let Some((name, strings)) = preview {
                    let (sample, options) = crate::previews::select(
                        (&file, written.as_deref()),
                        name,
                        strings,
                        target,
                        |base| {
                            let normalized = contract_syntax::normalize_merged(base);
                            finish(base, normalized)
                        },
                    )
                    .map_err(|errors| resolve(&self.sources, errors))?;
                    file = sample;
                    // A sample that gives no store is made from the lifted program.
                    if !file.components[0].stores.owned.is_empty() {
                        fallbacks = stores::lift(&mut file, vars)
                            .map_err(|all| resolve(&self.sources, all))?;
                    }
                    launch = Some(options);
                }
                let mut selected = self.selected_entry(&file);
                // The children of a map become lists, in which an arm can no longer be left out.
                if let Some(map) = self.sources.map_view() {
                    let lists = |file: &mut File| crate::package_views::map_children(map, file);
                    lists(&mut file).map_err(|e| resolve(&self.sources, vec![e]))?;
                    selected = selected.and_then(|mut file| lists(&mut file).ok().map(|()| file));
                }
                if let Some(host) = target {
                    crate::modules::host_options(selected.as_ref().unwrap_or(&file), host)
                        .map_err(|errors| resolve(&self.sources, errors))?;
                }
                let normalize = match self.cx.as_written {
                    true => contract_syntax::normalize_authored,
                    false => contract_syntax::normalize_merged,
                };
                let normalized = normalize(&mut file);
                finish(&mut file, normalized).map_err(|all| resolve(&self.sources, all))?;
                if let (Some(samples), Some(written)) = (samples, &written) {
                    let strings = crate::strings::load(self.app_root, path)?;
                    *samples = crate::previews::samples((&file, written), strings, |sample| {
                        stores::lift(sample, vars)?;
                        if let Some(map) = self.sources.map_view() {
                            crate::package_views::map_children(map, sample).map_err(|e| vec![e])?;
                        }
                        let normalized = contract_syntax::normalize_merged(sample);
                        finish(sample, normalized)
                    });
                }
                let selected = selected.and_then(|mut file| {
                    let normalized = contract_syntax::normalize_selected(&mut file);
                    finish(&mut file, normalized).ok()?;
                    Some(Box::new(file))
                });
                // The plan may have lost the `exactPage()` that bound it to its target.
                let chosen = self.cx.page_target.as_deref();
                if selected.is_some() && data::selects_scripts(chosen) {
                    self.sources.platform = chosen.map(str::to_owned);
                }
                self.sources.var_fallbacks.extend(fallbacks);
                self.sources.entry_names = std::mem::take(&mut scopes[0].names);
                if target == Some("android") {
                    let errors = self.sources.check_android_snapshots(&mut file);
                    if !errors.is_empty() {
                        return Err(resolve(&self.sources, errors));
                    }
                }
                let shown = selected.as_deref().unwrap_or(&file);
                self.sources.select_map_layers(shown);
                self.sources.event_names = file
                    .modules
                    .iter()
                    .filter(|m| m.handler.is_some() && m.name != m.declared)
                    .map(|m| (m.declared.clone(), m.name.clone()))
                    .collect();
                self.sources.preview = launch;
                self.sources.selected = selected;
                Ok(file)
            }
            Err(all) => Err(resolve(&self.sources, all)),
        }
    }
}

/// The refusal of a component file outside the app in no named package.
const UNNAMED: &str = "contract-package-unnamed";

/// [`UNNAMED`]'s words: the package as its `use` named it, never its path.
fn unnamed(package: &str) -> String {
    format!("the package `{package}` is outside the app and its `package.json` has no `name`: a package outside the app needs a name in its package.json")
}

/// Where the app's design is (LLP 1121 D2): the file `app.json`'s
/// `"forma"` names, else `app.forma` beside the app's `app.contract`.
pub fn design_path(root: &Path) -> Option<PathBuf> {
    let cx = CompileCx::empty();
    design_path_in(&cx, root)
}

pub(crate) fn design_path_in(cx: &CompileCx<'_>, root: &Path) -> Option<PathBuf> {
    let dir = root.parent()?;
    let manifest = read_design_manifest(dir);
    design_path_from(cx, root, manifest.as_ref())
}

fn read_design_manifest(dir: &Path) -> Option<serde_json::Value> {
    std::fs::read_to_string(dir.join("app.json"))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
}

fn design_path_from(
    cx: &CompileCx<'_>,
    root: &Path,
    manifest: Option<&serde_json::Value>,
) -> Option<PathBuf> {
    let dir = root.parent()?;
    let named = manifest.and_then(|app| app.get("forma")?.as_str().map(|p| dir.join(p)));
    named.or_else(|| {
        let beside = dir.join("app.forma");
        (root.file_name()? == "app.contract"
            && (beside.is_file() || cx.has_design_overlay(&beside)))
        .then_some(beside)
    })
}

fn read_design(cx: &CompileCx<'_>, path: &Path) -> std::io::Result<String> {
    cx.design_text(path)
        .map_or_else(|| std::fs::read_to_string(path), Ok)
}

/// The app's design, read (LLP 1121 D2), and a source of its own, so a
/// refusal in it names it.
fn design(
    cx: &CompileCx<'_>,
    root: &Path,
    sources: &mut Sources,
    bindable: bool,
) -> Result<Option<contract_syntax::DesignSource>, CompileError> {
    let root = cx.design_app.as_deref().unwrap_or(root);
    let path = sources.manifest.as_ref().map_or_else(
        || design_path_in(cx, root),
        |manifest| design_path_from(cx, root, Some(&manifest.json)),
    );
    let Some(path) = path else {
        return Ok(None);
    };
    let key = path.canonicalize().unwrap_or_else(|_| path.clone());
    let text = read_design(cx, &path).map_err(|e| CompileError {
        pass: "use",
        id: "forma-unreadable".into(),
        message: format!("the app's design `{}`: {e}", path.display()),
        span: Span::default(),
        file: Some(path.clone().into()),
        related: Box::new([]),
    })?;
    sources.app_design_source = Some(sources.paths.len());
    sources.paths.push(path.clone());
    sources.origins.push(Origin::App);
    sources.digests.push(digest(&text));
    sources.texts.push(text.as_str().into());
    let home = root
        .parent()
        .and_then(|dir| {
            let dir = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
            key.strip_prefix(dir).ok()
        })
        .map_or_else(
            || {
                path.file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
            },
            |p| p.to_string_lossy().replace('\\', "/"),
        );
    sources.homes.resize(sources.paths.len(), None);
    *sources.homes.last_mut().expect("the design is a source") = Some(home.clone());
    Ok(Some(contract_syntax::DesignSource {
        path: path.display().to_string(),
        home,
        text,
        source_id: (sources.paths.len() - 1) as u32,
        bindable,
        package: None,
        root: None,
    }))
}

/// @ref LLP 1121 D7 — whether the app at `root` (its `app.contract`) has code
/// beside it that can name a design token outside its views: a TypeScript
/// data module (`app.ts`), a Rust data crate (`data/Cargo.toml`), or native
/// modules or hatches its `app.json` declares. The driver's half of
/// `contract_lower::names_tokens_outside_views`.
pub fn code_beside(root: &Path) -> bool {
    let dir = root.parent().unwrap_or(Path::new("."));
    if dir.join("app.ts").is_file() || dir.join("data/Cargo.toml").is_file() {
        return true;
    }
    read_design_manifest(dir).is_some_and(|manifest| code_beside_manifest(root, &manifest))
}

fn code_beside_manifest(root: &Path, manifest: &serde_json::Value) -> bool {
    let dir = root.parent().unwrap_or(Path::new("."));
    let declared = |key: &str| match &manifest[key] {
        serde_json::Value::Array(a) => !a.is_empty(),
        serde_json::Value::Object(o) => !o.is_empty(),
        _ => false,
    };
    dir.join("app.ts").is_file()
        || dir.join("data/Cargo.toml").is_file()
        || declared("modules")
        || declared("hatches")
}

use home::{home, linked_home, named_home};
pub(crate) use uses::{apply as apply_uses, unreached, use_fixes};

/// One source a compilation reads (LLP 1091 D10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    /// Its canonical path, or its `exact:` name.
    pub path: PathBuf,
    /// Where it came from.
    pub origin: Origin,
}

/// A package a `use` reached: the name it was reached by, and where it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    /// The name `use` wrote.
    pub name: String,
    /// Its version, as its `package.json` says.
    pub version: String,
    /// Its directory, canonical.
    pub root: PathBuf,
    /// Its `package.json`, canonical.
    pub manifest: PathBuf,
}

/// Every source a compilation of one root reads, in load order, and why it
/// stopped, if it did: a watcher needs the files read before a failure too.
#[derive(Debug, Clone)]
pub struct SourceGraph {
    /// The sources, the root first.
    pub sources: Vec<Source>,
    /// Every package reached, by each name it was reached by.
    pub packages: Vec<Package>,
    /// Every `package.json` resolution read, including one whose `exports`
    /// then refused: what a fix would edit; and an icon's SVG the build
    /// looked for and did not find (LLP 1121 D10).
    pub consulted: Vec<PathBuf>,
    /// The loader's refusals; empty when every source loaded and scoped.
    pub errors: Vec<CompileError>,
    /// Each named package whose `assets/` an icon's SVG is read from (LLP
    /// 1121 stage 13), the SVG there or not (one vendored in the app
    /// included): what a watcher watches and digests for it.
    pub owners: Vec<Package>,
}

/// [`graph`]'s Contract half: every source loaded and scoped, which reads no design file (the design server's walk keeps
/// it across a design-only edit and re-runs [`GraphBase::tail`] alone: the third hands-on pass's latency).
pub(crate) fn graph_base_in(
    cx: &mut CompileCx<'_>,
    path: &Path,
    src: &str,
    app_root: &Path,
) -> GraphBase {
    let root_key = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let mut loader = Loader::new(cx, app_root, path, root_key.clone(), src, &root_key);
    let loaded = loader
        .load_root(&root_key, src)
        .and_then(|()| loader.load_inputs());
    // The components' params (LLP 1121 D15), named as the build names them
    // (an icon param naming another): an icon param's SVG is read too.
    for unit in &mut loader.units {
        let _ = contract_lower::params::rewrite(&mut unit.file);
    }
    // The Contract components' params (D15), before scoping: the tail adds its package designs' (and so reads none here).
    let contract_params: Vec<_> = loader
        .units
        .iter()
        .flat_map(|u| contract_lower::params::tokens(&u.file))
        .collect();
    // And their identities before scoping, as the compile load reads them for its motion tokens.
    let loaded_identities: Vec<String> = loader
        .units
        .iter()
        .flat_map(|u| contract_lower::params::identities(&u.file))
        .collect();
    let mut images = contract_lower::SvgImages::default();
    let errors = match loaded {
        Err(all) => all,
        Ok(()) if loader.refused.errors.is_empty() => loader
            // Without the design, a run-time dial can be what `dial` reads.
            .scope(true)
            .map(|(file, _)| {
                images = contract_lower::SvgImages::collect(&file);
            })
            .err()
            .unwrap_or_default(),
        Ok(()) => Vec::new(),
    };
    let errors = std::mem::take(&mut loader.refused.errors)
        .into_iter()
        .chain(errors.into_iter().map(|e| loader.sources.resolve(e)))
        .collect();
    let base: Vec<Source> = loader
        .sources
        .paths
        .iter()
        .zip(&loader.sources.origins)
        .map(|(path, origin)| Source {
            path: path.clone(),
            origin: origin.clone(),
        })
        .collect();
    // The components' identities, read after scoping as the icons' fold always read them (a lone unit scoped is gone).
    let identities: Vec<String> = loader
        .units
        .iter()
        .flat_map(|u| contract_lower::params::identities(&u.file))
        .collect();
    GraphBase {
        root_key,
        sources: loader.sources,
        base,
        images,
        params: contract_params,
        loaded_identities,
        identities,
        errors,
        app_root: app_root.to_path_buf(),
    }
}

/// One loaded file and, for each of its `use` lines, the file it names.
struct Unit {
    file: File,
    summary: Option<Arc<contract_syntax::scope::FileRefSummary>>,
    targets: Vec<usize>,
    /// What its components' `members` lines loaded (LLP 1091.002).
    parts: Vec<members::Part>,
}

struct Loader<'a, 'b> {
    cx: &'a mut CompileCx<'b>,
    file_load: crate::cache::FileLoad,
    app_root: &'a Path,
    manifest_root: &'a Path,
    /// The root file as it was named: one linked into the app's tree is
    /// named where the link sits ([`linked_home`]).
    root_given: PathBuf,
    sources: Sources,
    // Each file is loaded once, whichever paths reach it; a unit's index is
    // its source id. Only the active stack decides cycles.
    active: Vec<PathBuf>,
    units: Vec<Unit>,
    cache: HashMap<PathBuf, usize>,
    /// What each specifier leads to, by the using file's directory, the
    /// specifier, the file's origin and whether resolution is bounded. The
    /// paths a resolution consulted are in `sources` since it ran.
    resolved_uses: HashMap<(PathBuf, String, Origin, bool), crate::resolve::Resolved>,
    /// What `scope` found each file lacks, when it refused for that.
    fixes: Vec<uses::UseFix>,
    /// Every `use` edge §21's fixes would add, `(from, to)`: a cycle may be
    /// two new edges, neither on disk yet.
    proposed: Vec<(usize, usize)>,
    /// Each unit's declarations as written, before renaming, for §21's
    /// fixes to judge what a `use` would bring.
    declared: Vec<Vec<(Kind, String)>>,
    /// The app's duration and easing tokens (LLP 1121 D3), written into the
    /// motion rows before scoping.
    motion: Vec<(String, String)>,
    /// The app's tokens as a `var()` names them (LLP 1153 D6), once its
    /// design is read: each file's style rows are written with them before
    /// scoping.
    vars: Option<contract_lower::var_tokens::Tokens>,
    /// The syntax refusals of the files read so far, resolved.
    refused: Refused,
    /// Whether a file's `use` or `members` line that refuses is passed over,
    /// to read every file the others name ([`read_all`]).
    keep_going: bool,
    edge_errors: Vec<CompileError>,
    /// Whether a name can be a store that another file declares ([`Loader::load_root`]).
    other_stores: bool,
    /// Whether a file took a name for one.
    took_stores: bool,
    declaration_diagnostics: Vec<crate::PreflightDiagnostic>,
    declaration_files: crate::declaration::DeclarationFiles,
    /// Whether another target can make other package calls: a condition on the platform left out
    /// one of them, or a file is chosen for the platform.
    leaves_out_calls: bool,
    package_metadata:
        std::collections::BTreeMap<usize, Option<crate::preflight::PackageRequirements>>,
    imports: Option<uses::ImportScopes>,
    package_paths: HashMap<usize, (usize, crate::module_targets::PackageStep)>,
}
impl<'a, 'b> Loader<'a, 'b> {
    /// A loader of the root `src`, the file `first` names, canonically `root_key`.
    fn new(
        cx: &'a mut CompileCx<'b>,
        app_root: &'a Path,
        path: &Path,
        first: PathBuf,
        src: &str,
        root_key: &Path,
    ) -> Self {
        let file_load = cx
            .cache
            .as_deref()
            .map_or_else(Default::default, |cache| cache.file_load());
        let hostless = cx.hostless && cx.page_target.is_none();
        let tested = cx.page_target.clone().filter(|_| cx.authored_test);
        Loader {
            cx,
            file_load,
            app_root,
            manifest_root: app_root,
            root_given: path.to_path_buf(),
            sources: Sources {
                preview: None,
                allow_web_options: false,
                imports_module_stream: false,
                hostless,
                tested,
                watch_entry: false,
                paths: vec![first],
                origins: vec![Origin::App],
                digests: vec![digest(src)],
                homes: Vec::new(),
                texts: vec![src.into()],
                manifest: None,
                fetch_grants: None,
                manifest_bytes: Vec::new(),
                api_bases: Default::default(),
                package_admission: Vec::new(),
                linked_locals: Default::default(),
                omitted_exports: Vec::new(),
                omits_secrets: false,
                used_elsewhere: Default::default(),
                platform: None,
                absent_package_designs: HashSet::new(),
                endorsed: HashMap::new(),
                admission_importer: PathBuf::new(),
                admission_root: PathBuf::new(),
                admitted_watch: None,
                selected: None,
                entry_names: HashMap::new(),
                event_names: Vec::new(),
                module_aliases: Vec::new(),
                views: Default::default(),
                #[cfg(test)]
                declaration_opens: 0,
                #[cfg(test)]
                resolve_misses: 0,
                app_design_source: None,
                imports: Vec::new(),
                member_owners: Vec::new(),
                packages: Vec::new(),
                consulted: Vec::new(),
                motion: Vec::new(),
                var_fallbacks: Vec::new(),
                store_lines: Default::default(),
            },
            active: vec![root_key.to_path_buf()],
            units: Vec::new(),
            cache: HashMap::new(),
            resolved_uses: HashMap::new(),
            fixes: Vec::new(),
            proposed: Vec::new(),
            declared: Vec::new(),
            motion: Vec::new(),
            vars: None,
            refused: Refused::default(),
            keep_going: false,
            edge_errors: Vec::new(),
            other_stores: true,
            took_stores: false,
            declaration_diagnostics: Vec::new(),
            declaration_files: Default::default(),
            leaves_out_calls: false,
            package_metadata: Default::default(),
            imports: None,
            package_paths: HashMap::new(),
        }
    }

    /// `link`'s result for one line: refused, unless the loader keeps going,
    /// when the active stack is put back as it was before the line, and a
    /// source read with no unit gets an empty one, so a unit's index stays
    /// its source id.
    fn kept(
        &mut self,
        depth: usize,
        linked: Result<(), Vec<CompileError>>,
    ) -> Result<(), Vec<CompileError>> {
        if self.keep_going {
            let Err(errors) = linked else { return Ok(()) };
            self.edge_errors.extend(errors);
            self.active.truncate(depth);
            while self.units.len() < self.sources.paths.len() {
                self.units.push(Unit {
                    file: File::default(),
                    summary: None,
                    targets: Vec::new(),
                    parts: Vec::new(),
                });
            }
            return Ok(());
        }
        linked
    }
}
impl Loader<'_, '_> {
    /// Parse `src` as unit `source_id`, then every file its uses name, depth
    /// first: the order today's merge put declarations in.
    fn load_source(
        &mut self,
        path: &Path,
        src: &str,
        source_id: u32,
    ) -> Result<(), Vec<CompileError>> {
        // Every syntax refusal in this file, not only its first; what parsed
        // is still loaded and checked, unless the file's declarations
        // cannot be told apart.
        let (mut file, cached_summary) = match self.parse(path, src, source_id) {
            Ok(parsed) => parsed,
            Err(partial) => {
                self.took_stores |= partial.stores;
                let sources = &self.sources;
                let errors = partial.errors.into_iter();
                (self.refused.errors).extend(errors.map(|e| sources.resolve(e.into())));
                let hidden = partial.hidden.into_iter();
                self.refused.hidden.extend(hidden.map(|h| (source_id, h)));
                match partial.file {
                    Some(file) => (*file, None),
                    None => {
                        self.refused.whole = true;
                        return Err(Vec::new());
                    }
                }
            }
        };
        self.took_stores |= file.vnext().is_some_and(|v| v.store_calls);
        // Each component's identity, its file relative to its root and its
        // name (LLP 1121 D15): what its params are named by.
        let origin = &self.sources.origins[source_id as usize];
        let found = named_home(
            path,
            origin,
            self.app_root,
            self.declaration_files.boundary.is_some(),
        );
        let linked = || match source_id {
            0 => linked_home(&self.root_given, origin, self.app_root).map(|h| (h, None)),
            _ => None,
        };
        let Some((home, owner)) = found.or_else(linked) else {
            // `link` refuses it at the `use` first; this is the backstop.
            let span = Span::at(0, 0, 0, source_id);
            let name = match origin {
                Origin::Package { name, .. } => name.as_str(),
                _ => "",
            };
            return Err(vec![name_error(UNNAMED, unnamed(name), span)]);
        };
        // A package's components know their package, whose `assets/` a literal icon default
        // reads (stage 13): the named package their identity names, vendored ones included.
        let (package, root) = match owner {
            Some((name, dir)) => (Some(name), Some(dir.display().to_string())),
            None => (None, None),
        };
        for c in &mut file.components {
            c.params.identity = Some(format!("{home}#{}", c.name));
            c.params.package = package.clone();
            c.params.root = root.clone();
        }
        let homes = &mut self.sources.homes;
        if homes.len() <= source_id as usize {
            homes.resize(source_id as usize + 1, None);
        }
        homes[source_id as usize] = Some(home);
        // A standalone local table is checked against its importing line once linked.
        let table = self.active.len() == 2
            && matches!(origin, Origin::App)
            && load::standalone_routes(&mut file);
        let routes = if table {
            Ok(())
        } else {
            contract_analyze::check_routes_root(&file, self.active.len() == 1)
        };
        if let Err(error) = routes {
            if !self.keep_going {
                return Err(vec![error.into()]);
            }
            self.edge_errors.push(error.into());
        }
        self.units.push(Unit {
            file,
            summary: cached_summary,
            targets: Vec::new(),
            parts: Vec::new(),
        });
        self.link(path, source_id as usize)
    }

    /// Load each file unit `index`'s `use` lines name, depth first.
    fn link(&mut self, path: &Path, index: usize) -> Result<(), Vec<CompileError>> {
        let uses = std::mem::take(&mut self.units[index].file.uses);
        let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
        let from = self.sources.origins[index].clone();
        for u in uses {
            let depth = self.active.len();
            let linked = self.link_use(&u, &dir, &from, index);
            if linked.is_ok() {
                self.units[index].file.uses.push(u);
            }
            self.kept(depth, linked)?;
        }
        self.link_members(path, index)
    }

    /// Load the file unit `index`'s `use` line `u` names.
    fn link_use(
        &mut self,
        u: &UseDecl,
        dir: &Path,
        from: &Origin,
        index: usize,
    ) -> Result<(), Vec<CompileError>> {
        let platform::Selected {
            resolved,
            specifier,
            interface,
        } = self.select(u, dir, from)?;
        if let Origin::Package { name, .. } = &resolved.origin {
            if named_home(
                &resolved.key,
                &resolved.origin,
                self.app_root,
                self.declaration_files.boundary.is_some(),
            )
            .is_none()
            {
                let message = format!("{}: {}", described(u), unnamed(name));
                return Err(vec![use_error(UNNAMED, message, u)]);
            }
        }
        if let Origin::Package {
            name,
            version,
            root,
            manifest,
        } = &resolved.origin
        {
            let package = Package {
                name: name.clone(),
                version: version.clone(),
                root: root.clone(),
                manifest: manifest.clone(),
            };
            if !self.sources.packages.contains(&package) {
                self.sources.packages.push(package);
            }
        }
        if self.active.contains(&resolved.key) {
            let to = self.sources.paths.iter().position(|p| *p == resolved.key);
            if let Some(to) = to.filter(|&to| self.declaration_shapes(index, to, u)) {
                self.units[index].targets.push(to);
                return Ok(());
            }
        }
        let step = crate::module_targets::PackageStep::source(&specifier);
        let used = self.load_resolved(resolved, step, &described(u), u.span)?;
        if u.by_platform {
            if let Some(edits) = &mut self.cx.signatures {
                edits.interfaces.insert(used);
            }
        }
        self.check_selected(u, index, used, interface)?;
        if let Some(routes) = &self.units[used].file.routes {
            // A table beside other declarations was refused when its file was read.
            if !self.edge_errors.iter().any(|e| e.span == routes.span) {
                self.import_routes(index, used, u)?;
            }
        }
        if !self.declaration_shapes(index, used, u) {
            for m in &mut self.units[used].file.modules {
                m.view_only = false;
            }
        }
        self.units[index].targets.push(used);
        Ok(())
    }

    /// @ref LLP 1153 D6 — `file`'s style rows with each `var()` that names a
    /// token written as the name, before a motion token is written in or a
    /// keyframes name is scoped; a row naming none is refused beside the
    /// syntax's refusals, and dropped.
    fn vars(&mut self, file: &mut File) {
        let Some(tokens) = &self.vars else { return };
        let found = contract_lower::var_tokens::rewrite_rows(file, tokens);
        let sources = &self.sources;
        let refused = found.refused.into_iter();
        (self.refused.errors).extend(refused.map(|e| sources.resolve(e.into())));
        self.sources.var_fallbacks.extend(found.fallbacks);
    }

    /// Give every declaration its program-unique name (D4), rewrite each
    /// file through its own scope (D1, D5), and merge the files into the one
    /// `File` every later pass reads. Keep the scopes for module event attributes.
    /// `dial` says that `dial(…)` in a file that declares none reads the design.
    fn scope(&mut self, dial: bool) -> Result<(File, Vec<Scope>), Vec<CompileError>> {
        if self.imports.is_none() {
            self.prepare_members()?;
        }
        if self.units.len() == 1 {
            let mut file = self.units.pop().unwrap().file;
            self.vars(&mut file);
            self.sources.motion =
                contract_lower::motion::substitute(&mut file, &self.motion, self.vars.as_ref());
            contract_syntax::resolve_clock_timelines(&mut file).map_err(|e| vec![e.into()])?;
            file.uses.clear();
            return Ok((file, vec![Scope::default()]));
        }
        let files: Vec<&File> = self.units.iter().map(|unit| &unit.file).collect();
        contract_syntax::check_style_name(&files).map_err(|e| vec![e.into()])?;
        contract_syntax::stores::check_type_names(&files).map_err(|e| vec![e.into()])?;
        let (unique, mut scopes) = match self.imports.take() {
            Some(imports) if imports.0.len() == self.units.len() => imports,
            _ => self.import_scopes()?,
        };
        let elsewhere = Arc::new(self.declared_elsewhere(&unique));
        self.declared = self
            .units
            .iter()
            .map(|unit| {
                declarations(&unit.file)
                    .map(|(k, n)| (k, n.to_owned()))
                    .collect()
            })
            .collect();
        // Every file's references to names it does not see, refused together.
        let mut missing = Vec::new();
        let mut refused: Vec<CompileError> = Vec::new();
        let mut foreign_shapes: HashMap<String, Vec<(usize, String)>> = HashMap::new();
        for (index, unit) in self.units.iter().enumerate() {
            let path = &self.sources.paths[index];
            let shown = path
                .strip_prefix(self.app_root)
                .unwrap_or(path)
                .display()
                .to_string();
            for s in &unit.file.shapes {
                let generated = unique[index]
                    .get(&(Kind::Call, s.name.clone()))
                    .cloned()
                    .unwrap_or_else(|| s.name.clone());
                for name in [s.name.clone(), generated] {
                    let owners = foreign_shapes.entry(name).or_default();
                    owners.push((index, shown.clone()));
                }
            }
        }
        let foreign_shapes = Arc::new(foreign_shapes);
        let unique_of = &unique;
        let shapes: Arc<HashSet<String>> = Arc::new(
            self.units
                .iter()
                .enumerate()
                .flat_map(|(u, unit)| {
                    unit.file
                        .shapes
                        .iter()
                        .map(|s| &s.name)
                        .chain(unit.file.enums.iter().map(|e| &e.name))
                        .chain(
                            unit.file
                                .names
                                .vnext()
                                .into_iter()
                                .flat_map(|v| v.enum_vocabs.keys()),
                        )
                        .filter_map(move |name| unique_of[u].get(&(Kind::Call, name.clone())))
                })
                .cloned()
                .collect(),
        );
        let modules: Arc<HashSet<String>> = Arc::new(
            self.units
                .iter()
                .enumerate()
                .flat_map(|(u, unit)| {
                    unit.file
                        .modules
                        .iter()
                        .filter_map(move |m| unique_of[u].get(&(Kind::Call, m.name.clone())))
                })
                .cloned()
                .collect(),
        );
        let data_bindings: Arc<HashSet<String>> = Arc::new(
            self.units
                .iter()
                .enumerate()
                .flat_map(|(u, unit)| {
                    unit.file.data_decls().iter().flat_map(move |d| {
                        let declared = d.name.clone();
                        let unique = unique_of[u].get(&(Kind::Call, d.name.clone())).cloned();
                        std::iter::once(declared).chain(unique)
                    })
                })
                .collect(),
        );
        let sized = Arc::new(uses::sized_components(&self.units, &unique));
        let builtin_types = Arc::new(builtin_types());
        // @ref LLP 1121 D3 — the design's duration and easing tokens are
        // written into each motion row before scoping reads an animation's
        // keyframes name (the root's design, the app's).
        let motion = std::mem::take(&mut self.motion);
        let mut units = std::mem::take(&mut self.units);
        for unit in units.iter_mut() {
            self.vars(&mut unit.file);
            let sites =
                contract_lower::motion::substitute(&mut unit.file, &motion, self.vars.as_ref());
            self.sources.motion.extend(sites);
        }
        self.units = units;
        for (index, unit) in self.units.iter_mut().enumerate() {
            let scope = &mut scopes[index];
            scope.unit = index;
            scope.elsewhere = Arc::clone(&elsewhere);
            scope.foreign_shapes = Arc::clone(&foreign_shapes);
            scope.shapes = Arc::clone(&shapes);
            scope.modules = Arc::clone(&modules);
            scope.data_bindings = Arc::clone(&data_bindings);
            scope.sized = Arc::clone(&sized);
            scope.builtin_types = Arc::clone(&builtin_types);
            let mut aliases: Vec<_> = scope
                .names
                .iter()
                .filter(|((kind, _), _)| *kind == Kind::Decoration)
                .map(|((_, alias), target)| (alias.clone(), target.clone()))
                .collect();
            aliases.sort();
            unit.file.decoration_scopes.insert(index as u32, aliases);
            let mut atoms: Vec<_> = scope
                .names
                .iter()
                .filter(|((kind, _), _)| *kind == Kind::Atom)
                .map(|((_, alias), target)| (alias.clone(), target.clone()))
                .collect();
            atoms.sort();
            unit.file.atom_scopes.insert(index as u32, atoms);
            let mut calls: Vec<_> = scope
                .names
                .iter()
                .filter(|((kind, local), target)| *kind == Kind::Call && local != *target)
                .map(|((_, local), target)| (local.clone(), target.clone()))
                .collect();
            calls.sort();
            self.sources.module_aliases.extend(
                calls
                    .iter()
                    .filter(|(_, target)| modules.contains(target))
                    .cloned(),
            );
            unit.file.call_scopes.insert(index as u32, calls);
            rescope(&mut unit.file, scope).map_err(|e| vec![e.into()])?;
            // Refusals that are no `use` line's to fix, reported with the rest.
            refused.extend(scope.refused.take().into_iter().map(CompileError::from));
            let mut misses = scope.missing.take();
            misses.retain(|m| !(dial && m.kind == Kind::Call && m.name == "dial"));
            if !misses.is_empty() {
                let found: Vec<_> = misses
                    .into_iter()
                    .map(|m| {
                        let e = scope
                            .elsewhere(m.kind, &m.name)
                            .expect("a missing name is another file's")
                            .clone();
                        (m, e)
                    })
                    .collect();
                missing.push((index, found));
                continue;
            }
            let timelines = scope
                .names
                .iter()
                .filter(|((kind, _), _)| *kind == Kind::Timeline)
                .map(|((_, local), to)| (local.clone(), to.clone()))
                .collect();
            contract_syntax::resolve_clock_timelines_in(&mut unit.file, &timelines)
                .map_err(|e| vec![e.into()])?;
        }
        if !missing.is_empty() || !refused.is_empty() {
            // Only the edges a fix would write: one declarer, no clash, a
            // specifier that reaches it.
            self.proposed = missing
                .iter()
                .flat_map(|(index, found)| {
                    found
                        .iter()
                        .filter(|(m, e)| {
                            e.declared == m.name
                                && e.declaring.iter().filter(|&&u| u != *index).count() == 1
                                && self.clash(*index, e.unit, &m.name).is_none()
                                && self.specifier(*index, e.unit).is_some()
                        })
                        .map(move |(_, e)| (*index, e.unit))
                })
                .collect();
            self.fixes = missing
                .into_iter()
                .map(|(index, found)| self.use_fix(index, found))
                .collect();
            return Err(self
                .fixes
                .iter()
                .map(|f| f.error.clone())
                .chain(refused)
                .collect());
        }
        if let Some(s) = (self.units.iter().skip(1)).find_map(|u| u.file.sources.first()) {
            return Err(vec![helpers::source_outside_root(&s.name, s.span)]);
        }
        let mut shared = HashSet::new();
        // Leave records for optional map layers out of plans that never name them.
        let map = self.sources.map_view();
        let used = |child: &str, prop: &str, types: &[&str]| {
            let uses_layer = |node: &contract_syntax::Node| {
                matches!(node, contract_syntax::Node::Element { tag, attrs, .. } if tag == child
                    || map.is_some_and(|m| m.tag == *tag) && attrs.iter().any(|a| a.name == prop))
            };
            (self.units.iter().zip(&self.sources.origins))
                .zip(&self.sources.texts)
                .filter(|((_, origin), _)| !matches!(origin, Origin::Pinned(_)))
                .any(|((unit, _), text)| {
                    let mut components = unit.file.components.iter();
                    types.iter().any(|name| text.contains(name))
                        || components.any(|c| contract_syntax::Node::walk(&c.view).any(uses_layer))
                })
        };
        let imports_maps = self.sources.origins.iter().any(
            |origin| matches!(origin, Origin::Pinned(id) if id == exact_module_schema::local::MAPS),
        );
        let points = imports_maps && used("map-points", "points", &["MapPoints", "MapFilter"]);
        let user = imports_maps && used("map-user", "users", &["MapUser"]);
        for (unit, origin) in self.units.iter_mut().zip(&self.sources.origins) {
            if matches!(origin, Origin::Pinned(id) if id == exact_module_schema::local::MAPS) {
                unit.file.shapes.retain(|s| match s.name.as_str() {
                    "MapPoints" | "MapFilter" => points,
                    "MapUser" => user,
                    _ => true,
                });
            }
            if matches!(origin, Origin::Pinned(id) if id.starts_with("local/")) {
                unit.file.shapes.retain(|s| shared.insert(s.name.clone()));
            }
        }
        self.splice_members();
        Ok((self.merge(), scopes))
    }

    fn merge(&mut self) -> File {
        let first = self.primary_component_unit().unwrap_or(self.units.len());
        let mut files: Vec<File> = self.units.drain(..).map(|unit| unit.file).collect();
        let mut names = NameSpans::default();
        for file in &mut files {
            names
                .extend(std::mem::take(&mut file.names))
                .expect("loader assigns distinct source IDs");
        }
        let faces = |font: &contract_syntax::FontDecl| {
            let mut faces: Vec<_> = font
                .faces
                .iter()
                .map(|f| (f.weight, f.italic, f.source.clone()))
                .collect();
            faces.sort();
            faces
        };
        // Fonts stay app-global, as `@font-face` is (D6): one family declared
        // alike in two files is one; declared differently, lowering refuses it.
        let mut fonts: Vec<contract_syntax::FontDecl> = Vec::new();
        for font in files
            .iter_mut()
            .flat_map(|file| std::mem::take(&mut file.fonts))
        {
            let alike = |prior: &contract_syntax::FontDecl| {
                prior.name == font.name && faces(prior) == faces(&font)
            };
            if !fonts.iter().any(alike) {
                fonts.push(font);
            }
        }
        // A module's `sound` lines join its user's (LLP 1096 D1), one per path.
        let mut sounds: Vec<contract_syntax::SoundDecl> = Vec::new();
        for sound in files
            .iter_mut()
            .flat_map(|file| std::mem::take(&mut file.sounds))
        {
            if !sounds.iter().any(|prior| prior.source == sound.source) {
                sounds.push(sound);
            }
        }
        macro_rules! all {
            ($field:ident) => {
                files
                    .iter_mut()
                    .flat_map(|file| std::mem::take(&mut file.$field))
                    .collect()
            };
        }
        File {
            names,
            routes: files[0].routes.take(),
            tests: std::mem::take(&mut files[0].tests),
            properties: std::mem::take(&mut files[0].properties),
            launch: std::mem::take(&mut files[0].launch),
            uses: Vec::new(),
            fonts,
            sounds,
            shapes: all!(shapes),
            enums: all!(enums),
            styles: all!(styles),
            decorations: all!(decorations),
            decoration_scopes: files
                .iter_mut()
                .flat_map(|file| std::mem::take(&mut file.decoration_scopes))
                .collect(),
            atoms: all!(atoms),
            atom_scopes: files
                .iter_mut()
                .flat_map(|file| std::mem::take(&mut file.atom_scopes))
                .collect(),
            call_scopes: files
                .iter_mut()
                .flat_map(|file| std::mem::take(&mut file.call_scopes))
                .collect(),
            keyframes: all!(keyframes),
            timelines: all!(timelines),
            // CSS `@color-profile`s are global by name too (LLP 1100 D3).
            color_profiles: all!(color_profiles),
            // The app's theme is its root file's (LLP 1095 D4).
            theme: files[0].theme.take(),
            // The design is the app's, read beside its root (`design`).
            design: None,
            package_designs: Vec::new(),
            library: Vec::new(),
            library_packages: Vec::new(),
            fns: all!(fns),
            // A declared source is the root file's (LLP 1162.001 D1).
            sources: std::mem::take(&mut files[0].sources),
            modules: all!(modules),
            view_events: all!(view_events),
            components: load::take_components(&mut files[first..]),
            // Each block is spliced into its component (LLP 1091.002 D4).
            members: None,
            deferred: Vec::new(),
        }
    }
}
