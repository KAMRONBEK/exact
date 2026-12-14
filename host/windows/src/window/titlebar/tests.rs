use super::*;
use exact_runner::viewport::DisplayMode;

thread_local! {
    /// The next `extend_frame` fails, as `DwmExtendFrameIntoClientArea`
    /// does with no desktop composition.
    pub(super) static REFUSE_EXTEND: Cell<bool> = const { Cell::new(false) };
}

/// Runs a native window fixture on a thread with an 8 MiB stack. A debug
/// build's window startup needs about 2.7 MiB (measured with
/// `RUST_MIN_STACK`: 2.5 MiB overflows, 2.75 MiB passes), more than the
/// 2 MiB a test thread gets, so on the default stack these fixtures overflow
/// before they assert anything, at a desktop or over ssh. It is deep frames,
/// not unbounded recursion: 3 MiB passes as 32 MiB does.
fn on_a_desktop_stack(test: fn()) {
    let joined = std::thread::Builder::new()
        .name("native window fixture".into())
        .stack_size(8 << 20)
        .spawn(test)
        .unwrap()
        .join();
    if let Err(panic) = joined {
        std::panic::resume_unwind(panic);
    }
}

// Use the suggested outer size as winit would, without actually moving
// the test window to a different monitor or changing system DPI.
unsafe extern "system" fn apply_suggested_size(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    app: usize,
) -> LRESULT {
    unsafe {
        if msg == WM_DPICHANGED {
            let rect = &*(lp as *const RECT);
            let sized = SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                0,
                0,
                rect.right - rect.left,
                rect.bottom - rect.top,
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
            // Handle the resulting resize before the outer DPI message returns.
            let app = &*(app as *const std::cell::RefCell<crate::window::App<()>>);
            app.borrow_mut().resized();
            return sized as LRESULT;
        }
        if msg == WM_NCDESTROY {
            RemoveWindowSubclass(hwnd, Some(apply_suggested_size), id);
        }
        DefSubclassProc(hwnd, msg, wp, lp)
    }
}

#[test]
#[ignore = "requires a native Windows desktop"]
fn native_overlay_hit_test_follows_authored_drag_and_slop() {
    on_a_desktop_stack(native_overlay_hit_test_follows_authored_drag_and_slop_body);
}

