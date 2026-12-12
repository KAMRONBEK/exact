use super::*;

#[test]
fn selector_and_point_validation_rejects_invalid_inputs() {
    for invalid in [
        json!({"rect": {"x": 0, "y": 0, "width": 10, "height": 10}}),
        json!({"screen": {}, "window": "gone"}),
        json!({"cursor": "sometimes"}),
        json!({"cursor": 1}),
        json!({"window": "gone", "rect": {"x": 0, "y": 0, "width": 10, "height": 10}}),
        json!({"window": "gone", "cursor": "sometimes"}),
        json!({"window": 1}),
        json!({"screen": 1}),
        json!({"screen": {}, "rect": 1}),
        json!({"point": 1}),
        json!({"point": {"x": 10}}),
        json!({"point": {"x": "10", "y": 20}}),
    ] {
        assert_eq!(
            selection::validate(&invalid).err().unwrap().0,
            "TypeError",
            "{invalid}"
        );
    }
    for bad_point in [
        json!({}),
        json!({"x": 10}),
        json!({"x": "10", "y": 20}),
        json!({"x": null, "y": 0}),
    ] {
        assert_eq!(
            parse_point(&bad_point).unwrap_err().0,
            "TypeError",
            "{bad_point}"
        );
    }
    assert_eq!(
        parse_point(&json!({"x": -12.5, "y": 34.25})).unwrap(),
        [-12.5, 34.25]
    );
}

#[test]
fn gdi_rectangles_keep_negative_origins_and_physical_pixels() {
    for (rect, size) in [
        ([-3440, -1440, 0, 0], (3440, 1440)),
        ([2560, 0, 6000, 1440], (3440, 1440)),
        ([0, -2560, 1440, 0], (1440, 2560)),
    ] {
        assert_eq!(dimensions(rect).unwrap(), size);
    }
    assert!(dimensions([0, 0, 0, 1]).is_err());
    assert!(dimensions([10, 0, 5, 1]).is_err());
    let mut pixels = [1, 2, 3, 0, 255, 128, 0, 42];
    rgba(&mut pixels);
    assert_eq!(pixels, [3, 2, 1, 255, 0, 128, 255, 255]);
}

/// The app reads a record as JSON text and sends it back, with a region,
/// as text. At 104 % text size the scale, and at 150 % a region's edge on
/// a half pixel, are doubles `serde_json`'s default reader shifts by an ulp;
/// Windows native `ScreenCapture` opts into `exact_numbers()` so dispatch
/// decodes them through `exact_runner::json::parse_exact`.
#[test]
fn a_screen_and_region_sent_back_as_json_text_select_the_same_pixels() {
    use crate::displays::{capture_rects, scale, Monitor};
    for (dpi, text_size, x, width, expected) in [
        (96, 1.04, 0., 10., [0, 0, 10, 10]),
        (144, 1., 90.33333333333333, 1., [136, 0, 137, 15]),
    ] {
        let monitor = Monitor {
            rect: [0, 0, 1920, 1080],
            scale: scale(dpi, text_size),
            primary: true,
            instance: 1,
            ..Monitor::default()
        };
        let displays = capture_rects(&[monitor], None);
        let rect = json!({"x": x, "y": 0, "width": width, "height": 10});
        let call = json!({"screen": displays[0].0.json(true), "rect": rect}).to_string();
        let args = exact_runner::json::parse_exact(call.as_bytes()).unwrap();
        let selected = select_displays(&displays, &args).unwrap();
        assert_eq!(selected[0].desktop_rect, expected, "{call}");
    }
}

/// Opaque window handles never expose `HWND`, survive minimize/restore, retain
/// their bound capture item so same-process `HWND` reuse after close returns
/// `NotFoundError`, enforce `WINDOW_HANDLES_MAX`, and clear on destroy.
#[test]
fn window_handles_are_opaque_survive_minimize_and_prune_closed() {
    use std::sync::Arc;
    use wgc::ItemClosed;

    let mut handles: WindowHandles<Arc<ItemClosed<u32>>> = WindowHandles::default();
    let k1 = WindowKey {
        hwnd: 0x1001,
        pid: 42,
        created: 100,
    };
    let k2 = WindowKey {
        hwnd: 0x2002,
        pid: 84,
        created: 200,
    };
    let mut live = vec![k1, k2];
    fn is_live(live: &[WindowKey]) -> impl FnMut(WindowKey, &Arc<ItemClosed<u32>>) -> bool + '_ {
        move |k, item| !item.is_closed() && live.contains(&k)
    }
    let item1 = Arc::new(ItemClosed::<u32>::new());
    let item2 = Arc::new(ItemClosed::<u32>::new());
    let fixed_token = "fedcba9876543210fedcba9876543210";
    let h1 = handles
        .issue_with(
            k1,
            is_live(&live),
            |_| Ok(item1.clone()),
            || Ok(fixed_token.into()),
        )
        .unwrap();
    assert_eq!(h1, fixed_token);
    // Raw HWND representations never resolve as opaque handles.
    for raw in ["0x1001", "1001", "4097"] {
        assert!(handles.resolve(raw, is_live(&live)).is_none(), "{raw}");
    }
    // Issuing again while the bound capture item is open returns the same handle without rebinding.
    assert_eq!(
        handles
            .issue(k1, is_live(&live), |_| unreachable!(
                "must reuse bound item"
            ))
            .unwrap(),
        h1
    );
    let h2 = handles
        .issue(k2, is_live(&live), |_| Ok(item2.clone()))
        .unwrap();
    assert_eq!(h2.len(), 32);
    assert!(h2.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_ne!(h1, h2);
    // Minimizing keeps the capture item open, so the handle resolves after restore.
    let (resolved_k1, resolved_item1) = handles.resolve(&h1, is_live(&live)).unwrap();
    assert_eq!(resolved_k1, k1);
    assert!(Arc::ptr_eq(&resolved_item1, &item1));

    // Same-process HWND reuse: closing window 1 closes its GraphicsCaptureItem;
    // even though the exact same (hwnd, pid, created) stays live for a new window,
    // the stale handle returns None (NotFoundError) and a new lookup binds a fresh item.
    item1.mark_closed();
    assert!(handles.resolve(&h1, is_live(&live)).is_none());
    let item1_reused = Arc::new(ItemClosed::<u32>::new());
    let h1_reused = handles
        .issue(k1, is_live(&live), |_| Ok(item1_reused.clone()))
        .unwrap();
    assert_ne!(h1_reused, h1);
    let (_, resolved_reused) = handles.resolve(&h1_reused, is_live(&live)).unwrap();
    assert!(Arc::ptr_eq(&resolved_reused, &item1_reused));
    assert!(handles.resolve(&h2, is_live(&live)).is_some());

    // Process exit + PID reuse prunes old handles too.
    live.retain(|&k| k != k1);
    assert!(handles.resolve(&h1_reused, is_live(&live)).is_none());
    let pid_reused = WindowKey {
        hwnd: k1.hwnd,
        pid: k1.pid,
        created: 999,
    };
    live.push(pid_reused);
    assert!(handles.resolve(&h1_reused, is_live(&live)).is_none());

    // Bounded to WINDOW_HANDLES_MAX: after pruning closed handles, a full table
    // rejects new lookups with QuotaExceededError while preserving live handles.
    let mut bounded: WindowHandles<Arc<ItemClosed<u32>>> = WindowHandles::default();
    let mut issued = Vec::new();
    let mut items = Vec::new();
    for i in 0..WINDOW_HANDLES_MAX {
        let key = WindowKey {
            hwnd: 0x10000 + i as isize,
            pid: 1,
            created: 1,
        };
        let item = Arc::new(ItemClosed::new());
        let handle = bounded
            .issue(key, |_, it| !it.is_closed(), |_| Ok(item.clone()))
            .unwrap();
        issued.push(handle);
        items.push(item);
    }
    assert_eq!(bounded.entries.len(), WINDOW_HANDLES_MAX);
    // Re-looking up an already-tracked window succeeds even at capacity without rebinding.
    let existing_key = WindowKey {
        hwnd: 0x10000,
        pid: 1,
        created: 1,
    };
    assert_eq!(
        bounded
            .issue(existing_key, |_, it| !it.is_closed(), |_| unreachable!())
            .unwrap(),
        issued[0]
    );
    // A 257th live window fails QuotaExceededError without calling bind or evicting live handles.
    let extra_key = WindowKey {
        hwnd: 0x10000 + WINDOW_HANDLES_MAX as isize,
        pid: 1,
        created: 1,
    };
    assert_eq!(
        bounded
            .issue(extra_key, |_, it| !it.is_closed(), |_| unreachable!())
            .unwrap_err()
            .0,
        "QuotaExceededError"
    );
    assert_eq!(bounded.entries.len(), WINDOW_HANDLES_MAX);
    assert!(bounded
        .resolve(&issued[0], |_, it| !it.is_closed())
        .is_some());
    assert!(bounded
        .resolve(issued.last().unwrap(), |_, it| !it.is_closed())
        .is_some());
    // Closing one tracked window prunes its slot so a new lookup succeeds while keeping the rest.
    items[0].mark_closed();
    let extra_handle = bounded
        .issue(
            extra_key,
            |_, it| !it.is_closed(),
            |_| Ok(Arc::new(ItemClosed::new())),
        )
        .unwrap();
    assert_eq!(bounded.entries.len(), WINDOW_HANDLES_MAX);
    assert!(bounded
        .resolve(&issued[0], |_, it| !it.is_closed())
        .is_none());
    assert!(bounded
        .resolve(&issued[1], |_, it| !it.is_closed())
        .is_some());
    assert!(bounded
        .resolve(&extra_handle, |_, it| !it.is_closed())
        .is_some());
    bounded.clear();
    assert!(bounded
        .resolve(&extra_handle, |_, it| !it.is_closed())
        .is_none());

    // Executable path parsing for CaptureWindowApp, including multi-byte UTF-8 names.
    assert_eq!(
        process_name_parts(r"C:\Windows\System32\notepad.exe"),
        ("notepad".into(), Some("notepad.exe".into()))
    );
    assert_eq!(
        process_name_parts(r"C:\Program Files\App\Code.EXE"),
        ("Code".into(), Some("Code.EXE".into()))
    );
    assert_eq!(
        process_name_parts(r"C:\Apps\guide.工具"),
        ("guide.工具".into(), Some("guide.工具".into()))
    );
    assert_eq!(
        process_name_parts(r"C:\Apps\工具.ExE"),
        ("工具".into(), Some("工具.ExE".into()))
    );
    assert_eq!(
        process_name_parts(r"C:\Apps\.exe"),
        (".exe".into(), Some(".exe".into()))
    );
    assert_eq!(process_name_parts(""), (String::new(), None));
    let info = WindowInfo {
        key: k2,
        title: "Editor".into(),
        app_name: "Code".into(),
        process_name: Some("Code.exe".into()),
        window_rect: [93, 100, 907, 707],
        ext_bounds: [100, 100, 900, 700],
    };
    let rec = window_json(&h2, &info, [80., 80., 640., 480.]);
    assert_eq!(
        rec,
        json!({
            "handle": h2,
            "title": "Editor",
            "frame": {"x": 80.0, "y": 80.0, "width": 640.0, "height": 480.0},
            "app": {"name": "Code", "processName": "Code.exe", "pid": 84}
        })
    );
}

