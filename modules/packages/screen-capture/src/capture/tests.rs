use super::*;
use exact_grants::policy::AppGrantPolicy;

#[test]
fn seeded_missing_grant_never_prompts_and_only_yes_authorizes() {
    let grants = |op: &str| {
        AppGrantPolicy::parse_json(&format!(
        r#"{{"version":1,"app":[{{"cap":"native.module","module":"screen-capture","ops":["{op}"]}}],"packages":{{}}}}"#
    )).unwrap().app
    };
    let window = Some(HWND(8 as *mut _));
    let unasked = Consent::authorize(&grants("record"), window, |_| panic!("unexpected prompt"));
    assert!(unasked.is_err());
    let allowed = grants("captureScreens");
    for answer in [IDNO, MESSAGEBOX_RESULT(0)] {
        let declined = Consent::authorize(&allowed, window, |_| answer);
        assert_eq!(declined.err().unwrap().code(), E_ACCESSDENIED);
    }
    let yes = |owner| {
        assert_eq!(owner, window);
        IDYES
    };
    let consent = Consent::authorize(&allowed, window, yes).unwrap();
    let revoked = consent.start(
        &grants("record"),
        |_| panic!("unexpected capture"),
        std::convert::identity,
    );
    assert_eq!(revoked.err().unwrap().code(), E_ACCESSDENIED);
    let consent = Consent::authorize(&allowed, window, yes).unwrap();
    let capture = consent
        .start(&allowed, |_| Ok(empty()), std::convert::identity)
        .unwrap();
    assert!(capture.join().is_ok());

    let consent = Consent::authorize(&allowed, window, yes).unwrap();
    let capture = consent
        .start(
            &allowed,
            |_| Ok(empty()),
            |result| result.map(|s| s.pointer),
        )
        .unwrap();
    assert_eq!(capture.join().unwrap(), empty().pointer);
}

#[test]
fn seeded_delivery_may_end_its_own_capture_and_hears_a_failure() {
    use std::{sync::mpsc::channel, time::Duration};
    let policy = r#"{"version":1,"app":[{"cap":"native.module","module":"screen-capture","ops":["captureScreens"]}],"packages":{}}"#;
    let grants = AppGrantPolicy::parse_json(policy).unwrap().app;
    for fails in [false, true] {
        let (hand, handle) = channel::<Capture<()>>();
        let (send, delivered) = channel();
        let consent = Consent::authorize(&grants, None, |_| IDYES).unwrap();
        let worker = move |_: &Request| match fails {
            true => Err(Error::new(E_FAIL, "Display disconnected")),
            false => Ok(empty()),
        };
        let deliver = move |result: Result<Snapshot>| {
            // This waits forever if the worker still holds the lock that teardown takes.
            drop(handle.recv().unwrap());
            send.send(result.is_err()).unwrap();
        };
        hand.send(consent.tell(&grants, worker, deliver).unwrap())
            .unwrap();
        assert_eq!(delivered.recv_timeout(Duration::from_secs(10)), Ok(fails));
    }
}

// Consent covers one capture, so a capture uses it up.
const _: fn(Consent, &GrantSet) -> Result<Capture> = Consent::capture;

// This does not compile once `Consent` is `Clone` or `Copy`.
const _: fn() = || {
    trait Reusable<A> {
        fn check() {}
    }
    impl<T: ?Sized> Reusable<()> for T {}
    impl<T: ?Sized + Clone> Reusable<u8> for T {}
    let _ = <Consent as Reusable<_>>::check;
};

fn empty() -> Snapshot {
    Snapshot {
        pointer: (0, 0),
        displays: Vec::new(),
    }
}

#[test]
fn seeded_teardown_waits_for_a_start_under_way_and_allows_no_other() {
    use std::sync::mpsc::channel;
    let request = Request::default();
    let session: Capture = Capture {
        request: request.clone(),
        worker: None,
    };
    let (checked, starting) = channel();
    let (release, held) = channel::<()>();
    let worker = thread::spawn({
        let request = request.clone();
        move || {
            request.step(|| {
                checked.send(()).unwrap();
                held.recv().unwrap();
                Ok(())
            })
        }
    });
    // The worker has seen a live session and has not started its capture yet.
    starting.recv().unwrap();
    let (ended, teardown) = channel();
    let closing = thread::spawn(move || {
        ended.send("closing").unwrap();
        drop(session);
        ended.send("ended").unwrap();
    });
    assert_eq!(teardown.recv(), Ok("closing"));
    // The step holds the lock that the teardown needs, so the session cannot end yet.
    assert!(request.0.try_lock().is_err());
    assert!(teardown.try_recv().is_err());
    release.send(()).unwrap();
    assert!(worker.join().unwrap().is_ok());
    assert_eq!(teardown.recv(), Ok("ended"));
    closing.join().unwrap();
    let late = request.step(|| -> Result<()> { panic!("capture after teardown") });
    assert_eq!(late.err().unwrap().code(), E_ABORT);
}

#[test]
fn seeded_a_session_that_ends_during_a_capture_gets_no_picture() {
    let request = Request::default();
    let session: Capture = Capture {
        request: request.clone(),
        worker: None,
    };
    let result = request.run(|request| {
        request.step(|| Ok(()))?;
        drop(session);
        Ok(empty())
    });
    assert_eq!(result.err().unwrap().code(), E_ABORT);
}

