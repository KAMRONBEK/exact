//! Load the package beside this program, check it and run it (LLP 1271.000).
#[cfg(all(feature = "standard", any(windows, test)))]
mod claim;
#[cfg(feature = "modules")]
pub mod modules;
#[cfg(feature = "standard")]
pub mod saved;
#[cfg(feature = "standard")]
mod together;
#[cfg(windows)]
mod window;

use exact_plan::{Plan, Value};
use exact_windows::{Answer, Calls, Program, Sources};
#[cfg(feature = "standard")]
use exact_windows_api::writes;
use exact_windows_api::{App, Runner};
use std::{ffi::OsString, path::PathBuf};

pub const PACKAGE: &str = "app.exact";

/// What the command line asks of a packaged app.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Request {
    Protocol,
    #[cfg(feature = "toast-activation")]
    Toast,
    #[cfg(feature = "toast-activation")]
    ToastManifest,
    #[cfg(feature = "toast-activation")]
    UnregisterToasts,
    /// Check the package without opening a window.
    Verify,
    /// Report the first frame to the parent, and close when it does.
    Dev,
    /// Run one background source without opening a window. Its name lives as long as the program.
    #[cfg(feature = "app-code-background")]
    Background(&'static str),
    /// Remove all persisted Windows Task Scheduler entries for this app without opening a window.
    #[cfg(feature = "app-code-background")]
    CleanBackground,
    Open,
}

/// `--verify` and `--dev` can name a package. Windows can hold a new copy of an
/// unsigned program for a virus scan, so `exact dev` runs the installed one.
pub type Asked = (Request, Option<PathBuf>);

pub fn request(mut args: impl Iterator<Item = OsString>) -> Result<Asked, String> {
    #[cfg(feature = "app-code-background")]
    let (first, package) = {
        let (first, second) = (args.next(), args.next());
        if first.as_deref().is_some_and(|a| a == "--clean-background") {
            if second.is_some() || args.next().is_some() {
                return Err("too many arguments".into());
            }
            return Ok((Request::CleanBackground, None));
        }
        if first.as_deref().is_some_and(|a| a == "--background") {
            let Some(src) = second.and_then(|s| s.into_string().ok()) else {
                return Err("missing source name after --background".into());
            };
            let package = args.next().map(PathBuf::from);
            if args.next().is_some() {
                return Err("too many arguments".into());
            }
            return Ok((Request::Background(src.leak()), package));
        }
        (first, second.map(PathBuf::from))
    };
    #[cfg(not(feature = "app-code-background"))]
    let (first, package) = (args.next(), args.next().map(PathBuf::from));
    let request = match first.as_deref() {
        None => Request::Open,
        #[cfg(feature = "login-item")]
        Some(arg) if arg == exact_windows::LOGIN_ARGUMENT => Request::Open,
        #[cfg(feature = "toast-activation")]
        Some(arg) if arg == exact_windows::reminders::LAUNCH => {
            if package
                .as_deref()
                .is_some_and(|arg| arg.as_os_str() == "-Embedding")
                && args.next().is_none()
            {
                return Ok((Request::Toast, None));
            }
            Request::Toast
        }
        #[cfg(feature = "toast-activation")]
        Some(arg) if arg == "--toast-manifest" => Request::ToastManifest,
        #[cfg(feature = "toast-activation")]
        Some(arg) if arg == "--unregister-toasts" => Request::UnregisterToasts,
        Some(arg) if arg == "--protocol" => Request::Protocol,
        Some(arg) if arg == "--verify" => Request::Verify,
        Some(arg) if arg == "--dev" => Request::Dev,
        Some(_) => return Err("unknown argument. Use --protocol, --verify or --dev.".into()),
    };
    let extra = package.is_some() && !matches!(request, Request::Verify | Request::Dev);
    if extra || args.next().is_some() {
        return Err("too many arguments".into());
    }
    Ok((request, package))
}

/// Everything this program keeps for an app is under one folder.
#[cfg(any(windows, feature = "standard"))]
pub(crate) fn folder(app: &App) -> Result<PathBuf, String> {
    let data = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is not set")?);
    if !data.is_absolute() {
        return Err("LOCALAPPDATA is not a full path".into());
    }
    Ok(app.data_dir(&data))
}

#[cfg(all(windows, feature = "standard"))]
fn operations_folder(app: &App) -> Result<PathBuf, String> {
    let data = {
        use std::os::windows::ffi::OsStringExt;
        use windows_sys::Win32::{System::Com::CoTaskMemFree, UI::Shell::*};
        let mut path = std::ptr::null_mut();
        let result = unsafe {
            SHGetKnownFolderPath(
                &FOLDERID_LocalAppData,
                KF_FLAG_DONT_VERIFY as u32,
                std::ptr::null_mut(),
                &mut path,
            )
        };
        if result < 0 {
            return Err(format!("Cannot find local app data: {result:#x}"));
        }
        let mut len = 0;
        unsafe {
            while *path.add(len) != 0 {
                len += 1;
            }
            let data = PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(path, len)));
            CoTaskMemFree(path.cast());
            data
        }
    };
    Ok(app.data_dir(&data).join("state/operations"))
}

