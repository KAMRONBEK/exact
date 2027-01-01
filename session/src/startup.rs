//! Select the app's carrier when a session needs a new engine.
use super::*;
use contract::PortCompiled;
use exact_core_engine::{Compiled, SourceSites};
use origin::PreparedCollection;
use std::borrow::Cow;
use std::cell::Cell;

/// The session for the app directory `app`, keeping its state under `dir`, as
/// `exact-session` starts it, or the one already there. Its engine issues app calls only
/// when the app's plan has an app source, and only then is `carrying` asked for the carrier
/// that answers them (LLP 1172.005 E20), before the session answers: building it is long.
pub fn start_app(
    dir: &Path,
    app: &Path,
    hosts: Hosts,
    carrying: Carrying,
) -> Result<Started, String> {
    start_app_verifying(dir, app, hosts, carrying, None)
}

/// [`start_app`] with a data directory, absolute, for an app whose plan has an origin
/// collection: the partition's writer keeps its rows there while the session runs. With
/// none, they are kept in `<app>/.exact/data`, as [`start_app`] keeps them; an app with no
/// origin collection reads neither and creates nothing there.
pub fn start_app_with_data(
    dir: &Path,
    app: &Path,
    hosts: Hosts,
    carrying: Carrying,
    data: Option<PathBuf>,
) -> Result<Started, String> {
    let options = (hosts, None, None, data, CompileMode::Development);
    start_chosen(dir, app, options, carrying, app_calls)
}

/// [`start_app`], serving `verify` with `verifier`.
pub fn start_app_verifying(
    dir: &Path,
    app: &Path,
    hosts: Hosts,
    carrying: impl Into<AppCarriers>,
    verifier: Option<Verifier>,
) -> Result<Started, String> {
    start_app_for(dir, app, hosts, carrying, verifier, None)
}

/// [`start_app_verifying`], running as `platform` when it names one.
pub fn start_app_for(
    dir: &Path,
    app: &Path,
    hosts: Hosts,
    carrying: impl Into<AppCarriers>,
    verifier: Option<Verifier>,
    platform: Option<&'static str>,
) -> Result<Started, String> {
    let mode = CompileMode::development(platform);
    begin_prepared(Some(app), dir, hosts, move |app| {
        let app = app.expect("app session");
        let mut carriers = carrying.into();
        carriers.select(app)?;
        let plan = prepare(app, None, mode, &carriers, None)?;
        Ok(move |mut begun: Begun, ready| {
            begun.verifier = verifier;
            begun.compile_mode = mode;
            let local = development(&begun, carriers, plan);
            begun.started(ready, local);
        })
    })
}

/// The host that runs the app in its own engine. The preview refuses styles that only such a
/// host draws, so its session starts without the preview.
pub(super) fn own_engine(host: Option<&str>) -> Option<&str> {
    let host =
        host.filter(|host| crate::is_web(host) || crate::is_ios(host) || *host == "macos")?;
    host.split('#').next()
}

/// Web, iOS and verification supply their own engines. Start the portable preview
/// only when an operation needs it, using the sources at that point.
pub fn start_deferred(
    dir: &Path,
    app: &Path,
    hosts: Hosts,
    builder: cli::AppBuilder,
    verifier: Verifier,
) -> Result<Started, String> {
    begin(Some(app), dir, hosts, move |mut begun, ready| {
        if let Err(why) = begun.prepare_dir() {
            return drop(ready.send(Err(why)));
        }
        begun.verifier = Some(verifier);
        let _ = ready.send(Ok(()));
        serve(begun, None, Some(&move |s| demand(s, builder)));
    })
}

/// Refuses an app that does not compile, as [`start_app`] does before it starts a session.
pub fn compiles(app: &Path) -> Result<(), String> {
    let compiled = suite_source(app, CompileMode::Development);
    compiled.map(drop).map_err(|error| error.to_string())
}

fn demand(begun: &Begun, builder: cli::AppBuilder) -> Result<Live, String> {
    let carriers = AppCarriers::with_builder(built_carrier(), builder);
    let app = begun.app.as_deref().expect("app session");
    let plan = prepare(app, None, begun.compile_mode, &carriers, None)?;
    development(begun, carriers, plan)
}

fn development(begun: &Begun, carriers: AppCarriers, plan: AppPlan) -> Result<Live, String> {
    let build = SuiteBuild {
        bundle: carriers.build,
        ..Default::default()
    };
    process(begun, None, carriers, plan, build, app_calls)
}

