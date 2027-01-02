//! Development-only source locations beside a plan, never inside its bytes.
//! @ref LLP 1035.005 D3; LLP 1035.002 D6.

use crate::{share::skips_share, sources::Sources, BakeError, CompileError, RelatedLocation};
use contract_lower::{CaptureSites, Declared, Origin, Sites};
use contract_syntax::Span;
use exact_plan::{NodesId, Plan};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::Path;

#[path = "admission_sites.rs"]
mod admission_sites;
#[path = "component_costs.rs"]
mod component_costs;
#[path = "component_locations.rs"]
mod component_locations;
#[path = "development_table.rs"]
mod development_table;
#[path = "omitted_sites.rs"]
mod omitted_sites;
#[path = "plan_map.rs"]
mod plan_map;
#[path = "selection_sites.rs"]
mod selection_sites;
#[path = "style_sites.rs"]
mod style_sites;

pub use admission_sites::{
    binding_declarations, by_message, cache_only_image, unheeded_uses, WRITING_MODE_REPAIR,
};
pub(crate) use admission_sites::{check_saved_host_support, reorder_refusals};
pub use component_locations::ComponentLocations;
pub use development_table::{DevelopmentLocation, DevelopmentTable};

/// Whether an attribute writes paint rows alone (LLP 1122 D14): `set-row`
/// edits one; a layout row, a prop or a handler is the author's. The source
/// map marks a written row that is not (`layout`).
pub fn paint_row(a: &contract_syntax::Attr) -> bool {
    let rows = contract_lower::tags::rows(a);
    !rows.is_empty() && !rows.iter().any(|r| r.affects_layout())
}

/// The name and the type of each argument, for every canvas that names a surface. A type that
/// the compiler does not know is empty.
pub type SurfaceCalls = BTreeMap<String, BTreeSet<Vec<(String, String)>>>;

/// The table of the plan that a declaration belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Declaration {
    /// A state, or the outcome of a mutation.
    Slot,
    /// A `derive`.
    Derive,
    /// A `resource`.
    Resource,
    /// An `action`.
    Action,
}

/// Compiler-owned locations for plan nodes and named declarations.
/// Source files resolve through each span's identity, including slot fills and
/// declarations imported separately from their component call sites.
#[derive(Clone)]
pub struct SourceMap {
    // A compile carries space for the optional map even when it captures no sites.
    sites: std::sync::Arc<Sites>,
    unpruned: Option<std::sync::Arc<(exact_plan::Plan, SourceMap)>>,
    sources: std::sync::Arc<Sources>,
    /// The offset of each line of a source, by source id, found when a place in it is first read.
    line_starts: std::sync::Arc<[std::sync::OnceLock<Vec<usize>>]>,
    /// How often a source was searched for its lines.
    #[cfg(test)]
    line_scans: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    snapshot_input: Option<std::sync::Arc<(std::path::PathBuf, contract_syntax::File)>>,
    graph_base: std::sync::Arc<crate::sources::GraphBase>,
    compiled_streams: Vec<String>,
    event_streams: Result<Vec<(String, crate::EventStream)>, String>,
    wrote_notfound: bool,
    language_routes: std::collections::BTreeSet<String>,
    declared_modals: Vec<String>,
    /// See [`contract_lower::walks_visits`].
    pub(crate) walks_visits: bool,
    collection: Option<std::sync::Arc<CollectionSites>>,
}

struct CollectionSites {
    declaration: Span,
    calls: Box<[Span]>,
}

/// The declarations and combined data plan for a publication build.
pub struct PublicationDeclarations {
    pub text: String,
    pub replay: bool,
    pub widget_sources: Option<exact_plan::Plan>,
}

/// Compile for web publication with source ranges and surface signatures.
/// Capture omitted style rows only for development provenance.
/// Retains compiled-once `component_defs`/`component_uses` for web ES factory emission (`LLP 1243.002` D3).
pub fn compile_path_mapped_with_omissions(
    path: &std::path::Path,
    development_provenance: bool,
) -> Result<(exact_plan::Plan, SourceMap), Vec<CompileError>> {
    let mut cx = crate::cx::CompileCx::empty();
    compile_path_mapped_with_omissions_in(&mut cx, path, development_provenance)
}

/// Compile for web publication with source ranges while also collecting lowering warnings.
pub fn compile_path_mapped_with_omissions_and_warnings(
    path: &std::path::Path,
    development_provenance: bool,
    warnings: &mut Vec<CompileError>,
) -> Result<(exact_plan::Plan, SourceMap), Vec<CompileError>> {
    let mut cx = crate::cx::CompileCx::empty();
    compile_path_mapped_with_omissions_warned_in(
        &mut cx,
        path,
        development_provenance,
        Some(warnings),
    )
}

pub(crate) fn compile_path_mapped_with_omissions_in(
    cx: &mut crate::cx::CompileCx<'_>,
    path: &std::path::Path,
    development_provenance: bool,
) -> Result<(exact_plan::Plan, SourceMap), Vec<CompileError>> {
    compile_path_mapped_with_omissions_warned_in(cx, path, development_provenance, None)
}

pub(crate) fn compile_path_mapped_with_omissions_warned_in(
    cx: &mut crate::cx::CompileCx<'_>,
    path: &std::path::Path,
    development_provenance: bool,
    warnings: Option<&mut Vec<CompileError>>,
) -> Result<(exact_plan::Plan, SourceMap), Vec<CompileError>> {
    let capture = CaptureSites::Publication {
        omissions: development_provenance,
    };
    super::lowered::compile_publication_in(
        cx,
        path,
        None,
        capture,
        false,
        Some("web"),
        warnings,
        None,
    )
    .and_then(|(lowered, map)| {
        let contract_lower::LoweredPlan::Ordinary(plan) = lowered else {
            unreachable!("web publication has no collection port")
        };
        crate::check_plan_target(&plan, "web", map.as_ref(), path)?;
        Ok((plan, map.expect("map requested")))
    })
}

/// Inline-expanded variant of [`compile_path_mapped_with_omissions`] used by differential
/// parity tests comparing compiled-once components against full inlining (`LLP 1243.002` D5).
pub fn compile_path_mapped_inline(
    path: &std::path::Path,
    development_provenance: bool,
) -> Result<(exact_plan::Plan, SourceMap), Vec<CompileError>> {
    let capture = CaptureSites::Publication {
        omissions: development_provenance,
    };
    let src = crate::read_source(path).map_err(|e| vec![e])?;
    super::lowered::compile_path_warned_inline(
        path,
        &src,
        capture,
        true,
        contract_lower::Profile::Web,
        None,
    )
    .and_then(|(plan, map)| {
        crate::check_plan_target(&plan, "web", map.as_ref(), path)?;
        Ok((plan, map.expect("map requested")))
    })
}

fn write_hex_bytes(out: &mut String, bytes: &[u8]) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    out.reserve(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
}

