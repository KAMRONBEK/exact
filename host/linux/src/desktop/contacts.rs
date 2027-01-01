//! `pointerdown`, `pointermove`, `pointerup` and `pointercancel` of an element. The innermost
//! element that hears one of them keeps a press until its end (LLP 1231.000).
use super::*;
use exact_core_engine::PointerHandlers;
use exact_engine_api::{Contact, ContactEdge, PointerType};
use forms::Holder;
use gtk4::{
    EventSequenceState::{Claimed, Denied},
    GestureDrag, ScrolledWindow,
};
use native::yields::{gestures, room, PAN, PRESSES};

/// How far the pointer moves before a press becomes a drag, in layout pixels.
const DRAG: f64 = 4.;
/// Names the controllers that make a widget the innermost one for a move with no button down.
const MOVES: &str = "exact-moves";
/// The class of a button that is a field, from which no drag takes the press.
pub(super) const FIELD: &str = "exact-field";

/// The last place of the pointer of an element, for all its widgets.
#[derive(Default)]
pub(super) struct Trail {
    last: Cell<Option<[f32; 2]>>,
    held: Cell<bool>,
    over: Rc<native::crossing::Crossing>,
}

impl Trail {
    /// The pointer came over the element. A held one was followed outside it too.
    fn enter(&self) {
        if !self.held.get() {
            self.last.set(None);
        }
    }

    /// Tell an element of the pointer, if it hears this edge.
    pub fn tell(
        &self,
        hears: PointerHandlers,
        target: Target,
        tx: &Sender<Action>,
        mut contact: Contact,
    ) {
        use ContactEdge::{Cancel, Down, Early, EarlyCancel, EarlyUp, Move, Over, Up};
        let to = contact.at.client;
        let from = self.last.replace(Some(to));
        let from = from.filter(|_| contact.edge != Down).unwrap_or(to);
        contact.moved = [to[0] - from[0], to[1] - from[1]];
        self.held.set(matches!(contact.edge, Down | Move));
        if !self.held.get() {
            contact.pressure = 0.;
        }
        let heard = match contact.edge {
            // The engine finds what a press is on, which its later events can keep.
            Down => hears.down || contact.aim.is_some(),
            // The window tells it.
            Early | EarlyUp | EarlyCancel => false,
            Move | Over => hears.moves,
            Up => hears.up,
            Cancel => hears.cancel || hears.up,
        };
        if heard {
            let _ = tx.send(Action::Contact(target, Box::new(contact)));
        }
    }
}

/// The scrollers at and around an element with `touch-action="none"`, which take no finger during its press.
struct Still(Vec<ScrolledWindow>);

impl Still {
    fn around(widget: &Widget) -> Self {
        let around = std::iter::successors(Some(widget.clone()), WidgetExt::parent);
        let scrollers = around
            .filter_map(|w| w.downcast::<ScrolledWindow>().ok())
            .filter(ScrolledWindow::is_kinetic_scrolling)
            .inspect(|scroller| scroller.set_kinetic_scrolling(false))
            .collect();
        Self(scrollers)
    }
}

impl Drop for Still {
    fn drop(&mut self) {
        for scroller in &self.0 {
            scroller.set_kinetic_scrolling(true);
        }
    }
}

struct Hold {
    contact: Contact,
    holder: Holder,
    /// Where the press began.
    from: [f32; 2],
    /// The innermost widget under the press.
    hit: Widget,
    dragged: bool,
    claimed: bool,
    /// The control under the press. It acts on its press and its drag as if no element heard them.
    control: Option<Widget>,
    still: Option<Still>,
}

impl Hold {
    /// The text that took the press to select words, or the control that took its own. The gestures of
    /// a text act in the bubble phase, and those of the app, which end the press, in the capture phase.
    fn selecting(&self, widget: &Widget) -> Option<Widget> {
        let claims = |gesture: &gtk4::Gesture, own: bool| {
            (own || gesture.propagation_phase() == gtk4::PropagationPhase::Bubble)
                && claimed(gesture, &self.holder)
        };
        let mut widgets = inside(widget, &self.hit).chain([widget.clone()]);
        widgets.find(|w| {
            let own = (self.control.as_ref()).is_some_and(|c| c == w || w.is_ancestor(c));
            gestures(w).iter().any(|gesture| claims(gesture, own))
        })
    }

