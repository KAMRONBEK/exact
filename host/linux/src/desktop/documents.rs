//! Open one user-selected library per process and a store per window.
use super::*;
use std::path::PathBuf;

#[cfg(all(
    test,
    feature = "app-code",
    feature = "script-actor",
    not(feature = "app-code-direct")
))]
#[test]
fn a_presenter_without_app_code_direct_refuses_a_client() {
    let root = tempfile::tempdir().unwrap();
    let manifest = r#"{"app":{"id":"org.example.notes","name":"Notes"}}"#;
    std::fs::write(root.path().join("app.json"), manifest).unwrap();
    let plan = contract::compile("component App:\n  view:\n    text \"Notes\"\n").unwrap();
    let mut app = api::describe(root.path(), &plan, true).unwrap();
    app.data_actor = vec!["live".into()];
    let opened = open_app_code::<false, false>(app, plan, LaunchUrl::default(), true);
    let error = opened.unwrap_err();
    assert!(error.contains("`dataActor`"), "{error}");
}

#[cfg(all(test, feature = "documents"))]
#[path = "../../tests/desktop/stores.rs"]
mod tests;

#[cfg(feature = "documents")]
pub fn run<const MOTION: bool>() -> Result<(), String> {
    let provider = api::MotionWindow::Documents.presenter(MOTION);
    let Some((bundle, dev, entry)) = entry::package_for::<MOTION>(provider)? else {
        return Ok(());
    };
    let (app, plan) = bundle.decode(|data| api::script::decode_window::<MOTION>(data, provider))?;
    open::<MOTION>(app, plan, entry, dev)
}

#[cfg(feature = "documents")]
pub(super) fn open<const MOTION: bool>(
    app: api::App,
    plan: exact_plan::Plan,
    entry: LaunchUrl,
    dev: bool,
) -> Result<(), String> {
    app.check_client(cfg!(feature = "script-actor"))?;
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--verify")
    {
        return entry::check_surfaces(&app);
    }
    entry.admit(&plan)?;
    let Some(entry) = entry.first(&plan, dev)? else {
        return Ok(());
    };
    if app.dev != dev {
        return Err("Start development libraries with exact dev linux".into());
    }
    let library = if dev {
        let project = std::env::current_dir().map_err(|e| e.to_string())?;
        development(data_root()?, &project)?
    } else {
        let Some(path) = select_folder()? else {
            return Ok(());
        };
        path
    };
    present::<MOTION>(app, plan, entry, dev, library)
}

/// The windows of an app whose documents are in `library`.
#[cfg(feature = "documents")]
pub(super) fn present<const MOTION: bool>(
    mut app: api::App,
    plan: exact_plan::Plan,
    entry: LaunchUrl,
    dev: bool,
    library: PathBuf,
) -> Result<(), String> {
    #[cfg(feature = "script-actor")]
    let client = client(&mut app)?;
    let Some(api::Payload::Documents(binding, module)) = app.payload.take() else {
        return Err("Missing document binding".into());
    };
    #[cfg(feature = "script-actor")]
    if let Some(client) = client {
        return windows::run::<MOTION, _>(app, plan, entry, dev, move |plan| {
            let store = mount(library.clone(), plan, (*binding).clone(), LIBRARIES)?;
            client.clone().store(plan, store)
        });
    }
    windows::run::<MOTION, _>(app, plan, entry, dev, move |plan| {
        open_linked(
            library.clone(),
            plan.clone(),
            module.clone(),
            (*binding).clone(),
            LIBRARIES,
        )
    })
}

/// The client of `dataActor`, if the app keeps one.
#[cfg(feature = "script-actor")]
fn client(app: &mut api::App) -> Result<Option<script::actor::Client>, String> {
    let keeps = !app.data_actor.is_empty();
    keeps.then(|| script::actor::Client::take(app)).transpose()
}