/// Win32 point hit-testing respects shaped window regions: a click inside a
/// shaped window's bounding rectangle but outside its region (in a hole) falls
/// through to the editor underneath or to no window over the bare desktop.
#[test]
fn point_hit_testing_skips_holes_outside_window_region() {
    let shaped_bounds = [100, 100, 500, 400];
    let hole = [200, 180, 360, 300];
    let editor_bounds = [0, 0, 800, 600];
    let in_rect = |r: [i32; 4], [x, y]: [i32; 2]| x >= r[0] && x < r[2] && y >= r[1] && y < r[3];
    let in_shaped_region = |pt: [i32; 2]| in_rect(shaped_bounds, pt) && !in_rect(hole, pt);

    // Direct Win32 WindowFromPoint hit resolves to the editor's top-level window.
    assert_eq!(
        resolve_window_at_point(HitTarget::Capturable(0xE001), || unreachable!()),
        Some(0xE001)
    );
    // Clicking through a hole onto the bare desktop returns None without falling back.
    assert_eq!(
        resolve_window_at_point(HitTarget::DesktopOrNone, || unreachable!()),
        None
    );
    // Under a non-capturable overlay, Z-order fallback tests both bounds and region.
    let z_order = |pt: [i32; 2]| {
        if point_in_window(shaped_bounds, pt, || in_shaped_region(pt)) {
            Some(0x5001)
        } else if point_in_window(editor_bounds, pt, || true) {
            Some(0xE001)
        } else {
            None
        }
    };
    let in_frame_and_region = [120, 120];
    let in_frame_but_hole = [250, 220];
    assert_eq!(
        resolve_window_at_point(HitTarget::SkipOverlay, || z_order(in_frame_and_region)),
        Some(0x5001)
    );
    assert_eq!(
        resolve_window_at_point(HitTarget::SkipOverlay, || z_order(in_frame_but_hole)),
        Some(0xE001)
    );
}

