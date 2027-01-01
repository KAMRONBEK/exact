//! The hostless `exact verify` (LLP 1172.025 A8, step 8): a bounded walk over the inputs a
//! session already takes, and a receipt whose every claim states its evidence (LLP 1172.024
//! V4, V13). The walk opens the app's declared routes from launch and, in each state it
//! reaches, presses each control that takes a press, scrolls each list and scroll view to its
//! end and goes Back, each a fresh engine replayed from launch. It checks runtime errors,
//! controls, reachability and cold URL round trips. A fresh session replays a false claim's
//! counterexample before the claim is reported.
#![forbid(unsafe_code)]
mod authored;
mod call_failures;
mod call_ordering;
#[doc(hidden)]
pub mod canonical;
mod child;
mod facts;
mod failure_replay;
mod failure_view;
mod kept_grid;
mod key;
mod native;
mod properties;
mod replay;
mod requests;
mod results;
pub mod scene_checks;
mod seed;
mod served;
pub mod symmetry;
#[cfg(test)]
mod termination_tests;
mod urls;
mod walk;
mod world;
pub use native::{verify_with_native, NativeModel};

pub use exact_session_verify_api as api;
pub use served::{receipt, served, with_builder, SEED};
pub use world::{Answers, Process};

use api::{Claim, Counterexample, Evidence, Merge, Outcome, Receipt};
use exact_core_engine::{Compiled, CoreEngine};
use exact_session::test_driver::{self, CompileMode, SuitePlan, TestApp};
use exact_session::Carrying;
use facts::{Route, PARAMETER, UNMATCHED};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use world::World;

/// The walk's bound and how it counts states.
#[derive(Clone, Debug)]
pub struct Options {
    /// Inputs after an open, at most.
    pub depth: u32,
    /// States visited, at most.
    pub budget: u64,
    pub merge: Merge,
    /// The engine each fork builds.
    pub built: Built,
    /// The platform whose files the walk, the tests and the replays run on, without its host.
    pub platform: Option<&'static str>,
    /// The CLI supplies the development bundler for app.ts imports.
    pub build: Option<exact_session::cli::AppBuilder>,
    /// Simulate remote image failures only in the authored tests.
    pub offline_images: bool,
    /// When true, Stage 2 VM lowering validation fails closed (`Outcome::Unknown`) on any body
    /// outside the validated fragment (`LLP 1196` D5a). Real mismatches always fail closed.
    pub strict_lowering: bool,
    /// Doubles that stand for a native package's protocol, each compared with a recorded fixture.
    pub modeled_protocols: Vec<exact_module_doubles::QualifiedDouble>,
    /// Set by another thread to end the walk without a receipt.
    pub cancelled: Arc<AtomicBool>,
    /// A seeded failure, for the checks that must refuse it; none outside them.
    #[doc(hidden)]
    pub seed: Option<Seed>,
}

impl Options {
    fn wanted(&self) -> Result<(), String> {
        if self.cancelled.load(Ordering::Relaxed) {
            return Err("the walk was cancelled".into());
        }
        Ok(())
    }
}

impl Default for Options {
    fn default() -> Options {
        Options {
            depth: DEPTH,
            budget: BUDGET,
            merge: Merge::Key,
            built: Built::Development,
            platform: None,
            build: None,
            offline_images: false,
            strict_lowering: false,
            modeled_protocols: Vec::new(),
            cancelled: Arc::default(),
            seed: None,
        }
    }
}

/// The engine the walk forks.
#[derive(Clone, Copy, Debug)]
pub enum Built {
    /// The session's: compiled once, with its source map and the development router.
    Development,
    /// From the delivered plan by `build`, the constructor a host uses with the links its
    /// registry selects, so that a walk sees what that host does.
    Host(fn(&[u8], u64) -> Result<CoreEngine, String>),
}

/// The blocking verify's bound: what fits in seconds on the four apps.
pub const DEPTH: u32 = 6;
pub const BUDGET: u64 = 400;

/// The portable preview cannot run the replay commands for this model.
pub const UIKIT_MODEL: &str =
    "hostless UIKit model at 390 x 844 with monospace text. The walk omits text selection. The portable preview refused this plan";