    /// Whether the element takes the press now.
    fn claims(&self, hears: PointerHandlers) -> bool {
        hears.moves && self.dragged && !self.claimed && self.control.is_none()
    }

    /// Take the pointer's new place. A finger keeps the target of its press, and a mouse targets
    /// what it is over, until the element captures the pointer.
    fn place(&mut self, contact: Contact) {
        let over = match contact.pointer {
            PointerType::Touch => self.contact.aim,
            _ => contact.aim,
        };
        let aim = self.contact.aim.and(over);
        self.contact = Contact { aim, ..contact };
    }
}

struct Listener {
    target: Target,
    /// The widget of the target, for a listener on another widget.
    owner: Option<glib::WeakRef<Widget>>,
    hears: PointerHandlers,
    tx: Sender<Action>,
    held: RefCell<Option<Hold>>,
    trail: Rc<Trail>,
    /// The listener is on a fixed box that the widget of the target does not hold.
    fixed: bool,
}

impl Listener {
    /// The pointer of an event, from the corner of the target.
    fn contact(&self, widget: &Widget, event: &gdk::Event) -> Option<Contact> {
        let Some(owner) = &self.owner else {
            return forms::contact(widget, event);
        };
        let root = widget.root()?;
        let shown = owner.upgrade().filter(|w| w.is_ancestor(&root));
        let shown = shown.or_else(|| {
            let found = native::named(root.upcast_ref(), self.target)?;
            owner.set(Some(&found));
            Some(found)
        });
        forms::contact(&shown?, event)
    }

    fn tell(&self, edge: ContactEdge, mut contact: Contact) {
        let moves = matches!(edge, ContactEdge::Move | ContactEdge::Over);
        if moves && self.trail.last.get() == Some(contact.at.client) {
            return;
        }
        contact.edge = edge;
        (self.trail).tell(self.hears, self.target, &self.tx, contact);
    }

    /// Start the press, if no element inside hears it and it is on no scroll bar.
    fn press(&self, widget: &Widget, event: &gdk::Event) -> bool {
        let second = event
            .downcast_ref::<gdk::TouchEvent>()
            .is_some_and(|touch| !touch.is_emulating_pointer());
        let hit = gesture::hit(widget, event)
            .filter(|hit| hit == widget || hit.is_ancestor(widget))
            .filter(|hit| {
                !inside(widget, hit).any(|w| w.is::<gtk4::Scrollbar>() || hears(&w, PRESSES))
            });
        let (false, Some(hit), Some(contact), Some(holder)) = (
            second,
            hit,
            self.contact(widget, event),
            forms::holder(event),
        ) else {
            return false;
        };
        // As in a browser, `touch-action` counts up to the first scroller around the finger.
        let still = self.hears.keeps_touch
            && contact.pointer == PointerType::Touch
            && !inside(widget, &hit).any(|w| w.is::<ScrolledWindow>());
        // A fixed box can itself be a control.
        let own = self.fixed.then(|| widget.clone());
        let control = inside(widget, &hit).chain(own).find(is_field);
        *self.held.borrow_mut() = Some(Hold {
            contact,
            holder,
            from: contact.at.client,
            hit,
            dragged: false,
            claimed: false,
            control,
            still: still.then(|| Still::around(widget)),
        });
        self.tell(ContactEdge::Down, contact);
        true
    }

    /// Follow the pointer by its way from the press. An element with `pointermove` takes a drag
    /// from the buttons and the text under it.
    fn follow(&self, widget: &Widget, gesture: &GestureDrag, event: &gdk::Event) {
        let mut held = self.held.borrow_mut();
        let Some(hold) = held.as_mut().filter(|hold| hold.holder.moves(event)) else {
            return;
        };
        let Some(contact) = self.contact(widget, event) else {
            return;
        };
        hold.place(contact);
        let contact = hold.contact;
        let [dx, dy] = [0, 1].map(|i| f64::from(contact.at.client[i] - hold.from[i]));
        hold.dragged |= dx.hypot(dy) > DRAG;
        // As on the web, an element that hears a whole drag captures its pointer, and is the target
        // from the next event on (https://www.w3.org/TR/pointerevents3/#pointer-capture).
        let hears = self.hears;
        if hold.dragged && hears.down && hears.moves && (hears.up || hears.cancel) {
            hold.contact.aim = None;
        }
        let finger = contact.pointer == PointerType::Touch && hold.still.is_none();
        if finger && scrolls_inside(&hold.hit, widget, [dx, dy]) {
            drop(held);
            self.end(ContactEdge::Cancel);
            gesture.set_state(Denied);
            return;
        }
        let free = !finger || !scrolls_at(&hold.hit);
        let claims = free && hold.claims(self.hears);
        hold.claimed |= claims;
        // A claim ends the gestures of other widgets, whose handlers can come back here.
        drop(held);
        if claims {
            self.claim(widget, gesture);
        }
        self.tell(ContactEdge::Move, contact);
    }