/// SHA-256 of the final encoded plan, matching the development envelope.
pub fn plan_digest(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    write_hex_bytes(&mut out, &digest);
    out
}

/// Revision of the authored Contract files, in public path order.
pub fn contract_revision<'a>(files: impl IntoIterator<Item = (&'a str, &'a str)>) -> [u8; 32] {
    let files: std::collections::BTreeMap<_, _> = files.into_iter().collect();
    let mut digest = Sha256::new();
    for (path, text) in files {
        for bytes in [path.as_bytes(), text.as_bytes()] {
            digest.update((bytes.len() as u64).to_le_bytes());
            digest.update(bytes);
        }
    }
    digest.finalize().into()
}

/// Wire spelling for a Contract source graph revision on a mounted-site request.
pub fn contract_revision_label(revision: &[u8; 32]) -> String {
    let mut out = String::with_capacity("contract:".len() + revision.len() * 2);
    out.push_str("contract:");
    write_hex_bytes(&mut out, revision);
    out
}

impl SourceMap {
    /// The selected example's environment stays out of the app plan.
    pub fn preview_launch(&self) -> Option<&crate::previews::PreviewLaunch> {
        self.sources.preview.as_deref()
    }

    /// Swift fixture selected for a native preview. Never encoded in the plan.
    pub fn preview_setup(&self) -> Option<&str> {
        self.preview_launch()?.setup()
    }

    /// Contract file, line and column of the selected setup option.
    pub fn preview_setup_location(&self) -> Option<String> {
        let (_, span) = self.preview_launch()?.setup.as_deref()?;
        Some(format!(
            "{}:{}:{}",
            self.sources.path(*span).display(),
            span.line,
            span.col
        ))
    }

    pub(crate) fn parts(&self) -> (&Sites, &Sources) {
        (&self.sites, &self.sources)
    }

    /// TypeScript exports called only from platform arms that this target omits.
    pub fn omitted_exports(&self) -> &[String] {
        &self.sources.omitted_exports
    }

    /// Whether only the functions that this target omits import `exact:secrets`.
    pub fn omits_secrets(&self) -> bool {
        self.sources.omits_secrets
    }

    /// The last TypeScript source can disappear with its platform arm.
    pub fn omits_script(&self, plan: &Plan) -> bool {
        !self.omitted_exports().is_empty() && !exact_core_plan::has_app_sources(plan)
    }

    /// The packages that `app.json` lists and only the files of other targets use.
    pub fn used_elsewhere(&self) -> &std::collections::BTreeSet<String> {
        &self.sources.used_elsewhere
    }

    /// The full plan and its locations for target checks, when a literal
    /// argument let the compiler omit an arm from the published plan.
    pub fn unpruned(&self) -> Option<&(exact_plan::Plan, SourceMap)> {
        self.unpruned.as_deref()
    }

    /// Transfer the original to the publisher for the checks of omitted arms.
    /// The final map can then outlive those checks without holding the original.
    pub fn take_unpruned(&mut self) -> Option<std::sync::Arc<(Plan, SourceMap)>> {
        self.unpruned.take()
    }

    pub(crate) fn into_admission(self, plan: exact_plan::Plan) -> (exact_plan::Plan, Self) {
        match self.unpruned {
            Some(full) => std::sync::Arc::unwrap_or_clone(full),
            None => (plan, self),
        }
    }

    pub(crate) fn new(
        mut sites: Sites,
        sources: Sources,
        root: &std::path::Path,
        file: contract_syntax::File,
    ) -> Self {
        let has_entries = sources.manifest.as_ref().is_some_and(|manifest| {
            ["widgets", "live_activities", "watch"].iter().any(|key| {
                manifest
                    .json
                    .get(key)
                    .is_some_and(|rows| rows.as_array().is_none_or(|rows| !rows.is_empty()))
            })
        });
        let mut unpruned = sites.unpruned.take();
        let full = unpruned.as_deref_mut().map(|(_, sites)| sites);
        for table in std::iter::once(&mut sites).chain(full) {
            let Some(calls) = &mut table.commands else {
                continue;
            };
            for span in calls.values_mut() {
                if let Some(source) = file.names.sources.get(span) {
                    *span = *source;
                }
            }
        }
        let graph_base = crate::sources::graph_base_from_compiled(&sources, root, &file);
        let collection = file.collections().first().map(|declaration| {
            std::sync::Arc::new(CollectionSites {
                declaration: declaration.span,
                calls: file.names.sources.values().copied().collect(),
            })
        });
        let mut map = Self {
            collection,
            unpruned: None,
            sites: sites.into(),
            compiled_streams: file
                .modules
                .iter()
                .filter(|m| {
                    m.compiled_provider && m.live && m.kind == contract_syntax::ModuleKind::Source
                })
                .map(|m| m.name.clone())
                .collect(),
            event_streams: sources.manifest.as_ref().map_or_else(
                || Ok(Vec::new()),
                |manifest| manifest.event_streams(file.components.first()),
            ),
            line_starts: sources.texts.iter().map(|_| Default::default()).collect(),
            #[cfg(test)]
            line_scans: Default::default(),
            sources: sources.into(),
            wrote_notfound: contract_syntax::implicit_notfound(&file),
            walks_visits: contract_lower::walks_visits(&file),
            language_routes: file
                .routes
                .iter()
                .flat_map(|table| &table.rows)
                .filter(|row| row.fields.iter().any(|field| field.name == "lang"))
                .map(|row| row.name.clone())
                .collect(),
            declared_modals: file
                .routes
                .iter()
                .flat_map(|table| &table.rows)
                .filter(|row| {
                    row.presentation_written
                        && matches!(row.presentation.as_deref(), Some("modal" | "inspector"))
                })
                .map(|row| row.name.clone())
                .collect(),
            graph_base: std::sync::Arc::new(graph_base),
            snapshot_input: has_entries.then(|| std::sync::Arc::new((root.to_path_buf(), file))),
        };
        if let Some(full) = unpruned {
            let (plan, sites) = *full;
            let full_map = Self {
                sites: sites.into(),
                ..map.clone()
            };
            map.unpruned = Some((plan, full_map).into());
        }
        map
    }

    /// The app directory the compiler used for the manifest and local resources.
    pub fn compiled_app_root(&self) -> &Path {
        &self.graph_base.app_root
    }

    /// Whether this program was compiled for a session that has neither a host nor a target. Its
    /// `exactPage().platform` is `"web"`, but its `by platform` imports read the shared files.
    pub fn hostless(&self) -> bool {
        self.sources.hostless
    }

    /// Local names of module operations across the compiled files, paired with
    /// their program-wide names. Different files can reuse a local name.
    pub fn module_aliases(&self) -> &[(String, String)] {
        &self.sources.module_aliases
    }

    /// Whether TypeScript imports a stream from an app-owned module.
    pub fn imports_module_stream(&self) -> bool {
        self.sources.imports_module_stream
    }