/// Click coordinates from `getPointerPosition` round-trip through
/// `css_point_to_physical` and map 1:1 into window pixels via
/// `(click - frame.origin) * image_size / frame.size` across mixed scales,
/// 104 % Text size, and negative monitor origins.
#[test]
fn desktop_css_points_and_window_frames_map_clicks_to_exact_pixels() {
    use crate::displays::{
        css_point_to_physical, map_css_point_to_physical_origin, pointer, scale,
        window_frame_and_screen, Client, Monitor,
    };
    let monitors = vec![
        Monitor {
            rect: [-2560, -360, 0, 1080],
            work: [-2560, -360, 0, 1040],
            scale: scale(144, 1.04),
            label: "Left".into(),
            ..Monitor::default()
        },
        Monitor {
            rect: [0, 0, 1920, 1080],
            work: [0, 0, 1920, 1040],
            scale: scale(120, 1.04),
            primary: true,
            label: "Primary".into(),
            ..Monitor::default()
        },
        Monitor {
            rect: [1920, 0, 5760, 2160],
            work: [1920, 0, 5760, 2120],
            scale: 2.0,
            label: "4K".into(),
            ..Monitor::default()
        },
    ];
    let client = Some(Client {
        origin: [0, 0],
        dpi: 120,
    });
    // Round-trip physical points on every monitor (including near negative seams).
    for (on, phys) in [
        (0, [-2560, -360]),
        (0, [-3, 400]),
        (0, [-1, 1079]),
        (1, [0, 0]),
        (1, [330, 460]),
        (2, [2500, 750]),
    ] {
        let p = pointer(&monitors, Some(1), on, phys, client).unwrap();
        assert_eq!(
            css_point_to_physical(&monitors, p.at),
            Some(phys),
            "on={on} phys={phys:?} css={:?}",
            p.at
        );
    }
    assert_eq!(css_point_to_physical(&monitors, [99999., 0.]), None);
    assert_eq!(css_point_to_physical(&monitors, [f64::NAN, 0.]), None);

    // Click inside a window on the negative-origin 1.5 * 1.04 monitor maps to exact pixels.
    let win_ext = [-1800, 100, -1000, 700];
    let (frame, screen) = window_frame_and_screen(&monitors, client, win_ext).unwrap();
    assert_eq!(screen.label, "Left");
    assert!(screen.client.is_some());
    let click_phys = [-1640, 620];
    let click_css = pointer(&monitors, Some(1), 0, click_phys, client)
        .unwrap()
        .at;
    let img_w = (win_ext[2] - win_ext[0]) as f64;
    let img_h = (win_ext[3] - win_ext[1]) as f64;
    let mapped_x = (click_css[0] - frame[0]) * img_w / frame[2];
    let mapped_y = (click_css[1] - frame[1]) * img_h / frame[3];
    assert!((mapped_x - 160.).abs() < 1e-6, "mapped_x={mapped_x}");
    assert!((mapped_y - 520.).abs() < 1e-6, "mapped_y={mapped_y}");

    // Window spanning two monitors selects the monitor with larger physical overlap.
    let spanning = [1720, 100, 2920, 900]; // 200x800 on Primary, 1000x800 on 4K
    let (_, best) = window_frame_and_screen(&monitors, client, spanning).unwrap();
    assert_eq!(best.label, "4K");

    // Clicks on both sides of a 1x / 2x mixed-scale seam map to exact physical
    // image pixels when mapped through each click's own display first.
    let mixed = vec![
        Monitor {
            rect: [0, 0, 1920, 1080],
            work: [0, 0, 1920, 1040],
            scale: 1.0,
            primary: true,
            label: "1x".into(),
            ..Monitor::default()
        },
        Monitor {
            rect: [1920, 0, 5760, 2160],
            work: [1920, 0, 5760, 2120],
            scale: 2.0,
            label: "2x".into(),
            ..Monitor::default()
        },
    ];
    let seam_win = [1800, 0, 2200, 300];
    for (on, phys, want) in [
        (0, [1850, 100], [50.0, 100.0]),
        (0, [1919, 100], [119.0, 100.0]),
        (1, [1920, 100], [120.0, 100.0]),
        (1, [2000, 100], [200.0, 100.0]),
    ] {
        let css = pointer(&mixed, Some(0), on, phys, None).unwrap().at;
        let got = map_css_point_to_physical_origin(&mixed, css, [seam_win[0], seam_win[1]])
            .unwrap()
            .unwrap();
        assert!(
            (got[0] - want[0]).abs() < 1e-6 && (got[1] - want[1]).abs() < 1e-6,
            "on={on} phys={phys:?} css={css:?} got={got:?} want={want:?}"
        );
    }

    // Bottom-aligned 1x + 2x displays share identical CSS ScreenDetailed origins
    // with top-aligned displays, yet physical Y differs by 1080 px; host mapping
    // stays exact on both sides of the seam.
    let bottom_aligned = vec![
        mixed[0].clone(),
        Monitor {
            rect: [1920, -1080, 5760, 1080],
            work: [1920, -1080, 5760, 1040],
            scale: 2.0,
            label: "2x-bottom".into(),
            ..Monitor::default()
        },
    ];
    for (on, phys, want) in [
        (0, [1850, 100], [50.0, 100.0]),
        (1, [2000, 100], [200.0, 100.0]),
    ] {
        let css = pointer(&bottom_aligned, Some(0), on, phys, None)
            .unwrap()
            .at;
        let got =
            map_css_point_to_physical_origin(&bottom_aligned, css, [seam_win[0], seam_win[1]])
                .unwrap()
                .unwrap();
        assert!(
            (got[0] - want[0]).abs() < 1e-6 && (got[1] - want[1]).abs() < 1e-6,
            "bottom-aligned on={on} phys={phys:?} got={got:?} want={want:?}"
        );
    }

    // Negative-origin mixed fractional scales with 104% Text size map both sides cleanly.
    let neg_span = [-200, 100, 200, 500];
    for (on, phys, want) in [
        (0, [-100, 250], [100.0, 150.0]),
        (1, [50, 250], [250.0, 150.0]),
    ] {
        let css = pointer(&monitors, Some(1), on, phys, client).unwrap().at;
        let got = map_css_point_to_physical_origin(&monitors, css, [neg_span[0], neg_span[1]])
            .unwrap()
            .unwrap();
        assert!(
            (got[0] - want[0]).abs() < 1e-6 && (got[1] - want[1]).abs() < 1e-6,
            "neg seam on={on} phys={phys:?} got={got:?} want={want:?}"
        );
    }

    // Overflowing finite CSS points fail with TypeError before capturing.
    let only_2x = [mixed[1].clone()];
    assert_eq!(
        map_css_point_to_physical_origin(&only_2x, [1e306, 0.0], [0, 0]).unwrap(),
        Some([2e306, 0.0])
    );
    assert_eq!(
        map_css_point_to_physical_origin(&only_2x, [1e308, 0.0], [0, 0])
            .unwrap_err()
            .0,
        "TypeError"
    );

    // Window completely off all monitors returns None.
    assert!(window_frame_and_screen(&monitors, client, [9000, 9000, 9500, 9500]).is_none());
}

