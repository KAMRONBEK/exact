//! Connect compiled app code (`app.rs`, `app.c`) to GTK presenters (LLP 1279).
use super::*;
use crate::app_code::{AppCode, AppIdentity};
#[cfg(all(feature = "app-code-direct", feature = "commands"))]
use crate::{app_code::ScriptWithAppCode, worker::Requests};
use exact_plan::Plan;
#[cfg(all(feature = "app-code-direct", feature = "commands"))]
use std::path::PathBuf;

fn library_path() -> Result<std::path::PathBuf, String> {
    Ok(std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name(api::app_code::FILE))
}

pub(super) fn verify_and_digest(app: &api::App) -> Result<Library, String> {
    let code = app
        .app_code
        .as_ref()
        .ok_or("Missing compiled app code metadata")?;
    let path = library_path()?;
    code.check(&path)?;
    Ok((code.digest_bytes()?, path))
}

#[cfg(all(feature = "app-code", feature = "commands"))]
pub fn run<const HTTP: bool>() -> Result<(), String> {
    let provider = match HTTP {
        true => api::Provider::AppCodeHttp,
        false => api::Provider::AppCode,
    };
    let Some((bundle, dev, entry)) = entry::package_for::<true>(provider)? else {
        return Ok(());
    };
    let (app, plan) = bundle.decode(|data| api::app_code::decode_window::<true>(data, provider))?;
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--verify")
    {
        verify_and_digest(&app)?;
        return entry::check_surfaces(&app);
    }
    if dev && !app.dev {
        return Err("Use a development build for --dev".into());
    }
    entry.admit(&plan)?;
    let Some(entry) = entry.first(&plan, dev)? else {
        return Ok(());
    };
    let library = verify_and_digest(&app)?;
    present::<HTTP>(app, plan, entry, dev, library, Default::default())
}

/// The digest and the file of an app's compiled library.
pub(super) type Library = ([u8; 32], std::path::PathBuf);

/// The windows of an app whose sources are all in compiled code.
#[cfg(all(feature = "app-code", feature = "commands"))]
pub(super) fn present<const HTTP: bool>(
    app: api::App,
    plan: Plan,
    entry: LaunchUrl,
    dev: bool,
    (digest, path): Library,
    release: windows::Release,
) -> Result<(), String> {
    let dev_nav = (dev && plan.router.is_some())
        .then(|| data_dir(&app).ok())
        .flatten();
    let identity = AppIdentity::new(&app.id, app.dev);
    let open = move |plan: &Plan| {
        let opened = AppCode::open_file(&path, Some(digest), plan, HTTP, identity.clone())?;
        Ok(opened.with_dev_nav(dev_nav.clone()))
    };
    windows::run_as::<true, _>(app, plan, entry, dev, release, open)
}

#[cfg(all(feature = "app-code-direct", feature = "commands"))]
pub fn run_script<const HTTP: bool, S: Requests + Default>() -> Result<(), String> {
    let provider = match HTTP {
        true => api::Provider::ScriptAppCodeHttp,
        false => api::Provider::ScriptAppCode,
    };
    let Some((bundle, dev, entry)) = entry::package_for::<true>(provider)? else {
        return Ok(());
    };
    let (app, plan) =
        bundle.decode(|data| api::app_code::decode_script_window::<true>(data, provider, HTTP))?;
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--verify")
    {
        verify_and_digest(&app)?;
        return entry::check_surfaces(&app);
    }
    if dev && !app.dev {
        return Err("Use a development build for --dev".into());
    }
    entry.admit(&plan)?;
    let Some(entry) = entry.first(&plan, dev)? else {
        return Ok(());
    };
    let library = verify_and_digest(&app)?;
    present_script::<HTTP, S>(app, plan, entry, dev, library, Default::default())
}

/// The windows of an app whose sources are in compiled code and in app.ts.
#[cfg(all(feature = "app-code-direct", feature = "commands"))]
pub(super) fn present_script<const HTTP: bool, S: Requests + Default>(
    mut app: api::App,
    plan: Plan,
    entry: LaunchUrl,
    dev: bool,
    (digest, path): Library,
    release: windows::Release,
) -> Result<(), String> {
    let code_http = app.app_code.as_ref().is_some_and(|c| c.http);
    let Some(api::Payload::Script(module)) = app.payload.take() else {
        return Err("Missing app.ts module".into());
    };
    let folder: Result<PathBuf, String> = data_dir(&app);
    let dev_nav = (dev && plan.router.is_some())
        .then(|| folder.as_ref().ok().cloned())
        .flatten();
    let identity = AppIdentity::new(&app.id, app.dev);
    let open = move |plan: &Plan| {
        let app_code = AppCode::open_file(
            &path,
            Some(digest),
            plan,
            HTTP && code_http,
            identity.clone(),
        )?
        .with_dev_nav(dev_nav.clone());
        let files = S::default();
        files.keep(folder.clone());
        ScriptWithAppCode::open(app_code, plan.clone(), module.clone(), files)
    };
    windows::run_as::<true, _>(app, plan, entry, dev, release, open)
}