#[cfg(feature = "app-code")]
pub fn run_app_code<const MOTION: bool, const HTTP: bool>() -> Result<(), String> {
    let provider = api::MotionWindow::Documents.presenter(MOTION);
    let Some((bundle, dev, entry)) = entry::package_for::<MOTION>(provider)? else {
        return Ok(());
    };
    let (app, plan) = bundle
        .decode(|data| api::app_code::decode_documents_window::<MOTION>(data, provider, HTTP))?;
    open_app_code::<MOTION, HTTP>(app, plan, entry, dev)
}

#[cfg(feature = "app-code")]
pub(super) fn open_app_code<const MOTION: bool, const HTTP: bool>(
    app: api::App,
    plan: exact_plan::Plan,
    entry: LaunchUrl,
    dev: bool,
) -> Result<(), String> {
    app.check_client(cfg!(feature = "script-actor"))?;
    if app.check_client(cfg!(feature = "app-code-direct")).is_err() {
        return Err("This Linux document presenter cannot keep the client of `dataActor` beside compiled code. Build it with the Cargo feature `app-code-direct`.".into());
    }
    let code = app
        .app_code
        .as_ref()
        .ok_or("Missing compiled app code metadata")?;
    let lib_path = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name(api::app_code::FILE);
    code.check(&lib_path)?;
    let digest = code.digest_bytes()?;
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--verify")
    {
        return entry::check_surfaces(&app);
    }
    entry.admit(&plan)?;
    let Some(entry) = entry.first(&plan, dev)? else {
        return Ok(());
    };
    if app.dev != dev {
        return Err("Start development libraries with exact dev linux".into());
    }
    let library = if dev {
        let project = std::env::current_dir().map_err(|e| e.to_string())?;
        development(data_root()?, &project)?
    } else {
        let Some(path) = select_folder()? else {
            return Ok(());
        };
        path
    };
    present_app_code::<MOTION, HTTP>(app, plan, entry, dev, library, (digest, lib_path))
}

/// The windows of an app with compiled app code, whose documents are in `library`.
#[cfg(feature = "app-code")]
pub(super) fn present_app_code<const MOTION: bool, const HTTP: bool>(
    mut app: api::App,
    plan: exact_plan::Plan,
    entry: LaunchUrl,
    dev: bool,
    library: PathBuf,
    (digest, lib_path): ([u8; 32], PathBuf),
) -> Result<(), String> {
    let code_http = HTTP && app.app_code.as_ref().is_some_and(|code| code.http);
    #[cfg(all(feature = "script-actor", feature = "app-code-direct"))]
    let client = client(&mut app)?;
    #[cfg_attr(not(feature = "app-code-direct"), allow(unused_variables))]
    let Some(api::Payload::Documents(binding, module)) = app.payload.take() else {
        return Err("Missing document binding".into());
    };
    let dev_nav = (dev && plan.router.is_some())
        .then(|| data_dir(&app).ok())
        .flatten();
    let identity = crate::app_code::AppIdentity::new(&app.id, app.dev);
    let open = move |plan: &exact_plan::Plan| {
        let store = open_store(library.clone(), plan, (*binding).clone(), LIBRARIES)?;
        let app_code = crate::app_code::AppCode::open_file(
            &lib_path,
            Some(digest),
            plan,
            code_http,
            identity.clone(),
        )?;
        Ok::<_, String>((store, app_code.with_dev_nav(dev_nav.clone())))
    };
    #[cfg(all(feature = "script-actor", feature = "app-code-direct"))]
    if let Some(client) = client {
        return windows::run::<MOTION, _>(app, plan, entry, dev, move |plan| {
            let (store, app_code) = open(plan)?;
            let (script, actor) = client.clone().store_beside(&app_code, plan)?;
            let rest = StoreWithAppCode {
                store,
                app_code,
                script: Some(script),
            };
            Ok(crate::data_actor::Script { rest, actor })
        });
    }
    windows::run::<MOTION, _>(app, plan, entry, dev, move |plan| {
        let (store, app_code) = open(plan)?;
        #[cfg(feature = "app-code-direct")]
        let script = if !module.is_empty() {
            let libs = app_code.libraries();
            let script = crate::worker::Worker::<true, ()>::open_with_libraries(
                plan.clone(),
                module.clone(),
                None,
                (),
                libs,
            )?;
            Some(script)
        } else {
            None
        };
        #[cfg(not(feature = "app-code-direct"))]
        let script = None::<()>;
        Ok(StoreWithAppCode {
            store,
            app_code,
            script,
        })
    })
}