pub(super) enum AppPlan {
    Ordinary(exact_plan::Plan, contract::SourceMap),
    Collection(PreparedCollection),
}

type Mapped = (exact_plan::Plan, contract::SourceMap);

/// Only a missing collection port selects the collection compiler.
fn ordinary(app: &Path, mode: CompileMode) -> Result<Option<Mapped>, contract::CompileError> {
    match mode.compile(&test_driver::entry(app)) {
        Err(error) if error.id == "lower-collection-port" => Ok(None),
        other => other.map(Some),
    }
}

pub(super) fn suite_source(
    app: &Path,
    mode: CompileMode,
) -> Result<PortCompiled, contract::CompileError> {
    match ordinary(app, mode)? {
        Some((plan, map)) => Ok(PortCompiled::Ordinary(plan, map)),
        None => mode.compile_ported(&test_driver::entry(app)),
    }
}

fn prepare(
    app: &Path,
    data: Option<PathBuf>,
    mode: CompileMode,
    carriers: &AppCarriers,
    suite: Option<&SuitePlan>,
) -> Result<AppPlan, String> {
    let collection = |compiled| {
        let prepare = carriers
            .prepare_collection
            .ok_or(carried::COLLECTION_LINK)?;
        prepare(app, data, mode, compiled).map(AppPlan::Collection)
    };
    let compiled = match suite.map(|s| &s.source) {
        Some(Source::Shared(plan, map)) => Some((plan.as_ref().clone(), map.clone())),
        Some(Source::Single(plan)) => Some(plan.take().ok_or("the test plan was already used")?),
        Some(Source::Collection(app)) => return collection(Some(Arc::clone(app))),
        None => ordinary(app, mode).map_err(|error| error.to_string())?,
    };
    match compiled {
        Some((plan, map)) => Ok(AppPlan::Ordinary(plan, map)),
        None => collection(None),
    }
}

pub(super) fn app_calls(plain: &CoreEngine, _: &Path) -> bool {
    !plain.own_app_sources().is_empty()
}

/// [`start_app`], building the calling engine where [`calls`] says.
pub(super) fn start_chosen(
    dir: &Path,
    app: &Path,
    (hosts, suite, case, data, mode): Chosen<'_>,
    carrying: Carrying,
    calls: fn(&CoreEngine, &Path) -> bool,
) -> Result<Started, String> {
    begin_session(Some(app), dir, hosts, case.is_some(), move |app| {
        let carriers = carrying.into();
        let plan = prepare(app.expect("app session"), data, mode, &carriers, suite)?;
        let case = case
            .map(|(case, lines)| case.prepare(&plan, lines, mode.platform()))
            .transpose()?;
        let build = suite.map(|s| s.build.clone()).unwrap_or_default();
        Ok(move |mut begun: Begun, ready| {
            begun.test_faults = case.as_ref().map(|test| test.faults.clone());
            begun.test_window = case.as_ref().and_then(|test| test.settings.clone());
            begun.compile_mode = mode;
            let launch = case
                .as_ref()
                .filter(|_| matches!(plan, AppPlan::Collection(_)))
                .and_then(|test| {
                    use exact_origin_state::time::{Launch, Place};
                    let mut place = Place::default();
                    if let Some(locale) = &test.locale {
                        place.locale.clone_from(locale);
                    }
                    let time = test.clock.as_ref().map(|(time, zone)| {
                        place.time_zone.clone_from(zone);
                        *time
                    });
                    (time.is_some() || test.locale.is_some()).then_some(Launch {
                        time,
                        place: Some(place),
                        ..Launch::NONE
                    })
                });
            let run = || {
                let live = process(&begun, case, carriers, plan, build, calls);
                begun.started(ready, live);
            };
            if let Some(launch) = launch {
                exact_origin_state::time::launching_with(launch, run)
            } else {
                run()
            }
        })
    })
}

