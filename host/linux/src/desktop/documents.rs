//! Open one user-selected library per process and a store per window.
use super::*;
use std::path::PathBuf;

#[cfg(all(test, feature = "documents"))]
#[path = "../../tests/desktop/stores.rs"]
mod tests;

#[cfg(feature = "documents")]
pub fn run<const MOTION: bool>() -> Result<(), String> {
    let provider = api::MotionWindow::Documents.presenter(MOTION);
    let Some((bundle, dev, entry)) = entry::package_for::<MOTION>(provider)? else {
        return Ok(());
    };
    let (mut app, plan) =
        bundle.decode(|data| api::script::decode_window::<MOTION>(data, provider))?;
    entry.admit(&plan)?;
    let Some(entry) = entry.first(&plan, dev)? else {
        return Ok(());
    };
    let Some(api::Payload::Documents(binding, module)) = app.payload.take() else {
        return Err("Missing document binding".into());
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

#[cfg(feature = "app-code")]
pub fn run_app_code<const MOTION: bool, const HTTP: bool>() -> Result<(), String> {
    let provider = api::MotionWindow::Documents.presenter(MOTION);
    let Some((bundle, dev, entry)) = entry::package_for::<MOTION>(provider)? else {
        return Ok(());
    };
    let (mut app, plan) = bundle
        .decode(|data| api::app_code::decode_documents_window::<MOTION>(data, provider, HTTP))?;
    let code = app
        .app_code
        .as_ref()
        .ok_or("Missing compiled app code metadata")?;
    let lib_path = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name(api::app_code::FILE);
    code.check(&lib_path)?;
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
    #[cfg_attr(not(feature = "app-code-direct"), allow(unused_variables))]
    let Some(api::Payload::Documents(binding, module)) = app.payload.take() else {
        return Err("Missing document binding".into());
    };
    if app.dev != dev {
        return Err("Start development libraries with exact dev linux".into());
    }
    let digest = code.digest_bytes()?;
    let code_http = HTTP && code.http;
    let dev_nav = (dev && plan.router.is_some())
        .then(|| data_dir(&app).ok())
        .flatten();
    let library = if dev {
        let project = std::env::current_dir().map_err(|e| e.to_string())?;
        development(data_root()?, &project)?
    } else {
        let Some(path) = select_folder()? else {
            return Ok(());
        };
        path
    };
    let identity = crate::app_code::AppIdentity::new(&app.id, app.dev);
    windows::run::<MOTION, _>(app, plan, entry, dev, move |plan| {
        let store = open_store(library.clone(), plan, (*binding).clone(), LIBRARIES)?;
        let app_code = crate::app_code::AppCode::open_file(
            &lib_path,
            Some(digest),
            plan,
            code_http,
            identity.clone(),
        )?
        .with_dev_nav(dev_nav.clone());
        #[cfg(feature = "app-code-direct")]
        let script = if !module.is_empty() {
            let libs = app_code.libraries();
            Some(crate::worker::Worker::<true, ()>::open_with_libraries(
                plan.clone(),
                module.clone(),
                None,
                (),
                libs,
            )?)
        } else {
            None
        };
        Ok(StoreWithAppCode {
            store,
            app_code,
            #[cfg(feature = "app-code-direct")]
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
    let selection =
        glib::MainContext::default().block_on(dialog.select_folder_future(None::<&Window>));
    match selection {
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
    let entry = linked
        .iter()
        .find(|e| e.spec.name == binding.adapter && e.spec.version == binding.version)
        .ok_or("Install a Linux toolchain with the requested document adapter")?;
    binding.check(&plan, std::slice::from_ref(&entry.spec))?;
    let path = root.join(format!("{}-v{}", entry.spec.name, entry.spec.version));
    let call = (entry.mount)(path)?;
    script::Worker::<true>::open(plan, module, Some((binding.sources, call)), ())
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
    let entry = linked
        .iter()
        .find(|e| e.spec.name == binding.adapter && e.spec.version == binding.version)
        .ok_or("Install a Linux toolchain with the requested document adapter")?;
    binding.check(plan, std::slice::from_ref(&entry.spec))?;
    let path = root.join(format!("{}-v{}", entry.spec.name, entry.spec.version));
    let mut call = (entry.mount)(path)?;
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
        sources: binding.sources,
        send: Some(send),
        thread: Some(thread),
    })
}

#[cfg(feature = "app-code")]
struct StoreWithAppCode {
    store: StoreWorker,
    app_code: crate::app_code::AppCode,
    #[cfg(feature = "app-code-direct")]
    script: Option<crate::worker::Worker<true, ()>>,
}

#[cfg(feature = "app-code")]
impl std::panic::UnwindSafe for StoreWithAppCode {}

#[cfg(feature = "app-code")]
impl crate::Calls for StoreWithAppCode {
    fn durable() -> bool {
        true
    }

    fn cancellable() -> bool {
        true
    }

    fn cancel(&mut self, key: u64) {
        self.app_code.cancel(key);
        #[cfg(feature = "app-code-direct")]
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
        #[cfg(feature = "app-code-direct")]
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

    #[cfg(feature = "app-code-life")]
    fn window_active(&mut self, active: bool) {
        self.app_code.window_active(active);
    }

    fn attach_platform_main(&self, hook: crate::app_code::DesktopPlatformMainHook) {
        self.app_code.attach_platform_main(hook);
    }
}