/// WGC texture crop rules, BGRA staging pitch conversion, HRESULT classification,
/// and `WgcSignal` frame/closed/cancel/timeout coordination.
#[test]
fn wgc_crop_readback_errors_and_signal_state_machine() {
    use wgc::*;
    // Frame-pool sizing uses live Win32 bounds (window_rect when ext_bounds lies
    // inside it and fits D3D11's 16384 texture limit, else ext_bounds).
    assert_eq!(
        window_pool_size([93, 100, 907, 707], [100, 100, 900, 700]).unwrap(),
        (814, 607)
    );
    assert_eq!(
        window_pool_size([100, 100, 900, 700], [100, 100, 900, 700]).unwrap(),
        (800, 600)
    );
    assert_eq!(
        window_pool_size([110, 100, 900, 700], [100, 100, 900, 700]).unwrap(),
        (800, 600)
    );
    assert_eq!(
        window_pool_size(
            [-7, 0, D3D11_MAX_TEXTURE_DIM as i32 + 7, 107],
            [0, 0, D3D11_MAX_TEXTURE_DIM as i32, 100],
        )
        .unwrap(),
        (D3D11_MAX_TEXTURE_DIM, 100)
    );
    assert_eq!(
        window_pool_size([0, 0, 100, 100], [0, 0, 0, 100])
            .unwrap_err()
            .0,
        "EncodingError"
    );

    // Capturing a cached window handle after resize ignores stale creation-time
    // item size (800x600) and sizes the pool from the live resized Win32 bounds.
    let mut resized_handles: WindowHandles<std::sync::Arc<ItemClosed<u32>>> =
        WindowHandles::default();
    let resized_key = WindowKey {
        hwnd: 0x3003,
        pid: 77,
        created: 300,
    };
    let bound_item = std::sync::Arc::new(ItemClosed::new());
    let cached_handle = resized_handles
        .issue(
            resized_key,
            |_, item| !item.is_closed(),
            |_| Ok(bound_item.clone()),
        )
        .unwrap();
    let (live_key, live_bound) = resized_handles
        .resolve(&cached_handle, |_, item| !item.is_closed())
        .unwrap();
    assert_eq!(live_key, resized_key);
    assert!(!live_bound.is_closed());
    let resized_win_rect = [93, 100, 1107, 807];
    let resized_ext_bounds = [100, 100, 1100, 800];
    let resized_pool = window_pool_size(resized_win_rect, resized_ext_bounds).unwrap();
    assert_eq!(resized_pool, (1014, 707));
    assert_eq!(
        window_texture_crop(resized_win_rect, resized_ext_bounds, (1000, 700)).unwrap(),
        [0, 0, 1000, 700]
    );
    assert_eq!(
        window_texture_crop(resized_win_rect, resized_ext_bounds, resized_pool).unwrap(),
        [7, 0, 1000, 700]
    );
    // A frame carrying the stale pre-resize ContentSize (800x600) is still rejected.
    assert_eq!(
        window_texture_crop(resized_win_rect, resized_ext_bounds, (800, 600)).unwrap_err(),
        ("EncodingError", "window moved during capture".into())
    );
    assert_eq!(
        read_checked_window(
            || WindowCheck::Present(resized_ext_bounds),
            resized_ext_bounds,
            || Ok(vec![1, 2, 3, 4])
        ),
        Ok(vec![1, 2, 3, 4])
    );

    // Window texture matching DWMWA_EXTENDED_FRAME_BOUNDS directly: zero offset.
    assert_eq!(
        window_texture_crop([93, 100, 907, 707], [100, 100, 900, 700], (800, 600)).unwrap(),
        [0, 0, 800, 600]
    );
    // Window texture matching GetWindowRect (invisible DWM shadow border): cropped to ext_bounds.
    assert_eq!(
        window_texture_crop([93, 100, 907, 707], [100, 100, 900, 700], (814, 607)).unwrap(),
        [7, 0, 800, 600]
    );
    // Window resized mid-capture: EncodingError ("window moved during capture").
    assert_eq!(
        window_texture_crop([93, 100, 907, 707], [100, 100, 900, 700], (850, 600)).unwrap_err(),
        ("EncodingError", "window moved during capture".into())
    );

    // Monitor texture crop validates ContentSize == expected monitor size and crop bounds.
    assert_eq!(
        monitor_texture_crop([17, 35, 151, 82], (3440, 1440), (3440, 1440)).unwrap(),
        [17, 35, 151, 82]
    );
    assert_eq!(
        monitor_texture_crop([0, 0, 100, 100], (1920, 1080), (2560, 1440))
            .unwrap_err()
            .0,
        "NotFoundError"
    );
    assert_eq!(
        monitor_texture_crop([1900, 0, 100, 100], (1920, 1080), (1920, 1080))
            .unwrap_err()
            .0,
        "NotFoundError"
    );

    // D3D11 staging readback respects 256-byte RowPitch, swaps B<->R, forces
    // opaque alpha for monitor captures, and preserves premultiplied alpha for
    // window captures (transparent holes and translucent edges).
    let mut staged = vec![0x99u8; 256 + 8];
    staged[0..8].copy_from_slice(&[10, 20, 30, 0, 40, 50, 60, 128]);
    staged[256..264].copy_from_slice(&[0, 0, 0, 0, 100, 110, 120, 255]);
    assert_eq!(
        bgra_rows_to_rgba(&staged, 256, 2, 2, false).unwrap(),
        vec![30, 20, 10, 255, 60, 50, 40, 255, 0, 0, 0, 255, 120, 110, 100, 255,]
    );
    assert_eq!(
        bgra_rows_to_rgba(&staged, 256, 2, 2, true).unwrap(),
        vec![0, 0, 0, 0, 60, 50, 40, 128, 0, 0, 0, 0, 120, 110, 100, 255,]
    );
    assert_eq!(
        bgra_rows_to_rgba(&staged, 4, 2, 2, false).unwrap_err().0,
        "EncodingError"
    );
    assert_eq!(
        bgra_rows_to_rgba(&staged[..10], 256, 2, 2, true)
            .unwrap_err()
            .0,
        "EncodingError"
    );

    // HRESULT classification.
    for missing_hr in [
        E_INVALIDARG_HR,
        E_HANDLE_HR,
        ERROR_INVALID_WINDOW_HANDLE_HR,
        ERROR_INVALID_MONITOR_HANDLE_HR,
    ] {
        assert_eq!(classify_create_error(missing_hr, "gone").0, "NotFoundError");
    }
    assert_eq!(
        classify_create_error(E_NOINTERFACE_HR, "no iface").0,
        "NotSupportedError"
    );
    assert_eq!(
        classify_create_error(REGDB_E_CLASSNOTREG_HR, "no class").0,
        "NotSupportedError"
    );
    assert_eq!(classify_create_error(-1, "device lost").0, "EncodingError");

    // WgcSignal: frame delivery, extra frame rejected, closed, cancel, timeout.
    let sig = std::sync::Arc::new(WgcSignal::<u32>::new());
    let bg = sig.clone();
    std::thread::scope(|s| {
        s.spawn(move || {
            assert_eq!(bg.deliver_frame(7), None);
            assert_eq!(bg.deliver_frame(8), Some(8));
        });
        assert_eq!(sig.wait(std::time::Duration::from_secs(1)).unwrap(), 7);
    });
    // Late frames arriving after the first frame was taken are rejected immediately.
    assert_eq!(sig.deliver_frame(9), Some(9));
    let closed_sig = WgcSignal::<u32>::new();
    closed_sig.mark_closed();
    assert!(closed_sig.is_closed());
    assert_eq!(closed_sig.deliver_frame(1), Some(1));
    assert_eq!(
        closed_sig
            .wait(std::time::Duration::from_secs(1))
            .unwrap_err()
            .0,
        "NotFoundError"
    );
    let cancel_sig = std::sync::Arc::new(WgcSignal::<u32>::new());
    let cancel_bg = cancel_sig.clone();
    std::thread::scope(|s| {
        let waiter = s.spawn(move || cancel_bg.wait(std::time::Duration::from_secs(5)));
        cancel_sig.cancel();
        assert!(cancel_sig.is_cancelled());
        assert_eq!(waiter.join().unwrap().unwrap_err().0, "AbortError");
    });
    let timeout_sig = WgcSignal::<u32>::new();
    assert_eq!(
        timeout_sig.wait(std::time::Duration::ZERO).unwrap_err().0,
        "EncodingError"
    );

    // ItemClosed decouples item closure from per-capture cancellation and wakes active waiters.
    let item = std::sync::Arc::new(ItemClosed::<u32>::new());
    let sig1 = item.new_signal().unwrap();
    sig1.cancel();
    assert_eq!(
        sig1.wait(std::time::Duration::from_secs(1)).unwrap_err().0,
        "AbortError"
    );
    assert!(!item.is_closed());
    let sig2 = item.new_signal().unwrap();
    assert_eq!(sig2.deliver_frame(42), None);
    assert_eq!(sig2.wait(std::time::Duration::from_secs(1)).unwrap(), 42);
    let sig3 = item.new_signal().unwrap();
    let item_bg = item.clone();
    std::thread::scope(|s| {
        let waiter = s.spawn(move || sig3.wait(std::time::Duration::from_secs(5)));
        item_bg.mark_closed();
        assert_eq!(waiter.join().unwrap().unwrap_err().0, "NotFoundError");
    });
    assert!(item.is_closed());
    let sig_after = item.new_signal().unwrap();
    assert!(sig_after.is_closed());
    assert_eq!(
        sig_after
            .wait(std::time::Duration::from_secs(1))
            .unwrap_err()
            .0,
        "NotFoundError"
    );
}