/// The model of an app with commands that no hostless model runs. The preview refuses it too.
pub const PARTIAL_MODEL: &str =
    "the session's own engine without the commands that need a host, at a 390 x 844 viewport, text measured monospace";

/// The portable preview refuses the tools table even when the walk needs no tool input.
pub const TOOLS_SCOPE: &str = "the generated walk did not call these tools";

/// Each seeded failure the checks refuse (LLP 1177.010 W1).
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seed {
    #[cfg(test)]
    KeptGrid(kept_grid::tests::Fault),
    /// A walk cut by its budget reports no cut.
    CutClaimsWhole,
    /// A counterexample drops its last input, so it does not replay.
    Misplaced,
    /// The receipt is built without one fact's claim.
    OmitsFact,
    /// The not-found route is opened at a URL of one segment, which a pattern can match.
    ShortUnmatched,
    /// The engine panics where the location table refuses a pushed URL, in the walk and in
    /// the session that replays it.
    RestoresPanic,
    /// Uses the live URL projection as its own cold control.
    UrlUsesLive,
    /// Reports a hidden failure as presented.
    RequestSkipsPresentation,
    /// Skips calls cancelled by a reply after their release.
    CallSkipsLaterCancelled,
    /// Lets the first missing failure hide a replayable one.
    RequestStopsAtFirstFailure,
    /// Writes a different failure word into the test.
    RequestWrongFailureWord,
    /// A duplicate uses another release's live capability.
    ResultRedirectsDuplicate,
    /// Skips render binding bodies in the termination analysis.
    TerminationOmitsRender,
    /// Compiles the auxiliary entry without its warning locations.
    TerminationUnmappedEntry,
    /// Drops one compiler warning from the termination obligation.
    TerminationDropsWarning,
    /// Drops the refusal of an unread scene before reporting claims.
    SceneSkipsUnread,
    /// Skips the engine's next due timer.
    TimerSkipsDeadline,
    /// Includes raw monotonic `Kernel.epoch` in canonical state (blocks cycle merging).
    ExactRawEpoch,
    /// Omits stamp validity relations (`Admission.stamp`, `Receipts.stamp`).
    ExactOmitStampRelation,
    /// Omits the first root slot from canonical state (caught by falsification backstop).
    ExactLossySlot,
    /// Omits cached resource values from canonical state.
    ExactOmitCachedResources,
    /// Pins the 256-bit canonical digest to `[0u8; 32]` to verify exact byte equality.
    ExactForceHashCollision,
    /// Marks an opaque surface in canonical state (downgrades `Exhaustive` to `Tested`).
    ExactForceOpaque,
    /// Adds a quadratic slot rescan (caught by 8x linear work law).
    ExactQuadraticRescan,
    /// Forces merge-falsification replay checks on every merge.
    ExactForceFalsificationSample,
    #[cfg(test)]
    TimerExtraInput,
    #[cfg(test)]
    ResultExtraArrival,
    #[cfg(test)]
    ResultRedirectsRetiredCall,
    #[cfg(test)]
    RequestExtraFailure,
    #[cfg(test)]
    RequestExtraWitness,
    #[cfg(test)]
    CallExtraFailure,
    #[cfg(test)]
    UrlExtraOpen,
}

/// Why no receipt was made.
#[derive(Debug)]
pub enum Refusal {
    /// The app's source or manifest prevents verification.
    NoApp(String),
    /// The test file did not parse.
    Syntax(Box<exact_diag::Diagnostic>),
    /// Neither hostless model admits the plan.
    Unsupported(String),
    /// The walk or the receipt failed.
    Failed(String),
}

impl From<String> for Refusal {
    fn from(error: String) -> Self {
        Self::Failed(error)
    }
}

/// Verify the app using supplied answers, its TypeScript module or its data crate.
/// Fresh sessions replay counterexamples against the same build.
pub fn verify(
    app: &Path,
    options: &Options,
    carrying: Carrying,
    answers: Option<Box<dyn Answers>>,
) -> Result<Receipt, Refusal> {
    run(app, options, carrying, Provider::App(answers))
}

enum Provider {
    App(Option<Box<dyn Answers>>),
    Native(native::Open, native::Sessions),
}