    /// The platform that this program runs as without its host.
    pub fn tested(&self) -> Option<&str> {
        self.sources.tested.as_deref()
    }

    /// A compiler session that compiles the app for the same session or host.
    pub fn compiler(&self) -> crate::CompileSession {
        match self.tested() {
            Some(target) => crate::CompileSession::for_test(Some(target)),
            None if self.hostless() => crate::CompileSession::for_target(None),
            None => crate::CompileSession::new(),
        }
    }

    /// Look up the declaration by the local name, independent of the import alias.
    pub fn local_view(
        &self,
        package: &str,
        name: &str,
    ) -> Option<&crate::package_views::PackageView> {
        let tag = exact_module_schema::local::view_tag(package, name);
        self.sources
            .views
            .get(&tag)
            .filter(|v| v.package == package)
    }

    /// Literal SVG image sources relative to the app, including missing files.
    pub fn bundled_svg_images(&self) -> impl Iterator<Item = &Path> {
        self.graph_base.images.paths(self.compiled_app_root())
    }

    /// A direct image source requires a drawable file when present.
    pub fn is_direct_svg_image(&self, path: &Path) -> bool {
        self.graph_base.images.direct(path)
    }

    /// Resolve the source graph from this compilation's already-loaded sources and design
    /// without re-lexing or re-parsing Contract files (`LLP 1243.001` D3).
    pub fn source_graph(&self) -> crate::SourceGraph {
        self.graph_base.tail_with_design(self.compiled_design())
    }

    /// Inputs used to publish this compilation. An absent implicit package design
    /// is a watch dependency and supplied no bytes to the captured build.
    pub fn publication_graph(&self) -> crate::SourceGraph {
        let mut graph = self.source_graph();
        let absent = &self.sources.absent_package_designs;
        if !absent.is_empty() {
            graph
                .sources
                .retain(|source| !absent.contains(&source.path));
            graph.consulted.retain(|path| !absent.contains(path));
        }
        graph
    }

    /// TypeScript declarations over the exact app, widget and design sources
    /// compiled for publication. A build may omit declarations when it has
    /// no local reader and replay can derive them from the plan alone.
    pub fn publication_declarations(
        &self,
        plan: &exact_plan::Plan,
        needed_locally: bool,
        check_secondary: bool,
    ) -> Result<Option<PublicationDeclarations>, String> {
        self.publication_declarations_excluding(plan, needed_locally, check_secondary, &[])
    }

    /// Declare which resources can take an async iterator when `app.ts` reads a module stream.
    /// A session actor declares its own readers. `beside_actor` says that the host also shows
    /// each value of a function outside the actor.
    pub fn declare_stream_reads(
        &self,
        plan: &exact_plan::Plan,
        text: &mut String,
        beside_actor: bool,
    ) {
        let actor = (self.admitted_manifest()).is_some_and(|(m, _)| !m.data_actor().is_empty());
        if self.imports_module_stream() && (beside_actor || !actor) {
            crate::typescript::declare_stream_reads(plan, text);
        }
    }

    /// TypeScript declarations for `app.ts`, omitting sources that compiled Rust code exports.
    pub fn publication_declarations_excluding(
        &self,
        plan: &exact_plan::Plan,
        needed_locally: bool,
        check_secondary: bool,
        rust_sources: &[String],
    ) -> Result<Option<PublicationDeclarations>, String> {
        let exports = self
            .sources
            .app_design_source
            .and_then(|id| crate::typescript::design_exports_from(&self.sources.texts[id]));
        let widget_plan = self
            .snapshot_input
            .as_deref()
            .map(|(root, file)| {
                crate::snapshot::admitted_source_plan(
                    root,
                    file,
                    &self.sources,
                    plan,
                    check_secondary,
                )
            })
            .transpose()?
            .flatten();
        let retain = exports.is_some() || widget_plan.is_some();
        if !needed_locally && !retain {
            return Ok(None);
        }
        let plan = widget_plan.as_ref().unwrap_or(plan);
        let mut text = crate::typescript_exporting(plan, exports.as_deref(), rust_sources)?;
        if let Some((manifest, _)) = self.admitted_manifest() {
            manifest.declare_actor_reads(plan, &mut text);
        }
        Ok(Some(PublicationDeclarations {
            text,
            replay: retain,
            widget_sources: widget_plan,
        }))
    }

    /// Subscriptions resolved against the authored root before lowering introduces component-local names.
    pub fn event_streams(&self) -> Result<&[(String, crate::EventStream)], &str> {
        self.event_streams.as_deref().map_err(String::as_str)
    }

    /// Only a test keeps a TypeScript module between calls. The replay of an opened session and
    /// the verifier's walk cannot restore one.
    pub fn admit_hostless_calls(&self) -> Result<(), String> {
        match self.admitted_manifest() {
            Some((manifest, _)) if !manifest.data_actor().is_empty() => Err("app.json/dataActor cannot run in `exact open` or `exact verify`. Run `exact test`, or build the app with `exact build android`, `exact build linux`, `exact build ios --sdk simulator` or `exact build macos`.".into()),
            _ => Ok(()),
        }
    }

    fn shares_files_on(&self, plan: &exact_plan::Plan, host: &str) -> bool {
        self.sites
            .share_files
            .keys()
            .any(|&call| !skips_share(plan, call, host, true))
    }

    /// The app files that `plan` can share or preview on `host`.
    /// Drag and upload grants are separate.
    pub fn share_reads(&self, plan: &exact_plan::Plan, host: &str) -> exact_grants::GrantSet {
        if matches!(host, "ios" | "macos") && self.collection.is_some() {
            return Default::default();
        }
        let manifest = self.sources.manifest.as_ref();
        manifest
            .filter(|_| {
                matches!(host, "ios" | "windows") && !self.sites.shown_files.is_empty()
                    || self.shares_files_on(plan, host)
            })
            .map_or_else(Default::default, |m| crate::grants::share(m, host))
    }

    /// The manifest selected for this compilation and its input bytes.
    pub fn admitted_manifest(&self) -> Option<(&crate::Manifest, &[u8])> {
        self.sources
            .manifest
            .as_ref()
            .map(|manifest| (manifest, self.sources.manifest_bytes.as_slice()))
    }

    /// Whether the compiler wrote the app's `notfound` route (LLP 1116.009 D2), as it decided
    /// over the app's files merged.
    pub fn wrote_notfound(&self) -> bool {
        self.wrote_notfound
    }

    /// All links on a site with path languages open separate documents.
    pub fn language_documents(&self) -> bool {
        !self.language_routes.is_empty()
    }

    /// Whether the single parameter listed by `pages=` selects the document language.
    pub fn language_route(&self, name: &str) -> bool {
        self.language_routes.contains(name)
    }

    /// Routes written with `modal`, before stack normalization infers it from a column.
    pub fn declared_modals(&self) -> &[String] {
        &self.declared_modals
    }