#[test]
fn read_checked_window_distinguishes_closed_moved_and_capture_error() {
    let expected = [100, 100, 900, 700];
    let moved = [120, 100, 920, 700];
    let wgc_err = || Err(("EncodingError", "device lost".into()));

    let mut ok = [
        WindowCheck::Present(expected),
        WindowCheck::Present(expected),
    ]
    .into_iter();
    assert_eq!(
        read_checked_window(|| ok.next().unwrap(), expected, || Ok(vec![1, 2, 3, 4])),
        Ok(vec![1, 2, 3, 4])
    );
    // Window closed during capture (even if capture returned a COM error): NotFoundError.
    let mut closed = [WindowCheck::Present(expected), WindowCheck::GoneOrHidden].into_iter();
    assert_eq!(
        read_checked_window(|| closed.next().unwrap(), expected, wgc_err),
        Err(selection::missing())
    );
    // Window moved during capture: EncodingError ("window moved during capture").
    let mut shifted = [WindowCheck::Present(expected), WindowCheck::Present(moved)].into_iter();
    assert_eq!(
        read_checked_window(
            || shifted.next().unwrap(),
            expected,
            || Ok(vec![1, 2, 3, 4])
        ),
        Err(("EncodingError", "window moved during capture".into()))
    );
    // Window already minimized/closed before capture: capture does not run.
    assert_eq!(
        read_checked_window(|| WindowCheck::GoneOrHidden, expected, || unreachable!()),
        Err(selection::missing())
    );
}