fn process(
    begun: &Begun,
    case: Option<test_driver::Case>,
    carriers: AppCarriers,
    plan: AppPlan,
    build: SuiteBuild,
    calls: fn(&CoreEngine, &Path) -> bool,
) -> Result<Live, String> {
    let app = begun.app.clone().expect("app session");
    let mode = begun.compile_mode;
    let (plan, map) = match plan {
        AppPlan::Ordinary(plan, map) => (plan, map),
        AppPlan::Collection(mut prepared) => {
            prepared.offline_images = build.offline_images;
            let start = carriers.origin.ok_or(carried::COLLECTION_LINK)?;
            return start(begun, &app, prepared, carriers, build);
        }
    };
    if !mode.is_authored() {
        map.admit_hostless_calls()?;
    }
    let read = || SourceSites::read(&plan, &map);
    let sites =
        (build.sites.as_ref()).map_or_else(read, |shared| shared.get_or_init(read).clone())?;
    let compiled = Compiled::with_sites(plan, sites, app.clone());
    let session = identity(&app);
    let mut engine = match build.host {
        Some(build) => build(&compiled.plan().encode(), session),
        None => mode.start(&compiled, session),
    }
    .map_err(|why| build.refusals(why, &app, compiled.plan(), &map, mode))?;
    if build.offline_images {
        engine.test_offline_images();
    }
    if let Some(locale) = case.as_ref().and_then(|test| test.locale.as_ref()) {
        engine.update_host_facts(|facts| {
            facts.locale.clone_from(locale);
            facts.resolved_locale.clone_from(locale);
        });
    }
    if let Some((time, zone)) = case.as_ref().and_then(|test| test.clock.as_ref()) {
        engine.update_host_facts(|facts| {
            facts.epoch_at_zero = time.epoch_at_zero;
            facts.utc_offset = time.utc_offset;
            facts.time_zone.clone_from(zone);
        });
    }
    if engine.plan().has_kept_mutations() {
        let app = exact_core_engine::app::ExactApp::new(engine.plan().clone());
        let store: Box<dyn exact_kept_store::Records> = case.as_ref().map_or_else(
            || Box::new(exact_kept_store::Memory::default()) as Box<dyn exact_kept_store::Records>,
            |test| Box::new(test.kept.clone()),
        );
        app.set_kept_store(store);
        let tell = begun.tell.clone();
        engine.attach_app(app, true, move || {
            let _ = tell.send(crate::Msg::Collected);
        });
        let epoch = case
            .as_ref()
            .and_then(|test| test.clock.as_ref())
            .map_or(0, |(time, _)| time.epoch_at_zero as i64);
        engine.set_kept_epoch(epoch);
    }
    if let Some(store) = case.and_then(|test| test.settings) {
        engine.set_root_settings(store);
    }
    begun.prepare_dir()?;
    let carried = if !calls(&engine, &app) {
        None
    } else if let Some(module) = carriers.module {
        let carrier = module(&app, compiled.plan())?;
        carried::arm_session(&carrier, begun.tell.clone());
        Some(carrier)
    } else {
        let tell = begun.tell.clone();
        let faults = begun.test_faults.as_ref();
        let inline = build.carrier(
            &app,
            compiled.plan(),
            &map,
            faults,
            mode,
            tell.clone(),
            &carriers.process,
        )?;
        Some(inline.unwrap_or_else(|| carry(&app, (carriers.process)(&app), tell, faults, mode)))
    };
    Ok(begun.live(engine, Box::new(move || mode.engine(&app)), carried))
}

pub type HostEngine = fn(&[u8], u64) -> Result<CoreEngine, String>;

/// Tests share their compilation. Each launch validates and opens its own store.
pub struct SuitePlan<'a> {
    source: Source<'a>,
    pub(super) build: SuiteBuild,
}

enum Source<'a> {
    Single(Cell<Option<Mapped>>),
    Shared(Cow<'a, exact_plan::Plan>, contract::SourceMap),
    Collection(Arc<contract::CompiledCollection>),
}

impl<'a> SuitePlan<'a> {
    /// Create a new package provider for each authored session and counterexample replay.
    /// `direct` answers the package calls that Contract makes itself in a replay.
    /// Run sessions from this plan one at a time so the verifier reads the current model.
    pub fn with_native_sessions(
        mut self,
        open: impl Fn() -> test_driver::NativeAnswers + Send + Sync + 'static,
        direct: test_driver::DirectAnswers,
    ) -> Self {
        self.build.native = Some(Arc::new(open));
        self.build.direct = Some(direct);
        self
    }

    pub fn with_offline_images(mut self, offline: bool) -> Self {
        self.build.offline_images = offline;
        self
    }

    /// Bind authored sessions and the walk to the same compilation.
    pub fn verification(
        plan: &'a exact_plan::Plan,
        map: contract::SourceMap,
        build: Option<crate::cli::AppBuilder>,
        host: Option<HostEngine>,
    ) -> Self {
        Self {
            source: Source::Shared(Cow::Borrowed(plan), map),
            build: SuiteBuild {
                host,
                native: None,
                direct: None,
                offline_images: false,
                bundle: build,
                cache: Some(Default::default()),
                sites: Some(Default::default()),
            },
        }
    }