    /// Take the press from what is under the pointer.
    fn claim(&self, widget: &Widget, gesture: &GestureDrag) {
        let held = self.held.borrow();
        let Some(hold) = held.as_ref() else { return };
        let (hit, selecting) = (hold.hit.clone(), hold.selecting(widget));
        drop(held);
        if gesture::claim(gesture, &hit) {
            return;
        }
        // The text claimed the press first, which ended this gesture. One of its own can go on to
        // select words or drag them.
        for own in selecting.iter().flat_map(gestures) {
            if own.propagation_phase() == gtk4::PropagationPhase::Bubble {
                own.reset();
            }
        }
    }

    /// The pointer lifted. After a drag, the button under it hears no release.
    fn release(&self, widget: &Widget, gesture: &GestureDrag, event: &gdk::Event) {
        let mut held = self.held.borrow_mut();
        let lifts = |hold: &&mut Hold| forms::holder(event).as_ref() == Some(&hold.holder);
        let Some(hold) = held.as_mut().filter(lifts) else {
            return;
        };
        if let Some(contact) = self.contact(widget, event) {
            hold.place(contact);
        }
        let claims = hold.claims(self.hears);
        drop(held);
        if claims {
            self.claim(widget, gesture);
        }
        self.end(ContactEdge::Up);
    }

    /// Whether the mouse, which has no sequence, or this finger holds the press.
    fn held_by(&self, sequence: Option<&gdk::EventSequence>) -> bool {
        self.held.borrow().as_ref().is_some_and(|hold| {
            sequence
                == match &hold.holder {
                    Holder::Button(_) => None,
                    Holder::Touch(finger) => Some(finger),
                }
        })
    }

    fn end(&self, edge: ContactEdge) {
        let held = self.held.take();
        if let Some(hold) = held {
            self.tell(edge, hold.contact);
        }
    }
}

/// Whether a gesture claimed this press.
fn claimed(gesture: &gtk4::Gesture, holder: &Holder) -> bool {
    use glib::translate::*;
    let sequence = match holder {
        Holder::Touch(sequence) => sequence.to_glib_none().0,
        Holder::Button(_) => std::ptr::null_mut(),
    };
    // SAFETY: Both pointers live for this call. GTK names a mouse by no sequence, which the binding
    // cannot say.
    let state: gtk4::EventSequenceState = unsafe {
        let gesture = gesture.to_glib_none().0;
        from_glib(gtk4::ffi::gtk_gesture_get_sequence_state(gesture, sequence))
    };
    state == Claimed
}

/// The widgets from the one under the pointer up to an element, without the element.
fn inside<'a>(widget: &'a Widget, hit: &Widget) -> impl Iterator<Item = Widget> + 'a {
    let around = std::iter::successors(Some(hit.clone()), WidgetExt::parent);
    around.take_while(move |w| w != widget)
}

/// Whether a widget is a control that a drag changes, or a field.
fn is_field(widget: &Widget) -> bool {
    widget.has_css_class(FIELD) || gesture::is_control(widget) || native::editor(widget).is_some()
}

/// Whether a widget has the controller of this name, or a page of its own that hears the pointer.
fn hears(widget: &Widget, name: &str) -> bool {
    let controllers = widget.observe_controllers();
    let named = controllers.iter::<glib::Object>().flatten().any(|c| {
        let controller = c.downcast_ref::<gtk4::EventController>();
        controller.and_then(|c| c.name()).as_deref() == Some(name)
    });
    named || widget.type_().name().starts_with("WebKit")
}

