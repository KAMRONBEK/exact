//! Opt-in development compilation, provenance, turn detail, and read-only style snapshot
//! surface on [`CoreEngine`]. Compiled only when the `development` feature is enabled
//! outside `exact_core_no_std` and `exact_core_product` builds, so no product links any
//! compiler or runner development symbols.
use super::*;
pub use contract::Declaration;
use contract::{ComponentLocations, DevelopmentTable, SourceMap};
use exact_core::scene_delta::{StringProperty, TextNode};
use exact_core::SlotId;
use exact_core_plan::{paint::Reader, ActionError, ReadSite, Trap};
use exact_plan::{ComponentUsesId, EventKind, Plan, SlotsId};
use exact_plan_observe as persist;
use serde_json::Value as Json;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

pub(crate) mod authored_scroll;
mod context;
mod drags;
pub use context::MenuMiss;
mod edits;
mod focus;
mod headers;
#[cfg(exact_kept_mutations)]
mod kept_verification;
mod menus;
#[cfg(exact_motion_results)]
pub(crate) mod motions;
mod mounts;
mod named;
mod offline_images;
mod streams;
mod test_inputs;
mod touch;
mod transport;
pub use transport::Hit;
mod unlaid;
mod viewport;
mod views;

type Mount = (SlotId, u32);

fn mount(row: &TextNode, style: &Reader<'_>) -> Mount {
    let list_generation = style.list_generation(row.id);
    (row.id, list_generation.unwrap_or(row.mount_generation))
}

/// One turn's detail, beside the turn of the same index.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Detail {
    /// The cause omits secure text and cannot be replayed.
    pub secure_input: bool,
    /// The focus moved before the edit, even if the edit itself was refused.
    pub focus_changed: bool,
    /// The test id of the node the input was aimed at.
    pub target: Option<String>,
    /// The action the node's handler for the input names.
    pub handler: Option<String>,
    /// A change action that committed after input in the same turn.
    pub change_handler: Option<String>,
    /// A wired control ran no action: it already showed the value, or cannot take it.
    pub skipped_action: bool,
    /// Each write's value before the turn, in the turn's order; none at launch.
    pub old: Vec<Option<String>>,
    /// The action that wrote each state last in the turn.
    pub writers: BTreeMap<String, exact_plan::ActionsId>,
    /// The cause of a refused turn or a dropped command in an accepted turn.
    pub refusal: Option<String>,
}

impl Detail {
    pub(crate) fn skip_action(&mut self) {
        self.handler = None;
        self.skipped_action = true;
    }
}

/// A declaration's kind, as the source map lists them.
/// One-based `file:line:col`, using the source's public identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub file: String,
    pub line: u32,
    pub col: u32,
}

impl std::fmt::Display for Place {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}:{}", self.file, self.line, self.col)
    }
}

/// A mount, its nearest mounted ancestor and the calls enclosing its innermost use.
pub type SelectionMount = (Mounted, Option<Node>, Vec<u32>);

/// A region that keeps a declared node out of the scene now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exclusion {
    /// The plan site of the node it excludes.
    pub site: u64,
    /// The compiled use of the declaration, if it is shared.
    pub use_id: Option<u32>,
    /// Public source file and byte extent of that caller, when retained.
    pub caller: Option<(String, std::ops::Range<u32>)>,
    /// The region, as the development table numbers it.
    pub region: u64,
    /// `condition` for an `if`, `list` for a `for`, `match` for a `match`.
    pub kind: &'static str,
    /// What the subject is now: `false` or `true` for a condition whose other arm is
    /// taken, `empty` for a list, `none` or `some` for a match.
    pub now: &'static str,
    /// The state paths the subject reads, through derives and the lists it is inside.
    pub reads: Vec<String>,
}

struct Locations {
    table: DevelopmentTable,
    uses: Option<ComponentLocations>,
    // A precompiled table has no layout index, so every read needs its revision.
    presentations: Option<BTreeSet<u32>>,
}

impl Locations {
    fn read(map: &SourceMap, bytes: &[u8]) -> Result<Self, String> {
        let (table_bytes, uses) = if map.captures_callers() {
            (
                map.development_table_with_uses(bytes, false)?,
                Some(map.component_locations()?),
            )
        } else {
            (map.verification_table(bytes)?, None)
        };
        let table = SourceMap::read_development_table(&table_bytes, bytes)?;
        let presentations = table.contract_revision().map(|_| {
            table
                .node_locations()
                .filter(|&(id, _)| map.presentation(id as usize).is_some())
                .map(|(id, _)| id as u32)
                .collect()
        });
        Ok(Self {
            table,
            uses,
            presentations,
        })
    }
}

type Admissions = [std::cell::OnceCell<Result<Admitted<true, { u32::MAX }>, String>>; 5];

type Declarations = BTreeMap<(Declaration, String), Place>;

/// What an engine keeps of an app's source map. Engines of one plan can share it.
#[derive(Clone)]
pub struct SourceSites {
    map: Arc<SourceMap>,
    locations: Arc<Locations>,
    declarations: Arc<Declarations>,
}

impl SourceSites {
    pub fn read(plan: &Plan, map: &SourceMap) -> Result<Self, String> {
        let places = map.declaration_places()?;
        let declarations = places.into_iter().map(|(kind, name, file, at)| {
            let (file, line, col) = (file.into(), at.line, at.col);
            ((kind, name.into()), Place { file, line, col })
        });
        Ok(Self {
            map: Arc::new(map.clone()),
            locations: Locations::read(map, &plan.encode())?.into(),
            declarations: Arc::new(declarations.collect()),
        })
    }
}

/// An app compiled once: its plan and its development source map, from which
/// [`CoreEngine::compiled`] builds each engine without recompiling.
pub struct Compiled {
    clipboard_writer: Result<bool, String>,
    plan: exact_core_plan::PlanRef,
    portable: Admissions,
    native: Admissions,
    left_out: std::cell::OnceCell<String>,
    dev: DevState,
    map: Arc<SourceMap>,
}

