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
    verify_at(app, library_path()?)
}

/// Checks the library at `path` against the package, which must name one.
pub(super) fn verify_at(app: &api::App, path: std::path::PathBuf) -> Result<Library, String> {
    let code = app
        .app_code
        .as_ref()
        .ok_or("Missing compiled app code metadata")?;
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
    let Some((bundle, dev, entry)) = query_package(provider)? else {
        return Ok(());
    };
    let file = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name(api::live::FILE);
    let (app, plan) = bundle.decode(|data| api::live::decode(data, &file, provider))?;
    let library = verify_and_digest(&app)?;
    if dev && !app.dev {
        return Err("wrong Linux query launch mode".into());
    }
    #[cfg(feature = "query-files")]
    let app = start::query_pictures(app, &plan)?;
    entry.admit(&plan)?;
    present_queries::<HTTP>(app, plan, entry, dev, library, file)
}

#[cfg(all(feature = "queries", feature = "app-code"))]
fn query_package(
    provider: api::Provider,
) -> Result<Option<(entry::Package, bool, LaunchUrl)>, String> {
    #[cfg(all(feature = "query-clock", feature = "commands"))]
    if provider == api::Provider::QueryCommands {
        return entry::package_for::<{ start::QUERY_MOTION }>(provider);
    }
    entry::package_for::<false>(provider)
}

/// The windows of an app whose sources are in compiled code and in the query worker `file`.
#[cfg(all(feature = "queries", feature = "app-code"))]
fn present_queries<const HTTP: bool>(
    app: api::App,
    plan: Plan,
    entry: LaunchUrl,
    dev: bool,
    (digest, path): Library,
    file: std::path::PathBuf,
) -> Result<(), String> {
    let http = HTTP && app.app_code.as_ref().is_some_and(|c| c.http);
    let dev_nav = (dev && plan.router.is_some())
        .then(|| data_dir(&app).ok())
        .flatten();
    let identity = AppIdentity::new(&app.id, app.dev);
    let beside = move |queries, plan: &Plan| {
        let app_code = AppCode::open_file(&path, Some(digest), plan, http, identity.clone())?
            .with_dev_nav(dev_nav.clone());
        Ok::<_, String>(QueriesWithAppCode { app_code, queries })
    };
    #[cfg(all(feature = "query-clock", feature = "commands"))]
    if app.provider(&plan) == api::Provider::QueryCommands {
        let Some(entry) = entry.first(&plan, dev)? else {
            return Ok(());
        };
        return start::query_windows(app, plan, entry, dev, file, beside);
    }
    let catalogue = vector::decode(&app)?;
    let (queries, supervisor) = crate::live::Queries::start(file, start::query_needs(&app)?)?;
    let calls = beside(queries, &plan)?;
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
    let connect: script::Connections = Box::new(move |plan: &Plan, input| {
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
    #[cfg(feature = "collection-windows")]
    if api::opens_windows(plan.plan()) {
        return origin::several::run::<MOTION>(
            data_dir(&app)?,
            app,
            plan.plan(),
            catalogue,
            entry,
            dev,
            |_, _| Some(connect.again()),
        );
    }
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

    /// Answers `line()` with what `write` kept, and runs until its window closes.
    #[cfg(feature = "queries")]
    const WORKER: &str = r#"#!/bin/sh
line='EMPTY'
while read -r call; do
  key=$(printf %s "$call" | sed 's/.*"key":\([0-9]*\).*/\1/')
  case "$call" in
    *'"line"'*) reply=$line;;
    *'"write"'*) line='KEPT'; reply='DONE';;
    *) exit 1;;
  esac
  printf 'exact-carrier %s\n' "$(printf %s "$reply" | sed "s/KEY/$key/")"
done
"#;

    /// Opens the app of `source` with an app.rs and a query worker.
    #[cfg(feature = "queries")]
    fn open_queries(root: &std::path::Path, source: &str, name: String) -> Result<(), String> {
        use exact_plan::Value;
        use std::os::unix::fs::PermissionsExt;
        let path = |name: &str| root.join(name);
        let named = r#"{"app":{"id":"org.example.lines","name":"Lines"}}"#;
        std::fs::write(path("app.json"), named).unwrap();
        std::fs::write(path("app.contract"), source).unwrap();
        std::fs::write(path("app.rs"), GREETER).unwrap();
        let reply = |value: Value| {
            let reply = exact_engine_api::Reply::Called(Ok(value.to_bytes()));
            let answer = exact_engine_carrier::Answered { key: 7, reply };
            let answer = serde_json::to_string(&answer).unwrap();
            assert!(answer.contains("\"key\":7"), "{answer}");
            answer.replace("\"key\":7", "\"key\":KEY")
        };
        let script = WORKER
            .replace("EMPTY", &reply(Value::str("Empty")))
            .replace("KEPT", &reply(Value::str("Kept")))
            .replace("DONE", &reply(Value::Bool(true)));
        let worker = path(api::live::FILE);
        std::fs::write(&worker, script).unwrap();
        std::fs::set_permissions(&worker, std::fs::Permissions::from_mode(0o700)).unwrap();
        let plan = contract::compile_path(&path("app.contract")).unwrap();
        let (code, library) = built(root, &plan)?;
        let app = api::live::product_with_app_code(root, &plan, false, "sample", code, None);
        let mut app = app.map_err(String::from)?;
        app.name = name;
        let provider = app.provider(&plan);
        let linked = entry::protocol(provider);
        for (part, repair) in api::live::window_parts(&app, &plan) {
            assert!(linked.contains(part), "{repair}");
        }
        api::live::seal(&mut app, &plan, &worker)?;
        let (app, plan) = api::live::decode(&api::encode(&app, &plan)?, &worker, provider)?;
        present_queries::<false>(app, plan, LaunchUrl::default(), false, library, worker)
    }

    #[cfg(feature = "queries")]
    const LINES: &str = r#"component App:
  resource greeting = greeting() as shape string
  resource line = line() as shape string
  mutation sent as shape bool refreshes line
  action send:
    send sent = write("Kept")
  view:
    column width=300 height=300:
      text greeting
      text line
      button "Send" press=send width=80