#[cfg(all(feature = "queries", feature = "app-code"))]
struct QueriesWithAppCode {
    app_code: AppCode,
    queries: crate::live::Queries,
}

#[cfg(all(feature = "queries", feature = "app-code"))]
impl std::panic::UnwindSafe for QueriesWithAppCode {}

#[cfg(all(feature = "queries", feature = "app-code"))]
impl crate::Calls for QueriesWithAppCode {
    fn cancellable() -> bool {
        true
    }

    fn cancel(&mut self, key: u64) {
        self.app_code.cancel(key);
        self.queries.cancel(key);
    }

    fn call_bytes(
        &mut self,
        source: &str,
        args: &[u8],
        answer: crate::Answer,
    ) -> Option<crate::Answer> {
        self.app_code.call_bytes(source, args, answer)
    }

    fn poll(&mut self) {
        self.app_code.poll();
    }

    fn poll_frame(&mut self) {
        self.app_code.poll_frame();
    }

    fn has_pending_latest_streams(&self) -> bool {
        self.app_code.has_pending_latest_streams()
    }

    fn dev_nav_dir(&self) -> Option<&std::path::Path> {
        self.app_code.dev_nav_dir()
    }

    #[cfg(feature = "app-code-life")]
    fn window_active(&mut self, active: bool) {
        self.app_code.window_active(active);
    }

    fn attach_platform_main(&self, hook: crate::app_code::DesktopPlatformMainHook) {
        self.app_code.attach_platform_main(hook);
    }

    fn call(&mut self, source: &str, args: &[exact_plan::Value], answer: crate::Answer) {
        self.queries.call(source, args, answer);
    }
}

/// Runs a Linux Rust-queries host (`rust.module.package`) combined with compiled app code.
#[cfg(all(feature = "queries", feature = "app-code"))]
pub fn run_queries<const HTTP: bool>(provider: api::Provider) -> Result<(), String> {
    let Some((bundle, dev, entry)) = entry::package_for::<false>(provider)? else {
        return Ok(());
    };
    let file = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name(api::live::FILE);
    let (mut app, plan) = bundle.decode(|data| api::live::decode(data, &file, provider))?;
    let (digest, lib_path) = verify_and_digest(&app)?;
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--verify")
    {
        return entry::check_surfaces(&app);
    }
    if dev && !app.dev {
        return Err("wrong Linux query launch mode".into());
    }
    entry.admit(&plan)?;
    let code_http = HTTP && app.app_code.as_ref().is_some_and(|c| c.http);
    #[cfg(all(feature = "query-clock", feature = "commands"))]
    if provider == api::Provider::QueryCommands {
        let Some(entry) = entry.first(&plan, dev)? else {
            return Ok(());
        };
        let supervisors = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let started = supervisors.clone();
        let images = std::mem::take(&mut app.images);
        let asks = app.clone();
        app.images = images;
        let identity = AppIdentity::new(&app.id, app.dev);
        let result = windows::run::<false, _>(app, plan, entry, dev, move |plan| {
            let needs = start::query_needs(&asks)?;
            let (queries, supervisor) = crate::live::Queries::start(file.clone(), needs)?;
            let app_code =
                AppCode::open_file(&lib_path, Some(digest), plan, code_http, identity.clone())?;
            let mut started = started.lock().unwrap();
            started.retain(|s: &std::thread::JoinHandle<()>| !s.is_finished());
            started.push(supervisor);
            Ok(QueriesWithAppCode { app_code, queries })
        });
        for supervisor in supervisors.lock().unwrap().drain(..) {
            supervisor
                .join()
                .map_err(|_| "Linux query supervisor failed")?;
        }
        return result;
    }
    let catalogue = vector::decode(&app)?;
    let app_code = AppCode::open_file(
        &lib_path,
        Some(digest),
        &plan,
        code_http,
        AppIdentity::new(&app.id, app.dev),
    )?;
    let (queries, supervisor) = crate::live::Queries::start(file, start::query_needs(&app)?)?;
    let calls = QueriesWithAppCode { app_code, queries };
    let result = facts::resource_window(app, plan, entry, dev, catalogue, calls);
    supervisor
        .join()
        .map_err(|_| "Linux query supervisor failed")?;
    result
}