    fn source_at(&self, span: Span) -> Option<(&Path, &str, Span)> {
        let text = self.sources.texts.get(span.source_id as usize)?;
        Some((self.sources.path(span), text, span))
    }

    /// The declaration that selected the collection port, in its original source.
    pub fn collection_source(&self) -> Option<(&Path, &str, Span)> {
        self.source_at(self.collection.as_ref()?.declaration)
    }

    /// The first authored call to `name` in a collection resource, fallback or send.
    pub fn collection_call(&self, name: &str) -> Option<(&Path, &str, std::ops::Range<usize>)> {
        self.collection.as_ref()?.calls.iter().find_map(|&span| {
            let (file, text, _) = self.source_at(span)?;
            let [start, end] = self.source_range(span, span).ok()?;
            let range = start as usize..end as usize;
            (text.get(range.clone())? == name).then_some((file, text, range))
        })
    }

    /// The source files and their bytes as the compiler read them, in load order.
    pub fn compiled_sources(&self) -> impl Iterator<Item = (&std::path::Path, &str)> {
        self.sources
            .paths()
            .iter()
            .zip(&self.sources.texts)
            .map(|(path, text)| (path.as_path(), text.as_ref()))
    }

    /// The selected application design, when one is compiled.
    pub fn compiled_design(&self) -> Option<&std::path::Path> {
        self.sources
            .app_design_source
            .map(|id| self.sources.paths()[id].as_path())
    }

    /// Checked argument types of a surface call in this compilation's plan, for a host's build.
    pub fn surface_signature(
        &self,
        surface: exact_plan::SurfacesId,
    ) -> Option<&[contract_lower::SurfaceType]> {
        self.sites
            .surface_signatures
            .as_ref()?
            .get(&surface.0)
            .map(Vec::as_slice)
    }

    /// The arguments that each canvas passes to its surface, for a host that builds the app's own
    /// drawers (LLP 1009).
    pub fn surface_calls(&self, plan: &exact_plan::Plan) -> SurfaceCalls {
        const CANVAS: u8 = exact_kernel_style::NodeType::Canvas as u8;
        let mut calls = SurfaceCalls::new();
        let canvases = plan.nodes.iter().filter(|n| n.node_type == CANVAS);
        for id in canvases.filter_map(|n| n.surface) {
            let surface = plan.surface(id);
            let types = self.surface_signature(id).unwrap_or_default();
            let args = surface.args.iter().enumerate().map(|(index, arg)| {
                let kind = types.get(index).map_or("", |ty| ty.word());
                (plan.str(plan.surface_arg(arg).name).into(), kind.into())
            });
            let call = args.collect();
            let name = plan.str(surface.name).to_owned();
            calls.entry(name).or_default().insert(call);
        }
        calls
    }

    /// A producer compiled a verified copy of the app tree. Restore its original
    /// filenames by relative path, without reading newer source contents. Every
    /// source must belong to the captured tree; a refusal changes no locations.
    pub fn relocate_sources(
        &mut self,
        captured: &std::path::Path,
        original: &std::path::Path,
    ) -> Result<(), String> {
        self.relocate_sources_through(&[(captured.to_path_buf(), original.to_path_buf())])
    }

    /// [`relocate_sources`](Self::relocate_sources) through several captured
    /// directories: each pair maps the sources under its first path to the
    /// second, the first pair that holds a source winning.
    pub fn relocate_sources_through(
        &mut self,
        moves: &[(std::path::PathBuf, std::path::PathBuf)],
    ) -> Result<(), String> {
        std::sync::Arc::make_mut(&mut self.sources).relocate(moves)
    }

    fn line_starts(&self, source: u32) -> &[usize] {
        let source = source as usize;
        self.line_starts[source].get_or_init(|| {
            #[cfg(test)]
            (self.line_scans).fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let text = &self.sources.texts[source];
            let after = text.match_indices('\n').map(|(at, _)| at + 1);
            std::iter::once(0).chain(after).collect()
        })
    }

    /// The text at `span` and its range in a diagnostic, which names the source `file`.
    fn diagnostic_range(&self, file: &str, span: Span) -> Option<(&str, exact_diag::Range)> {
        let (_, text, _) = self.source_at(span)?;
        let line = span.line.checked_sub(1)? as usize;
        let starts = self.line_starts(span.source_id);
        let first = *starts.get(line)?;
        let last = starts.get(line + 1).map_or(text.len(), |next| next - 1);
        let (start, end) = crate::edits::on_line(&text[first..last], first, span);
        let range = exact_diag::Range {
            file: file.into(),
            start,
            end,
            line: line + 1,
            column: text[first..start].chars().count() + 1,
        };
        Some((&text[start..end], range))
    }

    /// Whether the source as compiled says `w` where it says it was
    /// written: its name at its place, then `=`. A row the compiler
    /// composed or renamed (an animation's longhands, a symbol's tint, a
    /// grouped field's `flex` made `flex-grow`) keeps another attribute's
    /// span and says nowhere (LLP 1122 D6, fail closed).
    fn written_there(&self, w: &contract_lower::Written) -> bool {
        let id = w.span.source_id;
        let Some(text) = self.sources.texts.get(id as usize) else {
            return false;
        };
        let starts = self.line_starts(id);
        let Some(&start) = starts.get((w.span.line as usize).wrapping_sub(1)) else {
            return false;
        };
        let line = text[start..].split('\n').next().unwrap_or("");
        line.get((w.span.col as usize).wrapping_sub(1)..)
            .and_then(|rest| rest.strip_prefix(w.name.as_str()))
            .is_some_and(|rest| rest.trim_start_matches(' ').starts_with('='))
    }

    /// The attribute a base row came from (LLP 1122 D6), `set-row`'s
    /// address, and its name as written (a shorthand's for an expansion:
    /// `padding` for `padding_top`).
    fn written(&self, out: &mut Vec<u8>, origin: &Origin) {
        let Some(w) = origin.written().filter(|w| self.written_there(w)) else {
            return;
        };
        out.extend_from_slice(b",\"at\":{");
        self.at(out, w.span);
        out.extend_from_slice(b"},\"attr\":");
        quote(out, &w.name);
        // A layout row (LLP 1122 D14), which `set-row` refuses by this same
        // test: said, so a client offers it no edit. The value is empty:
        // `tags::rows` reads it only for `resize`, a handler when an ident
        // or call, never a written row.
        let written = contract_syntax::Attr {
            name: w.name.clone(),
            value: contract_syntax::Expr::Str(String::new(), w.span),
            span: w.span,
            written: true,
        };
        if !crate::paint_row(&written) {
            out.extend_from_slice(b",\"layout\":true");
        }
    }

    fn at(&self, out: &mut Vec<u8>, span: Span) {
        out.extend_from_slice(b"\"file\":");
        quote(out, &self.sources.path(span).to_string_lossy());
        write!(
            out,
            ",\"line\":{},\"col\":{},\"end_col\":{}",
            span.line, span.col, span.end_col
        )
        .unwrap();
    }