#[allow(deprecated)]
fn native_overlay_hit_test_follows_authored_drag_and_slop_body() {
    use crate::accessibility::Event;
    use std::{cell::RefCell, time::Duration};
    use winit::{
        event_loop::EventLoop,
        platform::{pump_events::EventLoopExtPumpEvents, windows::EventLoopBuilderExtWindows},
    };

    let mut events = EventLoop::<Event>::with_user_event()
        .with_any_thread(true)
        .build()
        .unwrap();
    let plan = contract::compile(r#"component App
  view
    row width="env(titlebar-area-width, 100%)" height=100 margin-left="env(titlebar-area-x, 0px)" app-region="drag"
      box width=48 height=90 app-region="no-drag" -exact-hit-slop-right=8
      box width=10 height="env(titlebar-area-height, 40px)" testId="bar-height"
"#).unwrap().encode();
    let compat = r#"{"windowControlsOverlay":true,"painter":"cpu"}"#;
    let mut app = crate::window::tests::windowless_app(events.create_proxy(), &plan);
    app.config = crate::window::tests::test_config(&plan, compat);
    app.config.size = (440., 200.);
    app.direct = false;
    app.painter = crate::window::PainterBoot::windows::<false>(compat);
    let app = Rc::new(RefCell::new(app));
    app.borrow_mut().own_app = Rc::downgrade(&app);
    let mut native = crate::window::file_drop::Window::<_, false>::new(app.clone());
    events.pump_app_events(Some(Duration::ZERO), &mut native);
    let window = app.borrow().window.clone().expect("window started");
    let hwnd = super::hwnd(&window).unwrap();
    let data = {
        let state = app.borrow();
        let bar = state
            .titlebar
            .as_ref()
            .expect("overlay installed at startup");
        assert!(bar.frame.enabled.get());
        Rc::as_ptr(&bar.frame) as usize
    };

    // Place the synthetic DPI size handler below the production subclass.
    // Keep the production callback's reference until WM_NCDESTROY.
    unsafe {
        assert_ne!(RemoveWindowSubclass(hwnd, Some(message), 0), 0);
        assert_ne!(
            SetWindowSubclass(
                hwnd,
                Some(apply_suggested_size),
                0,
                Rc::as_ptr(&app) as usize
            ),
            0
        );
        assert_ne!(SetWindowSubclass(hwnd, Some(message), 0, data), 0);
    }
    let mut hidden = crate::placement::test_frame(hwnd).unwrap();
    assert_eq!(hidden.margins[1], 0);
    hidden.on_screen = false;
    hidden.dpi = 192;
    hidden.monitor_dpi = 96;
    let shown = crate::placement::shown(&hidden, (1., 1.));
    assert_eq!(shown.client.origin[1], shown.outer[1]);
    assert_eq!(
        shown.outer[3] - shown.outer[1] - hidden.margins[3],
        (f64::from(hidden.client[3] - hidden.client[1]) / 2.).round() as i32
    );
    let inner_height = window.inner_size().height as i32;
    let outer = window.outer_size();
    // A synthetic message doesn't change this HWND's monitor DPI. Windows
    // still measures the bottom frame at its real DPI after we remove the
    // stock top calculated for the simulated DPI.
    let bottom_frame = outer.height as i32 - inner_height;
    let (style, ex_style) = unsafe {
        (
            GetWindowLongW(hwnd, GWL_STYLE) as u32,
            GetWindowLongW(hwnd, GWL_EXSTYLE) as u32,
        )
    };
    for (scale, dpi) in [(0.5, 96), (1., 192)] {
        let expected = (inner_height as f32 * scale).round() as i32;
        let mut stock = RECT::default();
        unsafe {
            assert_ne!(
                AdjustWindowRectExForDpi(&mut stock, style, 0, ex_style, dpi),
                0
            );
        }
        assert!(stock.top < 0);
        let mut suggested = RECT {
            right: outer.width as i32,
            bottom: expected - stock.top + bottom_frame,
            ..Default::default()
        };
        unsafe {
            assert_ne!(
                SendMessageW(
                    hwnd,
                    WM_DPICHANGED,
                    (dpi as usize) | ((dpi as usize) << 16),
                    (&mut suggested as *mut RECT) as LPARAM,
                ),
                0
            );
        }
        assert_eq!(window.inner_size().height as i32, expected);
        assert_eq!(
            app.borrow()
                .titlebar
                .as_ref()
                .unwrap()
                .frame
                .dpi_caption
                .get(),
            0
        );
    }
    let geometry = app
        .borrow()
        .titlebar
        .as_ref()
        .unwrap()
        .frame
        .geometry
        .get()
        .unwrap();
    let size = window.inner_size();
    let scale = geometry.dpi as f32 / 96.;
    {
        let mut state = app.borrow_mut();
        let p = state.presenter.as_mut().unwrap();
        assert_eq!(
            p.resize_scaled(size.width as f32 / scale, size.height as f32 / scale, scale),
            None
        );
        p.frame();
    }
    let mut client = RECT::default();
    unsafe {
        assert_ne!(GetClientRect(hwnd, &mut client), 0);
    }
    let origin = unsafe { client_origin(hwnd, client) };
    let classify = |x: f32, y: f32| {
        let x = origin.x + (x * scale).round() as i32;
        let y = origin.y + (y * scale).round() as i32;
        let coordinates = (x as u16 as u32) | ((y as u16 as u32) << 16);
        unsafe { SendMessageW(hwnd, WM_NCHITTEST, 0, coordinates as LPARAM) }
    };
    let area = app
        .borrow()
        .presenter
        .as_ref()
        .unwrap()
        .host()
        .kernel()
        .env()
        .titlebar_area
        .unwrap();
    assert!(area.height < 80.);
    assert_eq!(classify(area.x + 52., 80.), HTCLIENT as LRESULT);
    assert_eq!(classify(area.x + 120., 80.), HTCAPTION as LRESULT);
    let held = app.borrow_mut();
    assert_eq!(classify(area.x + 120., 80.), HTCLIENT as LRESULT);
    drop(held);

    let plain = contract::compile("component App\n  view\n    view\n")
        .unwrap()
        .encode();
    {
        let mut state = app.borrow_mut();
        let presenter = state.presenter.as_mut().unwrap();
        presenter.reload(&plain, ()).unwrap();
        assert_eq!(presenter.host().kernel().env().titlebar_area, Some(area));
    }
    let suggested = RECT {
        right: outer.width as i32,
        bottom: outer.height as i32,
        ..Default::default()
    };
    unsafe {
        assert_ne!(
            SendMessageW(
                hwnd,
                WM_DPICHANGED,
                192 | (192 << 16),
                (&suggested as *const RECT) as LPARAM,
            ),
            0
        );
    }
    let state = app.borrow();
    let frame = &state.titlebar.as_ref().unwrap().frame;
    assert!(!frame.enabled.get());
    assert!(frame.geometry.get().is_none());
    assert_eq!(
        state
            .presenter
            .as_ref()
            .unwrap()
            .host()
            .kernel()
            .env()
            .titlebar_area,
        None
    );
    drop(state);

    let mut state = app.borrow_mut();
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        ShowWindow, SC_MINIMIZE, SW_RESTORE, WM_SYSCOMMAND,
    };
    unsafe {
        SendMessageW(hwnd, WM_SYSCOMMAND, SC_MINIMIZE as usize, 0);
        ShowWindow(hwnd, SW_RESTORE);
    }
    let restored = window.outer_size();
    state.sync_fullscreen(Some(true), crate::fullscreen::UpdateSource::Command);
    assert_eq!(
        state
            .presenter
            .as_ref()
            .unwrap()
            .host()
            .kernel()
            .env()
            .titlebar_area,
        None
    );
    state.presenter.as_mut().unwrap().reload(&plan, ()).unwrap();
    state
        .fit_viewport(crate::fullscreen::UpdateSource::Draw)
        .unwrap();
    {
        let presenter = state.presenter.as_ref().unwrap();
        let bar = state.titlebar.as_ref().unwrap();
        assert!(bar.enabled());
        assert_eq!(bar.frame.unpainted(), None);
        assert_eq!(
            presenter.host().kernel().env().titlebar_area,
            Some(Rect::default())
        );
        let kernel = presenter.host().kernel();
        let height = kernel
            .node_by_key(kernel.find_by_test_id("bar-height")[0])
            .unwrap()
            .frame
            .height;
        assert_eq!(height, 0.);
        assert_eq!(
            presenter
                .host()
                .runner()
                .viewport()
                .preferences
                .display_mode,
            DisplayMode::Fullscreen
        );
    }
    state.hide();
    state.sync_fullscreen(Some(false), crate::fullscreen::UpdateSource::Command);
    state.bring_forward();
    assert!(
        state.pending_show.is_some(),
        "the restored frame has yet to be revealed"
    );
    assert_eq!(window.outer_size(), restored);
    let presenter = state.presenter.as_ref().unwrap();
    assert_eq!(
        presenter
            .host()
            .runner()
            .viewport()
            .preferences
            .display_mode,
        DisplayMode::WindowControlsOverlay
    );
    assert!(presenter
        .host()
        .kernel()
        .env()
        .titlebar_area
        .is_some_and(|restored_area| restored_area.height > 0.));
    let scale = window.scale_factor() as f32;
    let client = window.inner_size();
    assert_eq!(
        presenter.viewport(),
        (client.width as f32 / scale, client.height as f32 / scale)
    );
}