/// Source-specific monitor tracking across snapshots, `WM_DEVICECHANGE`,
/// per-monitor `WM_DPICHANGED`, `WM_DISPLAYCHANGE`, and Text-size changes:
/// unrelated monitor changes never evict unaffected monitors (across any
/// snapshot/notification ordering), while removal, replacement, DPI restore,
/// or geometry/scale/label changes invalidate the affected monitor.
#[test]
#[allow(unsafe_code)]
fn monitor_tracker_uses_source_specific_invalidation_and_preserves_unaffected_monitors() {
    use crate::displays::{
        capture_rects, classify_display_config, pointer, probe_origin, removed_monitor_path,
        screens, DevBroadcastHdr, DevBroadcastInterface, DisplayConfigStatus, Monitor,
        MonitorTracker, SnapshotPart, DBT_DEVTYP_DEVICEINTERFACE, MONITOR_GUID,
        WIN32_ERROR_ACCESS_DENIED, WIN32_ERROR_INSUFFICIENT_BUFFER, WIN32_ERROR_NOT_SUPPORTED,
        WIN32_ERROR_SUCCESS,
    };
    let watched = || {
        let mut t = MonitorTracker::new();
        assert!(!t.is_watching());
        t.on_display_change(&[], Some("unwatched"));
        t.watch(true);
        assert!(t.is_watching());
        t
    };
    let mut tracker = watched();
    let snapshot = |tracker: &mut MonitorTracker, mut monitors: Vec<Monitor>| {
        tracker.reconcile(&mut monitors);
        capture_rects(&monitors, None)
    };
    let broadcast_buf = |kind: u32, guid: (u32, u16, u16, [u8; 8]), path: &str| -> Vec<u32> {
        let mut wide: Vec<u16> = path.encode_utf16().collect();
        wide.push(0);
        let off = std::mem::offset_of!(DevBroadcastInterface, name);
        let total = (off + wide.len() * 2).max(std::mem::size_of::<DevBroadcastInterface>());
        let words = total.div_ceil(4);
        let mut buf = vec![0u32; words];
        let bytes =
            unsafe { std::slice::from_raw_parts_mut(buf.as_mut_ptr().cast::<u8>(), words * 4) };
        bytes[0..4].copy_from_slice(&(total as u32).to_ne_bytes());
        bytes[4..8].copy_from_slice(&kind.to_ne_bytes());
        bytes[12..16].copy_from_slice(&guid.0.to_ne_bytes());
        bytes[16..18].copy_from_slice(&guid.1.to_ne_bytes());
        bytes[18..20].copy_from_slice(&guid.2.to_ne_bytes());
        bytes[20..28].copy_from_slice(&guid.3);
        for (i, unit) in wide.iter().enumerate() {
            bytes[off + i * 2..off + i * 2 + 2].copy_from_slice(&unit.to_ne_bytes());
        }
        buf
    };
    let wide = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
    let monitor = |target, handle, device: &str, rect: [i32; 4], scale| Monitor {
        rect,
        work: rect,
        scale,
        primary: rect[..2] == [0, 0],
        label: "U2720Q".into(),
        id: (
            handle,
            wide(device),
            Some((7, 0, target)),
            format!(
                r"\\?\DISPLAY#DELA157#5&1&UID{target}#{{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}}"
            ),
        ),
        ..Monitor::default()
    };
    let live = |m: &Monitor| (m.id.0, m.id.1.clone(), m.rect, m.scale.to_bits());
    let a = monitor(1, 0x10001, r"\\.\DISPLAY1", [0, 0, 1920, 1080], 1.25);
    let b = monitor(2, 0x10002, r"\\.\DISPLAY2", [1920, 0, 3840, 1080], 1.25);
    let b_final = monitor(2, 0x10002, r"\\.\DISPLAY2", [1920, 0, 4480, 1440], 1.25);

    // Probe window centers lie strictly inside positive and negative monitor bounds.
    assert_eq!(probe_origin([0, 0, 1920, 1080]), [960, 540]);
    assert_eq!(probe_origin([1920, 0, 3840, 1080]), [2880, 540]);
    assert_eq!(probe_origin([-3440, -1440, 0, 0]), [-1720, -720]);

    // Unwatched tracker assigns instance 0; named captures fail with EncodingError, all-display passes.
    let mut unwatched = MonitorTracker::new();
    let unwatched_displays = snapshot(&mut unwatched, vec![a.clone()]);
    assert_eq!(unwatched_displays[0].1.instance, 0);
    assert_eq!(
        select_displays(
            &unwatched_displays,
            &json!({"screen": unwatched_displays[0].0.json(false)}),
        )
        .unwrap_err()
        .0,
        "EncodingError"
    );
    assert_eq!(
        select_displays(&unwatched_displays, &json!({}))
            .unwrap()
            .len(),
        1
    );

    // `removed_monitor_path` decodes raw `lparam` safely.
    let raw_a = broadcast_buf(
        DBT_DEVTYP_DEVICEINTERFACE,
        MONITOR_GUID,
        &a.id.3.to_ascii_lowercase(),
    );
    assert_eq!(
        unsafe { removed_monitor_path(raw_a.as_ptr().cast()) },
        Some(a.id.3.to_ascii_lowercase())
    );
    let wrong_guid = broadcast_buf(DBT_DEVTYP_DEVICEINTERFACE, (1, 2, 3, [0; 8]), &a.id.3);
    assert_eq!(
        unsafe { removed_monitor_path(wrong_guid.as_ptr().cast()) },
        None
    );
    let short_hdr = DevBroadcastHdr {
        size: std::mem::size_of::<DevBroadcastHdr>() as u32,
        devicetype: 2,
        reserved: 0,
    };
    assert_eq!(
        unsafe { removed_monitor_path(std::ptr::from_ref(&short_hdr).cast()) },
        None
    );
    assert_eq!(unsafe { removed_monitor_path(std::ptr::null()) }, None);

    // Rapid unrelated changes on monitor B preserve unaffected monitor A across
    // any snapshot and WM_DISPLAYCHANGE ordering.
    let init = snapshot(&mut tracker, vec![a.clone(), b.clone()]);
    let (a_init, b_init) = (init[0].1.clone(), init[1].1.clone());
    let s_after_b = snapshot(&mut tracker, vec![a.clone(), b_final.clone()]);
    assert!(unchanged(&s_after_b, &a_init));
    assert!(!unchanged(&s_after_b, &b_init));
    let b_new = s_after_b[1].1.clone();
    tracker.on_display_change(&[live(&a), live(&b_final)], None);
    let s_mid = snapshot(&mut tracker, vec![a.clone(), b_final.clone()]);
    assert!(unchanged(&s_mid, &a_init));
    assert!(unchanged(&s_mid, &b_new));
    tracker.on_display_change(&[live(&a), live(&b_final)], None);
    let s_post = snapshot(&mut tracker, vec![a.clone(), b_final.clone()]);
    assert!(unchanged(&s_post, &a_init));
    assert!(unchanged(&s_post, &b_new));

    // A partial WM_DISPLAYCHANGE read failure (e.g. GetDpiForMonitor(B) fails
    // while A succeeds) preserves A's identity and propagates B's unresolved
    // failure as EncodingError rather than evicting A or returning NotFoundError.
    tracker.on_display_change(&[live(&a)], Some("GetDpiForMonitor: HRESULT 0x80004005"));
    let mut after_partial = vec![a.clone(), b_final.clone()];
    tracker.reconcile(&mut after_partial);
    assert_eq!(tracker.check_monitor(&after_partial, &a_init), Ok(true));
    assert_eq!(
        tracker.check_monitor(&after_partial, &b_new),
        Err("GetDpiForMonitor: HRESULT 0x80004005".into())
    );
    // A brand-new snapshot of B after recovery receives a fresh clean instance.
    let b_recovered = after_partial[1].clone();
    assert_ne!(b_recovered.instance, b_new.instance);
    assert_eq!(
        tracker.check_monitor(&after_partial, &b_recovered),
        Ok(true)
    );
    // A probe gap marks only uncovered monitors as unresolved while preserving covered ones.
    tracker.on_probe_gap(&[a.id.0], "monitor DPI probe registration failed");
    let mut after_gap = vec![a.clone(), b_final.clone()];
    tracker.reconcile(&mut after_gap);
    assert_eq!(tracker.check_monitor(&after_gap, &a_init), Ok(true));
    assert_eq!(
        tracker.check_monitor(&after_gap, &b_recovered),
        Err("monitor DPI probe registration failed".into())
    );
    // Once monitor B is explicitly removed, its unresolved entry is cleared so removal reports NotFoundError.
    tracker.on_device_removed(&b_final.id.3);
    assert_eq!(tracker.check_monitor(&after_gap, &b_recovered), Ok(false));

    // Per-monitor WM_DPICHANGED on secondary monitor B (100% -> 150% -> 100%)
    // invalidates ONLY B while preserving A, and vice versa even while B changed.
    let b_tracked = after_gap[1].clone();
    tracker.on_monitor_dpi_changed(b_final.id.0);
    let after_b_dpi = snapshot(&mut tracker, vec![a.clone(), b_final.clone()]);
    assert!(unchanged(&after_b_dpi, &a_init));
    assert!(!unchanged(&after_b_dpi, &b_tracked));
    let b_after_dpi = after_b_dpi[1].1.clone();
    tracker.on_monitor_dpi_changed(a.id.0);
    let after_a_dpi = snapshot(&mut tracker, vec![a.clone(), b_final.clone()]);
    assert!(!unchanged(&after_a_dpi, &a_init));
    assert!(unchanged(&after_a_dpi, &b_after_dpi));

    // System-wide Text size change invalidates all monitors.
    let a_cur = after_a_dpi[0].1.clone();
    tracker.on_text_scale_change();
    let after_text = snapshot(&mut tracker, vec![a.clone(), b_final.clone()]);
    assert!(!unchanged(&after_text, &a_cur));
    assert!(!unchanged(&after_text, &b_after_dpi));

    // Same-handle / same-path replacement: WM_DEVICECHANGE prunes A and keeps B.
    let a_live = after_text[0].1.clone();
    let b_live = after_text[1].1.clone();
    let decoded_a = unsafe { removed_monitor_path(raw_a.as_ptr().cast()) }.unwrap();
    tracker.on_device_removed(&decoded_a);
    tracker.on_display_change(&[live(&a), live(&b_final)], None);
    let after_replug = snapshot(&mut tracker, vec![a.clone(), b_final.clone()]);
    assert!(!unchanged(&after_replug, &a_live));
    assert!(unchanged(&after_replug, &b_live));

    // Total display enumeration failure marks tracked instances unresolved (EncodingError);
    // dropping the watcher clears live and unresolved state.
    let b_before_fail = after_replug[1].1.clone();
    tracker.on_display_change(&[], Some("EnumDisplayMonitors: failed"));
    let mut after_fail = vec![a.clone(), b_final.clone()];
    tracker.reconcile(&mut after_fail);
    assert_eq!(
        tracker.check_monitor(&after_fail, &b_before_fail),
        Err("EnumDisplayMonitors: failed".into())
    );
    let b_before_unwatch = after_fail[1].clone();
    tracker.watch(false);
    let after_unwatch = snapshot(&mut tracker, vec![a.clone(), b_final.clone()]);
    assert!(!unchanged(&after_unwatch, &b_before_unwatch));

    // Serialized enumeration + reconciliation under one lock prevents stale worker commits.
    let shared = std::sync::Mutex::new(watched());
    let attached = std::sync::atomic::AtomicBool::new(false);
    let enumerate = || -> Result<Vec<Monitor>, String> {
        Ok(if attached.load(std::sync::atomic::Ordering::SeqCst) {
            vec![a.clone(), b.clone()]
        } else {
            vec![a.clone()]
        })
    };
    let enter = std::sync::Barrier::new(2);
    let release = std::sync::Barrier::new(2);
    let (locked_during_enum, selected_b) = std::thread::scope(|s| {
        let worker = s.spawn(|| {
            MonitorTracker::snapshot(&shared, || {
                let list = enumerate()?;
                enter.wait();
                release.wait();
                Ok::<_, String>(list)
            })
            .unwrap()
        });
        enter.wait();
        let locked_during_enum = shared.try_lock().is_err();
        attached.store(true, std::sync::atomic::Ordering::SeqCst);
        let ui = s.spawn(|| MonitorTracker::snapshot(&shared, enumerate).unwrap());
        release.wait();
        let _ = worker.join().unwrap();
        (locked_during_enum, ui.join().unwrap()[1].clone())
    });
    assert!(locked_during_enum);

    // QueryDisplayConfig error classification & complete vs best_effort semantics.
    assert_eq!(
        classify_display_config(WIN32_ERROR_SUCCESS),
        DisplayConfigStatus::Ok
    );
    assert_eq!(
        classify_display_config(WIN32_ERROR_INSUFFICIENT_BUFFER),
        DisplayConfigStatus::Retry
    );
    assert_eq!(
        classify_display_config(WIN32_ERROR_ACCESS_DENIED),
        DisplayConfigStatus::Unavailable
    );
    assert_eq!(
        classify_display_config(WIN32_ERROR_NOT_SUPPORTED),
        DisplayConfigStatus::Unavailable
    );
    assert_eq!(classify_display_config(31), DisplayConfigStatus::Failed(31));

    let partial_enum = SnapshotPart {
        items: vec![a.clone()],
        error: Some("GetMonitorInfoW: gone".into()),
    };
    assert_eq!(screens(&partial_enum.items, Some(0), None).screens.len(), 1);
    assert!(pointer(&partial_enum.items, Some(0), 0, [100, 100], None).is_some());
    assert_eq!(
        MonitorTracker::snapshot(&shared, || partial_enum.complete()),
        Err("GetMonitorInfoW: gone".into())
    );
    // Transient error leaves live tracked instances intact.
    let recovered = capture_rects(&MonitorTracker::snapshot(&shared, enumerate).unwrap(), None);
    assert!(unchanged(&recovered, &selected_b));

    // Remote Desktop monitor (no CCD target/path) revalidates by GDI identity.
    let rdp = Monitor {
        rect: [0, 0, 1920, 1080],
        work: [0, 0, 1920, 1040],
        scale: 1.0,
        primary: true,
        id: (0x30001, wide(r"\\.\DISPLAY1"), None, String::new()),
        ..Monitor::default()
    };
    let mut rdp_tracker = watched();
    let called_rdp = snapshot(&mut rdp_tracker, vec![rdp.clone()])[0].1.clone();
    rdp_tracker.on_display_change(&[], None);
    let reconnected = snapshot(&mut rdp_tracker, vec![rdp.clone()]);
    assert!(!unchanged(&reconnected, &called_rdp));
    let new_rdp = reconnected[0].1.clone();
    rdp_tracker.on_display_change(&[live(&rdp)], None);
    assert!(unchanged(&snapshot(&mut rdp_tracker, vec![rdp]), &new_rdp));
}