/// Whether a scroller around the press can take its finger.
fn scrolls_at(hit: &Widget) -> bool {
    std::iter::successors(Some(hit.clone()), WidgetExt::parent)
        .filter_map(|w| w.downcast::<ScrolledWindow>().ok())
        .any(|scroller| room(&scroller) != [false; 2])
}

/// Whether a scroller between the press and the element scrolls along this way. GTK tells only
/// the widgets inside a scroller that it took the finger.
fn scrolls_inside(hit: &Widget, widget: &Widget, [dx, dy]: [f64; 2]) -> bool {
    let along = usize::from(dy.abs() > dx.abs());
    if dx.abs().max(dy.abs()) <= PAN {
        return false;
    }
    let outside = widget.parent();
    std::iter::successors(Some(hit.clone()), WidgetExt::parent)
        .take_while(|w| Some(w) != outside.as_ref())
        .filter_map(|w| w.downcast::<ScrolledWindow>().ok())
        .any(|scroller| room(&scroller)[along])
}

/// Whose pointer a listener tells of.
pub(super) enum Over<'a> {
    /// The widget's own element.
    Own,
    /// A slider, which tells its own presses.
    Slider,
    /// The element that a fixed box is written in. GTK sends it nothing of the box.
    Fixed,
    /// A dialog, by its content. The widget is its card or its backdrop.
    Dialog(&'a Widget),
}

/// Tell `target` of the pointer over the widget. The handler ends a press when the widget goes.
/// All widgets of an element share a trail.
pub(super) fn attach(
    widget: &Widget,
    target: Target,
    hears: PointerHandlers,
    over: Over<'_>,
    trail: Rc<Trail>,
    queue: &Rc<native::crossing::Queue>,
    tx: Sender<Action>,
) -> Option<glib::SignalHandlerId> {
    let owner = match over {
        Over::Own | Over::Slider => None,
        Over::Fixed => Some(glib::WeakRef::new()),
        Over::Dialog(content) => Some(content.downgrade()),
    };
    let listener = Rc::new(Listener {
        target,
        owner,
        hears,
        tx,
        held: RefCell::default(),
        trail,
        fixed: matches!(over, Over::Fixed),
    });
    if hears.moves {
        hover(widget, listener.clone(), queue.clone());
    }
    if matches!(over, Over::Slider) {
        return None;
    }
    let gesture = GestureDrag::new();
    gesture.set_name(Some(PRESSES));
    gesture.set_propagation_phase(gtk4::PropagationPhase::Capture);
    let to = listener.clone();
    gesture.connect_drag_begin(move |gesture, _, _| {
        // It begins again once a second finger is gone.
        if to.held.borrow().is_some() {
            return;
        }
        let (widget, event) = (gesture.widget(), gesture.current_event());
        if !widget
            .zip(event)
            .is_some_and(|(widget, event)| to.press(&widget, &event))
        {
            gesture.set_state(Denied);
        }
    });
    // GTK tells a gesture nothing when its widget goes away during the press.
    let to = listener.clone();
    let unmap = widget.connect_unmap(move |_| to.end(ContactEdge::Cancel));
    let to = listener.clone();
    gesture.connect_cancel(move |_, sequence| {
        if to.held_by(sequence) {
            to.end(ContactEdge::Cancel);
        }
    });
    let to = listener.clone();
    gesture.connect_end(move |gesture, sequence| {
        // A second finger ends the gesture too, and the first goes on.
        if !to.held_by(sequence) {
            return;
        }
        // Text or a control that claims the press ends the other gestures on it, and from GTK 4.22
        // also those around it. As in a browser, the element hears the rest of that press.
        let selects = gesture.widget().is_some_and(|widget| {
            let held = to.held.borrow();
            held.as_ref()
                .is_some_and(|hold| hold.selecting(&widget).is_some())
        });
        if !selects {
            to.end(ContactEdge::Cancel);
        }
    });
    widget.add_controller(gesture.clone());
    // The last controller of a widget is the first to hear an event, so the gesture can still claim
    // a release.
    let events = gtk4::EventControllerLegacy::new();
    events.set_propagation_phase(gtk4::PropagationPhase::Capture);
    let gesture = gesture.downgrade();
    events.connect_event(move |events, event| {
        use gdk::EventType::*;
        if let Some((widget, gesture)) = events.widget().zip(gesture.upgrade()) {
            match event.event_type() {
                MotionNotify | TouchUpdate => listener.follow(&widget, &gesture, event),
                ButtonRelease | TouchEnd => listener.release(&widget, &gesture, event),
                TouchCancel if !listener.held_by(Some(&event.event_sequence())) => {}
                TouchCancel | GrabBroken => listener.end(ContactEdge::Cancel),
                _ => {}
            }
        }
        glib::Propagation::Proceed
    });
    widget.add_controller(events);
    Some(unmap)
}

