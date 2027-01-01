//! A view that two threads use: the host's, and the engine's, which has a revision first.
use crate::view::View;
use dispatch2::{DispatchQoS, DispatchQueue, GlobalQueueIdentifier};
use exact_scene::{Header, Revision};
use std::{
    ffi::c_void,
    ops::{Deref, DerefMut},
    sync::{
        Arc, Condvar, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};

/// Which thread has the view for several calls in a row.
#[derive(Default)]
struct Turn {
    is_taken: Mutex<bool>,
    ended: Condvar,
}

impl Turn {
    /// Whether this thread has it now. It can wait for the one that has it.
    fn take(&self, waits: bool) -> bool {
        let is_taken = self.is_taken.lock().unwrap();
        let mut is_taken = match waits {
            true => self.ended.wait_while(is_taken, |it| *it).unwrap(),
            false => is_taken,
        };
        !std::mem::replace(&mut *is_taken, true)
    }

    fn end(&self) {
        *self.is_taken.lock().unwrap() = false;
        self.ended.notify_one();
    }
}

pub struct Shared {
    /// A thread other than the host's takes a turn for all that it does.
    turn: Turn,
    /// None once the host has closed it.
    view: Mutex<Option<View>>,
    /// Whether the view has a revision that the host does not have yet.
    is_ahead: AtomicBool,
    /// Where scrollers went in the meantime, in points.
    scrolled: Mutex<Vec<(u32, [f32; 2])>>,
    /// What the host was last given of [`View::apart`] and [`View::scroll_nodes`].
    lent: Mutex<[Vec<u32>; 2]>,
    /// Whether a thread of the system's is to plan what a scroll needs.
    is_asked: AtomicBool,
}

// SAFETY: Whoever uses the view holds its lock, and what the view has two references to is in the view
// both times. Only the host's thread changes its layers, asks the host for fonts, colours and views, and
// drops it.
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

/// The view, for as long as this is held.
pub struct Held<'a>(MutexGuard<'a, Option<View>>);

impl Deref for Held<'_> {
    type Target = View;
    fn deref(&self) -> &View {
        self.0.as_ref().expect("a view that is open")
    }
}

impl DerefMut for Held<'_> {
    fn deref_mut(&mut self) -> &mut View {
        self.0.as_mut().expect("a view that is open")
    }
}

impl Shared {
    pub fn open(view: View) -> *mut c_void {
        let shared = Self {
            turn: Turn::default(),
            view: Mutex::new(Some(view)),
            is_ahead: AtomicBool::new(false),
            scrolled: Mutex::default(),
            lent: Mutex::default(),
            is_asked: AtomicBool::new(false),
        };
        Arc::into_raw(Arc::new(shared)).cast_mut().cast()
    }

    /// # Safety
    /// This thread has a pointer that `open` or `again` gave, and has not released it.
    pub unsafe fn of<'a>(raw: *mut c_void) -> &'a Self {
        unsafe { &*raw.cast::<Self>() }
    }

    /// Gives the pointer to another thread too. From now on the host's plans no scroll.
    ///
    /// # Safety
    /// As for `of`.
    pub unsafe fn again(raw: *mut c_void) -> *mut c_void {
        unsafe { Arc::increment_strong_count(raw.cast::<Self>()) };
        unsafe { Self::of(raw) }.hold().is_helped = true;
        raw
    }

    /// Draws what the host's refreshes asked for, or has another thread do it.
    ///
    /// # Safety
    /// As for `of`.
    pub unsafe fn draw(raw: *mut c_void) {
        let shared = unsafe { Self::of(raw) };
        if !shared.hold().draw() || shared.is_asked.swap(true, Relaxed) {
            return;
        }
        let shared = unsafe {
            Arc::increment_strong_count(raw.cast::<Self>());
            Arc::from_raw(raw.cast::<Self>())
        };
        let class = GlobalQueueIdentifier::QualityOfService(DispatchQoS::UserInteractive);
        DispatchQueue::global_queue(class).exec_async(move || {
            objc2::rc::autoreleasepool(|_| shared.plan());
        });
    }