#[test]
fn watch_flush_drains_queued_events_and_handles_errors() {
    use crate::displays::{WatchFlush, WATCH_FLUSH_MAX};
    use std::sync::{mpsc, Arc};
    use std::time::Duration;

    let flush = Arc::new(WatchFlush::new());
    assert_eq!(
        flush.flush(Duration::from_secs(1), || Err("PostMessageW: gone".into())),
        Err("PostMessageW: gone".into())
    );

    let (msg_tx, msg_rx) = mpsc::channel::<u32>();
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen_bg = seen.clone();
    let flush_bg = flush.clone();
    std::thread::scope(|s| {
        let watcher = s.spawn(move || {
            while let Ok(msg) = msg_rx.recv() {
                if msg == 0 {
                    flush_bg.complete_one(Ok(()));
                } else if msg == 99 {
                    flush_bg.complete_one(Err("monitor DPI probe registration failed".into()));
                } else {
                    seen_bg.lock().unwrap().push(msg);
                }
            }
        });
        msg_tx.send(1).unwrap();
        msg_tx.send(2).unwrap();
        flush
            .flush(Duration::from_secs(1), || {
                msg_tx.send(0).unwrap();
                Ok(())
            })
            .unwrap();
        assert_eq!(*seen.lock().unwrap(), vec![1, 2]);
        assert_eq!(
            flush.flush(Duration::from_secs(1), || {
                msg_tx.send(99).unwrap();
                Ok(())
            }),
            Err("monitor DPI probe registration failed".into())
        );
        drop(msg_tx);
        watcher.join().unwrap();
    });

    assert_eq!(
        flush.flush(Duration::ZERO, || Ok(())),
        Err("monitor watch flush timed out".into())
    );
    flush.complete_one(Ok(()));

    let bounded = WatchFlush::new();
    for _ in 0..WATCH_FLUSH_MAX {
        assert_eq!(
            bounded.flush(Duration::ZERO, || Ok(())),
            Err("monitor watch flush timed out".into())
        );
    }
    assert_eq!(
        bounded.flush(Duration::ZERO, || Ok(())),
        Err("monitor watch flush queue full".into())
    );

    let closing = Arc::new(WatchFlush::new());
    let (posted_tx, posted_rx) = mpsc::sync_channel(1);
    let closing_bg = closing.clone();
    let res = std::thread::scope(|s| {
        let waiter = s.spawn(move || {
            closing_bg.flush(Duration::from_secs(5), || {
                posted_tx.send(()).unwrap();
                Ok(())
            })
        });
        posted_rx.recv().unwrap();
        closing.close();
        waiter.join().unwrap()
    });
    assert_eq!(res, Err("monitor watch thread stopped".into()));
}

#[test]
fn read_checked_rechecks_monitor_after_capture_error_and_success() {
    let err = || Err(("EncodingError", "WGC: failed".into()));
    let enum_err: Failure = ("EncodingError", "EnumDisplayMonitors: failed".into());

    let mut checks = [Ok(true), Ok(false)].into_iter();
    assert_eq!(
        read_checked(|| checks.next().unwrap(), err),
        Err(selection::missing())
    );
    let mut checks = [Ok(true), Ok(true)].into_iter();
    assert_eq!(read_checked(|| checks.next().unwrap(), err), err());
    let mut checks = [Ok(true), Ok(false)].into_iter();
    assert_eq!(
        read_checked(|| checks.next().unwrap(), || Ok(vec![1, 2, 3, 4])),
        Err(selection::missing())
    );
    let mut checks = [Ok(true), Ok(true)].into_iter();
    assert_eq!(
        read_checked(|| checks.next().unwrap(), || Ok(vec![1, 2, 3, 4])),
        Ok(vec![1, 2, 3, 4])
    );
    assert_eq!(
        read_checked(|| Ok(false), || unreachable!()),
        Err(selection::missing())
    );
    assert_eq!(
        read_checked(|| Err(enum_err.clone()), || unreachable!()),
        Err(enum_err)
    );
}

#[test]
fn select_displays_matches_one_display_and_crops_fractional_negative_origins() {
    use crate::displays::{capture_rects, Monitor};
    let monitors = vec![
        Monitor {
            rect: [-3440, -1440, 0, 0],
            work: [-3440, -1440, 0, -40],
            scale: 1.5,
            label: "Ultrawide".into(),
            instance: 1,
            ..Monitor::default()
        },
        Monitor {
            rect: [0, 0, 1920, 1080],
            work: [0, 0, 1920, 1040],
            scale: 1.25,
            primary: true,
            internal: true,
            label: "Primary".into(),
            id: (0, Vec::new(), Some((7, 0, 1)), String::new()),
            instance: 2,
        },
    ];
    let displays = capture_rects(&monitors, None);
    let all = select_displays(&displays, &json!({})).unwrap();
    assert_eq!(all.len(), 2);
    assert!(all.iter().all(|d| !d.named));
    assert_eq!(all[0].full_size, (3440, 1440));
    assert_eq!(all[0].crop, [0, 0, 3440, 1440]);
    assert_eq!(all[0].desktop_rect, [-3440, -1440, 0, 0]);

    let mut selected = displays[0].0.json(false);
    selected["availHeight"] = json!(10);
    let css_rect = json!({"x": 11, "y": 23, "width": 101, "height": 55});
    let expected_crop = selection::crop(&displays[0].0.json(true), &css_rect, 3440, 1440).unwrap();
    assert_eq!(expected_crop, [17, 35, 151, 82]);
    let cropped = select_displays(
        &displays,
        &json!({"screen": selected, "rect": css_rect, "cursor": "always"}),
    )
    .unwrap();
    assert_eq!(cropped.len(), 1);
    assert!(cropped[0].named);
    assert_eq!(cropped[0].crop, expected_crop);
    assert_eq!(cropped[0].full_size, (3440, 1440));
    assert_eq!(cropped[0].monitor, monitors[0]);
    assert_eq!(cropped[0].screen, displays[0].0.json(true));
    assert_eq!(
        cropped[0].desktop_rect,
        [-3440 + 17, -1440 + 35, -3440 + 17 + 151, -1440 + 35 + 82]
    );

    // Missing or ambiguous displays return NotFoundError; invalid rects return TypeError.
    let mut bad = selected.clone();
    bad["label"] = json!("Other");
    assert_eq!(
        select_displays(&displays, &json!({"screen": bad}))
            .unwrap_err()
            .0,
        "NotFoundError"
    );
    let duplicate = vec![displays[0].clone(), displays[0].clone()];
    assert_eq!(
        select_displays(&duplicate, &json!({"screen": selected}))
            .unwrap_err()
            .0,
        "NotFoundError"
    );
    assert_eq!(
        select_displays(
            &displays,
            &json!({"screen": selected, "rect": {"x": -1, "y": 0, "width": 10, "height": 10}})
        )
        .unwrap_err()
        .0,
        "TypeError"
    );
}