#[cfg(any(feature = "canvas-capture", feature = "query-files"))]
fn file_roots(app: &App) -> Result<[PathBuf; 3], String> {
    let data = folder(app)?;
    // App ids contain a dot, so these siblings cannot be another app's data.
    let cache = data.with_file_name("cache").join(&app.id);
    let tmp = data.with_file_name("tmp").join(&app.id);
    Ok([data, cache, tmp])
}

/// What the standard program gives a page: its pictures, its requests and what
/// it keeps on this computer.
#[derive(Default)]
pub struct Standard {
    #[cfg(feature = "video")]
    video: Option<exact_windows::MediaFiles>,
    #[cfg(feature = "sounds")]
    sounds: exact_windows::SoundFiles,
    #[cfg(feature = "surfaces")]
    surface: Option<exact_windows::SurfaceLibrary>,
    #[cfg(feature = "standard")]
    pub artwork: Option<std::sync::Arc<exact_windows::Artwork>>,
    /// The font files that the plan declares.
    #[cfg(feature = "standard")]
    pub fonts: Option<std::sync::Arc<exact_windows::Fonts>>,
    #[cfg(feature = "standard")]
    app: Option<App>,
    /// The part of app.json that the window library reads.
    #[cfg(feature = "standard")]
    manifest: String,
    #[cfg(feature = "standard")]
    kept: Option<Kept>,
    #[cfg(feature = "standard")]
    _instance: Option<saved::Folder>,
    /// What answers the requests of every window of the app.
    #[cfg(feature = "standard")]
    carriers: together::Carriers,
    /// How to ask the system for the date, zone and locale.
    #[cfg(feature = "standard")]
    pub place: Option<exact_windows::place::Read>,
    #[cfg(feature = "script")]
    pub script: Option<exact_windows::Script<std::sync::Arc<exact_windows::AppFiles>>>,
    #[cfg(feature = "app-code")]
    pub app_code: Option<exact_windows::AppCode>,
    #[cfg(feature = "modules")]
    pub modules: Option<exact_windows::modules::Services>,
    #[cfg(feature = "toast-activation")]
    pub activation: Option<exact_windows::reminders::Activation>,
    #[cfg(feature = "queries")]
    queries: Option<Box<modules::Provider>>,
    #[cfg(feature = "web-only")]
    pub web: Option<std::sync::Arc<exact_windows::frames::Web>>,
}

#[cfg(feature = "standard")]
#[derive(Clone)]
struct Kept {
    settings: std::sync::Arc<saved::Settings>,
    folder: std::sync::Arc<saved::Folder>,
    notify: Notify,
}

/// Tells the person something, and returns when they have read it.
pub type Notify = fn(&str);

#[cfg(feature = "standard")]
impl Standard {
    /// Downloads and pictures must resolve an app address in the same folder.
    #[cfg(feature = "script")]
    pub fn script_files(&mut self, folder: Result<PathBuf, String>) {
        if let Some(script) = &self.script {
            if let Some(artwork) = &mut self.artwork {
                std::sync::Arc::make_mut(artwork).folder = folder.as_ref().ok().cloned();
            }
            exact_windows::Requests::keep(&script.files, folder);
        }
    }

    /// Keep the app's values, rows and unfinished writes in `folder`.
    pub fn keep(&mut self, folder: saved::Folder, notify: Notify) -> Result<(), String> {
        let failed = move |e: String| notify(&format!("A setting could not be saved. {e}"));
        let settings = std::sync::Arc::new(saved::Settings::open(&folder, failed)?);
        let folder = std::sync::Arc::new(folder);
        // A cancelled provider can write until the process ends, so nothing frees the folder
        // earlier.
        #[cfg(feature = "modules")]
        if self.modules.is_some() {
            std::mem::forget(folder.clone());
        }
        self.kept = Some(Kept {
            settings,
            folder,
            notify,
        });
        Ok(())
    }
}

#[cfg(feature = "script")]
impl Drop for Standard {
    fn drop(&mut self) {
        if let Some(script) = &self.script {
            script.revoke_files();
        }
    }
}

impl Calls for Standard {
    #[cfg(any(feature = "script", feature = "provider-images"))]
    fn picked(
        &self,
        name: &str,
        copy: &std::sync::Arc<std::fs::File>,
        bytes: std::ops::Range<u64>,
    ) {
        #[cfg(feature = "script")]
        if let Some(script) = &self.script {
            script.picked(name, copy, bytes.clone());
        }
        #[cfg(feature = "provider-images")]
        if let Some(art) = &self.artwork {
            art.picked(name, copy, bytes);
        }
    }

    #[cfg(any(feature = "modules", feature = "script", feature = "app-code"))]
    fn cancellable() -> bool {
        true
    }

    #[cfg(any(feature = "modules", feature = "script", feature = "app-code"))]
    fn cancel(&mut self, key: u64) {
        #[cfg(feature = "app-code")]
        if let Some(app_code) = &mut self.app_code {
            app_code.cancel(key);
        }
        #[cfg(feature = "modules")]
        if let Some(modules) = &mut self.modules {
            modules.cancel(key);
        }
        #[cfg(feature = "queries")]
        if let Some(worker) = self.queries.as_mut().and_then(|q| q.worker.as_mut()) {
            worker.cancel(key);
        }
        #[cfg(feature = "script")]
        if let Some(script) = &mut self.script {
            script.cancel(key);
        }
    }

