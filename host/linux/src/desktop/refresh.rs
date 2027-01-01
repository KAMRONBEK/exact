//! Pull to refresh in a GTK window (LLP 1231.000 D27): a finger, a touchpad and F5, and the spinner
//! that a scroller shows while its app refreshes.
use super::*;
use crate::{travel::Travel, TOUCH_SLOP};
use exact_core_engine::PullState;
use gtk4::{Adjustment, GestureDrag, Overlay, ScrolledWindow, Spinner};
use scroll::wheel::Step;

/// The side of the spinner's disc, which `LOOK` gives it.
const SIDE: i32 = 36;
const LOOK: &str = "spinner { min-width: 20px; min-height: 20px; padding: 7px; border: 1px solid alpha(currentColor, 0.2); border-radius: 18px; background-color: @theme_base_color; }";

/// What the worker last saw of the scrollers that a person can pull.
#[derive(Default)]
pub(super) struct Pulls {
    used: Option<bool>,
    seen: Vec<(u32, PullState)>,
}

impl Pulls {
    /// Ask for a frame when they changed. A change of `refreshing` can leave the scene as it was.
    pub fn look(&mut self, surface: &backend::Surface<'_>, changed: &mut bool) {
        let used = || exact_core_link::plan_uses_refresh(surface.engine.plan());
        if !*self.used.get_or_insert_with(used) {
            return;
        }
        let now = surface.engine.pull_states(surface.view.snapshot);
        *changed |= now != self.seen;
        self.seen = now;
    }
}

/// The pull of one scroller.
pub(super) struct Pull {
    target: Target,
    tx: Sender<Action>,
    port: glib::WeakRef<ScrolledWindow>,
    document: glib::WeakRef<Overlay>,
    spinner: Spinner,
    state: Cell<PullState>,
    travel: Cell<Option<Travel>>,
    /// Keeps the spinner from a release until the app can have answered it.
    asked: RefCell<Option<glib::SourceId>>,
}