impl Compiled {
    /// Compile `app`, an app's `app.contract`, with its development source map.
    pub fn new(app: &Path) -> Result<Self, String> {
        Self::with_refusal(app, |error| error.to_string())
    }

    /// Compile with the calling host's source diagnostic renderer.
    pub fn with_refusal(
        app: &Path,
        refuse: impl FnOnce(contract::CompileError) -> String,
    ) -> Result<Self, String> {
        let (plan, map) = contract::compile_path_mapped(app).map_err(refuse)?;
        Self::from_map(app, plan, &map)
    }

    /// Compile `app` (`app.contract`) inside an explicit [`contract::CompileSession`].
    pub fn with_session(
        session: &mut contract::CompileSession,
        app: &Path,
    ) -> Result<Self, String> {
        let (plan, map) = session
            .compile_path_mapped(app)
            .map_err(|e| e.to_string())?;
        Self::from_map(app, plan, &map)
    }

    /// Keep declaration provenance for checks, without recording caller locations.
    pub fn for_verification(app: &Path) -> Result<Self, String> {
        let (plan, map) =
            contract::compile_path_for_verification(app).map_err(|error| error.to_string())?;
        Self::from_map(app, plan, &map)
    }

    fn from_map(app: &Path, plan: Plan, map: &SourceMap) -> Result<Self, String> {
        let directory = app
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."))
            .canonicalize()
            .map_err(|e| e.to_string())?;
        Self::mapped(plan, map, directory)
    }

    /// The compiled plan.
    pub fn plan(&self) -> &Plan {
        &self.plan
    }

    /// Keep the walk and its engines on the same grant if the manifest changes.
    pub fn clipboard_writer(&self) -> Result<bool, String> {
        self.clipboard_writer.clone()
    }

    /// Whether portable admission failed before boot, without authored list simulation.
    pub fn preview_refused(&self) -> bool {
        self.portable[0].get().is_some_and(Result::is_err)
    }

    /// Both hostless models refused the plan before either engine booted.
    pub fn verification_refused(&self) -> bool {
        self.preview_refused()
            && self.native[0].get().is_some_and(Result::is_err)
            && self.left_out().is_none()
    }

    /// The commands that verification leaves out, because neither hostless model runs them all.
    pub fn left_out(&self) -> Option<&str> {
        self.left_out.get().map(String::as_str)
    }

    /// An app compiled elsewhere: `plan` with the source `map` and its capture mode,
    /// named against the app's canonical `directory`.
    pub fn mapped<D: Into<PathBuf>>(
        plan: Plan,
        map: &SourceMap,
        directory: D,
    ) -> Result<Self, String> {
        let sites = SourceSites::read(&plan, map)?;
        Ok(Self::with_sites(plan, sites, directory))
    }

    /// [`Compiled::mapped`] with what [`SourceSites::read`] gave for the same plan.
    pub fn with_sites<D: Into<PathBuf>>(plan: Plan, sites: SourceSites, directory: D) -> Self {
        let mut dev = DevState::new(sites.locations, DEFAULT_VIEWPORT);
        dev.directory = directory.into();
        dev.declarations = sites.declarations;
        let manifest = sites.map.compiled_app_root().join("app.json");
        dev.map = Some(sites.map.clone());
        Self {
            clipboard_writer: exact_core_link::app_clipboard_writer(&plan, &manifest),
            map: sites.map,
            plan: plan.into(),
            portable: Default::default(),
            native: Default::default(),
            left_out: Default::default(),
            dev,
        }
    }
}

#[derive(Clone)]
pub(super) struct DevState {
    transport: Option<Box<transport::Recorder>>,
    pub(super) authored: bool,
    views: Option<Rc<BTreeMap<String, views::View>>>,
    captures: Vec<(Mount, String, CanvasCapture)>,
    focused: Option<Mount>,
    /// The finger of a test's drag, from its touch to its lift.
    contact: Option<touch::Contact>,
    /// The requests that their time limit ended.
    pub(super) timed_out: Vec<u64>,
    autofocus: Option<Box<focus::Autofocus>>,
    pub(super) tracks_context: bool,
    pub(super) open_menu: Option<(exact_core::SlotId, u32)>,
    /// Open popovers other than menus, outermost first.
    open_panels: Vec<Mount>,
    directory: PathBuf,
    locations: Arc<Locations>,
    map: Option<Arc<SourceMap>>,
    declarations: Arc<Declarations>,
    files: Vec<PathBuf>,
    details: BTreeMap<u64, Detail>,
    /// The writers of the turn that is not recorded yet.
    writers: BTreeMap<String, exact_plan::ActionsId>,
    pub(super) viewport: Viewport,
    /// Held only by an authored test engine whose plan binds a scroll offset.
    scroll_requests: Option<authored_scroll::Requests>,
    /// The reporting axis and bottom attachment before the latest layout.
    pub(super) drag_axes: BTreeMap<SlotId, authored_scroll::Drag>,
    list_error: Option<String>,
    offline_images: Option<Box<offline_images::Images>>,
    sizes: Option<Box<viewport::Sizes>>,
    /// Held only by an authored test engine whose plan awaits a motion.
    #[cfg(exact_motion_results)]
    motions: Option<Box<motions::Motions>>,
    regions: BTreeMap<Mount, Rc<[exact_core_plan::ReservedRegion]>>,
    /// What this test ignores and a layout step cannot measure around.
    unlaid: Rc<[unlaid::Unlaid]>,
    #[cfg(debug_assertions)]
    visits: core::cell::Cell<usize>,
}