/// Display capture point mapping uses the pre-sort layout that produced each
/// returned `ScreenDetailed` so enumeration-order-sensitive multi-monitor
/// topologies stay exact, and rejects overflowing finite coordinates with
/// `TypeError`.
#[test]
fn display_point_mapping_uses_pre_sort_layout_and_rejects_overflow() {
    use crate::displays::{capture_rects, map_css_point_to_physical_origin, pointer, Monitor};

    // Two stacked mixed-DPI monitors between Primary and Fourth: sorting by
    // (left, top) swaps MidBottom and MidTop, which would alter Fourth's parent
    // and shift its Y origin if `layout()` were recomputed after sorting.
    let monitors = vec![
        Monitor {
            rect: [0, 0, 1920, 1080],
            work: [0, 0, 1920, 1080],
            scale: 1.0,
            primary: true,
            label: "Primary".into(),
            instance: 1,
            ..Monitor::default()
        },
        Monitor {
            rect: [1920, 540, 3840, 1080],
            work: [1920, 540, 3840, 1080],
            scale: 1.0,
            label: "MidBottom".into(),
            instance: 2,
            ..Monitor::default()
        },
        Monitor {
            rect: [1920, 0, 3840, 540],
            work: [1920, 0, 3840, 540],
            scale: 1.25,
            label: "MidTop".into(),
            instance: 3,
            ..Monitor::default()
        },
        Monitor {
            rect: [3840, 0, 5760, 1080],
            work: [3840, 0, 5760, 1080],
            scale: 1.25,
            label: "Fourth".into(),
            instance: 4,
            ..Monitor::default()
        },
    ];
    let displays = capture_rects(&monitors, None);
    let click_css = pointer(&monitors, Some(0), 3, [3890, 50], None).unwrap().at;
    // Sanity check that re-laying out sorted monitors would indeed skew Y.
    let sorted_monitors: Vec<Monitor> = displays.iter().map(|(_, m)| m.clone()).collect();
    let skewed = map_css_point_to_physical_origin(&sorted_monitors, click_css, [3840, 0])
        .unwrap()
        .unwrap();
    assert!(
        (skewed[1] - 50.0).abs() > 100.0,
        "expected skew: {skewed:?}"
    );

    let fourth = displays
        .iter()
        .find(|(_, m)| m.label == "Fourth")
        .unwrap()
        .0
        .json(false);
    let selected = select_displays(&displays, &json!({"screen": fourth})).unwrap();
    let mapped = map_selected_points(&displays, &selected, Some(click_css)).unwrap();
    let got = mapped[0].unwrap();
    assert!(
        (got[0] - 50.0).abs() < 1e-6 && (got[1] - 50.0).abs() < 1e-6,
        "pre-sort layout mapping expected [50, 50], got {got:?}"
    );
    assert_eq!(
        map_selected_points(&displays, &selected, Some([1.5e308, 0.0]))
            .unwrap_err()
            .0,
        "TypeError"
    );
}

/// WGC window alpha (transparent holes and translucent edges alongside opaque
/// pixels) survives `bgra_rows_to_rgba(..., true)` and straight-alpha PNG
/// encoding through `Captures`.
#[test]
fn wgc_window_alpha_survives_readback_and_png_encoding() {
    use crate::screen_capture::wgc::bgra_rows_to_rgba;
    use exact_painted::package::Entry;

    // 3x1 premultiplied BGRA8 row: transparent hole, 50% red, opaque blue-green-red.
    let mut staged = vec![0u8; 256];
    staged[0..12].copy_from_slice(&[0, 0, 0, 0, 0, 0, 64, 128, 10, 20, 30, 255]);
    let rgba = bgra_rows_to_rgba(&staged, 256, 3, 1, true).unwrap();
    assert_eq!(rgba, vec![0, 0, 0, 0, 64, 0, 0, 128, 30, 20, 10, 255]);

    let folder = format!("exact-win-alpha-{}", std::process::id());
    let root = exact_painted::picker::roots()[2].clone();
    struct Clean(std::path::PathBuf);
    impl Drop for Clean {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _clean = Clean(root.join(&folder));
    let _stub = with_test_physical_capture(move |_| {
        let pixels = rgba.clone();
        Ok(vec![Display {
            screen: json!({"label": "WindowStub"}),
            frame: Some(json!({"x": 0.0, "y": 0.0, "width": 3.0, "height": 1.0})),
            point: None,
            width: 3,
            height: 1,
            read: Box::new(move || Ok(pixels)),
        }])
    });
    let plan = contract::compile("component App\n  view\n    text \"Hi\"\n")
        .unwrap()
        .encode();
    let (mut p, _) = exact_painted::Presenter::boot_with(
        &plan,
        (),
        (32., 32.),
        1.,
        Default::default(),
        exact_painted::presenter::PainterChoice::Cpu,
    )
    .unwrap();
    p.serve_packages(vec![Entry::of::<ScreenCapture>("screen-capture")]);
    let (tx, rx) = std::sync::mpsc::channel();
    let reply = exact_runner::Reply::new(move |outcome| {
        if let exact_runner::Outcome::Response(r) = outcome {
            let _ = tx.send(serde_json::from_slice::<Json>(&r.body).unwrap_or_default());
        }
    });
    let handler = p.host().runner().native_slot().handler().unwrap();
    let body = json!({
        "extension": "screen-capture",
        "send": "captureScreens",
        "args": {"directory": format!("app:/tmp/{folder}")}
    });
    handler(body.to_string().into_bytes(), reply);
    p.run_commands(|| ());
    let answer = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    assert!(answer.get("error").is_none(), "{answer}");
    let rel = answer["captures"][0]["path"]
        .as_str()
        .unwrap()
        .strip_prefix("app:/tmp/")
        .unwrap();
    let file = std::fs::File::open(root.join(rel)).unwrap();
    let mut reader = png::Decoder::new(std::io::BufReader::new(file))
        .read_info()
        .unwrap();
    let mut decoded = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut decoded).unwrap();
    decoded.truncate(info.buffer_size());
    assert_eq!((info.width, info.height), (3, 1));
    // Transparent hole stays alpha=0; 50% premultiplied red (64,0,0,128) demultiplies
    // to straight sRGB (~128,0,0,128); opaque pixel keeps exact RGB and alpha=255.
    assert_eq!(&decoded[0..4], &[0, 0, 0, 0]);
    assert_eq!(decoded[7], 128);
    assert!((126..=129).contains(&decoded[4]), "decoded={decoded:?}");
    assert_eq!((decoded[5], decoded[6]), (0, 0));
    assert_eq!(&decoded[8..12], &[30, 20, 10, 255]);
}
