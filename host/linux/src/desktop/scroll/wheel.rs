//! Which scroller takes a turn of the wheel or a swipe of a touchpad.
//!
//! GTK gives it to the innermost scroller with a scroll bar on either axis, also when that one
//! cannot move the way of the turn. Here it goes to the innermost scroller that can, or to one that
//! contains it (`overscroll-behavior`), and stays there until the gesture ends. GTK still moves
//! that scroller, with its own momentum. The wheel controllers of the others are off meanwhile.
use super::*;
use gtk4::{EventControllerScroll, EventControllerScrollFlags, PropagationPhase};

/// The longest pause within the turns of a wheel, which does not say when it stops, and how far
/// the pointer may move meanwhile. Both are Chromium's (`MouseWheelPhaseHandler`).
pub(in crate::desktop) const PAUSE: u32 = 500;
pub(in crate::desktop) const SLOP: f64 = 10.;

/// One step of a wheel or of a swipe.
#[derive(Clone, Copy)]
pub(in crate::desktop) struct Step {
    pub unit: gdk::ScrollUnit,
    pub smooth: bool,
    pub at: (f64, f64),
    /// In milliseconds. It can wrap.
    pub time: u32,
    pub modifiers: gdk::ModifierType,
    #[cfg(feature = "gtk-refresh")]
    pub touchpad: bool,
}

struct Gesture {
    port: glib::WeakRef<ScrolledWindow>,
    first: Step,
    /// When its last step came.
    time: u32,
    /// A gesture that has moved nothing can still change direction.
    blocked: Option<(bool, bool)>,
}

impl Gesture {
    fn goes_on(&self, next: &Step, direction: (bool, bool)) -> bool {
        let first = &self.first;
        let near = (next.at.0 - first.at.0).hypot(next.at.1 - first.at.1) < SLOP;
        let pause = next.time.wrapping_sub(self.time);
        near && next.unit == first.unit
            && (next.unit != gdk::ScrollUnit::Wheel
                || next.modifiers == first.modifiers && pause < PAUSE)
            && self.blocked.is_none_or(|first| direction == first)
    }
}

#[derive(Default)]
struct Router {
    gesture: Option<Gesture>,
    /// The controllers that are off, and the phase that each had.
    off: Vec<(glib::WeakRef<EventControllerScroll>, PropagationPhase)>,
}

impl Router {
    /// Choose the scroller for a step over `ports`, innermost first.
    fn step(&mut self, ports: &[ScrolledWindow], step: Step, dx: f64, dy: f64) {
        // GTK swaps the axes of a turn with Shift.
        let horizontal = dx.abs() > dy.abs();
        let across = horizontal != step.modifiers.contains(gdk::ModifierType::SHIFT_MASK);
        let forward = (if horizontal { dx } else { dy }) > 0.;
        let direction = (across, forward);
        let going = self.gesture.take().filter(|g| g.goes_on(&step, direction));
        let held = going.and_then(|g| {
            let port = g.port.upgrade()?;
            // Drifting just over a contained edge does not free the page.
            let holds = ports.contains(&port) || (!across && port.is_mapped() && contains(&port));
            holds.then_some((port, g))
        });
        let begins = held.is_none();
        let (port, gesture) = match held {
            Some((port, gesture)) => (port, gesture),
            None => {
                self.end();
                let Some((port, moves)) = choose(ports, across, forward) else {
                    return;
                };
                if step.smooth {
                    // GTK moves a smooth step in capture, but only after the bubble controller
                    // has seen the start. A hold need not precede the first movement.
                    for wheel in wheels(port) {
                        if wheel.propagation_phase() == PropagationPhase::Bubble {
                            wheel.emit_by_name::<()>("scroll-begin", &[]);
                        }
                    }
                }
                let gesture = Gesture {
                    port: port.downgrade(),
                    first: step,
                    time: step.time,
                    blocked: (!moves).then_some(direction),
                };
                (port.clone(), gesture)
            }
        };
        self.gesture = Some(Gesture {
            time: step.time,
            ..gesture
        });
        // The page can bring another scroller under the pointer during the gesture.
        for other in ports.iter().filter(|other| **other != port) {
            if begins {
                end_fling(other);
            }
            self.turn_off(other);
        }
    }

    /// The gesture is over. GTK then gives the end of a swipe to every scroller under it.
    fn end(&mut self) {
        self.gesture = None;
        for (wheel, phase) in self.off.drain(..) {
            if let Some(wheel) = wheel.upgrade() {
                wheel.set_propagation_phase(phase);
            }
        }
    }

    fn turn_off(&mut self, port: &ScrolledWindow) {
        for wheel in wheels(port) {
            let phase = wheel.propagation_phase();
            if phase != PropagationPhase::None {
                // Fingers that rest on a touchpad begin a swipe in every scroller under them.
                wheel.emit_by_name::<()>("scroll-end", &[]);
                wheel.set_propagation_phase(PropagationPhase::None);
                self.off.push((wheel.downgrade(), phase));
            }
        }
    }
}