impl DevState {
    fn new(locations: Arc<Locations>, viewport: Viewport) -> Self {
        Self {
            transport: None,
            authored: false,
            views: None,
            captures: Vec::new(),
            focused: None,
            contact: None,
            timed_out: Vec::new(),
            autofocus: None,
            tracks_context: false,
            open_menu: None,
            open_panels: Vec::new(),
            directory: PathBuf::from("."),
            locations,
            map: None,
            declarations: Arc::default(),
            files: Vec::new(),
            details: BTreeMap::new(),
            writers: BTreeMap::new(),
            viewport,
            scroll_requests: None,
            drag_axes: BTreeMap::new(),
            list_error: None,
            offline_images: None,
            sizes: None,
            #[cfg(exact_motion_results)]
            motions: None,
            regions: BTreeMap::new(),
            unlaid: Rc::default(),
            #[cfg(debug_assertions)]
            visits: Default::default(),
        }
    }

    pub(super) fn opened(&mut self) {
        if let Some(recorder) = self.transport.as_mut() {
            recorder.clear();
        }
        self.focused = None;
        if let Some(autofocus) = self.autofocus.as_mut() {
            **autofocus = Default::default();
        }
        self.tracks_context = false;
        self.open_menu = None;
        self.open_panels.clear();
        if let Some(images) = self.offline_images.as_mut() {
            **images = Default::default();
        }
        if let Some(sizes) = self.sizes.as_mut() {
            **sizes = Default::default();
        }
        #[cfg(exact_motion_results)]
        if let Some(motions) = self.motions.as_mut() {
            motions.restart();
        }
        self.drag_axes.clear();
        if let Some(requests) = self.scroll_requests.as_mut() {
            requests.clear();
        }
    }

    fn source(&mut self, kind: u8, key: u64) -> Option<Source> {
        let site = self.locations.table.get(kind, key)?;
        Some(intern_location(
            Path::new(&site.path),
            site.range,
            &mut self.files,
        ))
    }

    fn display_file(&self, path: &Path) -> String {
        let inside = |path: &Path| Some(path.strip_prefix(&self.directory).ok()?.to_owned());
        // The map can name a file through a symbolic link, such as `/var` on macOS.
        inside(path)
            .or_else(|| inside(&path.canonicalize().ok()?))
            .unwrap_or_else(|| path.into())
            .display()
            .to_string()
    }
}

impl InspectionState {
    pub(super) fn locate_write(&mut self, mut write: Write, pc: Option<u64>) -> Write {
        if let Some(dev) = self.dev.as_mut() {
            write.source = pc.and_then(|key| dev.source(1, key));
            match pc {
                Some(key) => {
                    let action = exact_plan::ActionsId((key >> 32) as u32);
                    dev.writers.insert(write.slot.clone(), action);
                }
                None => drop(dev.writers.remove(&write.slot)),
            }
        }
        write
    }
}

fn intern_location(path: &Path, [start, end]: [u32; 2], files: &mut Vec<PathBuf>) -> Source {
    let index = files
        .iter()
        .position(|file| file == path)
        .unwrap_or(files.len());
    if index == files.len() {
        files.push(path.into());
    }
    Source {
        file: index as u32,
        start,
        end,
    }
}

/// Monospace platform adapter matching `exact_kernel_style::mono_text::Monospace::default()`.
struct Monospace;

impl exact_scene::text::StyledPlatform for Monospace {
    fn measure(&self, request: &exact_scene::text::Measurement<'_>) -> Metrics {
        let m = exact_kernel_style::mono_text::Monospace::default().measure(
            request.runs,
            &request.paragraph,
            request.width,
        );
        Metrics {
            width: m.width,
            height: m.height,
            baseline: m.first_baseline.unwrap_or(m.height),
        }
    }
}

enum Mode {
    Preview,
    Verification,
    Authored,
}

impl CoreEngine {
    /// Compile `app` (`app.contract`) and open a development [`CoreEngine`] on it.
    pub fn from_app(app: &Path, session: u64) -> Result<Self, String> {
        Self::compiled(&Compiled::new(app)?, session)
    }

    /// Construct a development [`CoreEngine`] from a precompiled [`Compiled`] app.
    pub fn compiled(app: &Compiled, session: u64) -> Result<Self, String> {
        Self::development(app, session, false, Mode::Preview)
    }

    /// Construct a development [`CoreEngine`] with account sources admitted and enabled.
    pub fn compiled_with_accounts(app: &Compiled, session: u64) -> Result<Self, String> {
        Self::development(app, session, true, Mode::Preview)
    }

    /// Verify a native scene without enabling authored input simulation.
    pub fn compiled_for_verification(app: &Compiled, session: u64) -> Result<Self, String> {
        Self::development(app, session, false, Mode::Verification)
    }

    /// Authored tests can exercise actions without presenting the native scene.
    pub fn compiled_for_test(app: &Compiled, session: u64, accounts: bool) -> Result<Self, String> {
        Self::development(app, session, accounts, Mode::Authored)
    }

    /// Whether its time limit ended this request.
    pub fn timed_out(&self, ticket: u64) -> bool {
        let dev = self.inspect.dev.as_ref();
        dev.is_some_and(|dev| dev.timed_out.contains(&ticket))
    }

    /// Whether this names a mutation, whose requests are sends.
    pub fn sends(&self, name: &str) -> bool {
        let mut rows = self.plan.mutations.iter();
        rows.any(|row| self.plan.str(row.name) == name)
    }

    /// The first baseline from the top of this box. A text's host is asked where layout did not.
    pub fn measured_baseline(&self, node: u32) -> Option<f32> {
        let (session, id) = self.mounted_node(node)?;
        let core = session.core();
        let line = core.layout_driver().and_then(|d| d.text_baseline(id));
        let line = line.map(|line| line as f32 / 64.);
        line.or_else(|| Some(core.layout_output(id)?.points()[4]).filter(|line| *line >= 0.))
    }

