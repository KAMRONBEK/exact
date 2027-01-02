//! Start an application package in its window, by what the package holds.
use super::*;

#[cfg(feature = "sends")]
pub fn run_sends() -> Result<(), String> {
    let provider = api::Provider::Sends;
    let Some((bundle, dev, entry)) = package_for::<false>(provider)? else {
        return Ok(());
    };
    let (app, plan) = bundle.decode(api::decode_for::<false>)?;
    entry.admit(&plan)?;
    if provider != app.provider(&plan) || (dev && !app.dev) {
        return Err("wrong Linux host or launch mode".into());
    }
    let Some(entry) = entry.first(&plan, dev)? else {
        return Ok(());
    };
    let catalogue = vector::decode(&app)?;
    let options = Options::single(&app, &plan, entry, dev);
    with_sends(app, plan, (), catalogue, options)
}

#[cfg(feature = "sends")]
fn with_sends(
    app: api::App,
    plan: exact_plan::Plan,
    calls: impl crate::Calls + Send + 'static,
    catalogue: vector::Catalogue,
    mut options: Options,
) -> Result<(), String> {
    let (sender, notices) = unbounded();
    options.drain_on_close = true;
    options.notices = Some(notices);
    let (name, reorder) = (app.name.clone(), options.reorder);
    let start = worker::work::<LINKED_MOTION, _, _>(plan, reorder, catalogue, move |plan| {
        let path = data_dir(&app)?.join("submissions");
        let http = crate::sends::Service::open(&path, plan, reads(&app)?)?.window(
            1,
            move |notice| {
                let _ = sender.unbounded_send(notice);
            },
            std::sync::Arc::default(),
            || {},
        )?;
        Ok((app.images, calls, http))
    });
    window(name, options, start)
}

#[cfg(feature = "queries")]
pub fn run_queries(provider: api::Provider) -> Result<(), String> {
    let Some((bundle, dev, entry)) = package_for::<false>(provider)? else {
        return Ok(());
    };
    let file = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name(api::live::FILE);
    let (app, plan) = bundle.decode(|data| api::live::decode(data, &file, provider))?;
    #[cfg(feature = "query-files")]
    let app = query_pictures(app, &plan)?;
    entry.admit(&plan)?;
    if dev && !app.dev {
        return Err("wrong Linux query launch mode".into());
    }
    let catalogue = vector::decode(&app)?;
    let (calls, supervisor) = crate::live::Queries::start(file, query_needs(&app)?)?;
    let result = facts::resource_window(app, plan, entry, dev, catalogue, calls);
    supervisor
        .join()
        .map_err(|_| "Linux query supervisor failed")?;
    result
}

#[cfg(all(feature = "query-clock", feature = "commands"))]
pub(super) const QUERY_MOTION: bool = cfg!(feature = "query-motion");

/// Opens the windows of an app with Rust queries that needs commands. Each window has a session of
/// its own, and so a worker.
#[cfg(all(feature = "query-clock", feature = "commands"))]
pub fn run_query_windows() -> Result<(), String> {
    let provider = api::Provider::QueryCommands;
    let Some((bundle, dev, entry)) = package_for::<QUERY_MOTION>(provider)? else {
        return Ok(());
    };
    let file = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name(api::live::FILE);
    let (app, plan) = bundle.decode(|data| api::live::decode(data, &file, provider))?;
    #[cfg(feature = "query-files")]
    let app = query_pictures(app, &plan)?;
    if dev && !app.dev {
        return Err("wrong Linux query launch mode".into());
    }
    entry.admit(&plan)?;
    let Some(entry) = entry.first(&plan, dev)? else {
        return Ok(());
    };
    query_windows(app, plan, entry, dev, file, |queries, _| Ok(queries))
}

/// `beside` adds what else answers the calls of a window.
#[cfg(all(feature = "query-clock", feature = "commands"))]
pub(super) fn query_windows<C: crate::Calls + 'static>(
    mut app: api::App,
    plan: exact_plan::Plan,
    entry: LaunchUrl,
    dev: bool,
    file: std::path::PathBuf,
    beside: impl Fn(crate::live::Queries, &exact_plan::Plan) -> Result<C, String>
        + Clone
        + Send
        + Sync
        + 'static,
) -> Result<(), String> {
    let transport = linked_transport(&app, &plan)?;
    let workers = QueryWorkers::new(&mut app, file);
    let open = {
        let workers = workers.clone();
        move |plan: &_| beside(workers.start(crate::live::Queries::start)?, plan)
    };
    let result = match transport {
        api::Transport::Offline => windows::run::<QUERY_MOTION, _>(app, plan, entry, dev, open),
        #[cfg(feature = "reads")]
        api::Transport::Reads => {
            data::read_windows::<QUERY_MOTION, _, _>(&app, plan, entry, dev, move |_| {
                let open = open.clone();
                move |plan: &_, _: &mut _| open(plan)
            })
        }
        #[cfg(feature = "sends")]
        api::Transport::Sends => {
            data::send_windows::<QUERY_MOTION, _, _>(&app, plan, entry, dev, move |_| {
                let open = open.clone();
                move |plan: &_, _: &mut _| open(plan)
            })
        }
        #[cfg(not(feature = "sends"))]
        _ => unreachable!("refused above"),
    };
    workers.join()?;
    result
}