fn development(data: PathBuf, project: &std::path::Path) -> Result<PathBuf, String> {
    use sha2::{Digest, Sha256};
    let project = project.canonicalize().map_err(|e| e.to_string())?;
    let key = Sha256::digest(project.as_os_str().as_encoded_bytes());
    Ok(data.join("development-libraries").join(format!("{key:x}")))
}

fn select_folder() -> Result<Option<PathBuf>, String> {
    gtk4::init().map_err(|e| e.to_string())?;
    let dialog = gtk4::FileDialog::builder()
        .title("Choose a folder for the document library")
        .accept_label("Open Library")
        .build();
    let (send, selection) = futures_channel::oneshot::channel();
    dialog.select_folder(None::<&Window>, None::<&gtk4::gio::Cancellable>, |answer| {
        let _ = send.send(answer);
    });
    path_bar::keep();
    let selection = glib::MainContext::default().block_on(selection);
    match selection.map_err(|e| e.to_string())? {
        Ok(folder) => folder
            .path()
            .map(Some)
            .ok_or_else(|| "Choose a local library folder".into()),
        Err(e)
            if e.matches(gtk4::DialogError::Dismissed)
                || e.matches(gtk4::DialogError::Cancelled) =>
        {
            Ok(None)
        }
        Err(e) => Err(e.to_string()),
    }
}

mod fieldbook {
    include!("../../../../apps/fieldbook/store.rs");
}

type StoreFn = Box<dyn FnMut(&str, &[u8]) -> exact_engine_api::Reply + Send>;

struct Linked {
    spec: api::documents::Adapter,
    mount: fn(PathBuf) -> Result<StoreFn, String>,
}

const LIBRARIES: &[Linked] = &[Linked {
    spec: api::documents::FIELDBOOK,
    mount: |path| {
        let mut store = fieldbook::Store::open(path)?;
        Ok(Box::new(move |source, args| store.call(source, args)))
    },
}];

#[cfg(all(test, feature = "documents"))]
pub(super) fn opened(
    library: PathBuf,
    plan: &exact_plan::Plan,
    module: Vec<u8>,
    binding: api::documents::Binding,
) -> Result<impl crate::Calls + use<>, String> {
    open_linked(library, plan.clone(), module, binding, LIBRARIES)
}

#[cfg(feature = "documents")]
fn open_linked(
    root: PathBuf,
    plan: exact_plan::Plan,
    module: Vec<u8>,
    binding: api::documents::Binding,
    linked: &[Linked],
) -> Result<impl crate::Calls + use<>, String> {
    let store = mount(root, &plan, binding, linked)?;
    script::Worker::<true>::open(plan, module, Some(store), ())
}

/// Opens the store of `binding`, which answers the sources that it names.
fn mount(
    root: PathBuf,
    plan: &exact_plan::Plan,
    binding: api::documents::Binding,
    linked: &[Linked],
) -> Result<(Vec<String>, StoreFn), String> {
    let entry = linked
        .iter()
        .find(|e| e.spec.name == binding.adapter && e.spec.version == binding.version)
        .ok_or("Install a Linux toolchain with the requested document adapter")?;
    binding.check(plan, std::slice::from_ref(&entry.spec))?;
    let path = root.join(format!("{}-v{}", entry.spec.name, entry.spec.version));
    Ok((binding.sources, (entry.mount)(path)?))
}

#[cfg(feature = "app-code")]
const STORE_QUEUE_CAPACITY: usize = 128;