    fn development(
        app: &Compiled,
        session: u64,
        accounts: bool,
        mode: Mode,
    ) -> Result<Self, String> {
        use exact_core_plan::{native_tables::NativeTables, StyleColumn};
        let plan = &app.plan;
        let writer = app.clipboard_writer()?;
        let test = matches!(mode, Mode::Authored);
        let silent = !matches!(mode, Mode::Verification) && !plan.sequences.is_empty();
        let hostless = test && exact_core_plan::lists::uses_window(plan);
        // Each configuration has an admission of its own. The plan alone decides `hostless`.
        let (tables, index) = match mode {
            Mode::Verification => (&NativeTables::UNPAINTED, 0),
            Mode::Authored if silent => (&const { NativeTables::UNPAINTED.silent() }, 1),
            Mode::Preview if silent => (&const { NativeTables::PREVIEW.silent() }, 2),
            Mode::Authored => (&NativeTables::UNPAINTED, 1),
            Mode::Preview => (&NativeTables::PREVIEW, 2),
        };
        let links = |column, native| {
            let mut links = exact_core_link::development(plan, column, accounts)
                .with_clipboard_writer(writer)
                .with_wakelock(true)
                .with_orientationlock(!accounts);
            links.native = Some(native);
            if silent {
                const SOURCES: exact_core_plan::SourceLinks = exact_core_link::DEVELOPMENT_SOURCES
                    .with_split_reads()
                    .with_silent_host();
                links.data = Some(if accounts {
                    &const { SOURCES.with_accounts() }
                } else {
                    &SOURCES
                });
            }
            if let Some(regions) = &mut links.regions {
                regions.hostless_lists = hostless;
            }
            match test {
                true => exact_core_link::lenient(links),
                false => links,
            }
        };
        let hides = test && exact_core_plan::visibility::declared(plan);
        // `ignoring` admits what only a host shows or performs. The first two attempts leave it
        // out, so an app that needs none of it keeps the metrics of the model that admits it.
        let start = |column, native, cache: &Admissions, ignoring: bool| {
            let mut links = links(column, native);
            let mut index = index;
            if hides || ignoring {
                if !ignoring {
                    exact_core_plan::require_supported::<{ u32::MAX }>(&links.admit(plan)?)?;
                }
                links = exact_core_link::authored(links);
                index = 3 + usize::from(ignoring);
            }
            let host = HostInputs {
                viewport: DEFAULT_VIEWPORT,
                platform: Box::new(Monospace),
                column,
            };
            if accounts {
                return Self::selected(plan, session, host, links);
            }
            Self::product_with(app.plan.clone(), session, host, links, |plan, links| {
                cache[index]
                    .get_or_init(|| Admitted::new(plan, links))
                    .clone()
            })
        };
        let native = match silent {
            true => &NativeTables::SILENT_UIKIT_TEST,
            false => &NativeTables::UIKIT_TEST,
        };
        let portable = start(StyleColumn::Web, tables, &app.portable, false);
        // A failed boot after successful admission must remain visible to the verifier.
        let refused = matches!(mode, Mode::Verification) && app.preview_refused();
        let mut unlaid = Rc::default();
        let mut engine = match portable {
            Err(mut web) if test || refused => {
                let uikit = |ignoring| start(StyleColumn::Ios, native, &app.native, ignoring);
                let strict = [
                    links(StyleColumn::Web, tables),
                    links(StyleColumn::Ios, native),
                ];
                let mut engine = uikit(false);
                if !test && engine.is_err() && app.left_out().is_none() {
                    if let Some(commands) = app.refused_commands(strict[0], "web") {
                        app.left_out.get_or_init(|| commands);
                    }
                }
                if engine.is_err() && (test || app.left_out().is_some()) {
                    engine = start(StyleColumn::Web, tables, &app.portable, true);
                    if let Err(why) = engine {
                        web = why;
                        engine = uikit(true);
                    }
                    if let (true, Ok(engine)) = (test, &engine) {
                        let ios = engine.admitted.links().style_column == Some(StyleColumn::Ios);
                        let host = if ios { "ios" } else { "web" };
                        unlaid = app.unlaid(strict[usize::from(ios)], host);
                    }
                }
                engine.map_err(|ios| {
                    let [on_web, on_ios] = strict.map(|links| match test {
                        true => exact_core_link::authored(links),
                        false => links,
                    });
                    app.refusal([("web", on_web, web), ("ios", on_ios, ios)])
                })?
            }
            Err(why) if matches!(mode, Mode::Preview) => {
                return Err(app.session_refusal(links(StyleColumn::Web, tables), why))
            }
            result => result?,
        };
        if !matches!(mode, Mode::Preview)
            && engine.admitted.used().contains_key("resource.exactPage")
        {
            engine.set_window_name("main".into());
        }
        let mut dev = app.dev.clone();
        dev.authored = test;
        if silent || test && !plan.sounds.is_empty() {
            let manifest = app.map.compiled_app_root().join("app.json");
            let manifest = exact_core_link::app_manifest(&manifest)?;
            let midi = silent && test && app.map.declares_device("midi");
            dev.transport = Some(Box::new(transport::Recorder::new(&manifest, midi)));
        }
        dev.unlaid = unlaid;
        if test {
            if views::packages(plan).next().is_some() {
                let views = views::load(&app.map, plan)?;
                if !views.is_empty() {
                    dev.views = Some(Rc::new(views));
                }
            }
            if engine.admitted.used().contains_key("prop.autofocus") {
                dev.autofocus = Some(Box::default());
            }
            if !plan.mutations.is_empty() {
                let launch = engine.admitted.development.get_or_insert_default();
                launch.watch_sends = true;
            }
            dev.scroll_requests = authored_scroll::bound(plan).then(BTreeMap::new);
            #[cfg(exact_native)]
            {
                engine.select_declared_back_guards();
                // The authored menu driver owns popovers, even without a UIKit presenter.
                engine.view.sites.dialogs = false;
            }
            let measured = [EventKind::Resize, EventKind::Truncationchange];
            if plan.handlers.iter().any(|h| measured.contains(&h.event)) {
                dev.sizes = Some(Box::default());
            }
            #[cfg(exact_motion_results)]
            if exact_core_plan::uses_motion_results(plan) {
                let browser = app.map.tested().is_none_or(|host| host == "web");
                dev.motions = Some(Box::new(motions::Motions::new(browser)));
            }
        }
        engine.inspect.dev = Some(Box::new(dev));
        Ok(engine)
    }
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    pub(super) fn install_dev_table(&mut self, bytes: &[u8], plan: &[u8]) -> Result<(), String> {
        let table = SourceMap::read_development_table(bytes, plan)?;
        let dev = DevState::new(
            Arc::new(Locations {
                table,
                uses: None,
                presentations: None,
            }),
            self.current_viewport(),
        );
        self.inspect.dev = Some(Box::new(dev));
        Ok(())
    }