/// Starts a query worker for each window of an app, and ends after all of them.
#[cfg(all(feature = "queries", feature = "commands"))]
#[derive(Clone)]
pub(super) struct QueryWorkers {
    file: std::path::PathBuf,
    asks: std::sync::Arc<api::App>,
    supervisors: std::sync::Arc<std::sync::Mutex<Vec<std::thread::JoinHandle<()>>>>,
}

#[cfg(all(feature = "queries", feature = "commands"))]
impl QueryWorkers {
    pub fn new(app: &mut api::App, file: std::path::PathBuf) -> Self {
        // What a worker may ask for does not depend on the pictures, which can be large.
        let images = std::mem::take(&mut app.images);
        let asks = std::sync::Arc::new(app.clone());
        app.images = images;
        Self {
            file,
            asks,
            supervisors: Default::default(),
        }
    }

    /// `start` gets the worker's file and what it may ask for.
    pub fn start<T>(
        &self,
        start: impl FnOnce(
            std::path::PathBuf,
            crate::live::Needs,
        ) -> Result<(T, std::thread::JoinHandle<()>), String>,
    ) -> Result<T, String> {
        let (calls, supervisor) = start(self.file.clone(), query_needs(&self.asks)?)?;
        let mut supervisors = self.supervisors.lock().unwrap();
        supervisors.retain(|s| !s.is_finished());
        supervisors.push(supervisor);
        Ok(calls)
    }

    pub fn join(&self) -> Result<(), String> {
        let supervisors = std::mem::take(&mut *self.supervisors.lock().unwrap());
        for supervisor in supervisors {
            supervisor
                .join()
                .map_err(|_| "Linux query supervisor failed")?;
        }
        Ok(())
    }
}

/// How the app reaches the network, if this build links the client for it.
#[cfg(any(
    feature = "providers",
    all(feature = "query-clock", feature = "commands")
))]
pub(super) fn linked_transport(
    app: &api::App,
    plan: &exact_plan::Plan,
) -> Result<api::Transport, String> {
    let transport = api::transport(app, plan);
    let linked = match transport {
        api::Transport::Offline => true,
        api::Transport::Reads => cfg!(feature = "reads"),
        api::Transport::Sends => cfg!(feature = "sends"),
    };
    if !linked {
        return Err("This Linux presenter lacks the required HTTP transport".into());
    }
    Ok(transport)
}

#[cfg(feature = "query-files")]
pub(super) fn query_pictures(
    mut app: api::App,
    plan: &exact_plan::Plan,
) -> Result<api::App, String> {
    if api::live::keeps_files(&app) {
        let folder = data_dir(&app)?;
        api::live::open_pictures(&mut app, plan, Some(folder));
    }
    Ok(app)
}

/// What the live queries of `app` may ask for.
#[cfg(feature = "queries")]
pub(super) fn query_needs(app: &api::App) -> Result<crate::live::Needs, String> {
    let secrets = query_secrets(app)?;
    if !api::live::keeps_files(app) {
        return Ok(secrets);
    }
    #[cfg(feature = "query-files")]
    {
        query_files(app, secrets)
    }
    #[cfg(not(feature = "query-files"))]
    Err(api::live::FILES_REPAIR.into())
}

#[cfg(feature = "queries")]
fn query_secrets(app: &api::App) -> Result<crate::live::Needs, String> {
    if !api::live::keeps_secrets(app) {
        return Ok(Box::new(exact_engine_carrier::Nothing));
    }
    #[cfg(feature = "query-secrets")]
    {
        let space = if app.dev { "dev" } else { "apps" };
        let (root, id) = (data_root()?.join("secrets").join(space), app.id.clone());
        let open = move || exact_secrets::LinuxStore::open_service(&root, &id);
        let kept = crate::live::Kept::new(api::live::grants(app), open);
        Ok(Box::new(kept))
    }
    #[cfg(not(feature = "query-secrets"))]
    Err(api::live::SECRETS_REPAIR.into())
}