#[cfg(feature = "app-code")]
struct StoreWorker {
    sources: Vec<String>,
    send: Option<std::sync::mpsc::SyncSender<(String, Vec<u8>, crate::Answer)>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

#[cfg(feature = "app-code")]
impl Drop for StoreWorker {
    fn drop(&mut self) {
        self.send.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(feature = "app-code")]
fn open_store(
    root: PathBuf,
    plan: &exact_plan::Plan,
    binding: api::documents::Binding,
    linked: &[Linked],
) -> Result<StoreWorker, String> {
    let (sources, mut call) = mount(root, plan, binding, linked)?;
    let (send, recv) =
        std::sync::mpsc::sync_channel::<(String, Vec<u8>, crate::Answer)>(STORE_QUEUE_CAPACITY);
    let thread = std::thread::Builder::new()
        .name("exact-store".into())
        .spawn(move || {
            for (source, args, answer) in recv {
                match call(&source, &args) {
                    exact_engine_api::Reply::Called(result) => answer.complete(result),
                    _ => answer.give(Err("Unexpected native document reply".into())),
                }
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(StoreWorker {
        sources,
        send: Some(send),
        thread: Some(thread),
    })
}

#[cfg(feature = "app-code")]
struct StoreWithAppCode<S> {
    store: StoreWorker,
    app_code: crate::app_code::AppCode,
    /// The worker of app.ts.
    script: Option<S>,
}

#[cfg(feature = "app-code")]
impl<S> std::panic::UnwindSafe for StoreWithAppCode<S> {}

#[cfg(feature = "app-code")]
impl<S: crate::Calls> crate::Calls for StoreWithAppCode<S> {
    fn durable() -> bool {
        true
    }

    fn cancellable() -> bool {
        true
    }

    fn cancel(&mut self, key: u64) {
        self.app_code.cancel(key);
        if let Some(script) = &mut self.script {
            script.cancel(key);
        }
    }

    fn call_bytes(
        &mut self,
        source: &str,
        args: &[u8],
        answer: crate::Answer,
    ) -> Option<crate::Answer> {
        if self.store.sources.iter().any(|s| s == source) {
            if let Some(send) = &self.store.send {
                if let Err(err) = send.send((source.to_owned(), args.to_vec(), answer)) {
                    err.0
                         .2
                        .give(Err("The document store worker stopped".into()));
                }
            }
            return None;
        }
        self.app_code.call_bytes(source, args, answer)
    }

    fn call(&mut self, source: &str, args: &[exact_plan::Value], answer: crate::Answer) {
        if self.store.sources.iter().any(|s| s == source) {
            let mut writer = exact_plan::bytes::Writer::default();
            exact_plan::Value::List(args.to_vec().into()).encode(&mut writer);
            if let Some(send) = &self.store.send {
                if let Err(err) = send.send((source.to_owned(), writer.into_vec(), answer)) {
                    err.0
                         .2
                        .give(Err("The document store worker stopped".into()));
                }
            }
            return;
        }
        if let Some(script) = &mut self.script {
            return script.call(source, args, answer);
        }
        ().call(source, args, answer);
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

    #[cfg(all(feature = "app-code-direct", feature = "app-http"))]
    fn picked(
        &self,
        name: &str,
        copy: &std::sync::Arc<std::fs::File>,
        bytes: std::ops::Range<u64>,
    ) {
        if let Some(script) = &self.script {
            script.picked(name, copy, bytes);
        }
    }

    #[cfg(all(feature = "app-code-direct", feature = "app-http"))]
    fn revoke_files(&self) {
        if let Some(script) = &self.script {
            script.revoke_files();
        }
    }

    #[cfg(feature = "app-code-life")]
    fn window_active(&mut self, active: bool) {
        self.app_code.window_active(active);
    }

    fn attach_platform_main(&self, hook: crate::app_code::DesktopPlatformMainHook) {
        self.app_code.attach_platform_main(hook);
    }
}