    /// Site `site`'s chain as the page's walk up its own tree takes it (host/web-js/inspect-dev.js `selectUp`):
    /// from the node, each plan ancestor whose instance is one not yet seen is a step. Each step is
    /// `(call, at, slot)`: a lexical ancestor `at` is reached through the call of its child on the way
    /// (`call`), as the map's `chain` writes it; any other instance is a slot's host, named by its own call.
    /// None when the steps are the chain itself (no fill on the way, no instance without elements).
    fn steps(&self, site: usize, copies: &[usize]) -> Option<Vec<(u32, u32, bool)>> {
        let (nodes, instances) = (&self.sites.nodes, &self.sites.instances);
        let node = &nodes[site];
        let mut lexical = Vec::new();
        let mut at = node.instance;
        while let Some(parent) = instances[at as usize].parent {
            instances[at as usize].span?;
            lexical.push((at, parent, false));
            at = parent;
        }
        let (mut seen, mut from, mut steps) = (
            vec![copies[node.instance as usize]],
            node.instance,
            Vec::new(),
        );
        let mut visit_instance = |x: u32, seen: &mut Vec<usize>, from: &mut u32| -> Option<()> {
            let k = copies[x as usize];
            if !seen.contains(&k) {
                seen.push(k);
                // The child of `x` on `from`'s lexical chain, if `x` is a lexical ancestor of it.
                let mut child = *from;
                let lexical_step = loop {
                    match instances[child as usize].parent {
                        Some(parent) if parent == x => break Some(child),
                        Some(parent) => child = parent,
                        None => break None,
                    }
                };
                instances[lexical_step.unwrap_or(x) as usize].span?;
                steps.push(match lexical_step {
                    Some(call) => (call, x, false),
                    None => (x, x, true),
                });
                *from = x;
            }
            Some(())
        };
        let mut up = node.parent;
        let mut slot_idx = node.slot_hosts.len();
        while let Some(p) = up {
            let parent_node = &nodes[p as usize];
            while slot_idx > parent_node.slot_hosts.len() {
                slot_idx -= 1;
                visit_instance(node.slot_hosts[slot_idx], &mut seen, &mut from)?;
            }
            visit_instance(parent_node.instance, &mut seen, &mut from)?;
            up = parent_node.parent;
        }
        while slot_idx > 0 {
            slot_idx -= 1;
            visit_instance(node.slot_hosts[slot_idx], &mut seen, &mut from)?;
        }
        (steps != lexical).then_some(steps)
    }

    fn declarations(&self, out: &mut Vec<u8>, declarations: &[Declared]) {
        out.push(b'{');
        for (i, declaration) in declarations.iter().enumerate() {
            if i != 0 {
                out.push(b',');
            }
            quote(out, &declaration.name);
            out.extend_from_slice(b":{");
            self.at(out, declaration.span);
            out.extend_from_slice(b",\"component\":");
            quote(
                out,
                declaration
                    .component
                    .as_deref()
                    .unwrap_or(&self.sites.instances[declaration.instance as usize].component),
            );
            out.push(b'}');
        }
        out.push(b'}');
    }

    pub(crate) fn motion_game(&self, action: exact_plan::ActionsId, pc: usize) -> bool {
        let Some(canvas) = self.sites.motion_canvases.get(&(action, pc)) else {
            return false;
        };
        self.admitted_manifest()
            .and_then(|(manifest, _)| manifest.json["worlds"][canvas].as_str())
            .is_some_and(|package| !package.trim().is_empty())
    }

    /// The authored command or send source at an offset in this action's bytecode.
    pub fn command(
        &self,
        action: exact_plan::ActionsId,
        pc: usize,
    ) -> Option<(&std::path::Path, Span)> {
        let span = *self.sites.commands.as_ref()?.get(&(action, pc))?;
        Some((self.sources.path(span), span))
    }

    /// For each `showModal` and `close`, keyed as [`Self::command`]: a node of the component copy
    /// whose action wrote it. A copy without a node of its own has no entry.
    pub fn dialog_commands(
        &self,
    ) -> std::collections::BTreeMap<(exact_plan::ActionsId, usize), usize> {
        let node = |instance| (self.sites.nodes.iter()).position(|node| node.instance == instance);
        (self.sites.dialog_commands.iter())
            .filter_map(|(&at, &instance)| Some((at, node(instance)?)))
            .collect()
    }

    /// Authored tool names in the admission map, in plan order.
    pub fn tool_names(&self) -> impl Iterator<Item = (&Path, Span)> {
        self.sites
            .tool_names
            .iter()
            .map(|&span| (self.sources.path(span), span))
    }

    /// Authored calls to the built-in translation function in the lowered plan.
    pub fn translation_calls(&self) -> impl Iterator<Item = (&Path, Span)> {
        self.sites
            .translations
            .iter()
            .flatten()
            .map(|&span| (self.sources.path(span), span))
    }

    fn end(&self, span: Span) -> Span {
        self.sites.extents.get(&span).copied().unwrap_or(span)
    }

    /// The assignment identified by action index and relative StoreSlot offset.
    pub fn write(&self, pc: u64) -> Option<(&std::path::Path, (Span, Span))> {
        let (_, span) = self.sites.writes.iter().find(|(at, _)| *at == pc)?;
        let end = self.end(*span);
        Some((self.sources.path(*span), (*span, end)))
    }

    /// Where plan node `node` was declared: its file, its first token and its last. The
    /// declaration runs through its last authored token, its children's included, so the
    /// range is the text an edit of the declaration replaces.
    pub fn node(&self, node: usize) -> Option<(&std::path::Path, (Span, Span))> {
        let site = self.sites.nodes.get(node)?;
        Some((self.sources.path(site.span), (site.span, site.end)))
    }

    /// The app instance, even when another component declares its entire view.
    pub fn root_component_name(&self) -> Option<&str> {
        self.sites
            .instances
            .first()
            .map(|root| root.component.as_str())
    }

    /// The component whose view declared this element, including inlined views.
    pub fn node_component_name(&self, node: usize) -> Option<&str> {
        let site = self.sites.nodes.get(node)?;
        Some(&self.sites.instances[site.instance as usize].component)
    }

    /// The authored attribute responsible for a binding, including a pressed-state style.
    pub fn binding_source(
        &self,
        node: usize,
        kind: exact_plan::BindingKind,
        id: u16,
    ) -> Option<(&std::path::Path, Span)> {
        let span = match kind {
            exact_plan::BindingKind::Prop => *self
                .sites
                .binding_spans
                .as_ref()?
                .props
                .get(&(node as u32, id))?,
            exact_plan::BindingKind::Style => {
                match self.style_origin(node, exact_kernel_style::StyleId::from_bit(id.into())?)? {
                    Origin::State { span, .. } => *span,
                    origin => self.authored_style(origin)?.span,
                }
            }
        };
        Some((self.sources.path(span), span))
    }