/// Follow a pointer with no button down. Only the innermost element tells of a move, which goes on
/// to the other controllers around it.
fn hover(widget: &Widget, listener: Rc<Listener>, queue: Rc<native::crossing::Queue>) {
    let trail = listener.trail.clone();
    native::crossing::watch(
        widget,
        vec![trail.over.clone()],
        queue,
        move |_, entered, _| {
            if entered.is_some() {
                trail.enter();
            }
        },
    );
    let events = gtk4::EventControllerLegacy::new();
    events.set_name(Some(MOVES));
    events.connect_event(move |events, event| {
        use gdk::ModifierType as M;
        let buttons =
            M::BUTTON1_MASK | M::BUTTON2_MASK | M::BUTTON3_MASK | M::BUTTON4_MASK | M::BUTTON5_MASK;
        let over = event.event_type() == gdk::EventType::MotionNotify
            && !event.modifier_state().intersects(buttons);
        if let Some(widget) = events.widget().filter(|_| over) {
            let innermost = gesture::hit(&widget, event)
                .is_some_and(|hit| !inside(&widget, &hit).any(|w| hears(&w, MOVES)));
            if let Some(contact) = listener.contact(&widget, event).filter(|_| innermost) {
                listener.tell(ContactEdge::Over, contact);
            }
        }
        glib::Propagation::Proceed
    });
    widget.add_controller(events);
}

const SHOWS: &str = "exact-shows";

/// Let a widget of a dialog name the element, which `content` places.
pub(super) fn show(widget: &Widget, target: Target, content: &Widget) {
    // SAFETY: `SHOWS` holds this pair written and read only on this GTK thread.
    unsafe { widget.set_data(SHOWS, (target, content.downgrade())) }
}

/// The element at or around a widget, and the widget that places it.
fn shown(hit: &Widget) -> Option<(Target, Widget)> {
    std::iter::successors(Some(hit.clone()), WidgetExt::parent).find_map(|widget| {
        // SAFETY: As in `show`. The value is copied before GTK can drop it.
        let dialog = unsafe {
            let shows = widget.data::<(Target, glib::WeakRef<Widget>)>(SHOWS);
            shows.map(|shows| shows.as_ref().clone())
        };
        match dialog {
            Some((target, content)) => Some((target, content.upgrade()?)),
            None => Some((native::target(&widget)?, widget)),
        }
    })
}

/// The first element in a widget, and the widget that places it.
fn first(widget: &Widget) -> Option<(Target, Widget)> {
    if let Some(target) = native::target(widget) {
        return Some((target, widget.clone()));
    }
    std::iter::successors(widget.first_child(), WidgetExt::next_sibling)
        .filter(WidgetExt::is_mapped)
        .find_map(|child| first(&child))
}

