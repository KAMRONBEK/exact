//! When the pointer comes over an element and leaves it. A browser counts everything written in
//! the element, also a fixed box drawn away from it. GTK tells a widget only of what it holds, so
//! such an element has a watch on each widget. A move between those widgets stays in the element.
use super::*;
use gtk4::EventControllerMotion;
use std::rc::Weak;

/// The pointer over all the widgets of one element.
#[derive(Default)]
pub(in crate::desktop) struct Crossing {
    inside: Cell<bool>,
    watches: RefCell<Vec<glib::WeakRef<EventControllerMotion>>>,
}

impl Crossing {
    fn add(&self, watch: &EventControllerMotion) {
        let mut watches = self.watches.borrow_mut();
        watches.retain(|watch| watch.upgrade().is_some());
        watches.push(watch.downgrade());
    }

    fn held(&self) -> bool {
        let watches = self.watches.borrow();
        let mut watches = watches.iter().filter_map(|watch| watch.upgrade());
        watches.any(|watch| watch.contains_pointer())
    }

    /// Whether the pointer can go from one widget of the element to another one.
    fn several(&self) -> bool {
        let watches = self.watches.borrow();
        let watches = watches.iter().filter_map(|watch| watch.upgrade());
        watches.take(2).count() == 2
    }
}

/// GTK reports crossings before it sends the motion through the window. By the capture phase
/// every widget knows whether it holds the pointer, and the move has yet to reach its target.
#[derive(Default)]
pub(in crate::desktop) struct Queue {
    pending: RefCell<Vec<Box<dyn FnOnce(Option<&gdk::Event>)>>>,
    listening: Cell<bool>,
    /// Whether the window tells the listeners around a press of it first.
    #[cfg(feature = "commands")]
    pub early: Cell<bool>,
}

impl Queue {
    fn settle(&self, event: Option<&gdk::Event>) {
        for notify in self.pending.take() {
            notify(event);
        }
    }

    fn wait(
        self: &Rc<Self>,
        motion: &EventControllerMotion,
        notify: impl FnOnce(Option<&gdk::Event>) + 'static,
    ) {
        let first = self.pending.borrow().is_empty();
        self.pending.borrow_mut().push(Box::new(notify));
        if !first {
            return;
        }
        if !self.listening.get() {
            self.listen(motion);
        }
        // Unmapping a widget or leaving the window can give a crossing without a motion.
        let queue = self.clone();
        let settles = async move { queue.settle(None) };
        glib::MainContext::default().spawn_local_with_priority(glib::Priority::HIGH, settles);
    }

    fn listen(self: &Rc<Self>, motion: &EventControllerMotion) {
        let Some(root) = motion.widget().and_then(|w| w.root()) else {
            return;
        };
        let events = gtk4::EventControllerLegacy::new();
        events.set_propagation_phase(gtk4::PropagationPhase::Capture);
        let queue = self.clone();
        events.connect_event(move |_, event| {
            use gdk::EventType::{ButtonPress, ButtonRelease, MotionNotify};
            if matches!(
                event.event_type(),
                MotionNotify | ButtonPress | ButtonRelease
            ) {
                queue.settle(Some(event));
            }
            glib::Propagation::Proceed
        });
        root.add_controller(events);
        self.listening.set(true);
    }
}