    pub(super) fn current_viewport(&self) -> Viewport {
        if let Some(dev) = &self.inspect.dev {
            return dev.viewport;
        }
        Viewport {
            width: self.window.viewport.width as f32 / 64.,
            height: self.window.viewport.height as f32 / 64.,
            font: DEFAULT_VIEWPORT.font,
        }
    }

    pub(super) fn forget_dev_details(&mut self, before: u64) {
        if let Some(dev) = &mut self.inspect.dev {
            dev.details.retain(|&index, _| index >= before);
        }
    }

    pub(super) fn dev_sources(&self) -> Vec<String> {
        let Some(dev) = &self.inspect.dev else {
            return Vec::new();
        };
        dev.files
            .iter()
            .map(|path| dev.display_file(path))
            .collect()
    }

    pub(super) fn dev_site(&mut self, node: Node) -> Option<Site> {
        let (session, id) = self.mounted_node(node)?;
        let (_, site) = self.view.sites.site(session.core(), id)?;
        let declaration = site.declaration;
        if declaration == exact_core_plan::lists::VIEW {
            return None;
        }
        let header = self.inspect_header(id);
        let use_id = session.component_use_chain(id).last().copied();
        #[cfg(debug_assertions)]
        if !self.plan().component_uses.is_empty() {
            if let Some(dev) = self.inspect.dev.as_ref() {
                dev.visits.set(dev.visits.get() + 1);
            }
        }
        let tokens = self
            .style_snapshot()
            .map(|snap| snap.node_tokens(node))
            .unwrap_or_default();
        let dev = self.inspect.dev.as_mut()?;
        let source = dev.source(0, u64::from(declaration))?;
        let instance = use_id.and_then(|u| {
            let (path, range) = dev.locations.uses.as_ref()?.get(ComponentUsesId(u))?;
            Some(exact_engine_api::ComponentUseSource {
                use_id: u,
                file: path.to_str().map(str::to_owned),
                source: intern_location(path, range, &mut dev.files),
            })
        });
        let contract_revision = dev
            .locations
            .table
            .contract_revision()
            .filter(|_| {
                instance.is_some()
                    || dev
                        .locations
                        .presentations
                        .as_ref()
                        .is_none_or(|ids| ids.contains(&declaration))
            })
            .map(str::to_owned);
        Some(Site {
            header,
            presenter: None,
            declaration: Some(declaration),
            source,
            tokens,
            contract_revision,
            instance,
        })
    }

    /// Read the editor after the focus or paste handler. The text a test can
    /// inspect is masked for a password, so it cannot supply the prefix.
    fn append_to_field(&self, id: SlotId, data: &str) -> Result<String, Verdict> {
        let row = self
            .session
            .as_ref()
            .unwrap()
            .reader()
            .get(id)
            .ok_or(Verdict::Dropped)?;
        let mut text = row
            .properties
            .owned(StringProperty::Value)
            .map_err(|_| Verdict::CommitRefused)?
            .unwrap_or_default();
        text.push_str(data);
        Ok(text)
    }

    pub(super) fn authored_append(&self, node: u32, data: &str) -> Result<String, Verdict> {
        let (session, id) = self.mounted_node(node).ok_or(Verdict::Dropped)?;
        if matches!(
            self.view.sites.site(session.core(), id),
            Some((Kind::Field, _))
        ) {
            return self.append_to_field(id, data);
        }
        let mut text = self.texts(node)?.concat();
        text.push_str(data);
        Ok(text)
    }

    pub(super) fn authored_text(
        &mut self,
        id: exact_core::SlotId,
        kind: EventKind,
        props: &exact_core::scene_delta::Properties,
        data: &str,
        paste: bool,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        use exact_core_plan::vocab::PropId;
        use exact_plan::Value;
        if props.flag(PropId::Editable as u16) == Some(false) || self.focusable_mount(id).is_none()
        {
            return Verdict::Dropped;
        }
        let pasted = paste
            && self
                .session
                .as_ref()
                .unwrap()
                .handler(id, EventKind::Paste)
                .is_some();
        if pasted {
            let mut fields = vec![Value::str(data), Value::list(vec![])];
            if exact_core_plan::paste_items_required(&self.plan) {
                fields.push(Value::list(vec![]));
            }
            if exact_core_plan::paste_html_required(&self.plan) {
                fields.push(Value::NONE);
            }
            let event = Value::record(fields);
            let verdict = self.deliver_action(id, EventKind::Paste, Some(event), writes);
            if verdict != Verdict::Accepted {
                return verdict;
            }
            // The clipboard handler can remove or lock the editor before the default edit.
            if self.edit_kind(id).is_none()
                || self.focusable_mount(id).is_none()
                || self.locked_field(id)
            {
                return Verdict::Accepted;
            }
        }
        let (text, input_type) = if paste {
            let text = match self.append_to_field(id, data) {
                Ok(text) => text,
                Err(verdict) => return verdict,
            };
            (std::borrow::Cow::Owned(text), "insertFromPaste")
        } else {
            (std::borrow::Cow::Borrowed(data), "insertText")
        };
        let caret = text.encode_utf16().count();
        let value = Value::str(&text);
        use exact_core_plan::input_record;
        let record = input_record(
            &value,
            false,
            [caret; 2],
            "none",
            input_type,
            Some(data),
            false,
        );
        let refused = self.log.refused.len();
        let verdict = self.deliver_action_args(id, kind, &[value, record], writes);
        if pasted && verdict != Verdict::Accepted {
            // Keep the accepted clipboard turn replayable if the following edit refuses.
            self.log.refused.truncate(refused);
            return Verdict::Accepted;
        }
        verdict
    }