fn run(
    app: &Path,
    options: &Options,
    carrying: Carrying,
    provider: Provider,
) -> Result<Receipt, Refusal> {
    options.wanted()?;
    let entry = app.join("app.contract");
    // A host's own engine names its platform itself.
    let mut session = match (options.built, options.platform) {
        (Built::Host(_), Some(_)) => {
            return Err(Refusal::Failed("a host's engine names its own platform".into()))
        }
        (Built::Host(_), None) => contract::CompileSession::new(),
        (Built::Development, platform) => CompileMode::verification(platform).compiler(),
    };
    let (plan, map, collection) = match session.compile_path_for_verification(&entry) {
        Ok((plan, map)) => (plan, map, false),
        Err(error) if error.id == "lower-collection-port" => {
            if matches!(options.built, Built::Host(_)) {
                return Err(Refusal::NoApp(
                    "Select hostless verification for an origin collection.".into(),
                ));
            }
            let sites = contract_lower::CaptureSites::WithOmissions;
            let origin = (session.compile_path_captured(&entry, sites))
                .map_err(|why| Refusal::NoApp(why.to_string()))?;
            let contract::PortCompiled::Collection(origin) = origin else {
                return Err(Refusal::NoApp("the app changed while it compiled".into()));
            };
            (origin.plan.plan().clone(), origin.map, true)
        }
        Err(error) => return Err(Refusal::NoApp(error.to_string())),
    };
    let compiled = Compiled::mapped(
        plan,
        &map,
        app.canonicalize().map_err(|e| Refusal::NoApp(e.to_string()))?,
    )
    .map_err(Refusal::NoApp)?;
    compiled.clipboard_writer().map_err(Refusal::NoApp)?;
    let host = match options.built {
        Built::Host(build) => Some(build),
        Built::Development => None,
    };
    let suite = SuitePlan::verification(compiled.plan(), map, options.build, host)
        .with_offline_images(options.offline_images);
    let suite = if let Provider::Native(open, sessions) = &provider {
        if collection || !exact_core_plan::has_app_sources(compiled.plan()) {
            return Err(Refusal::NoApp(
                "a native model requires a single app with app.ts calls".into(),
            ));
        }
        let open = open.clone();
        let (sessions, current) = (sessions.clone(), sessions.clone());
        let direct = native::direct_sends(compiled.plan(), move || current.current());
        suite.with_native_sessions(move || sessions.start(&open), direct)
    } else {
        suite
    };
    walked(app, &mut session, &compiled, options, carrying, provider, &suite, collection)
}

/// The capability identity of the walk's engines: none of them meets another session's work.
const SESSION: u64 = 1;