/// The controllers with which GTK scrolls a port.
pub(super) fn wheels(port: &ScrolledWindow) -> impl Iterator<Item = EventControllerScroll> {
    let all = port.observe_controllers();
    let all: Vec<_> = all.iter::<glib::Object>().flatten().collect();
    all.into_iter()
        .filter_map(|c| c.downcast::<EventControllerScroll>().ok())
        .filter(|c| c.flags().contains(EventControllerScrollFlags::KINETIC))
}

/// The room of a port on one axis, before and after its offset.
fn room(port: &ScrolledWindow, across: bool) -> [f64; 2] {
    let (axis, policy) = if across {
        (port.hadjustment(), port.policy().0)
    } else {
        (port.vadjustment(), port.policy().1)
    };
    if policy == gtk4::PolicyType::Never {
        return [0.; 2];
    }
    let end = axis.upper() - axis.page_size();
    [axis.value() - axis.lower(), end - axis.value()]
}

/// The scroller for a gesture, and whether it can move. If none can, it is the innermost with
/// content beyond its port, which then shows GTK's mark at its edge.
fn choose(
    ports: &[ScrolledWindow],
    across: bool,
    forward: bool,
) -> Option<(&ScrolledWindow, bool)> {
    for port in ports {
        if room(port, across)[usize::from(forward)] >= 0.5 {
            return Some((port, true));
        }
        if !across && contains(port) {
            return Some((port, false));
        }
    }
    let long = |port: &&ScrolledWindow| room(port, across).iter().sum::<f64>() >= 0.5;
    let port = ports.iter().find(long).or(ports.first())?;
    Some((port, false))
}

/// Whether the port keeps vertical gestures from the scrollers around it.
fn contains(port: &ScrolledWindow) -> bool {
    layer(port).is_some_and(|layer| layer.imp().rows.contains.get())
}

/// Where the pointer is on the surface of a scroll event, which does not say so itself, and the
/// scrollers there, innermost first. The page behind a popup is not one of them.
fn ports_under(event: &gdk::Event) -> Option<((f64, f64), Vec<ScrolledWindow>)> {
    let surface = event.surface()?;
    let (x, y, _) = surface.device_position(&event.device()?.seat().pointer()?)?;
    let native = gtk4::Native::for_surface(&surface)?;
    let (left, top) = native.surface_transform();
    let hit = native.pick(x - left, y - top, gtk4::PickFlags::DEFAULT)?;
    let around = std::iter::successors(Some(hit), |widget| {
        widget.parent().filter(|_| !widget.is::<gtk4::Native>())
    });
    let ports = around.filter_map(|w| w.downcast().ok()).collect();
    Some(((x, y), ports))
}

/// Route the wheel and the touchpad within a window.
pub(in crate::desktop) fn route(window: &Window) {
    window.add_controller(controller(|wheel| {
        let event = wheel.current_event()?;
        let scroll = event.downcast_ref::<gdk::ScrollEvent>()?;
        let (at, ports) = ports_under(&event)?;
        let step = Step {
            unit: scroll.unit(),
            smooth: scroll.direction() == gdk::ScrollDirection::Smooth,
            at,
            time: event.time(),
            modifiers: event.modifier_state() & gtk4::accelerator_get_default_mod_mask(),
            #[cfg(feature = "gtk-refresh")]
            touchpad: event.device()?.source() == gdk::InputSource::Touchpad,
        };
        Some((step, ports))
    }));
}

pub(in crate::desktop) fn controller(
    read: impl Fn(&EventControllerScroll) -> Option<(Step, Vec<ScrolledWindow>)> + 'static,
) -> EventControllerScroll {
    let wheel = EventControllerScroll::new(EventControllerScrollFlags::BOTH_AXES);
    wheel.set_propagation_phase(PropagationPhase::Capture);
    let router = Rc::new(RefCell::new(Router::default()));
    // A wheel has no end signal. Restore the scrollers before GTK delivers a touchpad hold.
    let began = router.clone();
    wheel.connect_scroll_begin(move |_| began.borrow_mut().end());
    let ended = router.clone();
    wheel.connect_scroll_end(move |_| ended.borrow_mut().end());
    #[cfg(feature = "gtk-refresh")]
    let swipe = refresh::Swipe::watch(&wheel);
    wheel.connect_scroll(move |wheel, dx, dy| {
        if let Some((step, ports)) = read(wheel) {
            #[cfg(feature = "gtk-refresh")]
            if swipe.turn(&ports, step, dx, dy) {
                return glib::Propagation::Stop;
            }
            router.borrow_mut().step(&ports, step, dx, dy);
        }
        glib::Propagation::Proceed
    });
    wheel
}