#[test]
fn seeded_mixed_dpi_starts_every_display_before_readback() {
    let displays = [
        Monitor {
            handle: HMONITOR::default(),
            bounds: Rect {
                left: -6,
                top: -1,
                right: 0,
                bottom: 2,
            },
            dpi: 144,
        },
        Monitor {
            handle: HMONITOR::default(),
            bounds: Rect {
                left: 0,
                top: 0,
                right: 4,
                bottom: 2,
            },
            dpi: 96,
        },
    ];
    let primary = &displays[1..];
    assert!(validate_layout(&displays, &displays, (-1, 0)).is_ok());
    assert!(validate_layout(&displays, primary, (1, 0)).is_err());
    assert!(validate_layout(primary, primary, (-1, 0)).is_err());
    // The same display after a scale change, then after a move.
    let now = |top, dpi| Monitor {
        handle: HMONITOR::default(),
        bounds: Rect {
            left: 0,
            top,
            right: 4,
            bottom: top + 2,
        },
        dpi,
    };
    assert!(validate_layout(primary, &[now(0, 96)], (1, 0)).is_ok());
    assert!(validate_layout(primary, &[now(0, 120)], (1, 0)).is_err());
    assert!(validate_layout(primary, &[now(-1, 96)], (1, 0)).is_err());
    let started = std::cell::Cell::new(0);
    let start = |m: &Monitor| {
        started.set(started.get() + 1);
        Ok(m.dpi)
    };
    let stills = freeze(&displays, start, |dpi| {
        assert_eq!(started.get(), 2);
        Ok(vec![dpi as u8; if dpi == 144 { 72 } else { 32 }])
    })
    .unwrap();
    assert_eq!(stills.len(), 2);
    assert_eq!(stills[0].desktop_edge(2.0, 2.0), Some((-3, 2)));
    assert_eq!(stills[1].desktop_edge(2.0, 2.0), Some((2, 2)));
    assert_eq!(stills[0].bgra[0], 144);
    assert_eq!(stills[1].bgra[0], 96);
    assert_eq!(stills[1].bounds.crop(stills[0].bounds), None);
    assert!(freeze(
        &displays,
        |m| Ok(m.dpi),
        |dpi| {
            if dpi == 96 {
                Err(Error::from(E_FAIL))
            } else {
                Ok(vec![0; 72])
            }
        }
    )
    .is_err());
}

#[test]
fn seeded_a_list_that_windows_did_not_finish_is_an_error() {
    let one = || {
        vec![Monitor {
            handle: HMONITOR::default(),
            bounds: Rect {
                left: 0,
                top: 0,
                right: 4,
                bottom: 2,
            },
            dpi: 96,
        }]
    };
    assert_eq!(listed(BOOL(1), one()).unwrap().len(), 1);
    for (whole, list) in [(BOOL(0), one()), (BOOL(1), Vec::new())] {
        assert_eq!(listed(whole, list).err().unwrap().code(), E_FAIL);
    }
}

#[test]
fn seeded_a_silent_display_fails_instead_of_waiting() {
    let (_connected, silent) = std::sync::mpsc::sync_channel::<Result<()>>(1);
    assert!(frame::first(&silent, std::time::Duration::from_millis(1)).is_err());
}

#[test]
#[ignore = "requires an interactive Windows compositor and hardware D3D11"]
fn owned_window_still() -> Result<()> {
    use windows::Win32::Foundation::COLORREF;
    use windows::Win32::Graphics::Gdi::{
        CreateSolidBrush, DeleteObject, FillRect, GetDC, ReleaseDC, UpdateWindow,
    };

    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
        let result = (|| -> Result<_> {
            let window = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!(""),
                WS_POPUP | WS_VISIBLE,
                0,
                0,
                128,
                96,
                None,
                None,
                None,
                None,
            )?;
            let pixels = (|| -> Result<_> {
                UpdateWindow(window).ok()?;
                let dc = GetDC(Some(window));
                let brush = CreateSolidBrush(COLORREF(0x312217));
                let rect = RECT {
                    left: 0,
                    top: 0,
                    right: 128,
                    bottom: 96,
                };
                let painted = FillRect(dc, &rect, brush);
                ReleaseDC(Some(window), dc);
                DeleteObject(brush.into()).ok()?;
                assert_ne!(painted, 0);
                let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
                let item: GraphicsCaptureItem = interop.CreateForWindow(window)?;
                let size = item.Size()?;
                let bounds = Rect {
                    left: 0,
                    top: 0,
                    right: size.Width,
                    bottom: size.Height,
                };
                let device = frame::device()?;
                let request = Request::default();
                let pending = frame::Pending::start(&device, item.clone(), bounds, &request)?;
                let bytes = pending.read()?;
                *request.ended() = true;
                let late = frame::Pending::start(&device, item, bounds, &request);
                assert_eq!(late.err().unwrap().code(), E_ABORT);
                Ok((bytes, size))
            })();
            DestroyWindow(window)?;
            pixels
        })();
        RoUninitialize();
        let (bytes, size) = result?;
        assert_eq!(bytes.len(), (size.Width * size.Height * 4) as usize);
        let offset = ((size.Height / 2 * size.Width + size.Width / 2) * 4) as usize;
        assert_eq!(&bytes[offset..offset + 4], &[0x31, 0x22, 0x17, 255]);
    }
    Ok(())
}
