//! A press on text that something around the text can take. A scroller and a menu take a finger, and
//! a gesture and a draggable element also a mouse. GTK's label claims each press at once to select words, and from
//! GTK 4.22 a claim ends the gestures around the label. So the label hears such a press only once it
//! ends where it began, as a click.
use super::*;
use glib::{signal::SignalHandlerId, translate::*};
use gtk4::{GestureClick, GestureDrag, GestureLongPress};

/// How far a finger moves in a scroller before the scroller takes it, and how far a click can.
pub(in crate::desktop) const PAN: f64 = 8.;
/// Names the controllers that make a widget the innermost one for a press.
pub(in crate::desktop) const PRESSES: &str = "exact-presses";
/// Names the gesture of a window that moves rows by their grips, and nothing by its text.
pub(in crate::desktop) const GRIPS: &str = "exact-grips";
/// The class of a widget that a drag carries away.
pub(in crate::desktop) const LIFTS: &str = "exact-lifts";

pub(in crate::desktop) fn gestures(widget: &Widget) -> Vec<gtk4::Gesture> {
    let all = widget.observe_controllers();
    let all = all.iter::<glib::Object>().flatten();
    all.filter_map(|c| c.downcast().ok()).collect()
}

/// Whether a scroller has something to scroll across and down.
pub(in crate::desktop) fn room(scroller: &ScrolledWindow) -> [bool; 2] {
    let [across, down] = scroller.policy().into();
    [
        (across, scroller.hadjustment()),
        (down, scroller.vadjustment()),
    ]
    .map(|(policy, axis)| {
        policy != gtk4::PolicyType::Never && axis.upper() - axis.lower() > axis.page_size()
    })
}

/// A label that does not act on its press yet.
struct Quiet {
    /// GTK's handlers point to the label, and a press can remove it.
    _label: Label,
    /// The finger that presses it, or `None` for the mouse.
    finger: Option<gdk::EventSequence>,
    drag: GestureDrag,
    click: GestureClick,
    /// GTK's own handlers, which are blocked.
    blocked: [(gtk4::Gesture, SignalHandlerId); 3],
    /// Reads the press for its end.
    reads: Option<SignalHandlerId>,
    press: Rc<Cell<Option<(i32, f64, f64)>>>,
    /// Where it began on the surface. The press itself can move the label.
    from: (f64, f64),
    /// Which click in a row it is.
    count: i32,
}

impl Quiet {
    fn new(
        label: Label,
        finger: Option<gdk::EventSequence>,
        event: &gdk::Event,
        count: i32,
    ) -> Option<Self> {
        let from = event.position()?;
        let all = gestures(label.upcast_ref());
        let drag = all.iter().find_map(|g| g.downcast_ref::<GestureDrag>())?;
        let click = all.iter().find_map(|g| g.downcast_ref::<GestureClick>())?;
        let blocked = [
            own(&label, drag.upcast_ref(), "drag-begin")?,
            own(&label, drag.upcast_ref(), "drag-update")?,
            own(&label, click.upcast_ref(), "pressed")?,
        ];
        for (gesture, handler) in &blocked {
            gesture.block_signal(handler);
        }
        let press = Rc::<Cell<_>>::default();
        let read = press.clone();
        let reads = click.connect_pressed(move |_, n, x, y| read.set(Some((n, x, y))));
        Some(Self {
            finger,
            from,
            count,
            drag: drag.clone(),
            click: click.clone(),
            blocked,
            reads: Some(reads),
            press,
            _label: label,
        })
    }

    /// Give the label a press that nothing took, before it hears the release.
    fn click(mut self, event: &gdk::Event) {
        self.wake();
        let Some((n, x, y)) = self.press.get().filter(|_| self.click.is_recognized()) else {
            return;
        };
        let (from_x, from_y) = self.from;
        let near = |(to_x, to_y): (f64, f64)| (to_x - from_x).hypot(to_y - from_y) <= PAN;
        if event.position().is_some_and(near) {
            self.drag.emit_by_name::<()>("drag-begin", &[&x, &y]);
            let n = n.max(self.count);
            self.click.emit_by_name::<()>("pressed", &[&n, &x, &y]);
        }
    }

    fn wake(&mut self) {
        if let Some(reads) = self.reads.take() {
            self.click.disconnect(reads);
            for (gesture, handler) in &self.blocked {
                gesture.unblock_signal(handler);
            }
        }
    }
}

impl Drop for Quiet {
    fn drop(&mut self) {
        self.wake();
    }
}

/// A later click in a row on a label that the presses move, which GTK takes for a first one.
struct Repeat {
    click: GestureClick,
    hears: Option<SignalHandlerId>,
}

impl Repeat {
    fn new(label: &Label, count: i32) -> Option<Self> {
        let all = gestures(label.upcast_ref());
        let click = all
            .into_iter()
            .find_map(|g| g.downcast::<GestureClick>().ok())?;
        let told = Cell::new(false);
        // This handler comes after the one of the label, which selects nothing at a first click.
        let hears = click.connect_pressed(move |click: &GestureClick, n, x, y| {
            if n < count && !told.replace(true) {
                click.emit_by_name::<()>("pressed", &[&count, &x, &y]);
            }
        });
        Some(Self {
            click,
            hears: Some(hears),
        })
    }
}

