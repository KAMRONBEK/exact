//! Exercise the installed hook's filter and reader lifecycle without installing a hook.
#![allow(dead_code)]
#[path = "../../../../modules/schema/src/local/install/global-pointer/hook.rs"]
mod provider;
use provider::{Buttons, Inbox, Recording};
use windows_sys::Win32::{
    Foundation::POINT,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

// Stand-ins for the generated bindings and the page's queue.
use api::{GlobalPointerEvent, Sender as EveryStream};
mod api {
    use std::sync::{Arc, Mutex};
    #[derive(Clone, Debug)]
    pub struct GlobalPointerEvent {
        pub kind: String,
        pub screen_x: f64,
        pub screen_y: f64,
        pub button: f64,
        pub shift_key: bool,
        pub ctrl_key: bool,
        pub alt_key: bool,
        pub meta_key: bool,
        pub time: f64,
    }
    #[derive(Clone)]
    pub struct Sender<T>(
        pub Arc<Mutex<Vec<T>>>,
        pub Arc<std::sync::atomic::AtomicBool>,
    );
    impl<T> Sender<T> {
        pub fn is_closed(&self) -> bool {
            self.1.load(std::sync::atomic::Ordering::Acquire)
        }
        pub fn on_close(&self, _: impl FnOnce() + Send + 'static) {}
        pub fn try_send(&self, item: T) -> Result<(), ()> {
            let mut items = self.0.lock().unwrap();
            if items.len() == 64 {
                return Err(());
            }
            items.push(item);
            Ok(())
        }
    }
}

#[test]
fn a_drag_belongs_to_the_app_where_it_began() {
    let mut filter = Buttons::default();
    for msg in [
        WM_MOUSEMOVE,
        WM_MOUSEWHEEL,
        WM_MOUSEHWHEEL,
        WM_KEYDOWN,
        WM_XBUTTONDOWN,
    ] {
        assert_eq!(filter.edge(msg, 0, || panic!()), None);
    }
    for (down, up, data, button) in [
        (WM_LBUTTONDOWN, WM_LBUTTONUP, 0, 0),
        (WM_MBUTTONDOWN, WM_MBUTTONUP, 0, 1),
        (WM_RBUTTONDOWN, WM_RBUTTONUP, 0, 2),
        (WM_XBUTTONDOWN, WM_XBUTTONUP, 1 << 16, 3),
        (WM_XBUTTONDOWN, WM_XBUTTONUP, 2 << 16, 4),
    ] {
        assert_eq!(filter.edge(down, data, || false), None);
        assert_eq!(filter.edge(up, data, || true), None);
        assert_eq!(filter.edge(down, data, || true), Some((true, button)));
        assert_eq!(filter.edge(up, data, || false), Some((false, button)));
        assert_eq!(filter.edge(up, data, || true), None);
    }
}

#[test]
fn a_slow_reader_leaves_without_stopping_the_other() {
    let mut inbox = Inbox::new();
    let mouse = MSLLHOOKSTRUCT {
        pt: POINT { x: -1600, y: 150 },
        time: u32::MAX - 4,
        ..Default::default()
    };
    assert!(!inbox.capture(WM_MOUSEMOVE, &mouse, || panic!(), |_| panic!()));
    for i in 0..65 {
        assert_eq!(
            inbox.capture(
                WM_RBUTTONDOWN,
                &mouse,
                || true,
                |k| matches!(k, VK_SHIFT | VK_RWIN)
            ),
            i == 0
        );
        assert_eq!(inbox.overflow, i == 64);
    }
    assert_eq!(inbox.pending.len(), 64);
    let sample = inbox
        .pending
        .pop()
        .unwrap()
        .record(-1920, 0, 192, 144, 5, 1000.);
    assert_eq!(
        (sample.screen_x, sample.screen_y, sample.time),
        (-1760., 100., 990.)
    );
    assert_eq!((sample.kind.as_str(), sample.button), ("down", 2.));
    assert!(sample.shift_key && !sample.ctrl_key && !sample.alt_key && sample.meta_key);
    let mut recording = Recording::default();
    let slow = api::Sender(Default::default(), Default::default());
    recording.readers.push(slow.clone());
    recording.send(sample.clone());
    assert!(slow.0.lock().unwrap().is_empty());
    recording.armed = true;
    for _ in 0..64 {
        recording.send(sample.clone());
    }
    let fast = api::Sender(Default::default(), Default::default());
    recording.readers.push(fast.clone());
    recording.send(sample.clone());
    assert_eq!(slow.0.lock().unwrap().len(), 64);
    assert_eq!(recording.readers.len(), 1);
    assert!(recording.armed);
    let (send, wake) = std::sync::mpsc::channel();
    recording.wake = Some(Box::new(move || send.send(()).unwrap()));
    fast.1.store(true, std::sync::atomic::Ordering::Release);
    recording.prune();
    wake.try_recv().unwrap();
    assert!(!recording.armed);
    recording.readers.push(slow);
    recording.armed = true;
    recording.stop();
    recording.send(sample.clone());
    assert_eq!(recording.readers.len(), 1);
    recording.armed = true;
    recording.send(sample);
    assert!(!recording.armed);
}
