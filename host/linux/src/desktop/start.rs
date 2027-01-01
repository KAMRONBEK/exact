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
const QUERY_MOTION: bool = cfg!(feature = "query-motion");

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
    query_windows(app, plan, entry, dev, file)
}

#[cfg(all(feature = "query-clock", feature = "commands"))]
pub(super) fn query_windows(
    mut app: api::App,
    plan: exact_plan::Plan,
    entry: LaunchUrl,
    dev: bool,
    file: std::path::PathBuf,
) -> Result<(), String> {
    let transport = linked_transport(&app, &plan)?;
    let supervisors = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let started = supervisors.clone();
    // What a worker may ask for does not depend on the pictures, which can be large.
    let images = std::mem::take(&mut app.images);
    let asks = app.clone();
    app.images = images;
    let open = move || {
        let needs = query_needs(&asks)?;
        let (calls, supervisor) = crate::live::Queries::start(file.clone(), needs)?;
        let mut started = started.lock().unwrap();
        started.retain(|s: &std::thread::JoinHandle<()>| !s.is_finished());
        started.push(supervisor);
        Ok(calls)
    };
    let result = match transport {
        api::Transport::Offline => {
            windows::run::<QUERY_MOTION, _>(app, plan, entry, dev, move |_| open())
        }
        #[cfg(feature = "reads")]
        api::Transport::Reads => data::read_windows::<QUERY_MOTION, _>(app, plan, entry, dev, open),
        #[cfg(feature = "sends")]
        api::Transport::Sends => data::send_windows::<QUERY_MOTION, _>(app, plan, entry, dev, open),
        #[cfg(not(feature = "sends"))]
        _ => unreachable!("refused above"),
    };
    for supervisor in supervisors.lock().unwrap().drain(..) {
        supervisor
            .join()
            .map_err(|_| "Linux query supervisor failed")?;
    }
    result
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
fn query_pictures(mut app: api::App, plan: &exact_plan::Plan) -> Result<api::App, String> {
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
    let provider = api::Provider::Providers;
    let Some((bundle, dev, entry)) = package_for::<false>(provider)? else {
        return Ok(());
    };
    let (app, plan) = bundle.decode(|data| api::providers::decode(data, identity))?;
    let launch = Launch {
        entry,
        dev,
        flag: std::env::args_os().nth(1),
        ..Default::default()
    };
    show_providers(app, plan, linked, launch)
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
    let data = data_dir(&app).ok();
    #[cfg(feature = "queries")]
    api::live::open_pictures(&mut app, &plan, data);
    #[cfg(not(feature = "queries"))]
    app.images.open_saved(&plan, data);
    entry.check(&plan)?;
    if dev && !app.dev {
        return Err("wrong Linux module launch mode".into());
    }
    let catalogue = vector::decode(&app)?;
    #[cfg(feature = "queries")]
    let worker = {
        let file = match folder {
            Some(folder) => folder.join(api::live::FILE),
            None => std::env::current_exe()
                .map_err(|e| e.to_string())?
                .with_file_name(api::live::FILE),
        };
        match api::live::beside_modules(&app, &plan, &file)? {
            true => Some((file, query_needs(&app)?)),
            false => None,
        }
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
    calls.install_decoders(&mut app.images);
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
    let app_code_lib = if let Some(code) = &app.app_code {
        let path = match folder {
            Some(folder) => folder.join(api::app_code::FILE),
            None => std::env::current_exe()
                .map_err(|e| e.to_string())?
                .with_file_name(api::app_code::FILE),
        };
        code.check(&path)?;
        Some((code.digest_bytes()?, path, code.http))
    } else {
        None
    };
    if flag.as_deref() == Some(std::ffi::OsStr::new("--verify")) {
        return entry::check_surfaces(&app);
    }
    let Some(entry) = entry.first(&plan, dev)? else {
        return Ok(());
    };
    #[cfg(feature = "notifications")]
    let (receiver, entry) = {
        let mut entry = entry;
        let service = flag.is_some_and(|flag| flag == "--dbus");
        let receiver = if exact_module_schema::local::answers_reminders(&plan) {
            let Some(receiver) = reminders::Receiver::register(&app, &plan, &mut entry, service)?
            else {
                return Ok(());
            };
            Some(receiver)
        } else if service {
            return Err(
                "D-Bus activation requires a reminder with tapUrl or notificationclick.".into(),
            );
        } else {
            None
        };
        (receiver, entry)
    };
    #[cfg(any(feature = "origin", feature = "commands"))]
    let commands = module_commands || row_commands;
    #[cfg(feature = "script-actor")]
    let mut client = (!app.data_actor.is_empty())
        .then(|| script::actor::Client::take(&mut app))
        .transpose()?;
    #[cfg(feature = "script-actor")]
    let collected =
        matches!(&app.payload, Some(api::Payload::Providers(data)) if data.collection.is_some());
    #[cfg(feature = "script-actor")]
    let (keeps_client, mut actor) = (client.is_some(), None);
    #[cfg(not(feature = "script-actor"))]
    let keeps_client = false;
    #[cfg(feature = "app-code")]
    let beside_code = app_code_lib.is_some();
    #[cfg(not(feature = "app-code"))]
    let beside_code = false;
    #[cfg(feature = "script-actor")]
    if let Some(client) = client.take_if(|_| !beside_code) {
        let keep = client.keep();
        actor = client.link(&mut calls, &plan, keep, collected)?;
    }
    #[cfg(not(feature = "script-actor"))]
    let _ = beside_code;
    #[cfg(feature = "app-code")]
    #[cfg_attr(not(feature = "script"), allow(unused_variables))]
    let opened_app_code = if let Some((digest, path, code_http)) = app_code_lib {
        let dev_nav = (dev && plan.router.is_some())
            .then(|| data_dir(&app).ok())
            .flatten();
        let app_code = crate::app_code::AppCode::open_file(
            &path,
            Some(digest),
            &plan,
            cfg!(feature = "app-code-http") && code_http,
            crate::app_code::AppIdentity::new(&app.id, app.dev),
        )?
        .with_dev_nav(dev_nav);
        #[cfg(all(feature = "script-actor", feature = "app-code-direct"))]
        if let Some(client) = client.take() {
            let keep = app_code.lending(client.keep());
            actor = client.link(&mut calls, &plan, keep, collected)?;
        }
        #[cfg(feature = "script")]
        if let Some(api::Payload::Providers(data)) = &app.payload {
            if let Some(module) = data.module.as_ref().filter(|_| !keeps_client) {
                #[cfg(feature = "app-code-direct")]
                calls.run_script_with_libraries(&plan, module.clone(), app_code.libraries())?;
                #[cfg(not(feature = "app-code-direct"))]
                calls.run_script(&plan, module.clone())?;
            }
        }
        calls.run_app_code(app_code);
        true
    } else {
        false
    };
    #[cfg(all(not(feature = "app-code"), feature = "script"))]
    let opened_app_code = false;
    #[cfg(feature = "script")]
    if !opened_app_code && !keeps_client {
        if let Some(api::Payload::Providers(data)) = &app.payload {
            if let Some(module) = &data.module {
                calls.run_script(&plan, module.clone())?;
            }
        }
    }
    // All text of the process sees the fonts, so they enter it after the last refusal. GTK
    // refuses without a display.
    let fonts = || {
        gtk4::init().map_err(|e| e.to_string())?;
        match folder {
            Some(folder) => fonts::register(&plan, folder),
            None => fonts::load(&plan),
        }
    };
    #[cfg(feature = "origin")]
    if let Some(envelope) = api::origin::collection(&app)? {
        fonts()?;
        let mut options = Options::collection(&app.id, commands, &plan, dev);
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
            options.reminders = receiver;
        }
        #[cfg(all(feature = "notifications", feature = "tray"))]
        {
            options.badges = badges;
        }
        return window(app.name.clone(), options, move |font, channels| {
            origin::run::<false>(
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
        reminders: receiver,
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