"#;

    #[cfg(feature = "queries")]
    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn compiled_code_answers_beside_rust_queries() {
        let name = "app_code::tests::compiled_code_answers_beside_rust_queries";
        let root = tempfile::tempdir().unwrap();
        let hand = async {
            let hand = layers::tests::Hand::opened("Hello from app.rs").await;
            hand.shows("Empty").await;
            hand.click("1", "Send").await;
            hand.shows("Kept").await;
            hand.0.close();
        };
        layers::tests::alone(name, hand, |name| open_queries(root.path(), LINES, name));
    }

    #[cfg(all(feature = "query-motion", feature = "reads"))]
    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn compiled_code_and_rust_queries_share_a_window_with_requests_and_motion() {
        use std::{
            io::{BufRead, BufReader, Write},
            sync::mpsc,
        };
        let name = "app_code::tests::compiled_code_and_rust_queries_share_a_window_with_requests_and_motion";
        let server = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let origin = format!("http://{}", server.local_addr().unwrap());
        let source = LINES
            .replace(
                "component App:\n",
                &format!("source person() -> string:\n  url \"{origin}/person\"\ncomponent App:\n  state away = false\n  resource person = person() as shape string\n  action leave:\n    away = true\n"),
            )
            + "      button \"Leave\" press=leave width=80\n      text person opacity=(away ? 0 : 1) transition=\"opacity 1s linear\"\n"
            + &format!("      image \"{origin}/ada.png\" width=8 height=8 alt=\"Ada\"\n");
        let root = tempfile::tempdir().unwrap();
        let hand = async {
            gtk4::Settings::default()
                .unwrap()
                .set_gtk_enable_animations(true);
            let hand = layers::tests::Hand::opened("Hello from app.rs").await;
            hand.shows("Empty").await;
            hand.shows("Ada").await;
            hand.click("1", "Send").await;
            hand.shows("Kept").await;
            let person = layers::tests::labelled(hand.0.upcast_ref(), "Ada").unwrap();
            // The text or a box around it fades.
            let shown = || {
                std::iter::successors(Some(person.clone()), |w| w.parent())
                    .map(|w| w.opacity())
                    .fold(1., f64::min)
            };
            assert_eq!(shown(), 1.);
            hand.click("1", "Leave").await;
            let mut between = 0;
            for _ in 0..500 {
                match shown() {
                    0. => break,
                    now => between += usize::from((0.2..0.8).contains(&now)),
                }
                glib::timeout_future(std::time::Duration::from_millis(20)).await;
            }
            assert_eq!(shown(), 0.);
            assert!(between > 2, "the text jumped to its end");
            hand.0.close();
        };
        layers::tests::alone(name, hand, |name| {
            let mut picture = Vec::new();
            let mut writer = png::Encoder::new(&mut picture, 1, 1)
                .write_header()
                .unwrap();
            writer.write_image_data(&[9]).unwrap();
            writer.finish().unwrap();
            let (asked, paths) = mpsc::channel();
            std::thread::spawn(move || {
                for stream in server.incoming() {
                    let mut stream = stream.unwrap();
                    let mut lines = BufReader::new(&stream).lines().map(Result::unwrap);
                    let first = lines.next().unwrap();
                    lines.find(|line| line.is_empty()).unwrap();
                    let (kind, body): (_, &[u8]) = match first.contains("/ada.png") {
                        true => ("image/png", &picture),
                        false => ("application/json", b"\"Ada\""),
                    };
                    let length = body.len();
                    write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n").unwrap();
                    stream.write_all(body).unwrap();
                    let _ = asked.send(first);
                }
            });
            open_queries(root.path(), &source, name)?;
            let mut paths: Vec<_> = paths.try_iter().collect();
            paths.sort();
            assert_eq!(paths, ["GET /ada.png HTTP/1.1", "GET /person HTTP/1.1"]);
            Ok(())
        });
    }
}