    /// Prefer the direct handler. Resolve the same fallback for dispatch and its record.
    pub(super) fn authored_kind(&self, id: exact_core::SlotId, kind: EventKind) -> EventKind {
        use EventKind::{Focus, Input, Navigate, Press};
        let session = self.session.as_ref().expect("mounted target");
        let listens = |event| session.handler(id, event).is_some();
        if listens(kind) {
            return kind;
        }
        let authored = self.authored_test();
        let root = self.view.sites.roots.first() == Some(&id);
        let control = self.view.sites.site(session.core(), id).map(|(k, _)| k);
        match (kind, control) {
            (Input, _) if authored && root && listens(Navigate) => Navigate,
            (Press, Some(Kind::Field)) if authored => Focus,
            (Press, Some(Kind::Checkbox | Kind::Switch | Kind::Radio)) if self.hostless_input() => {
                self.edit_kind(id).unwrap_or(kind)
            }
            _ => kind,
        }
    }

    pub(super) fn dev_aim_input(&self, event: &Event) -> Option<(Detail, Vec<(String, String)>)> {
        self.inspect.dev.as_ref()?;
        let session = self.session.as_ref()?;
        let root_action = |action: Option<exact_plan::ActionsId>| {
            let detail = Detail {
                handler: action.map(|a| self.plan.str(self.plan.action(a).name).to_string()),
                ..Detail::default()
            };
            Some((detail, self.snapshot_slots(session)))
        };
        let (node, kind) = match event {
            Event::Module { event, .. } => return root_action(self.module_handler(event)),
            Event::Tool { name, .. } => {
                return root_action(self.tool(name).map(|tool| tool.action))
            }
            #[cfg(exact_native)]
            Event::Native { target, kind, .. } => (target.node, crate::input::native_kind(*kind)?),
            Event::KeyboardHeight { points }
                if self
                    .window
                    .env
                    .as_ref()
                    .map_or(0., |e| e.announced_keyboard)
                    != points.unwrap_or(0.) =>
            {
                let root = *self.view.sites.roots.first()?;
                (
                    session.reader().get(root)?.number,
                    EventKind::Keyboardgeometrychange,
                )
            }
            Event::Field { node, action } => (*node, crate::input::field_kind(action)),
            Event::Key { node, .. } => (*node, EventKind::Key),
            Event::Enter { node } => (*node, EventKind::Submit),
            Event::ContextMenu { node, .. } => (*node, EventKind::Contextmenu),
            Event::Press { node } | Event::MousePress { node, .. } => (*node, EventKind::Press),
            Event::Pick { node, wire: None } => (*node, EventKind::Cancel),
            Event::Pick {
                node,
                wire: Some(wire),
            } if wire.is_empty() => (*node, EventKind::Error),
            Event::Text { node, .. }
            | Event::Append { node, .. }
            | Event::Paste { node, .. }
            | Event::Pick { node, .. } => (*node, EventKind::Input),
            #[cfg(exact_native)]
            Event::Submit { target } => (target.node, EventKind::Submit),
            Event::Reveal { node, .. } | Event::Pan { node, .. } => (*node, EventKind::Scroll),
            Event::Drag { node, .. } => (*node, EventKind::Pan),
            Event::Drop { onto, .. } => (*onto, EventKind::Reorderdrop),
            Event::Touch(touch) => (touch.node, touch::pointer_kind(touch.phase)),
            Event::View(sent) => (sent.node, EventKind::Message),
            Event::Scroll { node, .. } => (*node, EventKind::Reachend),
            _ => (0, EventKind::Press),
        };
        let old = self.snapshot_slots(session);
        let reader = session.reader();
        let Some(id) = reader.resolve(node) else {
            return Some((Detail::default(), old));
        };
        let target = reader
            .get(id)
            .and_then(|row| row.properties.owned(StringProperty::TestId).ok().flatten());
        let kind = match event {
            Event::Text { .. } | Event::Append { .. } => {
                self.authored_kind(id, self.edit_kind(id).unwrap_or(kind))
            }
            Event::Paste { .. } if session.handler(id, EventKind::Paste).is_some() => {
                EventKind::Paste
            }
            Event::Paste { .. } | Event::Pick { .. } if kind == EventKind::Input => {
                self.edit_kind(id).unwrap_or(kind)
            }
            Event::Press { .. } | Event::MousePress { .. } => self.authored_kind(id, kind),
            _ => kind,
        };
        let sent = match event {
            Event::Press { .. } | Event::Touch(_) => {
                self.view_binding(id, kind).map(|b| b.event.as_str())
            }
            Event::View(sent) => Some(sent.event.as_str()),
            _ => None,
        };
        let heard = match event {
            Event::ContextMenu { at, .. } => self.menu_owners(self.menu_hit(id, *at)).0,
            _ => Some(id),
        };
        let handler = match sent {
            Some(event) => self.view_handler(id, event),
            None => heard.and_then(|id| session.handler(id, kind)),
        }
        .map(|action| self.plan.str(self.plan.action(action).name).to_string());
        Some((
            Detail {
                target,
                handler,
                ..Detail::default()
            },
            old,
        ))
    }

    pub(super) fn dev_snapshot_slots(&self) -> Option<Vec<(String, String)>> {
        self.inspect.dev.as_ref()?;
        Some(self.snapshot_slots(self.session.as_ref()?))
    }