impl Pull {
    pub fn new(
        target: Target,
        port: &ScrolledWindow,
        document: &Overlay,
        tx: &Sender<Action>,
    ) -> Rc<Self> {
        let spinner = Spinner::builder()
            .can_target(false)
            .spinning(true)
            .visible(false)
            .build();
        let css = gtk4::CssProvider::new();
        css.load_from_string(LOOK);
        #[allow(deprecated)]
        (spinner.style_context()).add_provider(&css, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
        document.add_overlay(&spinner);
        let pull = Rc::new(Self {
            target,
            tx: tx.clone(),
            port: port.downgrade(),
            document: document.downgrade(),
            spinner,
            state: Default::default(),
            travel: Default::default(),
            asked: Default::default(),
        });
        let placed = Rc::downgrade(&pull);
        document.connect_get_child_position(move |_, child| placed.upgrade()?.place(child));
        for axis in [port.hadjustment(), port.vadjustment()] {
            let pull = Rc::downgrade(&pull);
            // The document scrolls below the spinner, which stays at the top of the port.
            axis.connect_value_changed(move |_| {
                if let Some(pull) = pull.upgrade().filter(|pull| pull.spinner.is_visible()) {
                    pull.move_spinner();
                }
            });
        }
        pull.hear_finger(port);
        pull
    }

    /// What the last frame says of `refresh` and `refreshing`.
    pub fn follow(&self, state: PullState) {
        if self.state.replace(state) != state {
            self.settle();
        }
    }

    fn part(&self) -> Option<f32> {
        let held = self.state.get().busy || self.asked.borrow().is_some();
        held.then_some(1.)
            .or_else(|| Some(self.travel.get()?.part().min(1.)))
    }

    fn settle(&self) {
        let part = self.part();
        self.spinner.set_visible(part.is_some());
        self.spinner.set_opacity(part.unwrap_or(0.).into());
        self.move_spinner();
    }

    fn move_spinner(&self) {
        if let Some(document) = self.document.upgrade() {
            document.queue_allocate();
        }
    }

    fn place(&self, child: &Widget) -> Option<gdk::Rectangle> {
        let port = self
            .port
            .upgrade()
            .filter(|_| child == self.spinner.upcast_ref::<Widget>())?;
        let (x, y) = (port.hadjustment(), port.vadjustment());
        let left = x.value() + (x.page_size() - f64::from(SIDE)) / 2.;
        let top = y.value() as f32 + Travel::place(self.part().unwrap_or(0.), SIDE as f32);
        Some(gdk::Rectangle::new(left as i32, top as i32, SIDE, SIDE))
    }

    /// A finger moved down by this much. Returns whether the pull goes on.
    fn pull(&self, down: f32) -> bool {
        let travel = self.travel.get().unwrap_or_default().plus(down);
        self.travel.set(travel);
        self.settle();
        travel.is_some()
    }

    fn release(self: &Rc<Self>) {
        let pulled = self.travel.take().is_some_and(|travel| travel.part() >= 1.);
        if pulled && self.ask() {
            let pull = Rc::downgrade(self);
            let answered = glib::timeout_add_local_once(crate::snap::QUIET, move || {
                if let Some(pull) = pull.upgrade() {
                    pull.asked.take();
                    pull.settle();
                }
            });
            if let Some(earlier) = self.asked.replace(Some(answered)) {
                earlier.remove();
            }
        }
        self.settle();
    }

    fn forget(&self) {
        self.travel.take();
        self.settle();
    }

    /// Run the action, unless the app already refreshes.
    fn ask(&self) -> bool {
        let pulls = self.state.get().pulls;
        pulls && self.tx.send(Action::Refresh(self.target)).is_ok()
    }

    fn hear_finger(self: &Rc<Self>, port: &ScrolledWindow) {
        let drag = GestureDrag::builder()
            .name("refresh")
            .touch_only(true)
            .propagation_phase(gtk4::PropagationPhase::Capture)
            .build();
        // GTK's own drag takes the finger from every other gesture of a scroller that can move,
        // and leaves it to them in one that cannot.
        let own = drags(port).into_iter().next();
        let axis = port.vadjustment();
        let join = {
            let (drag, own) = (drag.downgrade(), own.map(|own| own.downgrade()));
            move |axis: &Adjustment| {
                let Some((drag, own)) = drag.upgrade().zip(own.as_ref().and_then(|o| o.upgrade()))
                else {
                    return;
                };
                let moves = axis.upper() > axis.page_size();
                if drag.is_grouped_with(&own) != moves && !drag.is_active() {
                    match moves {
                        true => drag.group_with(&own),
                        false => drag.ungroup(),
                    }
                }
            }
        };
        let last = Rc::new(Cell::new(0_f64));
        let start = Rc::new(Cell::new((0_f64, 0_f64)));
        let (begun, at) = (last.clone(), start.clone());
        let pull = Rc::downgrade(self);
        drag.connect_drag_update(move |drag, x, y| {
            let Some(pull) = pull.upgrade() else { return };
            let moving = pull.travel.get().is_some();
            // GTK measures from the press. The first step includes the distance within the slop.
            if !moving && y.abs() <= f64::from(TOUCH_SLOP) {
                return;
            }
            let down = (y - last.replace(y)) as f32;
            if moving {
                pull.pull(down);
            } else if down > 0. && y.abs() > x.abs() && pull.begins(start.get()) {
                pull.pull(down);
                // A button that the finger went down on is not pressed.
                drag.set_state(gtk4::EventSequenceState::Claimed);
            }
        });
        drag.connect_drag_begin(move |_, x, y| {
            begun.set(0.);
            at.set((x, y));
        });
        let pull = Rc::downgrade(self);
        let ended = pull.clone();
        drag.connect_drag_end(move |_, _, _| {
            if let Some(pull) = ended.upgrade() {
                pull.release();
            }
        });
        drag.connect_cancel(move |_, _| {
            if let Some(pull) = pull.upgrade() {
                pull.forget();
            }
        });
        port.add_controller(drag);
        join(&axis);
        axis.connect_changed(join);
    }

    /// Whether the finger went down where this scroller is the one to pull.
    fn begins(&self, (x, y): (f64, f64)) -> bool {
        let hit = || {
            let port = self.port.upgrade()?;
            let hit = port.pick(x, y, gtk4::PickFlags::DEFAULT)?;
            pulled(&ports_around(&hit))
        };
        hit().is_some_and(|pull| std::ptr::eq(&*pull, self))
    }
}

/// The gestures that follow a finger on a scroller.
fn drags(port: &ScrolledWindow) -> Vec<GestureDrag> {
    let all = port.observe_controllers();
    let drags = all.iter::<glib::Object>().flatten();
    let drags = drags.filter_map(|c| c.downcast::<GestureDrag>().ok());
    drags.filter(|drag| drag.is_touch_only()).collect()
}

fn ports_around(widget: &Widget) -> Vec<ScrolledWindow> {
    std::iter::successors(Some(widget.clone()), |w| w.parent())
        .filter_map(|w| w.downcast().ok())
        .collect()
}

/// The innermost scroller that a pull refreshes. It and each scroller in it are at the top.
fn pulled(ports: &[ScrolledWindow]) -> Option<Rc<Pull>> {
    ports
        .iter()
        .take_while(|port| port.vadjustment().value() <= port.vadjustment().lower())
        .find_map(ready)
}

/// The pull of a scroller that can refresh now.
fn ready(port: &ScrolledWindow) -> Option<Rc<Pull>> {
    scroll::pull_of(port).filter(|pull| pull.state.get().pulls)
}

/// A swipe of a touchpad, which says when it begins and ends. A wheel does not.
pub(super) struct Swipe {
    pull: RefCell<Option<Rc<Pull>>>,
    /// The swipe has moved nothing yet. One that scrolled to the top does not pull there.
    fresh: Cell<bool>,
}

impl Swipe {
    pub fn watch(wheel: &gtk4::EventControllerScroll) -> Rc<Self> {
        let swipe = Rc::new(Self {
            pull: Default::default(),
            fresh: Cell::new(true),
        });
        let end = swipe.clone();
        wheel.connect_scroll_begin(move |_| end.end());
        let end = swipe.clone();
        wheel.connect_scroll_end(move |_| end.end());
        swipe
    }