    fn plan(&self) {
        self.turn.take(true);
        self.is_asked.store(false, Relaxed);
        // The next refresh has the revision that the view has, and plans it.
        if let Some(mut view) = self.take(self.view.lock().unwrap())
            && !self.is_ahead.load(Relaxed)
        {
            view.plan();
        }
        self.turn.end();
    }

    /// # Safety
    /// As for `of`. The thread does not use the pointer afterwards.
    pub unsafe fn release(raw: *mut c_void) {
        drop(unsafe { Arc::from_raw(raw.cast::<Self>()) });
    }

    /// Ends the view on the host's thread, also if the other thread keeps the pointer for longer.
    pub fn close(&self) {
        drop(self.view.lock().unwrap().take());
    }

    fn take<'a>(&self, mut view: MutexGuard<'a, Option<View>>) -> Option<Held<'a>> {
        let open = view.as_mut()?;
        for (node, to) in self.scrolled.lock().unwrap().drain(..) {
            open.scroll(node, to);
        }
        Some(Held(view))
    }

    /// Begins a turn of the host's, which ends with [`Self::leave`]. Without `waits` it does so only if no
    /// other thread has the view. It does not if the view has a later revision than the host, unless the
    /// host `hurries`: then it waits, and draws all of the page itself.
    pub fn enter(&self, waits: bool, hurries: bool) -> bool {
        if !self.turn.take(waits || hurries) {
            return false;
        }
        if self.is_ahead.load(Relaxed) && !hurries {
            self.turn.end();
            return false;
        }
        self.hold().hurries = hurries;
        true
    }

    pub fn leave(&self) {
        self.turn.end();
    }

    /// The view for the host, which waits for the other thread.
    pub fn hold(&self) -> Held<'_> {
        let view = self.take(self.view.lock().unwrap());
        view.expect("a view that is open")
    }

    /// Says how far a scroller has gone. Whether that asks for a refresh, which the next revision brings
    /// if the view is ahead.
    pub fn scroll(&self, node: u32, to: [f32; 2]) -> bool {
        let view = self.view.try_lock();
        let is_ahead = self.is_ahead.load(Relaxed);
        match view {
            Ok(view) if !is_ahead => {
                let view = self.take(view);
                view.expect("a view that is open").scroll(node, to)
            }
            _ => {
                self.scrolled.lock().unwrap().push((node, to));
                !is_ahead
            }
        }
    }

    /// Takes a revision before the host has it.
    pub fn see(&self, revision: &Revision) {
        self.turn.take(true);
        if let Some(mut view) = self.take(self.view.lock().unwrap()) {
            // The host reads it in a turn, or after it has heard of the revision through a lock.
            self.is_ahead.store(view.ahead(revision), Relaxed);
        }
        self.turn.end();
    }

    /// Takes the host's revision, which `read` gives if the view does not have it.
    pub fn apply(&self, header: &Header, read: impl FnOnce() -> Revision) -> bool {
        let mut view = self.hold();
        self.is_ahead.store(false, Relaxed);
        view.host_has(header) || view.apply(&read()).is_ok()
    }

    /// [`View::apart`], which the host can read until the next call.
    pub fn apart(&self) -> (*const u32, usize) {
        self.lend(0, View::apart)
    }

    /// [`View::scroll_nodes`], which the host can read until the next call.
    pub fn scroll_nodes(&self) -> (*const u32, usize) {
        self.lend(1, View::scroll_nodes)
    }

    fn lend(&self, nth: usize, nodes: fn(&View) -> &[u32]) -> (*const u32, usize) {
        let (view, mut lent) = (self.hold(), self.lent.lock().unwrap());
        let lent = &mut lent[nth];
        // The host has no views yet for those of a later revision.
        if !self.is_ahead.load(Relaxed) {
            lent.clear();
            lent.extend_from_slice(nodes(&view));
        }
        (lent.as_ptr(), lent.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::{Again, PAGE};
    use exact_gpu_device::Size;
    use exact_scene::{
        Acknowledgement, ClipRect, Item, Kind, Node, Paint, PressFeedback, Producer, ScrollExtent,
        Side, Tables,
    };
    use exact_uniform::{Scheme, State};
    use objc2_quartz_core::CALayer;

    /// A page of one box, which has a look of its own while it is pressed.
    fn page(generation: u32, width: f32) -> Tables {
        let mut page = Tables::default();
        page.roots.push(1);
        page.items.push(Item {
            node: Node {
                node: 1,
                generation,
                width,
                height: 20.,
                ..Default::default()
            },
            children: vec![],
        });
        let press = PressFeedback {
            node: 1,
            flags: exact_scene::motion::press_flag::HAS_BG,
            bg_light: 0xff,
            ..Default::default()
        };
        PressFeedback::of_mut(&mut page.sides).insert(1, (press, String::new()));
        let paint = Paint {
            node: 1,
            background_light: 0x2040_60ff,
            ..Default::default()
        };
        Paint::of_mut(&mut page.sides).insert(1, (paint, String::new()));
        page
    }

    fn next(producer: &mut Producer, page: Tables) -> Revision {
        let revision = producer.next(page).unwrap().unwrap();
        let ack = Acknowledgement::new(1, revision.header.revision, 1);
        producer.acknowledge(&ack).unwrap();
        revision
    }

    #[cfg(exact_platform_paint)]
    #[test]
    fn a_first_named_line_or_stop_waits_for_the_host() {
        use exact_scene::{PlatformLines, PlatformStops};

        let mut view = View::open(CALayer::new()).unwrap();
        let mut producer = Producer::new(1, 1).unwrap();
        view.fonts(std::ptr::null_mut(), no_font);
        view.apply(&next(&mut producer, page(1, 10.))).unwrap();
        assert!(view.ahead(&next(&mut producer, page(1, 11.))));
        let mut lines = page(1, 12.);
        PlatformLines::of_mut(&mut lines.sides)
            .insert(1, (PlatformLines::new(1), "systemTealColor\0".into()));
        let change = next(&mut producer, lines);
        assert!(!view.ahead(&change));
        view.apply(&change).unwrap();
        let mut stops = page(1, 13.);
        PlatformStops::of_mut(&mut stops.sides)
            .insert(1, (PlatformStops::new(1), "\0\0systemTealColor\0".into()));
        assert!(!view.ahead(&next(&mut producer, stops)));
    }

    fn refresh(shared: &Shared) -> Again {
        let size = Size {
            width: 40,
            height: 40,
        };
        let space = crate::display::srgb();
        let mut view = shared.hold();
        let again = view.refresh(PAGE, size, 1., Scheme::Light, None, &space);
        view.draw();
        again
    }

    #[test]
    fn a_scroll_is_planned_on_another_thread_while_there_are_tiles_to_show() {
        const VIEW: [f32; 2] = [200., 640.];
        const ROWS: u32 = 400;
        let node = |node, kind: Kind, y, [width, height]: [f32; 2], children| Item {
            node: Node {
                node,
                generation: 1,
                kind: kind as u32,
                y,
                width,
                height,
                ..Default::default()
            },
            children,
        };
        let mut page = Tables::default();
        page.roots.push(1);
        let rows = 2..2 + ROWS;
        let items = rows.clone().map(|row| {
            let y = (row - 2) as f32 * 20.;
            node(row, Kind::Box, y, [30., 10.], vec![])
        });
        page.items
            .push(node(1, Kind::Scroll, 0., VIEW, rows.clone().collect()));
        page.items.extend(items);
        for row in rows {
            let paint = Paint {
                node: row,
                background_light: 0x2040_60ff,
                ..Default::default()
            };
            Paint::of_mut(&mut page.sides).insert(row.into(), (paint, String::new()));
        }
        let clip = ClipRect {
            node: 1,
            x: 0.,
            y: 0.,
            width: VIEW[0],
            height: VIEW[1],
        };
        ClipRect::of_mut(&mut page.sides).insert(1, (clip, String::new()));
        // This row cuts off what it holds, and does not scroll.
        let cut = ClipRect { node: 2, ..clip };
        ClipRect::of_mut(&mut page.sides).insert(2, (cut, String::new()));
        let extent = ScrollExtent::new(1, VIEW[0], ROWS as f32 * 20., 0, 0);
        ScrollExtent::of_mut(&mut page.sides).insert(1, (extent, String::new()));
        let page = Producer::new(1, 1).unwrap().next(page).unwrap().unwrap();

        let open = |is_helped: bool| {
            let raw = Shared::open(View::open(CALayer::new()).unwrap());
            // SAFETY: the pointer lives until the end of the test.
            let shared = unsafe { Shared::of(raw) };
            assert!(shared.apply(&page.header.clone(), || page.clone()));
            let mut view = shared.hold();
            assert_eq!(view.scroll_nodes(), [1]);
            view.carry(1, Some([CALayer::new(), CALayer::new()]), [0.; 4]);
            view.is_helped = is_helped;
            drop(view);
            shared
        };
        // One refresh of the host's. Whether it goes on, and whether it gave the GPU work.
        let show = |shared: &Shared| {
            let [width, height] = VIEW.map(|side| side as u32);
            let (size, space) = (Size { width, height }, crate::display::srgb());
            let mut view = shared.hold();
            let before = view.work(PAGE).0;
            let again = view.refresh(PAGE, size, 1., Scheme::Light, None, &space);
            let leaves = view.draw();
            let works = view.work(PAGE).0 > before;
            drop(view);
            if leaves {
                std::thread::scope(|threads| _ = threads.spawn(|| shared.plan()));
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
            (again == Again::Next, works)
        };
        let settle = |shared: &Shared| while show(shared).0 {};
        let (helped, alone) = (open(true), open(false));
        for shared in [helped, alone] {
            settle(shared);
        }
        let before = helped.hold().work(PAGE).0;
        for step in 1..120 {
            for shared in [helped, alone] {
                shared.scroll(1, [0., step as f32 * 10.]);
            }
            assert!(!show(helped).1, "the host drew at step {step}");
            show(alone);
        }
        assert!(helped.hold().work(PAGE).0 > before + 3, "nothing was drawn");
        for shared in [helped, alone] {
            settle(shared);
        }
        assert_eq!(helped.hold().work(PAGE).1, alone.hold().work(PAGE).1);
        // For a picture of the page the host needs no other thread, also where that has begun.
        helped.scroll(1, [0., 1400.]);
        while !show(helped).0 {}
        helped.hold().hurries = true;
        let steps = (0..500).take_while(|_| {
            std::thread::sleep(std::time::Duration::from_millis(1));
            let (size, space) = (
                Size {
                    width: 200,
                    height: 640,
                },
                crate::display::srgb(),
            );
            let mut view = helped.hold();
            let again = view.refresh(PAGE, size, 1., Scheme::Light, None, &space);
            view.draw();
            again == Again::Next
        });
        assert!(steps.count() < 500, "it never has all of the page");
        helped.hold().hurries = false;
        // What shows now has no tile yet.
        helped.scroll(1, [0., 5000.]);
        assert!(show(helped).1, "the view was left empty");
    }

    /// The view goes on with what it shows while another thread plans, and what is new comes nonetheless.
    #[cfg(all(target_os = "macos", exact_canvas_images))]
    #[test]
    fn a_picture_that_comes_to_a_page_at_rest_is_shown() {
        use crate::view::tests::white;
        let mut page = page(1, 20.);
        page.items[0].node.kind = Kind::Image as u32;
        let source = exact_scene::ImageSource {
            node: 1,
            ..Default::default()
        };
        exact_scene::ImageSource::of_mut(&mut page.sides).insert(1, (source, "photo".into()));
        let first = next(&mut Producer::new(1, 1).unwrap(), page);
        // SAFETY: the pointer lives until the end of the test.
        let shared = unsafe { Shared::of(Shared::open(View::open(CALayer::new()).unwrap())) };
        assert!(shared.apply(&first.header.clone(), || first));
        shared.hold().is_helped = true;
        let settle = || {
            let steps = (0..500).take_while(|_| {
                let again = refresh(shared) == Again::Next;
                shared.plan();
                std::thread::sleep(std::time::Duration::from_millis(1));
                again
            });
            assert!(steps.count() < 500, "it never rests");
            shared.hold().work(PAGE).0
        };
        let before = settle();
        shared.hold().picture("photo", white(20));
        assert!(settle() > before, "the picture is not drawn");
    }

    extern "C" fn no_font(_: *mut c_void, _: u32, _: u32) -> *const c_void {
        std::ptr::null()
    }

    #[test]
    fn a_revision_is_drawn_on_the_engines_thread_and_shown_on_the_hosts() {
        let mut producer = Producer::new(1, 1).unwrap();
        let raw = Shared::open(View::open(CALayer::new()).unwrap());
        // SAFETY: the pointer lives until the end of the test.
        let shared = unsafe { Shared::of(raw) };
        shared.hold().fonts(std::ptr::null_mut(), no_font);
        let first = next(&mut producer, page(1, 20.));
        // A whole scene is the host's.
        std::thread::scope(|threads| _ = threads.spawn(|| shared.see(&first)));
        // Whether the host has a turn now.
        let enters = |waits, hurries| {
            let enters = shared.enter(waits, hurries);
            enters.then(|| shared.leave()).is_some()
        };
        assert!(enters(false, false));
        let header = first.header;
        assert!(shared.apply(&header, || first));
        refresh(shared);

        // The box ends, and another gets its number.
        let second = next(&mut producer, page(2, 30.));
        std::thread::scope(|threads| _ = threads.spawn(|| shared.see(&second)));
        assert!(!enters(false, false) && !enters(true, false));
        assert!(enters(false, true), "it has no picture of the page");
        assert!(shared.hold().is_drawn(PAGE), "the host has to draw it");
        let press = |on| shared.hold().state(State::Held, 1, on, false);
        assert!(!press(true), "the host pressed the box that has ended");
        assert!(!shared.scroll(7, [0., 5.]));
        assert!(shared.apply(&second.header, || panic!("the view has it")));
        assert!(enters(false, false));
        // The other thread waits for the end of a turn, and the host need not wait for the other thread's.
        assert!(shared.enter(false, false));
        std::thread::scope(|threads| {
            let plan = threads.spawn(|| shared.plan());
            std::thread::sleep(std::time::Duration::from_millis(5));
            assert!(!plan.is_finished() && !shared.enter(false, false));
            shared.leave();
        });
        assert!(press(true));
        assert_eq!(shared.hold().scrolled(7), Some([0., 5.]));

        // A scroll does not wait for a thread that has the view, and is shown afterwards.
        let held = shared.hold();
        let changes = || std::thread::scope(|it| it.spawn(|| shared.scroll(7, [0., 6.])).join());
        assert!(changes().unwrap());
        drop(held);
        assert_eq!(shared.hold().scrolled(7), Some([0., 6.]));

        // The engine's thread can have the pointer for longer than the host.
        let engines = unsafe { Shared::again(raw) } as usize;
        shared.close();
        unsafe { Shared::release(raw) };
        let third = next(&mut producer, page(2, 40.));
        std::thread::spawn(move || {
            let engines = engines as *mut c_void;
            unsafe { Shared::of(engines) }.see(&third);
            unsafe { Shared::release(engines) };
        })
        .join()
        .unwrap();
    }
}
