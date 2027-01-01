//! The Windows side of a packaged app.
use crate::{folder, request, Asked, Package, Request, Standard};
use exact_plan::Plan;
use exact_windows::{alert, Shell, Sources, Window, WindowKind};
use exact_windows_api::{App, Runner};
use std::io::{Read, Write};

fn report(window: Window) {
    let mut out = std::io::stdout();
    let _ = writeln!(out, "ready").and_then(|()| out.flush());
    std::thread::spawn(move || {
        // The parent writes nothing. Closing the pipe or exiting ends this read.
        let _ = std::io::stdin().read_to_end(&mut Vec::new());
        window.close();
    });
}

/// The frame of a window. `place` is 0 for the first of the app's open windows, and each has a
/// file of its own for where the person left it.
fn shell(app: &App, place: usize, dev: bool) -> Shell {
    let file = match place {
        0 => "window".to_owned(),
        n => format!("window-{}", n + 1),
    };
    Shell {
        place: folder(app).ok().map(|dir| dir.join(file)),
        title: app.name.clone(),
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
    }
}

fn open<C: Sources>(plan: Plan, app: App, calls: C, dev: bool) -> Result<(), String> {
    exact_windows::run_app(plan, &app.start, calls, shell(&app, 0, dev))
}

/// Run an app that can open more windows. `next` prepares the page of a later one.
#[cfg(feature = "standard")]
fn open_all(
    plan: Plan,
    app: App,
    mut first: Standard,
    dev: bool,
    next: impl Fn() -> Result<Standard, String> + Sync,
) -> Result<(), String> {
    let together = crate::together::Together::of(&mut first);
    let next = || {
        let mut page = next()?;
        together.join(&mut page);
        Ok(page)
    };
    let frame = |seat: &exact_windows::app_windows::Seat| {
        let mut shell = shell(&app, seat.place(), dev && seat.first());
        // One window goes on without being seen, and the others close.
        shell.keep &= seat.first();
        shell
    };
    exact_windows::run_windows(plan, &app.start, first, next, frame)
}

fn run(
    runner: Runner,
    embedded: Option<&[u8]>,
    embedded_app_code: Option<&[u8]>,
    (request, package): Asked,
    link: impl Fn(Request, &App, &Plan, &mut Standard) -> Result<(), String> + Sync,
) -> Result<(), String> {
    if request == Request::Protocol {
        // The CLI does not put a debug build in a release.
        let debug = if cfg!(debug_assertions) { " debug" } else { "" };
        println!("{}{debug}", exact_windows_api::protocol(runner));
        return Ok(());
    }
    let package = Package::open(embedded, embedded_app_code, package)?;
    let load = |request| {
        let link = |app: &_, plan: &_, page: &mut _| link(request, app, plan, page);
        package.load(runner, request, link)
    };
    #[cfg_attr(not(feature = "app-code-background"), allow(unused_mut))]
    let (app, plan, mut _page) = load(request)?;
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
        (_, Runner::Plain) => {
            drop(package);
            open(plan, app, (), dev)
        }
        #[cfg(feature = "standard")]
        _ => {
            let mut page = _page;
            page.place = Some(if plan.locale.is_some() {
                exact_windows::system_place::<true>
            } else {
                exact_windows::system_place::<false>
            });
            if exact_windows_api::keeps(&app, &plan) {
                let existing = |process: Option<u32>| {
                    #[cfg(feature = "login-item")]
                    if exact_windows::launched_at_login() {
                        return true;
                    }
                    process.is_some_and(exact_windows::raise)
                };
                if !crate::claim::claim(
                    &app,
                    &plan,
                    &mut page,
                    folder(&app),
                    existing,
                    || std::thread::sleep(std::time::Duration::from_millis(100)),
                    |text| alert("Exact", text),
                )? {
                    return Ok(());
                }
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
            // A test drives one window, which stops where the page opens another.
            let several = exact_windows::app_windows::uses(&plan);
            if several && !cfg!(feature = "authored-tests") {
                // Only the first window answers a click or `exact dev`, and returns to its last page.
                return open_all(plan, app, page, dev, || Ok(load(Request::Open)?.2));
            }
            // The page has its own copies of what it shows.
            drop(package);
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
    link: impl Fn(Request, &App, &Plan, &mut Standard) -> Result<(), String> + Sync,
) {
    #[cfg(feature = "authored-tests")]
    exact_windows::keep_errors();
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