#[cfg(feature = "providers")]
pub fn run_providers(
    identity: [u8; 32],
    release: &[u8],
    packages: Vec<crate::providers::Package>,
    factories: &[views::Bindings],
) -> Result<(), String> {
    if super::try_headless_background()? {
        return Ok(());
    }
    let linked = Linked {
        release,
        packages,
        factories,
    };
    // Only the build of an app with an account sets the feature.
    if cfg!(feature = "account") {
        #[cfg(feature = "account")]
        return account::run_linked_product(identity, linked);
    }
    let Some((app, plan, launch)) = packaged(identity)? else {
        return Ok(());
    };
    show_providers(app, plan, linked, launch)
}

/// The app beside this program, and how the program was started.
#[cfg(feature = "providers")]
fn packaged(
    identity: [u8; 32],
) -> Result<Option<(api::App, exact_plan::Plan, Launch<'static>)>, String> {
    let provider = api::Provider::Providers;
    let Some((bundle, dev, entry)) = package_for::<false>(provider)? else {
        return Ok(None);
    };
    let (app, plan) = bundle.decode(|data| api::providers::decode(data, identity))?;
    let launch = Launch {
        entry,
        dev,
        flag: std::env::args_os().nth(1),
        ..Default::default()
    };
    Ok(Some((app, plan, launch)))
}

/// `run_providers` for an app that calls `openWindow`. Each window gets packages of its own, so
/// that it hears only its own calls and streams, and a provider that fails in one window goes on
/// in the others.
#[cfg(all(feature = "providers", feature = "commands"))]
pub fn run_provider_windows(
    identity: [u8; 32],
    release: &[u8],
    packages: impl Fn() -> Result<Vec<crate::providers::Package>, String>,
    factories: &[views::Bindings],
) -> Result<(), String> {
    if super::try_headless_background()? {
        return Ok(());
    }
    let Some((app, plan, launch)) = packaged(identity)? else {
        return Ok(());
    };
    let linked = || {
        Ok(Linked {
            release,
            packages: packages()?,
            factories,
        })
    };
    provider_windows(app, plan, linked, launch)
}

/// An application that a program opens in its own process.
#[cfg(feature = "providers")]
pub struct Embedded<'a> {
    /// The application package, as `exact_linux_api::encode` writes it.
    pub bundle: &'a [u8],
    /// The SHA-256 of `bundle`, recorded when the program was built.
    pub identity: [u8; 32],
    /// The JSON of the application's `exact_module_schema::local::Release`.
    pub release: &'a [u8],
    /// The providers that the release names, in its order.
    pub packages: Vec<crate::providers::Package>,
    pub factories: &'a [views::Bindings],
    pub entry: LaunchUrl,
    /// The folder of the query worker, `app.queries`, if the application has one. The paths of
    /// its font files start from here.
    pub folder: &'a std::path::Path,
    /// The first width and height of the window in logical pixels, or the usual ones.
    pub size: Option<(i32, i32)>,
}

/// Opens an application under the checks of `run_providers`, and returns when its window closes.
/// It reads neither the program's arguments nor a package beside the program. Call it on the
/// thread that uses GTK.
#[cfg(feature = "providers")]
pub fn present_providers(embedded: Embedded) -> Result<(), String> {
    let size = embedded.size;
    if size.is_some_and(|(w, h)| worker::dimensions(w, h).is_err()) {
        return Err("Use a window size of at least 1 by 1 and at most 16 megapixels.".into());
    }
    let (app, plan) = api::providers::decode(embedded.bundle, embedded.identity)?;
    let linked = Linked {
        release: embedded.release,
        packages: embedded.packages,
        factories: embedded.factories,
    };
    let launch = Launch {
        entry: embedded.entry,
        folder: Some(embedded.folder),
        size,
        ..Default::default()
    };
    show_providers(app, plan, linked, launch)
}

/// What the executable links for its application.
#[cfg(feature = "providers")]
pub(super) struct Linked<'a> {
    pub release: &'a [u8],
    pub packages: Vec<crate::providers::Package>,
    pub factories: &'a [views::Bindings],
}

#[cfg(feature = "providers")]
#[derive(Default)]
pub(super) struct Launch<'a> {
    pub entry: LaunchUrl,
    dev: bool,
    /// The first argument of a packaged program.
    flag: Option<std::ffi::OsString>,
    /// Where the fonts and the query worker are, unless they are beside the program.
    folder: Option<&'a std::path::Path>,
    size: Option<(i32, i32)>,
}

/// The linked packages of a window, and what it shows for them.
#[cfg(feature = "providers")]
pub(super) struct Connected {
    pub calls: crate::providers::Services,
    pub views: views::Registry,
    pub editors: Option<editor::Inbox>,
}