impl Drop for Repeat {
    fn drop(&mut self) {
        if let Some(hears) = self.hears.take() {
            self.click.disconnect(hears);
        }
    }
}

/// The handler that a label itself has for a signal of one of its gestures.
fn own(
    label: &Label,
    gesture: &gtk4::Gesture,
    signal: &str,
) -> Option<(gtk4::Gesture, SignalHandlerId)> {
    use glib::gobject_ffi::*;
    let signal = glib::subclass::SignalId::lookup(signal, gesture.type_())?;
    // SAFETY: Both objects live for this call, which only compares the label's address with the
    // data of each handler.
    let handler = unsafe {
        g_signal_handler_find(
            gesture.as_ptr().cast(),
            G_SIGNAL_MATCH_ID | G_SIGNAL_MATCH_DATA,
            signal.into_glib(),
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            label.as_ptr().cast(),
        )
    };
    // SAFETY: A handler that was found has an ID other than zero.
    (handler != 0).then(|| (gesture.clone(), unsafe { from_glib(handler) }))
}

/// Whether a gesture of this widget can take the press of a mouse or a finger from its text.
fn takes(widget: &Widget, touch: bool) -> bool {
    if let Some(scroller) = widget.downcast_ref::<ScrolledWindow>() {
        return touch && scroller.is_kinetic_scrolling() && room(scroller) != [false; 2];
    }
    widget.has_css_class(LIFTS)
        || gestures(widget).iter().any(|gesture| {
            // The drag of a label itself selects its words.
            let drags = gesture.is::<GestureDrag>() && !widget.is::<Label>();
            let holds = touch && gesture.is::<GestureLongPress>();
            // An element that hears the pointer takes the drag from the text itself.
            let others = [PRESSES, GRIPS]
                .map(Some)
                .contains(&gesture.name().as_deref());
            (drags || holds) && !others
        })
}

/// Hold back the text of a window while something around it can take the press.
pub(in crate::desktop) fn watch(window: &Window) {
    let quiet = RefCell::new(None::<Quiet>);
    let repeat = RefCell::new(None::<Repeat>);
    let (clicks, clicked) = (
        Cell::new(aim::Tally::default()),
        glib::WeakRef::<Label>::new(),
    );
    let events = gtk4::EventControllerLegacy::new();
    events.set_propagation_phase(gtk4::PropagationPhase::Capture);
    events.connect_event(move |events, event| {
        use gdk::EventType::*;
        let touch = event.is::<gdk::TouchEvent>();
        let finger = touch.then(|| event.event_sequence());
        let button = event.downcast_ref::<gdk::ButtonEvent>();
        let primary = touch || button.is_some_and(|button| button.button() == 1);
        let held = || primary && quiet.borrow().as_ref().is_some_and(|q| q.finger == finger);
        let drags = event.event_type() == MotionNotify
            && event
                .modifier_state()
                .contains(gdk::ModifierType::BUTTON1_MASK);
        if let Some(at) = event.position().filter(|_| drags) {
            let mut tally = clicks.take();
            let settings = events.widget().map(|w| w.settings());
            let distance = settings.map_or(0, |s| s.gtk_double_click_distance());
            tally.stay(at, distance);
            clicks.set(tally);
        }
        match event.event_type() {
            // The release of a press that became a drag goes elsewhere.
            ButtonPress | TouchBegin if primary && (held() || quiet.borrow().is_none()) => {
                let hit = events.widget().and_then(|w| gesture::hit(&w, event));
                let label = hit.and_downcast::<Label>().filter(Label::is_selectable);
                let mut tally = clicks.take();
                if clicked.upgrade() != label {
                    tally = aim::Tally::default();
                    clicked.set(label.as_ref());
                }
                let count = label
                    .as_ref()
                    .map(|label| tally.press(label.upcast_ref(), event));
                let count = count.unwrap_or(1) as i32;
                clicks.set(tally);
                let (held, free) = match label {
                    Some(label) => {
                        let mut around =
                            std::iter::successors(Some(label.clone().upcast()), Widget::parent);
                        match around.any(|w| takes(&w, touch)) {
                            true => (Quiet::new(label, finger, event, count), None),
                            false => (None, Some(label)),
                        }
                    }
                    None => (None, None),
                };
                quiet.replace(held);
                let free = free.filter(|_| count > 1);
                repeat.replace(free.and_then(|label| Repeat::new(&label, count)));
            }
            ButtonRelease | TouchEnd if held() => {
                let quiet = quiet.take();
                quiet.into_iter().for_each(|quiet| quiet.click(event));
            }
            TouchCancel if held() => drop(quiet.take()),
            GrabBroken => drop(quiet.take()),
            _ => {}
        }
        glib::Propagation::Proceed
    });
    window.add_controller(events);
}