    /// The authored handler attribute on this node.
    pub fn handler_source(
        &self,
        node: usize,
        event: exact_plan::EventKind,
    ) -> Option<(&std::path::Path, Span)> {
        let span = *self
            .sites
            .binding_spans
            .as_ref()?
            .events
            .get(&(node as u32, event as u32))?;
        Some((self.sources.path(span), span))
    }

    /// Resolve one admission site, falling back to the declaring node when
    /// the attribute span is absent. Callers expand shared bindings and calls.
    pub fn admission_source(
        &self,
        plan: &exact_plan::Plan,
        site: exact_core_plan::AdmissionSite,
    ) -> Option<(&Path, Span)> {
        use exact_core_plan::AdmissionSite::*;
        let (node, source) = match site {
            NodeBinding(node, id) => {
                let b = plan.binding(id);
                (node, self.binding_source(node.0 as usize, b.kind, b.id))
            }
            Handler(node, id) => (
                node,
                self.handler_source(node.0 as usize, plan.handler(id).event),
            ),
            Node(node) => (node, None),
            Resource(id) => return self.resource_source(id),
            Action(id) => {
                let span = self.sites.actions.get(id.0 as usize)?.span;
                return Some((self.sources.path(span), span));
            }
            Binding(_) | ModuleSource(_) | Send(_) => return None,
        };
        source.or_else(|| {
            self.node(node.0 as usize)
                .map(|(file, (start, _))| (file, start))
        })
    }