#[test]
fn a_left_caption_leaves_the_area_to_its_right() {
    let area = available_area(1000, [0, 0, 138, 32], 6);
    assert_eq!(
        [area.left, area.top, area.right, area.bottom],
        [138, 6, 1000, 32]
    );
}

#[test]
fn a_partial_maximized_caption_measurement_keeps_the_whole_strip() {
    let client = RECT {
        right: 1_000,
        bottom: 600,
        ..Default::default()
    };
    let group = client_rect(
        RECT {
            left: 867,
            top: 0,
            right: 1_012,
            bottom: 54,
        },
        -13,
        -13,
        client,
    );
    let close = client_rect(
        RECT {
            left: 1932,
            top: 25,
            right: 1980,
            bottom: 81,
        },
        -980,
        -25,
        client,
    )
    .unwrap();
    assert_eq!(
        [close.left, close.top, close.right, close.bottom],
        [952, 0, 1000, 56]
    );
    let union = caption_bounds(group, &[None, None, Some((close, HTCLOSE as LRESULT))]).unwrap();
    assert_eq!(
        [union.left, union.top, union.right, union.bottom],
        [854, 0, 1000, 56]
    );
}

#[test]
fn a_close_only_measurement_reserves_room_for_three_buttons() {
    let client = RECT {
        right: 1_000,
        bottom: 600,
        ..Default::default()
    };
    for (close, expected) in [([952, 1000], [856, 1000]), ([0, 48], [0, 144])] {
        let [left, right] = close;
        let close = RECT {
            left,
            right,
            top: 0,
            bottom: 56,
        };
        let buttons = [None, None, Some((close, HTCLOSE as LRESULT))];
        let group = caption_fallback(client, &buttons, 0, 40, 45, false);
        let bounds = caption_bounds(group, &buttons).unwrap();
        assert_eq!([bounds.left, bounds.right], expected);
        assert_eq!([bounds.top, bounds.bottom], [0, 56]);
        let geometry = Geometry {
            area: RECT::default(),
            buttons: Some([bounds.left, bounds.top, bounds.right, bounds.bottom]),
            maximized_buttons: buttons,
            slots: Slots::default(),
            dpi: 96,
        };
        let missing = if left == 0 { 90 } else { 910 };
        let hit = |x| caption_hit(&geometry, POINT { x, y: 25 });
        assert_eq!(hit(missing), Some(HTCLIENT as LRESULT));
        assert_eq!(hit(left + 24), Some(HTCLOSE as LRESULT));
        assert_eq!(hit(500), None);
    }
}