#[cfg(feature = "providers")]
pub(super) fn connect(
    app: &api::App,
    plan: &exact_plan::Plan,
    linked: Linked,
) -> Result<Connected, String> {
    let Linked {
        release,
        packages,
        factories,
    } = linked;
    let release: exact_module_schema::local::Release =
        serde_json::from_slice(release).map_err(|e| e.to_string())?;
    if release.surface.artifact_id != app.id {
        return Err("Linux module application identity changed".into());
    }
    let schemas = packages.iter().map(|p| &p.schema).collect::<Vec<_>>();
    let grants = exact_module_door::SessionGrants {
        capabilities: release.linux_capabilities(&schemas)?,
        programs: release.programs.clone(),
        ..Default::default()
    };
    let mut calls = crate::providers::Services::start(
        plan,
        packages,
        grants,
        data_dir(app).ok().as_deref(),
        exact_module_schema::Target::Linux,
    )?;
    let views = views::Registry::bind(plan, &calls, factories)?;
    if cfg!(feature = "clipboard") != exact_core_plan::clipboard_writer_required(plan) {
        return Err("Linux clipboard writer and application disagree".into());
    }
    #[cfg_attr(
        not(any(feature = "clipboard-image", feature = "clipboard-paste")),
        allow(unused_mut)
    )]
    let mut editors = editor::Inbox::connect(&mut calls, factories, &views)?;
    #[cfg(feature = "clipboard-image")]
    if let Some(reads) = editors.as_mut().and_then(|inbox| inbox.reads.as_mut()) {
        let photos = app.images.photos.clone();
        reads.pictures = clipboard_read::image::Pictures::new(photos, data_dir(app).ok());
    }
    #[cfg(feature = "clipboard-paste")]
    if let (Some(inbox), Some(pasted)) = (editors.as_mut(), &app.images.pasted) {
        inbox.reads.as_mut().unwrap().pasted = pasted.clone();
    }
    Ok(Connected {
        calls,
        views,
        editors,
    })
}

/// Checks a launch and opens the pictures that the app keeps.
#[cfg(feature = "providers")]
pub(super) fn admit(
    app: &mut api::App,
    plan: &exact_plan::Plan,
    entry: &LaunchUrl,
    dev: bool,
) -> Result<(), String> {
    let data = data_dir(app).ok();
    #[cfg(feature = "queries")]
    api::live::open_pictures(app, plan, data);
    #[cfg(not(feature = "queries"))]
    app.images.open_saved(plan, data);
    entry.check(plan)?;
    if !LINKED_MOTION && api::moves(plan) {
        return Err("This program plays no transition, animation, transform or gesture. Link it with the `package-motion` feature.".into());
    }
    if dev && !app.dev {
        return Err("wrong Linux module launch mode".into());
    }
    Ok(())
}

/// Starts GTK with the fonts of `plan`, which are in `folder` or beside the program.
#[cfg(feature = "providers")]
fn open_fonts(plan: &exact_plan::Plan, folder: Option<&std::path::Path>) -> Result<(), String> {
    gtk4::init().map_err(|e| e.to_string())?;
    match folder {
        Some(folder) => fonts::register(plan, folder),
        None => fonts::load(plan),
    }
}

/// The path of `file`, which is in `folder` or beside the program.
#[cfg(any(feature = "queries", all(feature = "providers", feature = "app-code")))]
fn beside(folder: Option<&std::path::Path>, file: &str) -> Result<std::path::PathBuf, String> {
    Ok(match folder {
        Some(folder) => folder.join(file),
        None => std::env::current_exe()
            .map_err(|e| e.to_string())?
            .with_file_name(file),
    })
}

/// The worker that answers the other sources of an app with packages, if it has one.
#[cfg(all(feature = "providers", feature = "queries"))]
pub(super) fn query_worker(
    app: &api::App,
    plan: &exact_plan::Plan,
    folder: Option<&std::path::Path>,
) -> Result<Option<std::path::PathBuf>, String> {
    let file = beside(folder, api::live::FILE)?;
    Ok(api::live::beside_modules(app, plan, &file)?.then_some(file))
}

/// The library of `app.rs` and `app.c`, checked against the package.
#[cfg(all(feature = "providers", feature = "app-code"))]
#[derive(Clone)]
pub(super) struct AppLibrary {
    path: std::path::PathBuf,
    digest: [u8; 32],
    http: bool,
    identity: crate::app_code::AppIdentity,
}

#[cfg(all(feature = "providers", feature = "app-code"))]
impl AppLibrary {
    pub fn find(app: &api::App, folder: Option<&std::path::Path>) -> Result<Option<Self>, String> {
        let Some(code) = &app.app_code else {
            return Ok(None);
        };
        let path = beside(folder, api::app_code::FILE)?;
        code.check(&path)?;
        Ok(Some(Self {
            digest: code.digest_bytes()?,
            path,
            http: cfg!(feature = "app-code-http") && code.http,
            identity: crate::app_code::AppIdentity::new(&app.id, app.dev),
        }))
    }
}