/// The walk over engines built from the app compiled once: a fork is an open and a replay.
#[allow(clippy::too_many_arguments)]
fn walked(
    app: &Path,
    session: &mut contract::CompileSession,
    compiled: &Compiled,
    options: &Options,
    carrying: Carrying,
    provider: Provider,
    suite: &SuitePlan,
    collection: bool,
) -> Result<Receipt, Refusal> {
    let plan = compiled.plan();
    let tests = authored::read(app, options.platform, suite)?;
    let streams = suite.has_streams().map_err(Refusal::NoApp)?;
    let termination = if options.seed == Some(Seed::TerminationOmitsRender) {
        contract::check_app_termination_omitting_bindings(plan, app)
    } else if options.seed == Some(Seed::TerminationUnmappedEntry) {
        contract::check_app_termination_without_entry_maps(plan, app)
    } else {
        contract::check_app_termination(plan, app, options.platform)
    };
    let router = plan.router.map(|s| plan.str(plan.slot(s).name).to_string());
    let router = router.unwrap_or_default();
    // A URL with more segments than any pattern, so that no pattern matches it.
    let segments = |r: &exact_plan::RoutesRow| {
        plan.str(r.pattern).split('/').filter(|s| !s.is_empty()).count()
    };
    let longest = plan.routes.iter().map(segments);
    let mut unmatched = UNMATCHED.to_string() + &"/x".repeat(longest.max().unwrap_or(0));
    if options.seed == Some(Seed::ShortUnmatched) {
        unmatched = UNMATCHED.into();
    }
    let routes: Vec<Route> = (plan.routes.iter().zip(1..))
        .map(|(r, number)| {
            let pattern = plan.str(r.pattern);
            let segments = pattern.split('/').map(|s| match s.starts_with(':') {
                true => PARAMETER,
                false => s,
            });
            let url = segments.collect::<Vec<_>>().join("/");
            let url = if r.notfound { unmatched.clone() } else { url };
            let name = plan.str(r.name).to_string();
            let guard = plan.route_guards.iter().any(|g| g.redirect_to.0 + 1 == number);
            Route { name, url, number, guard }
        })
        .collect();
    let mut roots = vec!["/".to_string()];
    roots.extend(routes.iter().map(|r| r.url.clone()));
    let roots = roots.iter().enumerate().filter(|(i, u)| !roots[..*i].contains(u));
    let roots: Vec<String> = roots.map(|(_, u)| u.clone()).collect();
    let url_projection = urls::Projection::new(plan)?;
    let calls = exact_core_plan::has_app_sources(plan);
    if calls && matches!(options.built, Built::Host(_)) {
        return Err(Refusal::Failed("a host's build of an engine with app calls is not walked: walk it as the session builds it".into()));
    }
    let journal = child::Journal::from_env()?;
    let mut call_scope = match &provider {
        Provider::Native(..) => "Each fork, authored example and replay starts with a fresh native model for package calls from app.ts. The walk and its replays also offer the model the local sends that Contract makes itself.",
        Provider::App(Some(_)) => "The walk uses supplied app answers. Authored examples cannot reuse them.",
        Provider::App(None) => "The walk reuses carrier replies for repeated calls with the same source, arguments and target.",
    };
    let walk_only = matches!(&provider, Provider::App(Some(_)));
    options.wanted()?;
    let mut context = walk::Context::new(&router, &journal, &url_projection, plan);
    let mut world = match (calls, provider) {
        (true, Provider::Native(open, sessions)) => {
            context.native = Some(sessions);
            let model = Arc::new(std::sync::Mutex::new(open()));
            let state = Arc::downgrade(&model);
            let current = state.clone();
            let direct = native::direct_sends(plan, move || current.upgrade());
            let worker = suite
                .module_worker_with_native(app, native::bind(model))
                .map_err(Refusal::NoApp)?
                .ok_or_else(|| Refusal::NoApp("no app.ts worker".into()))?;
            let native = native::Native { worker, model: state, open };
            let mut world = World::new(Some(Box::new(native)));
            world.direct = Some(direct);
            world
        }
        (false, _) => World::new(None),
        (true, Provider::App(Some(answers))) => World::new(Some(answers)),
        (true, Provider::App(None)) => match suite.module_worker(app).map_err(Refusal::NoApp)? {
            Some(worker) => World::new(Some(Box::new(world::Module(worker)))),
            None if !plan.tools.is_empty() => {
                call_scope = "The walk leaves app calls pending because it runs no external program for an app with tools.";
                World::new(None)
            }
            None => {
                let starts = carrying(app).map_err(Refusal::NoApp)?;
                World::new(Some(Box::new(Process::start(starts())?)))
            }
        },
    };
    if calls && !walk_only {
        // The app carrier only answers app sources. Contract's own calls go to the native
        // model, where there is one (LLP 1172.025 A8).
        world.module_sources =
            plan.modules.iter().map(|m| plan.str(plan.source(m.source).name).to_owned()).collect();
    }
    if collection {
        world.accounts = test_driver::offline_account(plan).map_err(Refusal::NoApp)?;
    }
    let program = verification_program(session, app);
    let sidecar_props = properties::read_sidecar(app)?;
    if let Some((file, expanded)) = &program {
        use contract_syntax::{PropertyForm, PropertyKind};
        let has_collection = plan.sources.iter().any(|s| {
            let n = plan.str(s.name);
            n.contains("collection") || n.contains("Collection")
        });
        let report = symmetry::analyze_file(file, !calls, has_collection);
        let id_slots = collect_id_slots(file);
        context.symmetry = Some(walk::SymmetryContext { report, id_slots });
        context.after = properties::declarations(file, expanded, &sidecar_props)
            .filter(|(_, p)| p.lines.iter().any(|line| matches!(line.form, PropertyForm::Expr(_))))
            .map(|(_, p)| &p.kind)
            .filter(|k| matches!(k, PropertyKind::After(_) | PropertyKind::Clock))
            .collect();
    }
    let development =
        || CoreEngine::compiled_for_verification(compiled, SESSION).map(kept_grid::engine::prepare);
    let mut walk = match (calls, options.seed, options.built) {
        _ if collection => {
            let (platform, offline) = (options.platform, options.offline_images);
            let make = || test_driver::verification_collection(app, platform, offline);
            walk::walk(&make, &mut world, &roots, &context, options)
        }
        (_, _, Built::Host(build)) => {
            let bytes = plan.encode();
            let make = || build(&bytes, SESSION);
            walk::walk(&make, &mut world, &roots, &context, options)
        }
        (false, Some(Seed::RestoresPanic), _) => {
            let make = || development().map(seed::Panics);
            walk::walk(&make, &mut world, &roots, &context, options)
        }
        _ => walk::walk(&development, &mut world, &roots, &context, options),
    }
    .map_err(|error| match compiled.verification_refused() {
        true => Refusal::Unsupported(error),
        false => Refusal::Failed(error),
    })?;
    let sessions = TestApp {
        suite: (!collection).then_some(suite),
        platform: options.platform,
        ..TestApp::new(app, &carrying)
    };
    let replay = |path: &[walk::Input], panics| {
        options.wanted()?;
        replay::replay(sessions, (path, panics), &context, options.seed, |_| Ok(()))
    };
    let mut props: Vec<Claim<String>> = vec![];
    let table = exact_core_route::route_table(plan);
    let mut tested = BTreeMap::new();
    for test in &tests {
        options.wanted()?;
        let (claim, urls, passed) = authored::check(test, sessions, walk_only && calls, &journal);
        if let Some(run) = passed {
            walk.kept.authored(
                test,
                &run,
                sessions,
                compiled,
                &context,
                &mut world,
                options,
                walk.walked.states,
            );
        }
        props.push(claim);
        for route in urls.iter().filter_map(|url| table.matches(url)) {
            tested.entry(route.name).or_insert(test.name.as_str());
        }
    }
    let urls = walk.urls.claim(&walk.walked, &replay, sessions, plan);
    let requests = walk.requests.claim(&walk, &replay, sessions, &context, calls);
    let single_results = walk.results.claim(&walk.walked, sessions, &context, calls);
    let mut claims = facts::claims(
        &walk,
        (&routes, &tested),
        &replay,
        options,
        [urls, requests, single_results],
    );
    claims.extend(walk.kept.claims(plan, &walk.walked));
    claims.push(facts::termination(termination, app, options.seed));
    let left = !world.unanswered.is_empty();
    if left {
        let sources = Vec::from_iter(world.unanswered).join(", ");
        props.push(Claim::authored(
            "native-calls".into(),
            Outcome::NotProven {
                reason: format!("the walk runs no native code, so it left the calls to {sources} waiting for an answer"),
            },
            if streams {
                "tests in app.test.contract cover the replies: `answer events` for streams and `answer call` for single replies. Run the app on its platform to check the native code"
            } else {
                "tests in app.test.contract cover the replies with `answer call`. Run the app on its platform to check the native code"
            }.into(),
        ));
    }
    if let Some(commands) = compiled.left_out() {
        props.push(Claim::authored(
            "host-commands".into(),
            Outcome::NotProven {
                reason: format!("the walk presses the controls and does not run {commands}"),
            },
            "run the app on its platform to check what they do".into(),
        ));
    }
    let engine = match options.built {
        Built::Development if compiled.left_out().is_some() => PARTIAL_MODEL,
        Built::Development if compiled.preview_refused() => UIKIT_MODEL,
        Built::Development => "the session's own engine, with no host, at a 390 x 844 viewport, text measured monospace",
        Built::Host(_) => "a host's engine, built from the delivered plan with the links its registry selects, at a 390 x 844 viewport, text measured by the host's platform",
    };
    let mut world = vec![
        engine.to_string(),
        "HTTP is withheld in the main walk; separate worlds inject failures and late, duplicate and newer-first HTTP replies".into(),
        if plan.timers.is_empty() {
            "time does not move".into()
        } else {
            "the walk may take the next engine deadline when the plan declares timers".into()
        },
        scene_checks::HOSTLESS_SCENE_SCOPE.into(),
    ];
    if !plan.tools.is_empty() {
        let names = plan.tools.iter().map(|tool| plan.str(tool.name)).collect::<Vec<_>>();
        world.push(format!(
            "{TOOLS_SCOPE} ({}). Use `call tool` in app.test.contract",
            names.join(", ")
        ));
    }
    if streams {
        world.push("the generated walk omits stream events. Authored tests deliver the schedules in `answer events`".into());
    }
    if collection {
        world.push("Every replay opens a new isolated collection. The walk starts signed out and cancels sign-in. Authored tests can supply account answers.".into());
    }
    if calls {
        world.push(call_scope.into());
        world.push("the app-call failure world withholds carrier replies from the selected release batch onward and delivers one protocol failure".into());
        world.push("the app-call ordering world holds selected calls for late, duplicate and newer-first delivery and tries one same-identity root pair across an engine restore".into());
        if left {
            world.push("unanswered native calls from Contract get no carrier reply: the ordering world delivers a refusal, and every other world leaves them waiting unless it injects their failure".into());
        }
    }
    if let Some(scope) = &walk.orbit_scope {
        world.push(scope.clone());
    }

    // D3a/D3b properties, D5a Stage 2 VM lowering validation, and D5b quiet-scroll advisories.
    if let Some((file, expanded)) = &program {
        props.extend(properties::check_all(file, expanded, &sidecar_props, &walk, &replay));
        let lowering = match options.built {
            Built::Host(_) => contract_validate::validate_plan(file, expanded, plan),
            Built::Development => {
                contract_validate::validate_hostless_plan(file, expanded, plan, options.platform)
            }
        };
        let mismatches = lowering.mismatches();
        if !mismatches.is_empty() {
            props.push(Claim::authored(
                "vm-lowering".into(),
                Outcome::Unknown { obligation: mismatches.join("; ") },
                "VM lowering validation detected a semantic mismatch between Contract IR and plan bytecode"
                    .into(),
            ));
        } else {
            match lowering.require_all_validated() {
                Ok(()) => {
                    world.push("VM lowering validated (contract-validate-vm-lowering)".into())
                }
                Err(issues) if options.strict_lowering => {
                    props.push(Claim::authored(
                        "vm-lowering".into(),
                        Outcome::Unknown { obligation: issues.join("; ") },
                        "strict VM lowering validation requires every body in the validated fragment"
                            .into(),
                    ));
                }
                Err(issues) => {
                    world.push(format!(
                        "VM lowering partially validated ({} body/bodies outside Stage 2 fragment)",
                        issues.len()
                    ));
                }
            }
        }
        let scroll_advisories = scene_checks::check_quiet_scroll_advisory(file, expanded);
        if !scroll_advisories.is_empty() {
            let quiet = scroll_advisories.iter().filter(|a| !a.has_scroll_reader).count();
            world.push(format!(
                "quiet-scroll app-authoring advisory: {quiet}/{} scroll container(s) have zero engine scroll readers",
                scroll_advisories.len()
            ));
        }
    }

    // D4 Protocol coverage & conditional protocol receipt assumptions.
    // The hostless compile prefixes `local/` to an Exact package whose calls it carries.
    let package = |id: &str| match id.strip_prefix("local/") {
        Some(exact) if exact.starts_with("@exact/") => exact.to_string(),
        _ => id.to_string(),
    };
    // Importing a type loads every declaration of its interface. The plan has the calls, views,
    // surfaces and events that the app and its `app.ts` use, including those the walk does not
    // reach.
    let mut reached = BTreeMap::<String, BTreeSet<String>>::new();
    let uses = (plan.modules.iter().map(|m| (m.package, m.declared)))
        .chain(plan.views.iter().map(|v| (v.package, v.tag)))
        .chain(plan.module_events.iter().map(|e| (e.package, e.declared)));
    for (id, name) in uses {
        reached.entry(package(plan.str(id))).or_default().insert(plan.str(name).to_string());
    }
    if let Some((file, _)) = &program {
        let mut declared = BTreeSet::new();
        for m in &file.modules {
            let id = package(&m.package);
            // The plan names a package's surface `<package>:<canvas id>`.
            let drawn =
                |name| plan.str(name).strip_prefix(&*id).is_some_and(|r| r.starts_with(':'));
            if m.kind == contract_syntax::ModuleKind::Surface
                && plan.surfaces.iter().any(|s| drawn(s.name))
            {
                reached.entry(id).or_default().insert(m.declared.clone());
            } else {
                declared.insert(id);
            }
        }
        for id in declared.iter().filter(|id| !reached.contains_key(*id)) {
            world.push(format!(
                "interface `{id}` declares names but has no native operation in the plan"
            ));
        }
    }
    for double in &options.modeled_protocols {
        reached.entry(double.package_id().to_string()).or_default();
    }
    if !reached.is_empty() {
        let cov = exact_module_doubles::ProtocolCoverage::evaluate_for_app(
            &reached,
            &options.modeled_protocols,
            app,
            options.platform,
        );
        world.extend(cov.receipt_lines());
        if !cov.coverage_complete {
            props.push(Claim::authored(
                "protocol-coverage".into(),
                // `modeled_protocols` comes from the caller of the verifier: an app cannot add to it.
                Outcome::NotProven {
                    reason: format!(
                        "the walk has no qualified protocol model for these native modules, and an app cannot supply one: {}",
                        cov.unmodeled_packages.join(", ")
                    ),
                },
                "Package replies alone do not establish protocol coverage. Cover the replies to a module's calls with `answer call` in your tests, and run the app on its platform.".into(),
            ));
        }
    }

    // D5b Hostless pointer-reachability check over every reached state's scene snapshot.
    if let Some((state, occ)) = walk.states.iter().find_map(|s| s.occluded.first().map(|o| (s, o)))
    {
        let counterexample =
            Counterexample { inputs: state.path.iter().map(walk::Input::to_string).collect() };
        let detail = format!(
            "control node {} at {} is occluded in hostless hit-test (bounds {:?}, hits {:?})",
            occ.node, state.observed.url, occ.bounds, occ.hits_observed
        );
        let scope = [scene_checks::HOSTLESS_SCENE_SCOPE.to_string()];
        let claim = match replay(&state.path, false).and_then(|r| {
            counterexample.replayed(state.observed.key, r.key, r.checkpoint, r.inputs)
        }) {
            Ok(replayed) => Claim::authored(
                "pointer-reachability".into(),
                Outcome::False {
                    evidence: Evidence::of(walk.walked.clone()),
                    counterexample: replayed,
                },
                detail,
            )
            .assuming(&scope),
            Err(why) => Claim::authored(
                "pointer-reachability".into(),
                Outcome::Unknown { obligation: format!("a counterexample that replays ({why})") },
                detail,
            ),
        };
        props.push(claim);
    }

    options.wanted()?;
    let name = app.canonicalize().map_err(|e| e.to_string())?;
    let name = name.file_name().map(|n| n.to_string_lossy().to_string());
    Receipt::with_properties(name.unwrap_or_default(), world, claims, props)
        .map(|receipt| receipt.on(options.platform))
        .map_err(Refusal::Failed)
}

fn verification_program(
    session: &mut contract::CompileSession,
    app: &Path,
) -> Option<(contract_syntax::File, contract_syntax::Expanded)> {
    let entry = app.join("app.contract");
    let program = contract::load_program_for_verification(session, &entry).ok()?;
    debug_assert!(program.1.instances.iter().all(|instance| instance.span.is_none()));
    Some(program)
}

fn collect_id_slots(file: &contract_syntax::File) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for c in &file.components {
        for s in &c.states {
            if let contract_syntax::Expr::Typed(_, ty, _) = &s.expr {
                if let Some(entity) = extract_id_entity(ty) {
                    out.insert(s.name.clone(), entity);
                }
            }
        }
    }
    out
}

fn extract_id_entity(ty: &contract_syntax::TypeExpr) -> Option<String> {
    match ty {
        contract_syntax::TypeExpr::Id(entity, _, _) => Some(entity.clone()),
        contract_syntax::TypeExpr::Option(inner, _) => extract_id_entity(inner),
        _ => None,
    }
}