/// A maximized caption whose close alone Windows measured: the reserved
/// strip's other slots answer as Windows' own caption does, but only for
/// buttons the window has.
#[test]
fn an_unmeasured_restore_slot_answers_as_the_maximize_button() {
    let client = RECT {
        right: 1_000,
        bottom: 600,
        ..Default::default()
    };
    for mirrored in [false, true] {
        let close = if mirrored { [0, 48] } else { [952, 1000] };
        let close = RECT {
            left: close[0],
            right: close[1],
            top: 0,
            bottom: 56,
        };
        let buttons = [None, None, Some((close, HTCLOSE as LRESULT))];
        let bounds = caption_bounds(
            caption_fallback(client, &buttons, 0, 40, 45, mirrored),
            &buttons,
        )
        .unwrap();
        let geometry = |slots| Geometry {
            area: RECT::default(),
            buttons: Some([bounds.left, bounds.top, bounds.right, bounds.bottom]),
            maximized_buttons: buttons,
            slots,
            dpi: 96,
        };
        // From the close end: 0..48 close, 48..96 restore, 96..144 minimize.
        let at = |from_close: i32| {
            if mirrored {
                from_close
            } else {
                999 - from_close
            }
        };
        let both = geometry(Slots {
            minimize: true,
            maximize: true,
            mirrored,
        });
        let hit = |g: &Geometry, x| caption_hit(g, POINT { x: at(x), y: 25 });
        assert_eq!(hit(&both, 10), Some(HTCLOSE as LRESULT), "{mirrored}");
        assert_eq!(hit(&both, 48), Some(HTMAXBUTTON as LRESULT), "{mirrored}");
        assert_eq!(hit(&both, 95), Some(HTMAXBUTTON as LRESULT), "{mirrored}");
        assert_eq!(hit(&both, 96), Some(HTMINBUTTON as LRESULT), "{mirrored}");
        assert_eq!(hit(&both, 143), Some(HTMINBUTTON as LRESULT), "{mirrored}");
        assert_eq!(hit(&both, 144), None, "past the strip: {mirrored}");
        // No WS_MINIMIZEBOX: that slot stays out of dragging, and does nothing.
        let no_min = geometry(Slots {
            minimize: false,
            maximize: true,
            mirrored,
        });
        assert_eq!(hit(&no_min, 60), Some(HTMAXBUTTON as LRESULT));
        assert_eq!(hit(&no_min, 120), Some(HTCLIENT as LRESULT));
    }
    // A measured but unavailable Restore is not answered for.
    let close = RECT {
        left: 952,
        right: 1000,
        top: 0,
        bottom: 56,
    };
    let restore = RECT {
        left: 904,
        right: 952,
        ..close
    };
    let buttons = [None, Some((restore, 0)), Some((close, HTCLOSE as LRESULT))];
    let bounds = caption_bounds(
        caption_fallback(client, &buttons, 0, 40, 45, false),
        &buttons,
    )
    .unwrap();
    let geometry = Geometry {
        area: RECT::default(),
        buttons: Some([bounds.left, bounds.top, bounds.right, bounds.bottom]),
        maximized_buttons: buttons,
        slots: Slots {
            minimize: true,
            maximize: true,
            mirrored: false,
        },
        dpi: 96,
    };
    let hit = |x| caption_hit(&geometry, POINT { x, y: 25 });
    assert_eq!(hit(920), Some(HTCLIENT as LRESULT));
    assert_eq!(hit(870), Some(HTMINBUTTON as LRESULT));
}

