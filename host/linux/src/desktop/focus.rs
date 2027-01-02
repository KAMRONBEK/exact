//! Gives a window of a test the keyboard.
use gtk4::{glib, prelude::*, Window};
use std::time::{Duration, Instant};

pub(in crate::desktop) const LIMIT: Duration = Duration::from_secs(20);

/// Return once `window` has the keyboard, or say after [`LIMIT`] what has it.
///
/// An X server refuses a window that it does not show yet, and a window that closes can move the
/// focus after the request. So ask until the server names the window and GTK has heard of it.
/// A Wayland compositor gives the focus itself.
pub(in crate::desktop) async fn give(window: &Window) -> Result<(), String> {
    within(window, LIMIT).await
}

async fn within(window: &Window, limit: Duration) -> Result<(), String> {
    let start = Instant::now();
    while let Err(seen) = ask(window).await {
        if start.elapsed() >= limit {
            let title = window.title().unwrap_or_default();
            return Err(format!("{title:?} has no keyboard after {limit:?}: {seen}"));
        }
        glib::timeout_future(Duration::from_millis(50)).await;
    }
    Ok(())
}

/// Ask for the keyboard, unless `window` has it. The error is what the window lacks.
async fn ask(window: &Window) -> Result<(), String> {
    if !window.is_mapped() {
        return Err("it is not mapped".into());
    }
    if WidgetExt::display(window).backend().is_x11() {
        let id = id(window).to_string();
        // The first answer is the exact holder. A window manager can give the focus to a child of
        // the window, for which the second answer is the window.
        let holders = xdotool(&["getwindowfocus", "-f", "getwindowfocus"]).await;
        if !holders.lines().any(|holder| holder == id) {
            let answer = xdotool(&["windowfocus", &id]).await;
            return Err(format!(
                "the focus was at {holders:?}, and a request for {id} got {answer:?}"
            ));
        }
    }
    // GTK also calls a window active that is under the pointer while no window has the focus.
    let active = window.is_active().then_some(());
    active.ok_or_else(|| "the display gave it, and GTK has not heard of it".into())
}

/// The number of `window` on its X server.
fn id(window: &Window) -> std::ffi::c_ulong {
    unsafe extern "C" {
        fn gdk_x11_surface_get_xid(surface: *mut std::ffi::c_void) -> std::ffi::c_ulong;
    }
    let surface = window.surface().unwrap();
    // SAFETY: the caller found an X11 display, so this is an X11 surface.
    unsafe { gdk_x11_surface_get_xid(surface.as_ptr().cast()) }
}

/// What xdotool prints, also as an error.
pub(in crate::desktop) async fn xdotool(args: &[&str]) -> String {
    use std::process::{Command, Stdio};
    let mut run = Command::new("xdotool");
    run.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = run.spawn().unwrap();
    while child.try_wait().unwrap().is_none() {
        glib::timeout_future(Duration::from_millis(5)).await;
    }
    let output = child.wait_with_output().unwrap();
    String::from_utf8_lossy(&[output.stdout, output.stderr].concat()).into_owned()
}

#[gtk4::test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_window_gets_the_keyboard_late_and_from_no_window() {
    let window = Window::builder().title("Late").build();
    let show = window.clone();
    glib::MainContext::default().block_on(async move {
        let unseen = within(&window, Duration::ZERO).await.unwrap_err();
        assert!(unseen.ends_with("it is not mapped"), "{unseen}");
        glib::timeout_add_local_once(Duration::from_millis(200), move || show.present());
        give(&window).await.unwrap();

        // 1 is the window under the pointer, which GTK takes for its own focus.
        let id = id(&window).to_string();
        let under = ["mousemove", "--window", &id, "20", "20", "windowfocus", "1"];
        xdotool(&under).await;
        assert!(ask(&window).await.is_err());
        give(&window).await.unwrap();
        assert_eq!(xdotool(&["getwindowfocus", "-f"]).await.trim(), id);
        window.destroy();
    });
}