    /// Calls of a node's enclosing components, including uses of a shared body.
    pub fn node_calls<'a>(
        &'a self,
        plan: &'a exact_plan::Plan,
        node: usize,
    ) -> impl Iterator<Item = (&'a Path, Span)> {
        let mut site = self.sites.nodes.get(node).map(|n| n.instance);
        let inline = std::iter::from_fn(move || {
            let instance = &self.sites.instances[site? as usize];
            site = instance.parent;
            instance.span
        });
        let shared = self.node_component(node).into_iter().flat_map(move |def| {
            self.sites
                .component_uses
                .iter()
                .filter_map(move |&(span, id)| (plan.component_use(id).def == def).then_some(span))
        });
        inline
            .chain(shared)
            .map(|span| (self.sources.path(span), span))
    }

    /// The shared definition holding the plan node, when its component was compiled once.
    pub fn node_component(&self, node: usize) -> Option<exact_plan::ComponentDefsId> {
        self.sites.nodes.get(node)?.component_def
    }

    /// The grouped layout or route header recorded for this development site.
    pub fn presentation(&self, node: usize) -> Option<contract_lower::Presentation> {
        self.sites.nodes.get(node)?.presentation
    }

    /// The compiler holds the public name and text even for a built-in component.
    pub fn source_token(&self, span: Span) -> Option<(&str, &str)> {
        let (_, text, _) = self.source_at(span)?;
        let [a, b] = self.source_range(span, span).ok()?;
        Some((
            self.public_name(span).ok()?,
            text.get(a as usize..b as usize)?,
        ))
    }

    /// The attribute that authored the plan node's base style row.
    pub fn written_style(
        &self,
        node: usize,
        row: exact_kernel_style::StyleId,
    ) -> Option<&contract_lower::Written> {
        self.authored_style(self.style_origin(node, row)?)
    }

    fn style_origin(&self, node: usize, row: exact_kernel_style::StyleId) -> Option<&Origin> {
        self.sites
            .nodes
            .get(node)?
            .rows
            .iter()
            .find(|(id, _)| *id == row)
            .map(|(_, origin)| origin)
    }

    fn authored_style<'a>(&self, origin: &'a Origin) -> Option<&'a contract_lower::Written> {
        origin.written().filter(|w| self.written_there(w))
    }

    /// The source and full authored extent of a compiled use in plan order.
    pub fn component_use(
        &self,
        id: exact_plan::ComponentUsesId,
    ) -> Option<(&std::path::Path, (Span, Span))> {
        let (span, _) = *self.sites.component_uses.get(id.0 as usize)?;
        let end = self.end(span);
        Some((self.sources.path(span), (span, end)))
    }

    /// Where plan region `region` was declared: its `if`, `for` or `match`, first token and
    /// last.
    pub fn region(&self, region: usize) -> Option<(&std::path::Path, (Span, Span))> {
        let (span, end) = *self.sites.region_spans.get(region)?;
        Some((self.sources.path(span), (span, end)))
    }

    /// Source buttons D9's migration must make explicitly bare. These facts
    /// come from lowering's admission check and merged rows, never source text.
    pub fn button_migrations(&self) -> Vec<(&std::path::Path, Span)> {
        self.sites
            .nodes
            .iter()
            .filter(|node| node.button.as_ref().is_some_and(|b| b.migrate))
            .map(|node| (self.sources.path(node.span), node.span))
            .collect()
    }

    /// Buttons that lowering drew as a bare box, each with its reason.
    pub(crate) fn bare_buttons(&self) -> impl Iterator<Item = (&Path, Span, &str)> {
        self.sites.nodes.iter().filter_map(|node| {
            let reason = node.button.as_ref()?.bare_reason.as_deref()?;
            Some((self.sources.path(node.span), node.span, reason))
        })
    }

    /// The buttons that lowering drew as a box in the route `header` that holds one of `nodes`,
    /// each with the style that made it one. A platform's navigation bar has no place for a box.
    pub fn boxed_bar_buttons(&self, plan: &Plan, nodes: &[NodesId]) -> Vec<(NodesId, String)> {
        use exact_core_plan::{enclosing_row, literal_text, BindingKey};
        use exact_kernel_style::PropId::{NavigationKey, SemanticTag};
        let routed = |b| plan.binding(b).is_prop(NavigationKey);
        // The box right below the route, if it is a `header`.
        let bar = |id| {
            std::iter::successors(Some(id), |&at| enclosing_row(plan, &plan.node(at)))
                .take_while(|&at| !plan.node(at).bindings.iter().any(routed))
                .last()
                .filter(|&at| literal_text(plan, &plan.node(at), SemanticTag) == Some("header"))
        };
        let Some(header) = nodes.iter().find_map(|&id| bar(id)) else {
            return Vec::new();
        };
        let boxed = (0..).map(NodesId).zip(&self.sites.nodes);
        boxed
            .filter_map(|(id, site)| Some((id, site.button.as_ref().filter(|b| !b.native)?)))
            .filter(|(id, _)| bar(*id) == Some(header))
            .map(|(id, button)| {
                // A reason is a style's name, or a sentence whose later parts lead away from the bar.
                let reason = button.bare_reason.as_deref().unwrap_or("appearance");
                let first = reason.split("; ").next().filter(|part| part.contains('`'));
                (
                    id,
                    first.map_or_else(|| format!("its `{reason}` draws a box"), str::to_owned),
                )
            })
            .collect()
    }

    /// The authored declaration of a resource, including lifted component instances.
    pub fn resource_source(&self, id: exact_plan::ResourcesId) -> Option<(&Path, Span)> {
        let span = self.sites.resources.get(id.0 as usize)?.span;
        Some((self.sources.path(span), span))
    }

    /// Where the plan's slot, derive, resource or action named `name` was declared.
    pub fn declared(&self, name: &str) -> Option<(&std::path::Path, Span)> {
        let d = self
            .sites
            .slots
            .iter()
            .chain(&self.sites.derives)
            .chain(&self.sites.resources)
            .chain(&self.sites.actions)
            .find(|d| d.name == name)?;
        Some((self.sources.path(d.span), d.span))
    }

    /// Resolve a bake refusal through the node the runner actually measured.
    /// Refusals without a node keep an absent file and zero source range.
    pub fn bake_error(&self, error: &BakeError) -> CompileError {
        let (id, message, site) = match error {
            BakeError::Lint { id, message, site } => (*id, message.clone(), *site),
            BakeError::Runner(_) => ("bake-runner", error.to_string(), None),
        };
        let node = site.and_then(|site| self.sites.nodes.get(site.0 as usize));
        let mut related = Vec::new();
        if let Some(node) = node {
            let mut instance = node.instance as usize;
            while let Some((parent, span)) = self.sites.instances[instance]
                .parent
                .zip(self.sites.instances[instance].span)
            {
                let call = &self.sites.instances[instance];
                related.push(RelatedLocation {
                    span,
                    file: Some(self.sources.path(span).to_path_buf()),
                    note: format!("`{}` is instantiated here", call.component),
                });
                instance = parent as usize;
            }
        }
        CompileError {
            pass: "bake",
            id: id.into(),
            message,
            span: node.map_or_else(Span::default, |node| node.span),
            file: node.map(|node| self.sources.path(node.span).into()),
            related: related.into_boxed_slice(),
        }
    }

    /// Authored uses and plan nodes by component, most nodes first. Inlined children
    /// contribute nodes to their enclosing component. A shared body counts once.
    pub fn component_costs(&self) -> Vec<(String, usize, usize)> {
        let mut costs: std::collections::BTreeMap<&str, (usize, usize)> = Default::default();
        for inst in self.sites.instances.iter().filter(|i| i.parent.is_some()) {
            costs.entry(inst.component.as_str()).or_default().0 += 1;
        }
        for node in &self.sites.nodes {
            let mut instance = node.instance as usize;
            let mut seen: Vec<&str> = Vec::new();
            while instance != 0 {
                let name = self.sites.instances[instance].component.as_str();
                if !seen.contains(&name) {
                    seen.push(name);
                    costs.entry(name).or_default().1 += 1;
                }
                match self.sites.instances[instance].parent {
                    Some(parent) => instance = parent as usize,
                    None => break,
                }
            }
        }
        let mut out: Vec<(String, usize, usize)> = costs
            .into_iter()
            .map(|(name, (uses, nodes))| (name.to_string(), uses, nodes))
            .collect();
        out.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
        out
    }

    /// Values, so the caller supplies the encoded bytes *after* baking.
    /// `nodes[site].bare_reason` is the first default-button refusal (LLP 1104
    /// D2). The agent can join it by plan digest and site, as it joins row
    /// origins, and render `bare: <reason>` in `layout`. Hosts need no new prop.
    pub fn json(&self, plan_bytes: &[u8]) -> String {
        // Serialize directly: no second tree of JSON objects proportional to
        // all nodes and repeated call chains on the edit-to-plan path.
        let mut out = Vec::with_capacity(self.sites.nodes.len() * 256);
        out.extend_from_slice(b"{\"digest\":");
        quote(&mut out, &plan_digest(plan_bytes));
        out.extend_from_slice(b",\"nodes\":[");
        let (mut walks, mut walk_index) = (
            Vec::<Vec<usize>>::new(),
            std::collections::HashMap::<Vec<usize>, usize>::new(),
        );
        // Each instance's copy, as `copies` keys one: its call-site chain (one call expanded twice is one copy).
        let mut copies = Vec::with_capacity(self.sites.instances.len());
        let mut copy_ids = std::collections::HashMap::<(Span, usize), usize>::new();
        for instance in &self.sites.instances {
            let id = instance.parent.zip(instance.span).map(|(p, span)| {
                let next = copy_ids.len() + 1;
                *copy_ids.entry((span, copies[p as usize])).or_insert(next)
            });
            copies.push(id.unwrap_or(0));
        }
        let (mut walk_steps, mut step_index) = (
            Vec::<Vec<u8>>::new(),
            std::collections::HashMap::<Vec<u8>, usize>::new(),
        );
        for (i, node) in self.sites.nodes.iter().enumerate() {
            if i != 0 {
                out.push(b',');
            }
            out.push(b'{');
            self.at(&mut out, node.span);
            write!(
                out,
                ",\"end_line\":{},\"extent_col\":{}",
                node.end.line, node.end.end_col
            )
            .unwrap();
            out.extend_from_slice(b",\"component\":");
            quote(
                &mut out,
                &self.sites.instances[node.instance as usize].component,
            );
            // The part its element is named as (LLP 1139 D5).
            if let Some(part) = &node.part {
                out.extend_from_slice(b",\"part\":");
                quote(&mut out, part);
            }
            // The exported library component it is of (LLP 1139 D5).
            if let Some(identity) = &node.library {
                out.extend_from_slice(b",\"library\":");
                quote(&mut out, identity);
            }
            out.extend_from_slice(b",\"chain\":[");
            let mut instance = node.instance as usize;
            let mut first = true;
            while let Some((parent, span)) = self.sites.instances[instance]
                .parent
                .zip(self.sites.instances[instance].span)
            {
                if !first {
                    out.push(b',');
                }
                first = false;
                out.push(b'{');
                self.at(&mut out, span);
                out.extend_from_slice(b",\"component\":");
                quote(&mut out, &self.sites.instances[parent as usize].component);
                out.push(b'}');
                instance = parent as usize;
            }
            out.push(b']');
            // The chain as a page's walk up its tree meets it, where that differs: a slot's host is a step, a
            // component that only renders another none (stage 15 D3). Written once in `walks`, each node naming
            // its own by index (`walk`): the copies of a component share theirs.
            if let Some(steps) = node
                .component_def
                .is_none()
                .then(|| self.steps(i, &copies))
                .flatten()
            {
                // (Each step once in `walk_steps`, each walk a list of their indices: hosts and calls repeat.)
                let walk: Vec<usize> = steps
                    .into_iter()
                    .map(|(call, at, slot)| {
                        let mut step = Vec::new();
                        step.push(b'{');
                        self.at(
                            &mut step,
                            self.sites.instances[call as usize]
                                .span
                                .expect("walk step has a caller span"),
                        );
                        step.extend_from_slice(b",\"component\":");
                        quote(&mut step, &self.sites.instances[at as usize].component);
                        if slot {
                            step.extend_from_slice(b",\"slot\":true");
                        }
                        step.push(b'}');
                        let next = step_index.len();
                        *step_index.entry(step.clone()).or_insert_with(|| {
                            walk_steps.push(step);
                            next
                        })
                    })
                    .collect();
                let next = walk_index.len();
                let index = *walk_index.entry(walk.clone()).or_insert_with(|| {
                    walks.push(walk);
                    next
                });
                write!(out, ",\"walk\":{index}").unwrap();
            }
            if let Some(reason) = node.button.as_ref().and_then(|b| b.bare_reason.as_deref()) {
                out.extend_from_slice(b",\"bare_reason\":");
                quote(&mut out, reason);
            }
            out.extend_from_slice(b",\"bindings\":[");
            // Each row once: its base value's origin and place where a base row writes it
            // (none for a row only a state part writes, a press row among them), and each
            // state part that writes it, `:active`'s press paint and the looks' rows, keyed
            // by (row, state), never by row alone.
            let mut rows: Vec<(exact_kernel_style::StyleId, Option<&Origin>, Vec<&Origin>)> =
                Vec::new();
            for (row, origin) in &node.rows {
                match origin {
                    Origin::State { .. } => rows.push((*row, None, vec![origin])),
                    Origin::Folded { base, parts } => {
                        rows.push((*row, base.as_deref(), parts.iter().collect()))
                    }
                    _ => rows.push((*row, Some(origin), Vec::new())),
                }
            }
            for (row, origin) in node.looks.iter().flat_map(|(_, rows)| rows) {
                match rows.iter_mut().find(|(r, ..)| r == row) {
                    Some((.., states)) => states.push(origin),
                    None => rows.push((*row, None, vec![origin])),
                }
            }
            for (i, (row, base, states)) in rows.iter().enumerate() {
                if i != 0 {
                    out.push(b',');
                }
                out.extend_from_slice(b"{\"row\":");
                quote(&mut out, row.name());
                if let Some(origin) = base {
                    out.extend_from_slice(b",\"origin\":");
                    quote(&mut out, &origin.label());
                    self.written(&mut out, origin);
                }
                // Each state part's row: its state, origin and where it is written (LLP 1121 D8).
                for (i, part) in states.iter().enumerate() {
                    let Origin::State { of, state, span } = part else {
                        continue;
                    };
                    out.extend_from_slice(if i == 0 { b",\"states\":[" } else { b"," });
                    out.extend_from_slice(b"{\"state\":");
                    quote(&mut out, state);
                    out.extend_from_slice(b",\"origin\":");
                    quote(&mut out, &of.label());
                    // (A conditional class's part is either style's, as its
                    // base row is: it says nowhere.)
                    if !matches!(&**of, Origin::Class(label, _) if label.contains('/')) {
                        out.extend_from_slice(b",\"at\":{");
                        self.at(&mut out, *span);
                        out.push(b'}');
                    }
                    out.push(b'}');
                }
                if !states.is_empty() {
                    out.push(b']');
                }
                out.push(b'}');
            }
            out.extend_from_slice(b"]}");
        }
        // Each source as compiled (LLP 1122 D5): a reader checks a file it
        // joins against its digest, and fails closed on one that moved.
        out.extend_from_slice(b"],\"sources\":[");
        for (i, (path, digest)) in self.sources.digested().enumerate() {
            if i != 0 {
                out.push(b',');
            }
            out.extend_from_slice(b"{\"file\":");
            quote(&mut out, &path.to_string_lossy());
            out.extend_from_slice(b",\"sha256\":");
            quote(&mut out, digest);
            // Its components' identities' home (LLP 1121 D15): a param's full name,
            // `<home>#<component>.<param>`, from the file it is read in (LLP 1122).
            if let Some(home) = self.sources.home(i) {
                out.extend_from_slice(b",\"home\":");
                quote(&mut out, home);
            }
            out.push(b'}');
        }
        out.push(b']');
        if !walks.is_empty() {
            out.extend_from_slice(b",\"walk_steps\":[");
            out.extend_from_slice(&walk_steps.join(&b',')[..]);
            out.extend_from_slice(b"],\"walks\":[");
            for (k, walk) in walks.iter().enumerate() {
                if k != 0 {
                    out.push(b',');
                }
                let list: Vec<String> = walk.iter().map(usize::to_string).collect();
                write!(out, "[{}]", list.join(",")).unwrap();
            }
            out.push(b']');
        }
        self.write_declarations(&mut out);
        if !self.sites.component_uses.is_empty() {
            out.extend_from_slice(b",\"component_uses\":[");
            for (i, &(span, _)) in self.sites.component_uses.iter().enumerate() {
                let end = self.end(span);
                if i != 0 {
                    out.push(b',');
                }
                out.push(b'{');
                self.at(&mut out, span);
                write!(
                    out,
                    ",\"end_line\":{},\"extent_col\":{}}}",
                    end.line, end.end_col
                )
                .unwrap();
            }
            out.push(b']');
        }
        out.push(b'}');
        String::from_utf8(out).expect("JSON serialization is UTF-8")
    }

    /// Every slot, derive, resource and action of the plan: its kind and name, its public file and
    /// its first token.
    pub fn declaration_places(&self) -> Result<Vec<(Declaration, &str, &str, Span)>, String> {
        let sites = &self.sites;
        [
            (Declaration::Slot, &sites.slots),
            (Declaration::Derive, &sites.derives),
            (Declaration::Resource, &sites.resources),
            (Declaration::Action, &sites.actions),
        ]
        .into_iter()
        .flat_map(|(kind, declared)| declared.iter().map(move |d| (kind, d)))
        .map(|(kind, d)| Ok((kind, d.name.as_str(), self.public_name(d.span)?, d.span)))
        .collect()
    }

    fn write_declarations(&self, out: &mut Vec<u8>) {
        let sections = [
            ("slots", &self.sites.slots),
            ("derives", &self.sites.derives),
            ("resources", &self.sites.resources),
            ("actions", &self.sites.actions),
        ];
        for (kind, declarations) in sections {
            out.push(b',');
            quote(out, kind);
            out.push(b':');
            self.declarations(out, declarations);
        }
    }
}

fn quote(out: &mut Vec<u8>, value: &str) {
    serde_json::to_writer(out, value).expect("writing JSON into a Vec cannot fail");
}

pub(crate) fn public_path(path: &str) -> bool {
    let path = path.strip_prefix("exact:").unwrap_or(path);
    !path.is_empty()
        && !path.contains(['\\', ':', '\0'])
        && path
            .split('/')
            .all(|p| !p.is_empty() && p != "." && p != ".." && p != "~")
}
#[cfg(test)]
#[path = "map_tests.rs"]
mod portable_tests;