/// What the app itself answers, beside its packages.
#[cfg(feature = "providers")]
#[derive(Clone)]
pub(super) struct Answers {
    #[cfg(feature = "app-code")]
    code: Option<AppLibrary>,
    /// app.ts, unless the client below runs it.
    #[cfg(feature = "script")]
    module: Option<Vec<u8>>,
    #[cfg(feature = "script-actor")]
    client: Option<script::actor::Client>,
}

/// The client that the calls of a collection keep.
#[cfg(all(feature = "providers", feature = "script-actor"))]
pub(super) type Collected = Option<script::actor::Collected>;
#[cfg(all(feature = "providers", not(feature = "script-actor")))]
pub(super) type Collected = ();

#[cfg(feature = "providers")]
impl Answers {
    pub fn take(
        _app: &mut api::App,
        #[cfg(feature = "app-code")] code: Option<AppLibrary>,
    ) -> Result<Self, String> {
        #[cfg(feature = "script-actor")]
        let client = (!_app.data_actor.is_empty())
            .then(|| script::actor::Client::take(_app))
            .transpose()?;
        #[cfg(feature = "script")]
        let module = match &_app.payload {
            #[cfg(feature = "script-actor")]
            _ if client.is_some() => None,
            Some(api::Payload::Providers(data)) => data.module.clone(),
            _ => None,
        };
        Ok(Self {
            #[cfg(feature = "app-code")]
            code,
            #[cfg(feature = "script")]
            module,
            #[cfg(feature = "script-actor")]
            client,
        })
    }

    /// Connects the app to the packages of one window, which keeps the client unless it has a
    /// collection (`_collected`). `_nav` is where a development window keeps its place.
    pub fn link(
        self,
        _calls: &mut crate::providers::Services,
        _plan: &exact_plan::Plan,
        _nav: Option<std::path::PathBuf>,
        _collected: bool,
        _images: &mut api::Images,
    ) -> Result<Collected, String> {
        #[cfg_attr(not(feature = "script-actor"), allow(unused_mut))]
        let mut _kept = Collected::default();
        #[cfg(feature = "app-code")]
        if let Some(code) = self.code {
            let app_code = crate::app_code::AppCode::open_file(
                &code.path,
                Some(code.digest),
                _plan,
                code.http,
                code.identity,
            )?
            .with_dev_nav(_nav);
            if let Some(files) = &mut _images.folder {
                app_code.add_decoders(&mut files.decoders);
            }
            #[cfg(all(feature = "script-actor", feature = "app-code-direct"))]
            if let Some(client) = self.client {
                let keep = app_code.lending(client.keep());
                _kept = client.link(_calls, _plan, keep, _collected)?;
            }
            #[cfg(feature = "script")]
            if let Some(module) = self.module {
                #[cfg(feature = "app-code-direct")]
                _calls.run_script_with_libraries(_plan, module, app_code.libraries())?;
                #[cfg(not(feature = "app-code-direct"))]
                _calls.run_script(_plan, module)?;
            }
            _calls.run_app_code(app_code);
            return Ok(_kept);
        }
        #[cfg(feature = "script-actor")]
        if let Some(client) = self.client {
            let keep = client.keep();
            _kept = client.link(_calls, _plan, keep, _collected)?;
        }
        #[cfg(feature = "script")]
        if let Some(module) = self.module {
            _calls.run_script(_plan, module)?;
        }
        Ok(_kept)
    }
}