    #[cfg(feature = "toast-activation")]
    fn connect_reminders(&mut self, window: exact_windows::modules::Opener) -> usize {
        self.activation
            .as_mut()
            .map_or(0, |active| active.connect(window))
    }

    #[cfg(feature = "reminders")]
    fn begin(&mut self, opener: exact_windows::modules::Opener) {
        if let Some(modules) = &mut self.modules {
            modules.begin(opener);
        }
    }

    #[cfg(any(feature = "reminders", feature = "taskbar-badge"))]
    fn flush_reminders(&mut self) {
        if let Some(modules) = &mut self.modules {
            modules.flush_reminders();
        }
    }

    #[cfg(feature = "app-code")]
    fn call_bytes(&mut self, source: &str, args: &[u8], answer: Answer) -> Option<Answer> {
        if let Some(app_code) = &mut self.app_code {
            return app_code.call_bytes(source, args, answer);
        }
        Some(answer)
    }

    #[cfg(feature = "app-code")]
    fn poll(&mut self) {
        if let Some(app_code) = &mut self.app_code {
            app_code.poll();
        }
    }

    #[cfg(feature = "app-code")]
    fn poll_frame(&mut self) {
        if let Some(app_code) = &mut self.app_code {
            app_code.poll_frame();
        }
    }

    #[cfg(feature = "app-code")]
    fn has_pending_latest_streams(&self) -> bool {
        self.app_code
            .as_ref()
            .is_some_and(|c| c.has_pending_latest_streams())
    }

    #[cfg(feature = "app-code")]
    fn dev_nav_dir(&self) -> Option<&std::path::Path> {
        self.app_code.as_ref().and_then(|c| c.dev_nav_dir())
    }

    #[cfg(feature = "app-code-life")]
    fn window_active(&mut self, active: bool) {
        if let Some(app_code) = &mut self.app_code {
            app_code.window_active(active);
        }
    }

    #[cfg(feature = "app-code")]
    fn attach_platform_main(&self, hook: exact_windows::app_code::DesktopPlatformMainHook) {
        if let Some(app_code) = &self.app_code {
            app_code.attach_platform_main(hook);
        }
    }

    fn call(&mut self, source: &str, args: &[Value], answer: Answer) {
        #[cfg(feature = "modules")]
        if let Some(modules) = self.modules.as_mut().filter(|m| {
            #[cfg(feature = "script")]
            if m.runs_script() {
                return true;
            }
            m.answers(source)
        }) {
            modules
                .foreground
                .set(modules::foreground(std::process::id()));
            return modules.call(source, args, answer);
        }
        #[cfg(feature = "queries")]
        if let Some(queries) = self.queries.as_mut().filter(|q| q.names.contains(&source)) {
            if let Some(worker) = queries.worker.as_mut() {
                return worker.call(source, args, answer);
            }
        }
        #[cfg(feature = "script")]
        if let Some(script) = &mut self.script {
            return script.call(source, args, answer);
        }
        ().call(source, args, answer);
    }

    #[cfg(feature = "streams-only")]
    fn event_streams(&self) -> Option<exact_windows::Streams> {
        Some(exact_windows::streams(&self.app.as_ref()?.streams))
    }

    #[cfg(feature = "standard")]
    fn settings(&self) -> Option<std::sync::Arc<dyn exact_core_plan::RootSettings>> {
        Some(self.kept.as_ref()?.settings.clone())
    }

    #[cfg(feature = "standard")]
    fn place(&mut self) -> Option<exact_windows::place::Read> {
        self.place.take()
    }
}

impl Sources for Standard {
    #[cfg(feature = "standard")]
    fn kept_folder(&self) -> Result<PathBuf, String> {
        #[cfg(windows)]
        if let Some(app) = &self.app {
            return operations_folder(app);
        }
        if let Some(kept) = &self.kept {
            return Ok(kept.folder.path.join("operations"));
        }
        folder(self.app.as_ref().ok_or("the app has no identity")?)
            .map(|path| path.join("state/operations"))
    }

    #[cfg(feature = "canvas-capture")]
    fn capture_files(&self) -> Option<([PathBuf; 3], String)> {
        let app = self.app.as_ref()?;
        Some((
            file_roots(app).ok()?,
            app.grants
                .iter()
                .map(String::as_str)
                .filter(|line| App::capture_write(line))
                .collect::<Vec<_>>()
                .join("\n"),
        ))
    }
    #[cfg(feature = "surfaces")]
    fn surface_library(&self) -> Option<exact_windows::SurfaceLibrary> {
        self.surface.clone()
    }

