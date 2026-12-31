//! The Windows side of a packaged app.
use crate::{folder, load, request, Asked, Request, Standard};
use exact_plan::Plan;
use exact_windows::{alert, Shell, Sources, Window, WindowKind};
use exact_windows_api::{App, Runner};
use std::io::{Read, Write};

/// Take the app's folder. When a window of the app is already open, bring it
/// forward instead. A window that is closing frees the folder soon.
#[cfg(feature = "standard")]
fn claim(app: &App, page: &mut Standard) -> Result<bool, String> {
    let path = folder(app)?.join("state");
    let owner = path.join("window");
    for _ in 0..200 {
        if let Some(folder) = crate::saved::Folder::open(path.clone())? {
            std::fs::write(owner, std::process::id().to_string()).map_err(|e| e.to_string())?;
            page.keep(folder, |text| alert("Exact", text))?;
            return Ok(true);
        }
        #[cfg(feature = "login-item")]
        if exact_windows::launched_at_login() {
            return Ok(false);
        }
        let process = std::fs::read_to_string(&owner).ok();
        if process.is_some_and(|id| id.parse().is_ok_and(exact_windows::raise)) {
            return Ok(false);
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Err("Another copy of this app is still finishing. Try again in a moment.".into())
}

fn report(window: Window) {
    let mut out = std::io::stdout();
    let _ = writeln!(out, "ready").and_then(|()| out.flush());
    std::thread::spawn(move || {
        // The parent writes nothing. Closing the pipe or exiting ends this read.
        let _ = std::io::stdin().read_to_end(&mut Vec::new());
        window.close();
    });
}

fn open<C: Sources>(plan: Plan, app: App, calls: C, dev: bool) -> Result<(), String> {
    let place = folder(&app).ok().map(|dir| dir.join("window"));
    let shell = Shell {
        place,
        title: app.name,
        kind: match app.window.kind {
            exact_windows_api::WindowKind::Overlay => WindowKind::Overlay,
            exact_windows_api::WindowKind::Framed => WindowKind::Framed {
                size: (app.window.width, app.window.height),
                minimum: (app.window.min_width, app.window.min_height),
            },
        },
        #[cfg(feature = "standard")]
        keep: app.window.keep_running,
        #[cfg(feature = "standard")]
        hints: app.hints,
        opened: dev.then(|| Box::new(report) as _),
    };
    exact_windows::run_app(plan, &app.start, calls, shell)
}

fn run(
    runner: Runner,
    embedded: Option<&[u8]>,
    embedded_app_code: Option<&[u8]>,
    (request, package): Asked,
    link: impl FnOnce(Request, &App, &Plan, &mut Standard) -> Result<(), String>,
) -> Result<(), String> {
    if request == Request::Protocol {
        // The CLI does not put a debug build in a release.
        let debug = if cfg!(debug_assertions) { " debug" } else { "" };
        println!("{}{debug}", exact_windows_api::protocol(runner));
        return Ok(());
    }
    #[cfg_attr(not(feature = "app-code-background"), allow(unused_mut))]
    let (app, plan, mut _page) = load(
        runner,
        request,
        embedded,
        embedded_app_code,
        package,
        |app, plan, page| link(request, app, plan, page),
    )?;
    #[cfg(feature = "toast-activation")]
    match request {
        Request::ToastManifest => {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let name = exe
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or("Missing program name")?;
            println!("{}", exact_windows::reminders::manifest(&app.id, name));
            return Ok(());
        }
        Request::UnregisterToasts => {
            let dir = folder(&app)?;
            let _owner = crate::lock_for_removal(&dir)?;
            return exact_windows::reminders::unregister(&app.id, &dir);
        }
        _ => {}
    }
    let dev = request == Request::Dev;
    match (request, runner) {
        (Request::Verify, _) => Ok(()),
        #[cfg(feature = "app-code-background")]
        (Request::CleanBackground, _) => {
            let _ = exact_windows::app_code_services::clean_background_schedules(&app.id, app.dev)?;
            Ok(())
        }
        #[cfg(feature = "app-code-background")]
        (Request::Background(source), _) => {
            let Some(app_code) = _page.app_code.as_mut() else {
                return Err("This app has no compiled app code for --background".into());
            };
            app_code.run_headless(source)?;
            Ok(())
        }
        (_, Runner::Plain) => open(plan, app, (), dev),
        #[cfg(feature = "standard")]
        _ => {
            let mut page = _page;
            page.place = Some(if plan.locale.is_some() {
                exact_windows::system_place::<true>
            } else {
                exact_windows::system_place::<false>
            });
            if exact_windows_api::keeps(&app, &plan) && !claim(&app, &mut page)? {
                return Ok(());
            }
            #[cfg(feature = "toast-activation")]
            let _listener = if let Some(active) = &page.activation {
                active.start(&folder(&app)?);
                let listen = || exact_windows::reminders::listen(&app.id, active.clone());
                if request == Request::Toast {
                    let Some(listener) = active.launch(listen)? else {
                        return Ok(());
                    };
                    Some(listener)
                } else {
                    Some(listen()?)
                }
            } else {
                None
            };
            open(plan, app, page, dev)
        }
        #[cfg(not(feature = "standard"))]
        _ => Err("this is the plain program".into()),
    }
}

pub fn main(
    runner: Runner,
    embedded: Option<&[u8]>,
    embedded_app_code: Option<&[u8]>,
    link: impl FnOnce(Request, &App, &Plan, &mut Standard) -> Result<(), String>,
) {
    let request = request(std::env::args_os().skip(1));
    let person = request == Ok((Request::Open, None));
    if let Err(error) =
        request.and_then(|asked| run(runner, embedded, embedded_app_code, asked, link))
    {
        eprintln!("{error}");
        if person {
            alert("This app could not start", &error);
        }
        std::process::exit(1);
    }
}