/// Count the pointer over `widget` for each of `elements`, from the innermost outward. `crossed`
/// gets the place of an element in them with where the pointer came over the widget, or `None` once
/// it is over no widget of the element.
pub(in crate::desktop) fn watch(
    widget: &Widget,
    elements: Vec<Rc<Crossing>>,
    queue: Rc<Queue>,
    crossed: impl Fn(usize, Option<(f64, f64)>, Option<&gdk::Event>) + 'static,
) -> EventControllerMotion {
    let motion = EventControllerMotion::new();
    elements.iter().for_each(|element| element.add(&motion));
    let watch = Rc::new((elements, crossed));
    let (enters, enter_queue) = (watch.clone(), queue.clone());
    motion.connect_enter(move |motion, x, y| {
        let (elements, crossed) = &*enters;
        for (i, element) in elements.iter().enumerate().rev() {
            if element.inside.replace(true) {
                continue;
            }
            // An arrival waits behind any departures from the same move.
            let at = Some((x, y));
            if enter_queue.pending.borrow().is_empty() {
                crossed(i, at, None);
            } else {
                let watch = enters.clone();
                enter_queue.wait(motion, move |event| watch.1(i, at, event));
            }
        }
    });
    motion.connect_leave(move |motion| {
        let (elements, crossed) = &*watch;
        for (i, element) in elements.iter().enumerate() {
            if element.several() || !queue.pending.borrow().is_empty() {
                let watch = watch.clone();
                queue.wait(motion, move |event| {
                    let (elements, crossed) = &*watch;
                    if !elements[i].held() && elements[i].inside.replace(false) {
                        crossed(i, None, event);
                    }
                });
            } else if element.inside.replace(false) {
                crossed(i, None, None);
            }
        }
    });
    widget.add_controller(motion.clone());
    motion
}

/// Tell each of `targets` when the pointer comes over it and leaves it, with the pointer if its
/// action takes that. `shown` finds the widget of a target from the one that the pointer came over.
pub(super) fn watch_hover(
    widget: &Widget,
    targets: Vec<((Target, bool), Rc<Crossing>)>,
    queue: Rc<Queue>,
    shown: impl Fn(&Widget, Target) -> Option<Widget> + 'static,
    tx: Sender<Action>,
) {
    let (targets, elements): (Vec<_>, _) = targets.into_iter().unzip();
    // Where the pointer last was on the widget, for an action that takes its record.
    let last = targets.iter().any(|(_, crosses)| *crosses);
    let last = last.then(Rc::<Cell<(f64, f64)>>::default);
    let (at, on) = (last.clone(), widget.downgrade());
    let motion = watch(widget, elements, queue, move |i, entered, event| {
        let (target, crosses) = targets[i];
        let placed = || {
            let widget = on.upgrade()?;
            let r = aim::bounds(&shown(&widget, target)?)?;
            Some((widget, r))
        };
        let placed = (entered.is_some() || crosses).then(placed).flatten();
        if entered.is_some() && placed.is_none() {
            return;
        }
        let mouse = placed.as_ref().filter(|_| crosses).and_then(|(w, r)| {
            let at = entered.or(at.as_ref().map(|at| at.get()))?;
            aim::crossing(w, entered.is_some(), at, [r.x(), r.y()], event)
        });
        let bounds = placed.filter(|_| entered.is_some());
        let bounds = bounds.map(|(_, r)| [r.x(), r.y(), r.width(), r.height()]);
        let _ = tx.send(Action::Hover(target, bounds, mouse));
    });
    if let Some(last) = last {
        let moves = last.clone();
        motion.connect_enter(move |_, x, y| last.set((x, y)));
        motion.connect_motion(move |_, x, y| moves.set((x, y)));
    }
}

/// What the widgets of each element share.
pub(super) struct Shared<T>(RefCell<HashMap<Target, Weak<T>>>);

impl<T> Default for Shared<T> {
    fn default() -> Self {
        Self(RefCell::default())
    }
}

impl<T: Default> Shared<T> {
    pub fn of(&self, target: Target) -> Rc<T> {
        let mut all = self.0.borrow_mut();
        if let Some(kept) = all.get(&target).and_then(Weak::upgrade) {
            return kept;
        }
        if all.len() == all.capacity() {
            all.retain(|_, kept| kept.strong_count() > 0);
        }
        let new = Rc::default();
        all.insert(target, Rc::downgrade(&new));
        new
    }
}

/// The pointer over the elements of a window.
#[derive(Default)]
pub(super) struct Pointer {
    pub hovers: Shared<Crossing>,
    pub queue: Rc<Queue>,
    #[cfg(feature = "commands")]
    pub trails: Shared<contacts::Trail>,
}