#[cfg(feature = "providers")]
pub(super) fn show_providers(
    mut app: api::App,
    plan: exact_plan::Plan,
    linked: Linked,
    launch: Launch,
) -> Result<(), String> {
    let Launch {
        entry,
        dev,
        flag,
        folder,
        size,
    } = launch;
    admit(&mut app, &plan, &entry, dev)?;
    if api::opens_windows(&plan) {
        return Err("This program shows one window of the app. Remove `openWindow`, and `window` and `target` on links to its pages, from its Linux entry. Or open the app that `exact build linux` makes.".into());
    }
    let catalogue = vector::decode(&app)?;
    #[cfg(feature = "queries")]
    let worker = match query_worker(&app, &plan, folder)? {
        Some(file) => Some((file, query_needs(&app)?)),
        None => None,
    };
    #[cfg_attr(
        not(any(
            feature = "queries",
            feature = "app-code",
            all(feature = "notifications", feature = "tray")
        )),
        allow(unused_mut)
    )]
    let Connected {
        mut calls,
        views,
        editors,
    } = connect(&app, &plan, linked)?;
    let module_commands = api::module_commands(&app, &plan);
    let row = api::providers::WindowServices::for_app(&app, &plan);
    let row_commands = row.is_some_and(|row| row.commands());
    // The clipboard brings `commands` into the row of a collection also when its plan needs none.
    let spare = api::providers::clipboard(&plan) && !api::providers::reminders(&plan);
    let needed = module_commands || row_commands && !spare;
    if needed && !cfg!(feature = "commands") {
        return Err("Linux module presenter lacks the required window commands".into());
    }
    #[cfg(all(feature = "notifications", feature = "tray"))]
    let badges = Some(calls.badges());
    #[cfg(feature = "app-code")]
    let code = AppLibrary::find(&app, folder)?;
    if flag.as_deref() == Some(std::ffi::OsStr::new("--verify")) {
        return entry::check_surfaces(&app);
    }
    let Some(entry) = entry.first(&plan, dev)? else {
        return Ok(());
    };
    #[cfg(feature = "notifications")]
    let Some((clicks, entry)) = register_clicks(&app, &plan, entry, flag)?
    else {
        return Ok(());
    };
    #[cfg(any(feature = "origin", feature = "commands"))]
    let commands = module_commands || row_commands;
    let answers = Answers::take(
        &mut app,
        #[cfg(feature = "app-code")]
        code,
    )?;
    let collected =
        matches!(&app.payload, Some(api::Payload::Providers(data)) if data.collection.is_some());
    let dev_nav = (dev && plan.router.is_some())
        .then(|| data_dir(&app).ok())
        .flatten();
    #[cfg_attr(not(feature = "script-actor"), allow(unused_variables))]
    let actor = answers.link(&mut calls, &plan, dev_nav, collected, &mut app.images)?;
    // All text of the process sees the fonts, so they enter it after the last refusal. GTK
    // refuses without a display.
    let fonts = || open_fonts(&plan, folder);
    #[cfg(feature = "origin")]
    if let Some(envelope) = api::origin::collection(&app)? {
        fonts()?;
        let mut options = Options::collection(&app.id, commands, &plan, dev);
        if LINKED_MOTION {
            options.play(&plan);
        }
        options.entry = entry;
        options.size = size;
        options.hint_delays = app.hint_delays;
        #[cfg(feature = "surfaces")]
        {
            options.surfaces = surface::App::new(&app);
        }
        options.editors = editors;
        #[cfg(feature = "notifications")]
        {
            options.reminders = clicks;
        }
        #[cfg(all(feature = "notifications", feature = "tray"))]
        {
            options.badges = badges;
        }
        return window(app.name.clone(), options, move |font, channels| {
            origin::run::<LINKED_MOTION>(
                data_dir(&app)?,
                app,
                envelope,
                catalogue,
                font,
                channels,
                dev,
                Some(Box::new(move |_, input| {
                    let calls = script::CollectionCalls::linked(calls, input);
                    #[cfg(feature = "script-actor")]
                    if let Some(actor) = actor {
                        return Ok(calls.keeping(actor));
                    }
                    Ok(calls)
                })),
            )
        });
    }
    #[cfg(not(feature = "origin"))]
    if matches!(&app.payload, Some(api::Payload::Providers(data)) if data.collection.is_some()) {
        return Err(
            "Linux module presenter lacks the app's collection. Link it with the `origin` feature."
                .into(),
        );
    }
    use api::Transport;
    let transport = linked_transport(&app, &plan)?;
    fonts()?;
    let options = Options {
        settings: settings::open(&plan, || data_dir(&app)),
        #[cfg(feature = "notifications")]
        reminders: clicks,
        #[cfg(all(feature = "notifications", feature = "tray"))]
        badges,
        #[cfg(feature = "commands")]
        commands: commands.then(|| commands::Policy::read(&plan)),
        #[cfg(feature = "commands")]
        slider: exact_core_plan::needs_slider(&plan),
        #[cfg(feature = "tray")]
        tray: tray::Spec::read(&app.id, &plan),
        #[cfg(feature = "surfaces")]
        surfaces: surface::App::new(&app),
        views,
        editors,
        before_unload: Rc::new(Cell::new(api::before_unload(&plan))),
        entry,
        size,
        dev,
        hint_delays: app.hint_delays,
        ..Options::of(&plan)
    }
    .linked_motion(&plan);
    let reorder = options.reorder;
    #[cfg(feature = "queries")]
    let supervisor = worker
        .map(|(file, needs)| calls.run_queries(file, needs))
        .transpose()?;
    let result = match transport {
        Transport::Offline => {
            let start = worker::work::<LINKED_MOTION, _, _>(plan, reorder, catalogue, move |_| {
                Ok((app.images, calls, ()))
            });
            window(app.name, options, start)
        }
        #[cfg(feature = "reads")]
        Transport::Reads => {
            let name = app.name.clone();
            let start = worker::work::<LINKED_MOTION, _, _>(plan, reorder, catalogue, move |_| {
                let reads = reads(&app)?;
                Ok((app.images, calls, reads))
            });
            window(name, options, start)
        }
        #[cfg(feature = "sends")]
        Transport::Sends => with_sends(app, plan, calls, catalogue, options),
        #[cfg(not(feature = "sends"))]
        _ => unreachable!("refused above"),
    };
    #[cfg(feature = "queries")]
    if let Some(supervisor) = supervisor {
        supervisor
            .join()
            .map_err(|_| "Linux query supervisor failed")?;
    }
    result
}