/// On this desktop: an overlay DWM refused at startup is asked for again by
/// the next plan; maximized, each caption slot answers its button even when
/// Windows' measurement of Restore is missing, and the hidden window's
/// client top is foreseen where `WM_NCCALCSIZE` puts it. Run alone: winit
/// makes one event loop per process.
#[test]
#[ignore = "requires a native Windows desktop"]
fn a_refused_overlay_retries_and_a_maximized_one_answers_each_slot() {
    on_a_desktop_stack(a_refused_overlay_retries_and_a_maximized_one_answers_each_slot_body);
}

#[allow(deprecated)]
fn a_refused_overlay_retries_and_a_maximized_one_answers_each_slot_body() {
    use crate::accessibility::Event;
    use std::{cell::RefCell, time::Duration};
    use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_MAXIMIZE};
    use winit::{
        event_loop::EventLoop,
        platform::{pump_events::EventLoopExtPumpEvents, windows::EventLoopBuilderExtWindows},
    };

    let mut events = EventLoop::<Event>::with_user_event()
        .with_any_thread(true)
        .build()
        .unwrap();
    let source = r#"component App
  view
    row width="env(titlebar-area-width, 100%)" height=100 margin-left="env(titlebar-area-x, 0px)" app-region="drag"
      box width=10 height="env(titlebar-area-height, 40px)" testId="bar-height"