/// Runs a Linux device-local collection with compiled app code (and optional `app.ts`).
#[cfg(all(feature = "origin", feature = "app-code"))]
pub fn run_origin<const MOTION: bool, const HTTP: bool>(commands: bool) -> Result<(), String> {
    let provider = if cfg!(feature = "script") {
        #[cfg(feature = "script")]
        {
            if cfg!(feature = "script-actor") {
                #[cfg(feature = "script-actor")]
                {
                    api::Provider::OriginScriptActor
                }
                #[cfg(not(feature = "script-actor"))]
                unreachable!()
            } else if HTTP {
                api::Provider::OriginScriptHttp
            } else {
                api::Provider::OriginScript
            }
        }
        #[cfg(not(feature = "script"))]
        unreachable!()
    } else if MOTION {
        api::MotionWindow::Origin.presenter(true)
    } else {
        api::Provider::origin(commands && cfg!(feature = "commands"))
    };
    let Some((bundle, dev, entry)) = entry::package_for::<MOTION>(provider)? else {
        return Ok(());
    };
    #[cfg_attr(not(feature = "app-code-direct"), allow(unused_mut))]
    let (mut app, plan) =
        bundle.decode(|bytes| api::origin::decode_app_code::<MOTION>(bytes, HTTP))?;
    let (digest, path) = verify_and_digest(&app)?;
    let code_http = app.app_code.as_ref().is_some_and(|c| c.http);
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--verify")
    {
        return entry::check_surfaces(&app);
    }
    entry.admit(plan.plan())?;
    if dev && !app.dev {
        return Err("wrong Linux host or launch mode".into());
    }
    let Some(entry) = entry.first(plan.plan(), dev)? else {
        return Ok(());
    };
    let catalogue = vector::decode(&app)?;
    let mut options = Options::collection(&app.id, commands, plan.plan(), dev);
    options.entry = entry;
    options.hint_delays = app.hint_delays;
    if MOTION {
        options.play(plan.plan());
    }
    #[cfg(feature = "surfaces")]
    {
        options.surfaces = surface::App::new(&app);
    }
    #[cfg(feature = "script-actor")]
    let client = script::actor::Client::take(&mut app)?;
    #[cfg(all(feature = "app-code-direct", not(feature = "script-actor")))]
    let module = match &mut app.payload {
        Some(api::Payload::DeviceScript(_, module)) => Some(std::mem::take(module)),
        _ => None,
    };
    #[cfg(not(feature = "script-actor"))]
    let folder = data_dir(&app);
    let identity = AppIdentity::new(&app.id, app.dev);
    let connect: script::Connect = Box::new(move |plan, input| {
        let app_code = AppCode::open_file(
            &path,
            Some(digest),
            plan,
            HTTP && code_http,
            identity.clone(),
        )?;
        #[cfg(feature = "script-actor")]
        return client.collect_beside(app_code, plan, input);
        #[cfg(all(feature = "app-code-direct", not(feature = "script-actor")))]
        if let Some(module) = module {
            #[cfg(feature = "app-http")]
            let calls: Box<dyn crate::Calls + Send> = if HTTP {
                let files = std::sync::Arc::<crate::app_files::AppFiles>::default();
                crate::worker::Requests::keep(&files, folder);
                Box::new(crate::app_code::ScriptWithAppCode::open(
                    app_code,
                    plan.clone(),
                    module,
                    files,
                )?)
            } else {
                Box::new(crate::app_code::ScriptWithAppCode::open(
                    app_code,
                    plan.clone(),
                    module,
                    (),
                )?)
            };
            #[cfg(not(feature = "app-http"))]
            let calls: Box<dyn crate::Calls + Send> = {
                let _ = folder;
                Box::new(crate::app_code::ScriptWithAppCode::open(
                    app_code,
                    plan.clone(),
                    module,
                    (),
                )?)
            };
            return Ok(script::CollectionCalls::app_code(calls, input));
        }
        #[cfg(not(feature = "script-actor"))]
        {
            let _ = folder;
            Ok(script::CollectionCalls::app_code(Box::new(app_code), input))
        }
    });
    window(app.name.clone(), options, move |font, channels| {
        origin::run::<MOTION>(
            data_dir(&app)?,
            app,
            plan,
            catalogue,
            font,
            channels,
            dev,
            Some(connect),
        )
    })
}

#[cfg(all(test, feature = "commands"))]
pub(super) mod tests {
    use super::*;

    /// Answers `greeting()`.
    pub const GREETER: &str = r#"use exact_app::Error;
#[derive(Default)]
struct Notes;
exact_app::export!(Notes: greeting);
impl Notes {
    async fn greeting(&self) -> Result<String, Error> { Ok("Hello from app.rs".into()) }
}
"#;

    /// Build the app.rs of `root`, which answers `greeting()`, to the library beside it.
    pub fn built(
        root: &std::path::Path,
        plan: &Plan,
    ) -> Result<(api::app_code::AppCode, Library), String> {
        use exact_library_build::{build_shared, Host};
        let manifest = std::fs::read(root.join("app.json")).unwrap();
        let plans = contract::app_code_plans(root, Some(plan), Some("linux"))?;
        let library = root.join(api::app_code::FILE);
        build_shared(
            root,
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."),
            &root.join("build"),
            Host::Linux,
            exact_toolchain_api::TARGET,
            &serde_json::from_slice(&manifest).unwrap(),
            Some(&plans),
            false,
            &library,
        )?;
        let mut code = api::app_code::AppCode::new(false, vec!["greeting".into()]);
        code.seal(&library)?;
        let digest = code.digest_bytes()?;
        Ok((code, (digest, library)))
    }
}