    const NAMES: &'static [&'static str] = &[];
    const DATA: bool = true;

    #[cfg(feature = "sounds")]
    fn sounds(&self) -> Option<&exact_windows::SoundFiles> {
        Some(&self.sounds)
    }

    #[cfg(feature = "video")]
    const VIDEO: bool = true;
    #[cfg(feature = "video")]
    const MEDIA_TIME: bool = true;
    #[cfg(feature = "video")]
    const MEDIA_SEEK: bool = true;
    #[cfg(feature = "video")]
    const MEDIA_VOLUME: bool = true;
    #[cfg(feature = "video")]
    const MEDIA_RATE: bool = true;
    #[cfg(feature = "video")]
    fn media(&self) -> Option<exact_windows::MediaFiles> {
        self.video.clone()
    }

    #[cfg(any(feature = "queries", feature = "script", feature = "app-code"))]
    fn answers(&self, _name: &str) -> bool {
        #[cfg(feature = "app-code")]
        if self.app_code.as_ref().is_some_and(|c| c.answers(_name))
            || self
                .app
                .as_ref()
                .and_then(|a| a.app_code.as_ref())
                .is_some_and(|c| c.sources.iter().any(|s| s == _name))
        {
            return true;
        }
        #[cfg(feature = "queries")]
        if let Some(queries) = &self.queries {
            if queries.names.contains(&_name) {
                return true;
            }
        }
        #[cfg(feature = "script")]
        if self.script.is_some()
            || self
                .app
                .as_ref()
                .is_some_and(|a| a.script && !a.module.is_empty())
        {
            return true;
        }
        #[cfg(all(feature = "modules", feature = "script"))]
        if self.modules.as_ref().is_some_and(|m| m.runs_script()) {
            return true;
        }
        false
    }

    #[cfg(feature = "modules")]
    fn modules(&self) -> bool {
        self.modules.is_some()
    }

    #[cfg(feature = "standard")]
    const FORMS: bool = true;
    #[cfg(feature = "standard")]
    const OUTSIDE: bool = true;
    #[cfg(feature = "standard")]
    const FILE_VIEWER: bool = true;
    #[cfg(feature = "standard")]
    fn preview_files(&self) -> Option<(PathBuf, String)> {
        let app = self.app.as_ref()?;
        let grants: Vec<_> = app.preview_reads().collect();
        Some((folder(app).ok()?, grants.join("\n")))
    }
    #[cfg(feature = "standard")]
    const TEXT_EXPORT: bool = true;
    #[cfg(feature = "standard")]
    const DROPS: bool = true;

    #[cfg(feature = "standard")]
    fn output_manifest(&self) -> Option<&str> {
        Some(&self.manifest)
    }

    #[cfg(feature = "standard")]
    fn artwork(&self) -> Option<&std::sync::Arc<exact_windows::Artwork>> {
        self.artwork.as_ref()
    }

    #[cfg(feature = "standard")]
    fn fonts(&self) -> Option<&std::sync::Arc<exact_windows::Fonts>> {
        self.fonts.as_ref()
    }

    #[cfg(feature = "web-only")]
    fn web(&self) -> Option<&std::sync::Arc<exact_windows::frames::Web>> {
        self.web.as_ref()
    }

    /// The package's admission checked each request.
    #[cfg(feature = "standard")]
    fn answers_http(&self, _: &Plan) -> bool {
        self.app.is_some()
    }

    #[cfg(feature = "standard")]
    fn http(
        &self,
        plan: &Plan,
        wake: std::sync::Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Option<Box<dyn exact_windows::Http>>, String> {
        let local = self.app.as_ref().and_then(|app| app.local.clone());
        #[cfg(feature = "picture-cache")]
        let pictures = self.app.as_ref().and_then(|a| a.picture_cache.as_deref());
        #[cfg(feature = "picture-cache")]
        let stored = pictures.is_some();
        #[cfg(not(feature = "picture-cache"))]
        let stored = false;
        if local.is_none() && !stored && !writes(plan) {
            return Ok(None);
        }
        let kept = self.kept.as_ref();
        #[cfg(feature = "picture-cache")]
        let pictures =
            pictures.and_then(|policy| Some((kept?.folder.path.join("pictures"), policy.clone())));
        #[cfg(feature = "picture-cache")]
        if let Some((root, policy)) = pictures.clone().filter(|_| !writes(plan)) {
            let open = || exact_windows::Reads::cached(root, policy);
            return Ok(Some(Box::new(self.carriers.reads(open)?)));
        }
        if let Some(local) = local {
            let open = || {
                let rows = Box::new(kept.ok_or("the app has no folder")?.folder.entry("rows"));
                exact_windows::Local::over(rows, local)
            };
            return Ok(Some(Box::new(self.carriers.rows(open)?)));
        }
        let open = || {
            let record: Box<dyn exact_windows::Record> = if plan.has_kept_mutations()
                && (plan.kept_mutations.len() == plan.mutations.len() || kept.is_none())
            {
                Box::new(saved::NoForms)
            } else {
                Box::new(kept.ok_or("the app has no folder")?.folder.entry("write"))
            };
            #[cfg_attr(not(feature = "picture-cache"), allow(unused_mut))]
            let mut service = exact_windows::Service::over(record, plan)?;
            #[cfg(feature = "picture-cache")]
            if let Some((root, policy)) = pictures {
                service.keep_pictures(root, policy)?;
            }
            Ok(service)
        };
        let (service, id) = self.carriers.service(open)?;
        let notify: Notify = kept.map_or(
            |text| {
                #[cfg(windows)]
                exact_windows::alert("Exact", text);
                #[cfg(not(windows))]
                eprintln!("{text}");
            },
            |k| k.notify,
        );
        let answered = wake.clone();
        let notice = move |notice: exact_windows::Notice| {
            let answered = answered.clone();
            std::thread::spawn(move || {
                notify(&notice.detail);
                let _ = notice.acknowledge.send(());
                answered();
            });
        };
        let window = service.window(id, notice, Default::default(), move || wake())?;
        Ok(Some(Box::new(window)))
    }
}