    fn snapshot_slots(&self, session: &Session<DATA, SELECT>) -> Vec<(String, String)> {
        (0..self.plan.slots.len())
            .filter_map(|i| {
                let slot = SlotsId(i as u32);
                let mut write = journal::write(&self.plan, slot, session.slot(slot)?);
                if let Some(passwords) = &self.log.passwords {
                    passwords.hide_previous(&mut write);
                }
                Some((write.slot, write.value))
            })
            .collect()
    }

    pub(super) fn record_dev_detail(&mut self) {
        let turn = self.log.turns.last().expect("recorded turn");
        let refusal = self.log.reason(turn.index).map(|reason| match reason {
            refusal::Reason::Named(key) => (*key).to_string(),
            refusal::Reason::Message(msg) => msg.clone(),
            refusal::Reason::Action(action) => match self.refused_at(&action.error) {
                Some(at) => format!("{} ({at})", action.message(&self.plan)),
                None => action.message(&self.plan),
            },
        });
        if let Some(dev) = &mut self.inspect.dev {
            let detail = Detail {
                old: vec![None; turn.writes.len()],
                writers: core::mem::take(&mut dev.writers),
                refusal,
                ..Detail::default()
            };
            dev.details.insert(turn.index, detail);
        }
    }

    /// Where the derive or region that could not be evaluated is written.
    fn refused_at(&self, error: &ActionError) -> Option<Place> {
        let ActionError::Trap(Trap::Reader { site, .. }) = error else {
            return None;
        };
        match *site {
            ReadSite::Derive(id) => self.declared(
                Declaration::Derive,
                self.plan.str(self.plan.derive(id).name),
            ),
            ReadSite::Region(id) => self.located(2, id as u64),
            _ => None,
        }
    }

    pub(super) fn describe_last_turn(
        &mut self,
        input: Detail,
        old_slots: Vec<(String, String)>,
        secure: bool,
    ) {
        let (Some(turn), Some(dev)) = (self.log.turns.last(), &mut self.inspect.dev) else {
            return;
        };
        let Some(detail) = dev.details.get_mut(&turn.index) else {
            return;
        };
        detail.target = input.target;
        detail.handler = input.handler.filter(|_| turn.verdict != Verdict::Dropped);
        detail.change_handler = input.change_handler;
        detail.skipped_action = input.skipped_action;
        detail.secure_input = secure;
        detail.focus_changed = input.focus_changed;
        for (old, write) in detail.old.iter_mut().zip(&turn.writes) {
            if let Some((_, value)) = old_slots.iter().find(|(slot, _)| *slot == write.slot) {
                let mut value = value.clone();
                if let Some(passwords) = &self.log.passwords {
                    passwords.hide(&mut value);
                }
                *old = Some(value);
            }
        }
        if secure && detail.refusal.is_some() {
            detail.refusal = Some("secure input was refused".into());
        }
    }

    /// Committed sends in the current launch, including those still queued.
    pub fn sent(&self, source: exact_plan::StrId) -> (u64, &[exact_plan::Value]) {
        self.session
            .as_ref()
            .and_then(|s| s.sent(source))
            .unwrap_or_default()
    }

    /// Borrow the open engine's running plan and app directory for development reads.
    pub fn read_development<T>(
        &self,
        read: impl FnOnce(&Plan, &Path) -> Result<T, String>,
    ) -> Result<T, String> {
        if self.session.is_none() {
            return Err("open a URL before reading development facts".into());
        }
        let app = self
            .inspect
            .dev
            .as_ref()
            .map_or(Path::new("."), |d| d.directory.as_path());
        read(self.plan(), app)
    }

    /// Read-only scene table projection of the live session, without mutating publication flight.
    pub fn walk(&self) -> Result<Option<exact_scene::Tables>, String> {
        let Some(session) = &self.session else {
            return Ok(None);
        };
        let mut tables = Self::walked(session, &self.view, self.inspect.dev.as_deref())?;
        // Only inspection hides the value. The host needs the text for editing.
        if self.admitted.used().contains_key("prop.type") {
            for item in &tables.items {
                if item.node.kind != Kind::Field as u32 {
                    continue;
                }
                let node = item.node.node;
                if let Some((_, text)) = tables.sides.texts.get_mut(&u64::from(node)) {
                    if !text.is_empty() && self.secure_node(node) {
                        input::MASKED.clone_into(text);
                    }
                }
            }
        }
        Ok(Some(tables))
    }

    /// [`Self::walk`] for a caller that holds the session apart from the engine.
    pub(super) fn walked(
        session: &Session<DATA, SELECT>,
        view: &PublicationState<SELECT>,
        dev: Option<&DevState>,
    ) -> Result<exact_scene::Tables, String> {
        if let Some(error) = dev.and_then(|d| d.list_error.as_ref()) {
            return Err(error.clone());
        }
        let (projection, _) = view.project::<EDITS>(&session.style_reader())?;
        #[cfg(debug_assertions)]
        if let Some(dev) = dev {
            dev.visits
                .set(dev.visits.get() + projection.tables.items.len());
        }
        #[cfg(not(exact_native))]
        view.scene.mark_input_stamp();
        Ok(projection.tables)
    }

    fn read_scene(&self) -> Result<(&Session<DATA, SELECT>, exact_scene::Snapshot), String> {
        let session = self
            .session
            .as_ref()
            .ok_or("open the app before reading the screen")?;
        let mut tables = self.walk()?.expect("open session");
        self.hide_names(session, &mut tables);
        let scene = exact_scene::Snapshot::for_reading(tables, self.selected_tab_orders())?;
        Ok((session, scene))
    }

    /// The active screen's text, in the scene's reading order, for development sessions.
    pub fn screen(&self) -> Result<Vec<String>, String> {
        let (_, scene) = self.read_scene()?;
        Ok(scene
            .reading_order()
            .into_iter()
            .filter_map(|node| scene.row::<exact_scene::Text>(node))
            .map(|(_, text)| text.clone())
            .collect())
    }