"#;
    let plan = contract::compile(source).unwrap().encode();
    let compat = r#"{"windowControlsOverlay":true,"painter":"cpu"}"#;
    let mut app = crate::window::tests::windowless_app(events.create_proxy(), &plan);
    app.config = crate::window::tests::test_config(&plan, compat);
    app.config.size = (640., 360.);
    app.direct = false;
    app.painter = crate::window::PainterBoot::windows::<false>(compat);
    let app = Rc::new(RefCell::new(app));
    app.borrow_mut().own_app = Rc::downgrade(&app);
    let mut native = crate::window::file_drop::Window::<_, false>::new(app.clone());
    REFUSE_EXTEND.with(|refuse| refuse.set(true));
    events.pump_app_events(Some(Duration::ZERO), &mut native);
    assert!(!REFUSE_EXTEND.with(Cell::get), "startup asked DWM");
    let window = app.borrow().window.clone().expect("window started");
    let hwnd = super::hwnd(&window).unwrap();
    {
        let state = app.borrow();
        let bar = state.titlebar.as_ref().expect("the refused bar is kept");
        assert!(!bar.enabled());
        let p = state.presenter.as_ref().unwrap();
        assert_eq!(p.host().kernel().env().titlebar_area, None);
    }
    // The next plan (a reload, the same source) asks DWM again.
    {
        let mut state = app.borrow_mut();
        let p = state.presenter.as_mut().unwrap();
        p.reload(&plan, ()).unwrap();
        state
            .fit_viewport(crate::fullscreen::UpdateSource::Draw)
            .unwrap();
        let bar = state.titlebar.as_ref().unwrap();
        assert!(bar.enabled(), "retried at the next plan");
        let area = state
            .presenter
            .as_ref()
            .unwrap()
            .host()
            .kernel()
            .env()
            .titlebar_area;
        assert!(area.is_some_and(|a| a.height > 0.), "{area:?}");
    }

    unsafe { ShowWindow(hwnd, SW_MAXIMIZE) };
    events.pump_app_events(Some(Duration::ZERO), &mut native);
    assert!(window.is_maximized());
    let frame = Rc::as_ptr(&app.borrow().titlebar.as_ref().unwrap().frame);
    // SAFETY: the bar lives as long as the window, which outlives this test's reads.
    let frame = unsafe { &*frame };
    unsafe { frame.refresh(hwnd) };
    let geometry = frame.geometry.get().expect("a maximized caption");
    let strip = geometry.buttons.expect("a caption strip");
    let measured = geometry
        .maximized_buttons
        .map(|b| b.map(|(r, hit)| ([r.left, r.top, r.right, r.bottom], hit)));
    eprintln!("dpi {} strip {strip:?} measured {measured:?}", geometry.dpi);
    let mut client = RECT::default();
    unsafe { assert_ne!(GetClientRect(hwnd, &mut client), 0) };
    let origin = unsafe { client_origin(hwnd, client) };
    let classify = |x: i32, y: i32| {
        let (x, y) = (origin.x + x, origin.y + y);
        let coordinates = (x as u16 as u32) | ((y as u16 as u32) << 16);
        unsafe { SendMessageW(hwnd, WM_NCHITTEST, 0, coordinates as LPARAM) }
    };
    let width = (strip[2] - strip[0]) / 3;
    let middle = (strip[1] + strip[3]) / 2;
    let slot = |from_close: i32| strip[2] - width * from_close - width / 2;
    let answers = |label: &str| {
        let got = [0, 1, 2].map(|k| classify(slot(k), middle));
        eprintln!("{label}: close/restore/minimize slots answer {got:?}");
        got
    };
    let want = [HTCLOSE, HTMAXBUTTON, HTMINBUTTON].map(|h| h as LRESULT);
    assert_eq!(answers("as measured"), want);
    // What the review saw: Windows measured no Restore button.
    frame.geometry.set(Some(Geometry {
        maximized_buttons: [
            geometry.maximized_buttons[0],
            None,
            geometry.maximized_buttons[2],
        ],
        ..geometry
    }));
    assert_eq!(answers("restore unmeasured"), want);
    frame.geometry.set(Some(Geometry {
        maximized_buttons: [None, None, geometry.maximized_buttons[2]],
        ..geometry
    }));
    assert_eq!(answers("close alone measured"), want);
    unsafe { frame.refresh(hwnd) };

    // The hidden maximized window, foreseen at another scale.
    let now = crate::placement::test_frame(hwnd).unwrap();
    eprintln!(
        "maximized frame: outer {:?} client {:?} margins {:?} work {:?}",
        now.outer, now.client, now.margins, now.work
    );
    assert_eq!(now.client[1], now.work[1], "WM_NCCALCSIZE's client top");
    assert_eq!(now.margins[1], 0, "an overlay has no top margin");
    for other in [96, 144, 192].into_iter().filter(|&d| d != now.dpi) {
        let hidden = crate::placement::Frame {
            on_screen: false,
            monitor_dpi: other,
            ..now
        };
        let shown = crate::placement::shown(&hidden, (1., 1.));
        assert_eq!(shown.client.origin[1], now.work[1], "at {other} dpi");
    }
}