/// Apply the package's admission, then the window library's own.
pub fn check(bytes: &[u8], runner: Runner) -> Result<(App, Plan, Standard), String> {
    check_linked(bytes, runner, |_, _, _| Ok(()))
}

/// The package that this program runs. Every window of the app prepares its page from it.
#[derive(Default)]
struct Package<'a> {
    bytes: std::borrow::Cow<'a, [u8]>,
    /// The folder that holds the app's compiled code.
    dir: Option<PathBuf>,
    app_code: Option<&'a [u8]>,
    #[cfg(feature = "app-code-http")]
    identity: std::sync::OnceLock<exact_windows::app_code::AppIdentity>,
}

#[cfg(any(windows, test))]
impl<'a> Package<'a> {
    fn open(
        embedded: Option<&'a [u8]>,
        app_code: Option<&'a [u8]>,
        named: Option<PathBuf>,
    ) -> Result<Self, String> {
        let program = std::env::current_exe().map_err(|e| e.to_string())?;
        if let Some(bytes) = embedded {
            if named.is_some() {
                return Err("This executable contains its own app. Omit the package path.".into());
            }
            return Ok(Self {
                bytes: bytes.into(),
                dir: program.parent().map(PathBuf::from),
                app_code,
                #[cfg(feature = "app-code-http")]
                identity: Default::default(),
            });
        }
        let path = named.unwrap_or_else(|| program.with_file_name(PACKAGE));
        let bytes =
            std::fs::read(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        Ok(Self {
            bytes: bytes.into(),
            dir: path.parent().map(PathBuf::from),
            app_code: None,
            #[cfg(feature = "app-code-http")]
            identity: Default::default(),
        })
    }

    fn load(
        &self,
        runner: Runner,
        request: Request,
        link: impl FnOnce(&App, &Plan, &mut Standard) -> Result<(), String>,
    ) -> Result<(App, Plan, Standard), String> {
        check_linked_for(self, runner, request, link)
    }
}

#[cfg(test)]
fn load(
    runner: Runner,
    request: Request,
    embedded: Option<&[u8]>,
    app_code: Option<&[u8]>,
    named: Option<PathBuf>,
    link: impl FnOnce(&App, &Plan, &mut Standard) -> Result<(), String>,
) -> Result<(App, Plan, Standard), String> {
    Package::open(embedded, app_code, named)?.load(runner, request, link)
}

#[test]
fn portable_load_uses_only_the_embedded_package() {
    use exact_windows_api::{admit, describe, encode, Art};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/meter");
    let app = describe(&root, false).unwrap();
    let plan = contract::compile("component App:\n  view:\n    text \"Meter\"\n").unwrap();
    let runner = admit(&plan, &app).unwrap();
    let bytes = encode(&app, &plan, &Art::default()).unwrap();
    let read = |named| {
        load(
            runner,
            Request::Verify,
            Some(&bytes),
            None,
            named,
            |_, _, _| Ok(()),
        )
    };
    assert_eq!(read(None).unwrap().0.id, app.id);
    #[cfg(feature = "toast-activation")]
    for request in [Request::ToastManifest, Request::UnregisterToasts] {
        let (identity, _, _) = load(runner, request, Some(&bytes), None, None, |_, _, _| {
            panic!("{request:?} linked the app's providers")
        })
        .unwrap();
        assert_eq!(identity.id, app.id);
    }
    assert!(read(Some("other.exact".into()))
        .err()
        .unwrap()
        .contains("Omit the package path"));
}

#[cfg(feature = "app-code")]
#[test]
fn portable_verify_checks_embedded_app_code_digest_without_unpacking() {
    use exact_windows_api::{admit, describe, encode, AppCode, Art};
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"org.exact.portable","name":"Portable"}}"#,
    )
    .unwrap();
    let plan = contract::compile(
        "component App:\n  resource g = greeting() as shape string\n  view:\n    text g\n",
    )
    .unwrap();
    let dll = dir.path().join(exact_windows_api::APP_CODE_FILE);
    std::fs::write(&dll, b"fake-dll-bytes").unwrap();
    let mut app = describe(dir.path(), false).unwrap();
    let mut code = AppCode::new(cfg!(feature = "app-code-http"), vec!["greeting".into()]);
    code.seal(&dll).unwrap();
    app.app_code = Some(code);
    let runner = admit(&plan, &app).unwrap();
    let bytes = encode(&app, &plan, &Art::default()).unwrap();

    #[cfg(feature = "toast-activation")]
    for request in [Request::ToastManifest, Request::UnregisterToasts] {
        let (identity, _, _) = load(runner, request, Some(&bytes), None, None, |_, _, _| {
            panic!("{request:?} started the app")
        })
        .unwrap();
        assert_eq!(identity.id, app.id);
    }

    load(
        runner,
        Request::Verify,
        Some(&bytes),
        Some(b"fake-dll-bytes"),
        None,
        |_, _, _| Ok(()),
    )
    .unwrap();
    let bad = load(
        runner,
        Request::Verify,
        Some(&bytes),
        Some(b"tampered-bytes"),
        None,
        |_, _, _| Ok(()),
    )
    .err()
    .unwrap();
    assert!(bad.contains("damaged"), "{bad}");

    #[cfg(feature = "app-code-http")]
    {
        let package = Package {
            bytes: bytes.into(),
            dir: Some(dir.path().into()),
            ..Default::default()
        };
        let open = || {
            // The fixture reaches the loader but contains no executable code.
            let error = package
                .load(runner, Request::Open, |_, _, _| Ok(()))
                .err()
                .unwrap();
            assert!(
                error.contains("dlopen") || error.contains("LoadLibraryExW"),
                "{error}"
            );
            package.identity.get().unwrap()
        };
        assert!(std::ptr::eq(open(), open()));
    }
}