    pub fn has_streams(&self) -> Result<bool, String> {
        let Source::Shared(plan, map) = &self.source else {
            return Err("missing suite plan".into());
        };
        let streams = map.event_streams()?;
        for (name, spec) in streams {
            spec.resolve(plan, name)?;
        }
        Ok(!streams.is_empty() || crate::state::streams::local_streams(plan).next().is_some())
    }

    pub fn module_worker(&self, app: &Path) -> Result<Option<carried::ModuleWorker>, String> {
        self.worker(app, None)
    }

    /// As [`Self::module_worker`], with `native` answering the package calls from app.ts. The
    /// caller owns the provider's state: it resets the state on replay and includes it in the
    /// walk's state key. A provider makes no claim about protocol coverage.
    pub fn module_worker_with_native(
        &self,
        app: &Path,
        native: test_driver::NativeAnswers,
    ) -> Result<Option<carried::ModuleWorker>, String> {
        self.worker(app, Some(native))
    }

    fn worker(
        &self,
        app: &Path,
        native: Option<test_driver::NativeAnswers>,
    ) -> Result<Option<carried::ModuleWorker>, String> {
        let Source::Shared(plan, map) = &self.source else {
            return Err("missing suite plan".into());
        };
        map.admit_hostless_calls()?;
        self.build.worker(app, plan, map, native)
    }

    /// `None` when only one session may open the build.
    pub fn shared_plan(&self) -> Option<(&exact_plan::Plan, &contract::SourceMap)> {
        match &self.source {
            Source::Shared(plan, map) => Some((plan, map)),
            Source::Collection(app) => Some((app.plan.plan(), &app.map)),
            Source::Single(_) => None,
        }
    }

    pub(super) fn new(
        compiled: PortCompiled,
        shared: bool,
        build: Option<crate::cli::AppBuilder>,
    ) -> Self {
        Self {
            source: match compiled {
                PortCompiled::Ordinary(plan, map) if shared => {
                    Source::Shared(Cow::Owned(plan), map)
                }
                PortCompiled::Ordinary(plan, map) => Source::Single(Cell::new(Some((plan, map)))),
                PortCompiled::Collection(app) => Source::Collection(Arc::new(app)),
            },
            build: SuiteBuild {
                bundle: build,
                cache: shared.then(Default::default),
                sites: shared.then(Default::default),
                ..Default::default()
            },
        }
    }
}

#[derive(Clone, Default)]
pub(super) struct SuiteBuild {
    pub native: Option<Arc<dyn Fn() -> test_driver::NativeAnswers + Send + Sync>>,
    pub direct: Option<test_driver::DirectAnswers>,
    host: Option<HostEngine>,
    offline_images: bool,
    pub bundle: Option<crate::cli::AppBuilder>,
    pub cache: Option<Arc<std::sync::OnceLock<Result<carried::Module, String>>>>,
    sites: Option<Arc<std::sync::OnceLock<Result<SourceSites, String>>>>,
}

type Chosen<'a> = (
    Hosts,
    Option<&'a SuitePlan<'a>>,
    Option<(test_driver::Case, &'a [contract_syntax::Step])>,
    Option<PathBuf>,
    CompileMode,
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sessions_of_a_suite_share_what_they_keep_of_the_source_map() {
        let dir = tempfile::tempdir().unwrap();
        let app = "component App\n  view\n    text \"Hello\" testId=\"title\"\n";
        std::fs::write(dir.path().join("app.contract"), app).unwrap();
        let mode = CompileMode::Authored;
        let suite = SuitePlan::new(suite_source(dir.path(), mode).unwrap(), true, None);
        let sites = suite.build.sites.clone().unwrap();
        assert!(sites.get().is_none());
        let carrying = crate::built_carrier();
        let app = test_driver::TestApp {
            suite: Some(&suite),
            ..test_driver::TestApp::new(dir.path(), &carrying)
        };
        let test = "test \"greets\"\n  expect text \"title\" == \"Hello\"\n";
        for test in test_driver::parse(dir.path(), test, mode).unwrap() {
            app.authored(&test).unwrap();
        }
        assert!(sites.get().unwrap().is_ok());
    }

    #[test]
    fn a_host_with_its_own_engine_starts_without_the_preview() {
        let engine = |host| super::own_engine(Some(host));
        assert_eq!(engine("ios"), Some("ios"));
        assert_eq!(engine("web#detail"), Some("web"));
        assert_eq!(engine("android"), None);
        assert_eq!(super::own_engine(None), None);
    }
}