/// What hears the clicks on the app's reminders, if it answers any, and where the app opens. `None`
/// if a running copy has taken over.
#[cfg(feature = "notifications")]
fn register_clicks(
    app: &api::App,
    plan: &exact_plan::Plan,
    mut entry: LaunchUrl,
    flag: Option<std::ffi::OsString>,
) -> Result<Option<(Option<reminders::Clicks>, LaunchUrl)>, String> {
    let service = flag.is_some_and(|flag| flag == "--dbus");
    if exact_module_schema::local::answers_reminders(plan) {
        let receiver = reminders::Receiver::register(app, plan, &mut entry, service)?;
        return Ok(receiver.map(|receiver| (Some(reminders::Clicks::new(receiver)), entry)));
    }
    if service {
        return Err(
            "D-Bus activation requires a reminder with tapUrl or notificationclick.".into(),
        );
    }
    Ok(Some((None, entry)))
}

/// Opens the windows of an app with packages. `linked` makes what each of them links.
#[cfg(all(feature = "providers", feature = "commands"))]
pub(super) fn provider_windows<'a>(
    mut app: api::App,
    plan: exact_plan::Plan,
    linked: impl Fn() -> Result<Linked<'a>, String>,
    launch: Launch,
) -> Result<(), String> {
    let Launch {
        entry,
        dev,
        flag,
        folder,
        ..
    } = launch;
    admit(&mut app, &plan, &entry, dev)?;
    let transport = linked_transport(&app, &plan)?;
    #[cfg(feature = "queries")]
    let workers = match query_worker(&app, &plan, folder)? {
        Some(file) => {
            query_needs(&app)?;
            Some(QueryWorkers::new(&mut app, file))
        }
        None => None,
    };
    let connected = connect(&app, &plan, linked()?)?;
    #[cfg(feature = "app-code")]
    let code = AppLibrary::find(&app, folder)?;
    if flag.as_deref() == Some(std::ffi::OsStr::new("--verify")) {
        return entry::check_surfaces(&app);
    }
    let Some(entry) = entry.first(&plan, dev)? else {
        return Ok(());
    };
    #[cfg(feature = "notifications")]
    let Some((clicks, entry)) = register_clicks(&app, &plan, entry, flag)?
    else {
        return Ok(());
    };
    let answers = Answers::take(
        &mut app,
        #[cfg(feature = "app-code")]
        code,
    )?;
    open_fonts(&plan, folder)?;
    let nav = dev.then(|| data_dir(&app).ok()).flatten();
    #[cfg(feature = "notifications")]
    let clicked = reminders::Windows::new(clicks);
    // The status item belongs to the first window and shows the number that any window sets.
    #[cfg(all(feature = "notifications", feature = "tray"))]
    let (badge, badges) = {
        let (badge, badges) = unbounded();
        (badge, Cell::new(Some(badges)))
    };
    let first = Cell::new(Some(connected));
    let connected = |options: &mut Options| {
        let connected = first.take().map_or_else(
            || linked().and_then(|linked| connect(&app, &plan, linked)),
            Ok,
        );
        #[cfg(feature = "notifications")]
        {
            options.reminders = clicked.next(|| {
                let again = register_clicks(&app, &plan, LaunchUrl::default(), None);
                let again = again.inspect_err(|e| eprintln!("Reminders cannot open the app. {e}"));
                again.ok()??.0
            });
        }
        #[cfg(all(feature = "notifications", feature = "tray"))]
        {
            options.badges = badges.take();
        }
        connected.map(|connected| {
            options.views = connected.views;
            options.editors = connected.editors;
            #[cfg_attr(
                not(all(feature = "notifications", feature = "tray")),
                allow(unused_mut)
            )]
            let mut calls = connected.calls;
            #[cfg(all(feature = "notifications", feature = "tray"))]
            calls.tell_badges(badge.clone());
            calls
        })
    };
    #[cfg(feature = "collection-windows")]
    if api::origin::collection(&app)?.is_some() {
        return origin::several::run::<LINKED_MOTION>(
            data_dir(&app)?,
            app.clone(),
            &plan,
            vector::decode(&app)?,
            entry,
            dev,
            |options, images| {
                let calls = connected(options);
                if let Ok(calls) = &calls {
                    calls.install_decoders(images);
                }
                let (answers, nav) = (answers.clone(), nav.clone());
                Some(Box::new(move |plan, input| {
                    let mut calls = calls?;
                    let _actor = answers.link(&mut calls, plan, nav, true)?;
                    let calls = script::CollectionCalls::linked(calls, input);
                    #[cfg(feature = "script-actor")]
                    if let Some(actor) = _actor {
                        return Ok(calls.keeping(actor));
                    }
                    Ok(calls)
                }))
            },
        );
    }
    let prepare = |options: &mut Options| {
        let calls = connected(options);
        let (answers, nav) = (answers.clone(), nav.clone());
        #[cfg(feature = "queries")]
        let workers = workers.clone();
        move |plan: &exact_plan::Plan, images: &mut api::Images| {
            let mut calls = calls?;
            let _ = answers.link(&mut calls, plan, nav, false, images)?;
            #[cfg(feature = "queries")]
            if let Some(workers) = workers {
                workers.start(|file, needs| Ok(((), calls.run_queries(file, needs)?)))?;
            }
            Ok::<_, String>(calls)
        }
    };
    let result = match transport {
        api::Transport::Offline => windows::sessions::<LINKED_MOTION, _, _, _>(
            &app,
            vector::decode(&app)?,
            plan.clone(),
            entry,
            dev,
            |options, _, _, _| {
                let open = prepare(options);
                move |plan: &exact_plan::Plan, images: &mut api::Images| {
                    Ok((open(plan, images)?, ()))
                }
            },
        ),
        #[cfg(feature = "reads")]
        api::Transport::Reads => {
            data::read_windows::<LINKED_MOTION, _, _>(&app, plan.clone(), entry, dev, prepare)
        }
        #[cfg(feature = "sends")]
        api::Transport::Sends => {
            data::send_windows::<LINKED_MOTION, _, _>(&app, plan.clone(), entry, dev, prepare)
        }
        #[cfg(not(feature = "sends"))]
        _ => unreachable!("refused above"),
    };
    #[cfg(feature = "queries")]
    if let Some(workers) = workers {
        workers.join()?;
    }
    result
}