    /// The committed value of each named root state, in the persisted text form.
    pub fn state(&self, paths: &[String]) -> Result<Vec<String>, String> {
        let session = self
            .session
            .as_ref()
            .ok_or("open the app before reading its state")?;
        paths
            .iter()
            .map(|path| {
                let value = session.slot_by_name(path).ok_or_else(|| {
                    format!("state `{path}` is not declared by the running app; reopen it")
                })?;
                let mut text = String::new();
                persist::encode(value, &mut text);
                Ok(text)
            })
            .collect()
    }

    /// The persisted state schema JSON for the running plan.
    #[cfg(feature = "state-schema")]
    pub fn state_schema(&self) -> Result<String, String> {
        self.read_development(|plan, _| persist::state_schema(plan))
    }

    /// The detail of turn `turn`; none without the development source map.
    pub fn detail(&self, turn: u64) -> Option<&Detail> {
        self.inspect.dev.as_ref()?.details.get(&turn)
    }

    /// Where the slot, derive, resource or action `name` was declared.
    pub fn declared(&self, kind: Declaration, name: &str) -> Option<Place> {
        self.inspect
            .dev
            .as_ref()?
            .declarations
            .get(&(kind, name.to_string()))
            .cloned()
    }

    /// A source range's start, as a place, read from the file it names.
    pub fn source_place(&self, source: Source) -> Option<Place> {
        let dev = self.inspect.dev.as_ref()?;
        let file = dev.files.get(source.file as usize)?;
        let text = std::fs::read_to_string(dev.directory.join(file)).ok()?;
        let before = text.get(..source.start as usize)?;
        let line = before.matches('\n').count() as u32 + 1;
        let col = (before.len() - before.rfind('\n').map_or(0, |i| i + 1)) as u32 + 1;
        let file = dev.display_file(file);
        Some(Place { file, line, col })
    }

    /// The place of plan node `id` (kind 0) or plan region `id` (kind 2).
    pub fn located(&self, kind: u8, id: u64) -> Option<Place> {
        let site = self.inspect.dev.as_ref()?.locations.table.get(kind, id)?;
        let [line, col, ..] = site.position;
        Some(Place {
            file: site.path.clone(),
            line,
            col,
        })
    }

    /// The public extents of a shared use's enclosing callers when unique.
    pub fn enclosing_callers(&self, id: u32) -> Option<impl Iterator<Item = (&Path, [u32; 2])>> {
        let (_, uses) = self.development_locations()?;
        uses?.enclosing(ComponentUsesId(id))
    }

    /// Node and call locations from the mounted development publication.
    pub fn development_locations(
        &self,
    ) -> Option<(&DevelopmentTable, Option<&ComponentLocations>)> {
        let dev = self.inspect.dev.as_ref()?;
        Some((&dev.locations.table, dev.locations.uses.as_ref()))
    }

    /// Check a local Contract source reading before using it with this publication.
    pub fn check_contract_revision(&self, revision: &str, file: &str) -> Result<(), String> {
        let current = self
            .development_locations()
            .and_then(|(table, _)| table.contract_revision());
        if current == Some(revision) {
            return Ok(());
        }
        Err(format!(
            "{file}: the source differs from the mounted publication; reopen the app"
        ))
    }

    /// Read and reset the work counted by development scene and site reads.
    #[cfg(debug_assertions)]
    pub fn take_development_visits(&self) -> usize {
        self.inspect
            .dev
            .as_ref()
            .map_or(0, |dev| dev.visits.replace(0))
    }

    /// Whether the current request is extending the committed page chain.
    pub fn pending_more(&self, name: &str) -> bool {
        self.session
            .as_ref()
            .and_then(|session| session.resource_tail(name))
            .is_some_and(|[_, _, pending, _, _]| pending == exact_plan::Value::Bool(true))
    }

    /// Observe whether a visible node reads the active resource or mutation failure.
    /// For a paginated resource, the read must match the failed head or tail.
    pub fn failure_read(
        &self,
        visible: &[u32],
        resource: Option<usize>,
        mutation: Option<usize>,
    ) -> Result<bool, String> {
        let Some(session) = self.session.as_ref() else {
            return Ok(false);
        };
        session.failure_read_target(&self.shown_slots(visible), resource, mutation)
    }

    /// Whether a visible node would show something else with `before` in those root states.
    pub fn shows_change_from(
        &self,
        visible: &[u32],
        before: &[(exact_plan::SlotsId, exact_plan::Value)],
    ) -> Result<bool, String> {
        let Some(session) = self.session.as_ref() else {
            return Ok(false);
        };
        session.shows_change_from(&self.shown_slots(visible), before)
    }

    /// Whether the last send of `mutation` failed.
    pub fn mutation_failed(&self, mutation: usize) -> bool {
        (self.session.as_ref()).is_some_and(|session| session.mutation_failed(mutation))
    }

    /// A root state's value.
    pub fn root_state(&self, id: exact_plan::SlotsId) -> Option<exact_plan::Value> {
        self.session.as_ref()?.slot(id).cloned()
    }

    fn shown_slots(&self, visible: &[u32]) -> Vec<exact_core::SlotId> {
        let Some(session) = self.session.as_ref() else {
            return Vec::new();
        };
        let reader = session.reader();
        let mut slots: Vec<_> = visible
            .iter()
            .filter_map(|&node| self.view.numbers.resolve(&reader, node))
            .collect();
        if slots.len() < visible.len() {
            let mut numbers = self.view.numbers.clone();
            let _ = self.view.sites.project::<EDITS>(
                &session.style_reader(),
                &self.view.entries,
                &mut numbers,
            );
            slots = visible
                .iter()
                .filter_map(|&node| numbers.resolve(&reader, node))
                .collect();
        }
        slots
    }

    /// Test-only helper for W1 seeded stamp-relation mutation: clears the acknowledged stamp.
    #[doc(hidden)]
    pub fn forget_input_stamp_for_test(&mut self) {
        #[cfg(not(exact_native))]
        self.view.scene.forget_input_stamp();
    }
}

#[cfg(test)]
mod tests;