#[cfg(feature = "app-code-background")]
#[test]
fn clean_background_request_short_circuits_without_linking_or_opening_ui_resources() {
    use exact_windows_api::{admit, describe, encode, AppCode, Art};
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"org.exact.winbg","name":"WinBg"}}"#,
    )
    .unwrap();
    let plan = contract::compile(
        "component App:\n  resource g = bgSync() as shape string\n  view:\n    text g\n",
    )
    .unwrap();
    let dll = dir.path().join(exact_windows_api::APP_CODE_FILE);
    std::fs::write(&dll, b"fake-dll-bytes").unwrap();
    for dev in [false, true] {
        let mut app = describe(dir.path(), dev).unwrap();
        let mut code = AppCode::new(false, vec!["bgSync".into()]);
        code.seal(&dll).unwrap();
        app.app_code = Some(code);
        let runner = admit(&plan, &app).unwrap();
        let bytes = encode(&app, &plan, &Art::default()).unwrap();
        let mut linked_called = false;
        let (loaded, _, page) = load(
            runner,
            Request::CleanBackground,
            Some(&bytes),
            Some(b"fake-dll-bytes"),
            None,
            |_, _, _| {
                linked_called = true;
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(loaded.id, "org.exact.winbg");
        assert_eq!(loaded.dev, dev);
        assert!(
            !linked_called,
            "CleanBackground must not start module/query linkers"
        );
        assert!(page.app_code.is_none());
    }
    // Verify CLI arg parsing for --clean-background and --background.
    assert_eq!(
        request([OsString::from("--clean-background")].into_iter()).unwrap(),
        (Request::CleanBackground, None)
    );
    assert_eq!(
        request([OsString::from("--background"), OsString::from("bgSync")].into_iter()).unwrap(),
        (Request::Background("bgSync"), None)
    );
}

/// As [`check`], for a program that adds its own parts to the page.
pub fn check_linked(
    bytes: &[u8],
    runner: Runner,
    link: impl FnOnce(&App, &Plan, &mut Standard) -> Result<(), String>,
) -> Result<(App, Plan, Standard), String> {
    let package = Package {
        bytes: bytes.into(),
        ..Default::default()
    };
    check_linked_for(&package, runner, Request::Open, link)
}

#[cfg(all(feature = "portable", feature = "app-code"))]
fn open_embedded<T, G>(library: (PathBuf, G), open: impl FnOnce(&std::path::Path) -> T) -> T {
    // Keep the cache read lock until the loader has acquired its own.
    open(&library.0)
}

#[cfg(all(feature = "portable", feature = "app-code"))]
#[test]
fn compiled_code_holds_the_file_only_until_the_loader_returns() {
    use std::sync::Arc;
    let file = tempfile::NamedTempFile::new().unwrap();
    let guard = Arc::new(file.reopen().unwrap());
    let held = Arc::downgrade(&guard);
    open_embedded((file.path().to_owned(), guard), |path| {
        assert_eq!(path, file.path());
        assert!(held.upgrade().is_some());
    });
    assert!(held.upgrade().is_none());
}

fn check_linked_for(
    package: &Package<'_>,
    runner: Runner,
    _request: Request,
    link: impl FnOnce(&App, &Plan, &mut Standard) -> Result<(), String>,
) -> Result<(App, Plan, Standard), String> {
    let (app, plan, _art) = exact_windows_api::decode(&package.bytes, runner)?;
    #[cfg(feature = "app-code-background")]
    if matches!(_request, Request::CleanBackground) {
        return Ok((app, plan, Standard::default()));
    }
    #[cfg(feature = "app-code-background")]
    let headless_bg = matches!(_request, Request::Background(_));
    #[cfg(not(feature = "app-code-background"))]
    let headless_bg = false;
    #[cfg(feature = "toast-activation")]
    if matches!(_request, Request::ToastManifest | Request::UnregisterToasts) {
        // Both commands need only the package identity. Leave app libraries and workers alone.
        return Ok((app, plan, Standard::default()));
    }
    #[cfg(feature = "app-code")]
    let _has_app_code = app.app_code.is_some();
    #[cfg(not(feature = "app-code"))]
    let _has_app_code = false;
    #[cfg(feature = "script")]
    let script = !headless_bg && app.script && exact_core_plan::has_app_sources(&plan);
    // The worker of the modules runs app.ts too, so that it can call them. It has no HTTP client.
    #[cfg(all(feature = "modules", feature = "script"))]
    let joined = script
        && !_has_app_code
        && app.providers.is_some()
        && !exact_windows_api::sends(&app.module);
    #[cfg(all(not(feature = "modules"), feature = "script"))]
    let joined = false;
    let mut page = Standard {
        #[cfg(feature = "video")]
        video: match headless_bg {
            true => None,
            false => exact_windows_api::Videos::read(&plan, &app)
                .map_err(|e| e.message)?
                .map(|videos| {
                    let snapshot = |(key, bytes): (String, Vec<u8>)| {
                        let file = exact_windows::AudioFile {
                            mime: "video/mp4",
                            bytes: bytes.into_boxed_slice(),
                        };
                        (key, file)
                    };
                    let files = _art.videos.into_iter().map(snapshot).collect();
                    exact_windows::MediaFiles::Online(
                        std::sync::Arc::new(files),
                        std::sync::Arc::new(move |url| videos.permits(url)),
                    )
                }),
        },
        #[cfg(feature = "sounds")]
        sounds: _art.sounds.into(),
        #[cfg(feature = "surfaces")]
        surface: None,
        #[cfg(feature = "standard")]
        artwork: match !headless_bg
            && (exact_windows::Artwork::needed(&plan)
                || cfg!(any(
                    feature = "clipboard-image",
                    feature = "clipboard-read-image"
                ))) {
            true => Some(
                exact_windows::Artwork::read(_art.pictures, &_art.symbols, &_art.vectors)?.into(),
            ),
            false => None,
        },
        #[cfg(feature = "standard")]
        fonts: match !headless_bg && exact_windows::Fonts::needed(&plan) {
            true => Some(exact_windows::Fonts::read(&plan, _art.fonts)?.into()),
            false => None,
        },
        #[cfg(feature = "standard")]
        manifest: serde_json::json!({ "grants": app.grants }).to_string(),
        #[cfg(feature = "standard")]
        app: Some(app.clone()),
        #[cfg(feature = "standard")]
        kept: None,
        #[cfg(feature = "standard")]
        _instance: None,
        #[cfg(feature = "standard")]
        carriers: Default::default(),
        #[cfg(feature = "standard")]
        place: None,
        #[cfg(feature = "script")]
        script: match script && !_has_app_code && !joined {
            true => Some(exact_windows::Script::sending(&plan, app.module.clone())?),
            false => None,
        },
        #[cfg(feature = "app-code")]
        app_code: None,
        #[cfg(feature = "modules")]
        modules: None,
        #[cfg(feature = "toast-activation")]
        activation: None,
        #[cfg(feature = "queries")]
        queries: None,
        #[cfg(feature = "web-only")]
        web: (!headless_bg)
            .then(|| web(&app, _art.documents))
            .transpose()?,
    };
    #[cfg(feature = "app-code")]
    if let Some(code) = &app.app_code {
        let digest = code.digest_bytes()?;
        if let Some(dll_bytes) = package.app_code {
            use sha2::Digest;
            if sha2::Sha256::digest(dll_bytes)[..] != digest {
                return Err(format!(
                    "{} is damaged. Replace the executable.",
                    exact_windows_api::APP_CODE_FILE
                ));
            }
        }
        if _request == Request::Verify {
            if package.app_code.is_none() {
                let dir = package
                    .dir
                    .as_deref()
                    .ok_or("Missing folder for exact_app_code.dll")?;
                code.check(&dir.join(exact_windows_api::APP_CODE_FILE))?;
            }
            #[cfg(feature = "script-app-code")]
            if app.script && exact_core_plan::has_app_sources(&plan) {
                exact_windows::Script::<std::sync::Arc<exact_windows::AppFiles>>::verify_sending_with_direct(
                    &plan,
                    &app.module,
                    &code.sources,
                )?;
            }
        } else {
            let identity = || {
                exact_windows::app_code::AppIdentity::new(
                    &app.id,
                    _request == Request::Dev || app.dev,
                )
            };
            #[cfg(feature = "app-code-http")]
            let identity = || package.identity.get_or_init(identity).clone();
            let open = |path: &std::path::Path| {
                exact_windows::AppCode::open_file(path, Some(digest), &plan, code.http, identity())
            };
            let mut app_code = if let Some(dll_bytes) = package.app_code {
                #[cfg(feature = "portable")]
                {
                    open_embedded(
                        modules::embedded_library(
                            exact_windows_api::APP_CODE_FILE,
                            digest,
                            dll_bytes,
                        )?,
                        open,
                    )?
                }
                #[cfg(not(feature = "portable"))]
                {
                    let _ = dll_bytes;
                    return Err("Embedded app code requires a portable Windows build.".into());
                }
            } else {
                let dir = package
                    .dir
                    .as_deref()
                    .ok_or("Missing folder for exact_app_code.dll")?;
                let path = dir.join(exact_windows_api::APP_CODE_FILE);
                code.check(&path)?;
                open(&path)?
            };
            if _request == Request::Dev && plan.router.is_some() {
                app_code = app_code.with_dev_nav(folder(&app).ok());
            }
            #[cfg(feature = "script-app-code")]
            if !headless_bg && app.script && exact_core_plan::has_app_sources(&plan) {
                let libs = app_code.libraries();
                page.script = Some(exact_windows::Script::sending_with_libraries(
                    &plan,
                    app.module.clone(),
                    &code.sources,
                    libs,
                )?);
            }
            #[cfg(feature = "provider-images")]
            if let Some(artwork) = &mut page.artwork {
                let mut decoders = Default::default();
                app_code.add_decoders(&mut decoders);
                if !decoders.is_empty() {
                    let artwork = std::sync::Arc::make_mut(artwork);
                    artwork
                        .decoders
                        .get_or_insert_with(Default::default)
                        .0
                        .extend(decoders);
                }
            }
            page.app_code = Some(app_code);
        }
    }
    #[cfg(feature = "script")]
    if page.script.is_some() {
        page.script_files(folder(&app));
    }
    link(&app, &plan, &mut page)?;
    #[cfg(all(feature = "modules", feature = "app-code"))]
    if let (Some(app_code), Some(modules)) = (page.app_code.as_ref(), page.modules.as_ref()) {
        app_code.set_package_host(modules.package_host());
    }
    #[cfg(all(feature = "modules", feature = "script"))]
    if let Some(modules) = page.modules.as_mut().filter(|_| joined) {
        exact_js_ibex::IbexAppCarrier::verify_partition(&plan, &app.module, &[])?;
        modules.run_script(&plan, app.module.clone())?;
    }
    if !headless_bg {
        match runner {
            Runner::Plain => Program::admit(plan.clone(), &app.start)?,
            _ => Program::admit_with(plan.clone(), &app.start, &page)?,
        };
    }
    Ok((app, plan, page))
}

/// The app's documents, and where WebView2 keeps its files.
#[cfg(feature = "web-only")]
fn web(
    app: &App,
    documents: std::collections::BTreeMap<u32, Vec<u8>>,
) -> Result<std::sync::Arc<exact_windows::frames::Web>, String> {
    let html = |(at, bytes)| Some((at, String::from_utf8(bytes).ok()?.into()));
    Ok(std::sync::Arc::new(exact_windows::frames::Web {
        documents: documents.into_iter().filter_map(html).collect(),
        #[cfg(windows)]
        folder: folder(app)?.join("webview"),
        #[cfg(not(windows))]
        folder: Default::default(),
        inspect: app.dev,
    }))
}

/// The program's entry. On another system it can only explain itself.
pub fn main(runner: Runner) {
    start(runner, None, None, |_, _, _, _| Ok(()));
}

fn start(
    runner: Runner,
    embedded: Option<&[u8]>,
    embedded_app_code: Option<&[u8]>,
    link: impl Fn(Request, &App, &Plan, &mut Standard) -> Result<(), String> + Sync,
) {
    #[cfg(windows)]
    window::main(runner, embedded, embedded_app_code, link);
    #[cfg(not(windows))]
    {
        let _ = (embedded, embedded_app_code, link);
        eprintln!("run {} on Windows", runner.program());
        std::process::exit(1);
    }
}

#[cfg(all(test, feature = "canvas-capture"))]
#[test]
fn capture_files_keeps_only_app_writes() {
    if std::env::var_os("LOCALAPPDATA").is_none() {
        let folder = tempfile::tempdir().unwrap();
        assert!(std::process::Command::new(std::env::current_exe().unwrap())
            .env("LOCALAPPDATA", folder.path())
            .args(["--exact", "capture_files_keeps_only_app_writes"])
            .status()
            .unwrap()
            .success());
        return;
    }
    let mut page = Standard::default();
    page.app = Some(App {
        id: "org.example.ink".into(),
        grants: [
            "fs.write screenshots:/",
            "fs.write app:/data/meter.png",
            "fs.read app:/data",
            "fs.write doc:/chosen",
            "fs.write app:/tmp\nfs.write app:/data",
        ]
        .map(String::from)
        .into(),
        ..Default::default()
    });
    let ([data, cache, tmp], lines) = page.capture_files().unwrap();
    assert!(data.ends_with("Exact/apps/org.example.ink"));
    assert!(cache.ends_with("Exact/apps/cache/org.example.ink"));
    assert!(tmp.ends_with("Exact/apps/tmp/org.example.ink"));
    exact_grants::GrantSet::parse(&lines).unwrap();
    assert_eq!(lines, "fs.write app:/data/meter.png");
}

#[cfg(all(feature = "toast-activation", any(windows, test)))]
fn lock_for_removal(data: &std::path::Path) -> Result<Option<saved::Folder>, String> {
    let state = data.join("state");
    if !state.try_exists().map_err(|e| e.to_string())? {
        return Ok(None);
    }
    saved::Folder::open(state)?
        .map(Some)
        .ok_or_else(|| "Close the app before removing its reminders.".into())
}

#[cfg(feature = "toast-activation")]
#[test]
fn removal_leaves_a_new_profile_alone_and_respects_the_running_app() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    assert!(lock_for_removal(data).unwrap().is_none());
    let state = data.join("state");
    assert!(!state.exists());
    let owner = saved::Folder::open(state).unwrap().unwrap();
    assert!(lock_for_removal(data).is_err());
    drop(owner);
    assert!(lock_for_removal(data).unwrap().is_some());
}

#[cfg(all(test, feature = "standard"))]
mod kept_tests;