pub fn run<const MOTION: bool, H: Http + 'static>(
    provider: api::Provider,
    open: impl FnOnce(&api::App) -> Result<H, String> + Send + 'static,
) -> Result<(), String> {
    let Some((bundle, dev, entry)) = package_for::<MOTION>(provider)? else {
        return Ok(());
    };
    let (app, plan) = bundle.open::<MOTION>(provider, dev, &entry)?;
    let Some(entry) = entry.first(&plan, dev)? else {
        return Ok(());
    };
    #[cfg(feature = "commands")]
    if provider.base() == api::Provider::Commands {
        return windows::run::<MOTION, _>(app, plan, entry, dev, |_| Ok(()));
    }
    show::<MOTION, H>(app, plan, entry, dev, open)
}

/// Embed the presenter around an in-process application and its own
/// provider. Installed executables enter through `run` and validate the package.
pub fn present<H: Http + 'static>(
    app: api::App,
    plan: exact_plan::Plan,
    dev: bool,
    open: impl FnOnce(&api::App) -> Result<H, String> + Send + 'static,
) -> Result<(), String> {
    show::<false, H>(app, plan, LaunchUrl::default(), dev, open)
}

pub(super) fn show<const MOTION: bool, H: Http + 'static>(
    app: api::App,
    plan: exact_plan::Plan,
    entry: LaunchUrl,
    dev: bool,
    open: impl FnOnce(&api::App) -> Result<H, String> + Send + 'static,
) -> Result<(), String> {
    let catalogue = vector::decode(&app)?;
    let mut options = Options::single(&app, &plan, entry, dev);
    options.motion::<MOTION>(&plan);
    #[cfg(feature = "wayland-desktop")]
    if direct::try_root::<MOTION>(&options.entry, dev) {
        options.prepare_direct(&plan, &app.id);
        let id = options.direct_id.as_ref();
        options.first = id.and_then(|_| direct::First::lower(&plan));
    }
    let name = app.name.clone();
    let start = worker::work::<MOTION, _, H>(plan, options.reorder, catalogue, move |_| {
        let http = open(&app)?;
        Ok((app.images, (), http))
    });
    window(name, options, start)
}

#[cfg(all(test, feature = "notifications"))]
#[cfg_attr(not(feature = "clipboard"), allow(dead_code))]
#[path = "reminder_click_tests.rs"]
mod reminder_click_tests;

#[cfg(all(test, feature = "clipboard"))]
#[path = "start_tests.rs"]
mod tests;