    fn end(&self) {
        self.fresh.set(true);
        if let Some(pull) = self.pull.take() {
            pull.release();
        }
    }

    /// A step spent pulling the spinner cannot also scroll an ancestor.
    pub fn turn(&self, ports: &[ScrolledWindow], step: Step, dx: f64, dy: f64) -> bool {
        if !step.touchpad || (dx, dy) == (0., 0.) {
            return false;
        }
        let pull = self.pull.borrow().clone().or_else(|| {
            let fresh = self.fresh.replace(false);
            pulled(ports).filter(|_| fresh && dy < 0. && dy.abs() > dx.abs())
        });
        let Some(pull) = pull else { return false };
        let pixels = match step.unit {
            gdk::ScrollUnit::Surface => 1.,
            // An X server counts the turns of a wheel, which GTK makes this long.
            _ => pull
                .port
                .upgrade()
                .map_or(0., |port| port.vadjustment().page_size().powf(2. / 3.)),
        };
        let goes_on = pull.pull((-dy * pixels) as f32);
        self.pull.replace(goes_on.then_some(pull));
        true
    }
}

/// F5 refreshes the innermost scroller around the focus or, without a focus, the first in the
/// window. A key that the app takes does not come here.
pub(super) fn hear_key(window: &Window) {
    let keys = gtk4::EventControllerKey::new();
    let down = Rc::new(Cell::new(false));
    let (released, left) = (down.clone(), down.clone());
    keys.connect_key_pressed(move |keys, key, _, held| {
        let bare = !held.intersects(gtk4::accelerator_get_default_mod_mask());
        if key != gdk::Key::F5 || !bare || down.replace(true) {
            return glib::Propagation::Proceed;
        }
        let window = keys.widget().and_downcast::<Window>();
        if let Some(pull) = window.and_then(|window| at_focus(&window)) {
            pull.ask();
        }
        glib::Propagation::Proceed
    });
    keys.connect_key_released(move |_, key, _, _| {
        if key == gdk::Key::F5 {
            released.set(false);
        }
    });
    window.connect_is_active_notify(move |_| left.set(false));
    window.add_controller(keys);
}

fn at_focus(window: &Window) -> Option<Rc<Pull>> {
    let focus = gtk4::prelude::GtkWindowExt::focus(window);
    // GTK gives the first focus of a window to the scroller around the page.
    let bare = |w: &Widget| native::focused_node(window).is_none() && w.is::<ScrolledWindow>();
    match focus.filter(|w| !bare(w)) {
        Some(focus) => ports_around(&focus).iter().find_map(ready),
        None => first(window.upcast_ref()),
    }
}

fn first(widget: &Widget) -> Option<Rc<Pull>> {
    if !widget.is_mapped() {
        return None;
    }
    let own = widget.downcast_ref().and_then(ready);
    own.or_else(|| {
        std::iter::successors(widget.first_child(), |w| w.next_sibling()).find_map(|w| first(&w))
    })
}

#[cfg(all(test, feature = "context-menus"))]
#[path = "refresh_tests.rs"]
mod tests;