/// Tell the engine of each press in the window of `widget`, and of its end, before a gesture of any
/// element hears it. The engine finds the listeners, because GTK sends a disabled widget nothing and holds a
/// fixed box outside the element that it is written in.
pub(super) fn hear_early(
    widget: &Widget,
    queue: &Rc<native::crossing::Queue>,
    tx: &Sender<Action>,
) {
    if queue.early.get() {
        return;
    }
    let (queue, tx) = (queue.clone(), tx.clone());
    let attach = move |widget: &Widget| {
        let Some(root) = widget.root().filter(|_| !queue.early.replace(true)) else {
            return;
        };
        let events = gtk4::EventControllerLegacy::new();
        events.set_propagation_phase(gtk4::PropagationPhase::Capture);
        let pressed = Rc::new(RefCell::<Option<Pressed>>::default());
        // A list or a menu that opens takes the pointer. GTK then cancels the gestures of the window
        // and sends it no event, also not of the release. The press ends where it began. From GTK
        // 4.22 a drag that an element takes cancels them too, and the window still hears the release.
        let gesture = GestureDrag::new();
        gesture.set_propagation_phase(gtk4::PropagationPhase::Capture);
        let (to, ended) = (tx.clone(), pressed.clone());
        gesture.connect_cancel(move |_, _| {
            let ended = ended.borrow_mut().take_if(|pressed| !pressed.taken());
            if let Some(Pressed {
                target, contact, ..
            }) = ended
            {
                let edge = ContactEdge::EarlyCancel;
                let contact = Contact { edge, ..contact };
                let _ = to.send(Action::Contact(target, Box::new(contact)));
            }
        });
        root.add_controller(gesture);
        let tx = tx.clone();
        events.connect_event(move |events, event| {
            if let Some(root) = events.widget() {
                let told = early(&root, event, &pressed).or_else(|| {
                    let mut pressed = pressed.borrow_mut();
                    let pressed = pressed.take_if(|pressed| pressed.lifts(event))?;
                    pressed.lifted(&root, event)
                });
                if let Some((target, contact)) = told {
                    let _ = tx.send(Action::Contact(target, Box::new(contact)));
                }
            }
            glib::Propagation::Proceed
        });
        root.add_controller(events);
    };
    if widget.is_mapped() {
        attach(widget);
    } else {
        widget.connect_map(attach);
    }
}

/// A press that the engine heard early.
struct Pressed {
    holder: Holder,
    target: Target,
    contact: Contact,
    /// The widget that places the target. The press can remove it.
    widget: glib::WeakRef<Widget>,
}

impl Pressed {
    /// Whether an element around it took its drag. That element hears what ends it.
    fn taken(&self) -> bool {
        std::iter::successors(self.widget.upgrade(), WidgetExt::parent)
            .flat_map(|widget| gestures(&widget))
            .any(|gesture| claimed(&gesture, &self.holder))
    }

    /// The end of the press. The pointer can be outside the window.
    fn lifted(self, root: &Widget, event: &gdk::Event) -> Option<(Target, Contact)> {
        let widget = self.widget.upgrade().filter(|w| w.is_ancestor(root));
        let (target, widget) = match widget {
            Some(widget) => (self.target, widget),
            // The engine knows which element hears the end, and needs one on the page to place it.
            // Nothing is under a pointer outside the window.
            None => gesture::pick(root, event, gtk4::PickFlags::INSENSITIVE)
                .and_then(|hit| shown(&hit))
                .or_else(|| first(root))?,
        };
        let edge = ContactEdge::EarlyUp;
        let contact = forms::contact(&widget, event)?;
        Some((target, Contact { edge, ..contact }))
    }

    fn lifts(&self, event: &gdk::Event) -> bool {
        use gdk::EventType::{ButtonRelease, TouchEnd};
        matches!(event.event_type(), ButtonRelease | TouchEnd)
            && forms::holder(event).as_ref() == Some(&self.holder)
    }
}

fn early(
    root: &Widget,
    event: &gdk::Event,
    pressed: &RefCell<Option<Pressed>>,
) -> Option<(Target, Contact)> {
    let begins = match event.downcast_ref::<gdk::ButtonEvent>() {
        Some(button) => {
            event.event_type() == gdk::EventType::ButtonPress
                && button.button() == gdk::BUTTON_PRIMARY
        }
        None => {
            event.event_type() == gdk::EventType::TouchBegin
                && event
                    .downcast_ref::<gdk::TouchEvent>()
                    .is_some_and(|touch| touch.is_emulating_pointer())
        }
    };
    if !begins {
        return None;
    }
    let hit = gesture::pick(root, event, gtk4::PickFlags::INSENSITIVE)?;
    let (target, widget) = shown(&hit)?;
    let contact = forms::contact(&widget, event)?;
    let edge = ContactEdge::Early;
    pressed.replace(Some(Pressed {
        holder: forms::holder(event)?,
        target,
        contact,
        widget: widget.downgrade(),
    }));
    Some((target, Contact { edge, ..contact }))
}

#[cfg(test)]
#[path = "contacts_tests.rs"]
mod tests;
