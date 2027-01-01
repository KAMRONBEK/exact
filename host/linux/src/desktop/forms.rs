//! One native menu item per displayed option (LLP 1231.000 D22).
use super::*;
pub(super) mod color;
pub(super) mod files;
pub(super) mod picker;
use exact_core_engine::forms::{Choice, Choices};
use gtk4::{
    gio, DropDown, FlattenListModel, ListHeader, ListItem, SignalListItemFactory, StringList,
};
use std::{cell::LazyCell, sync::Arc};

const LABEL_RELEASE: &str = "exact-checkbox-label-release";

#[derive(Default)]
struct LabelPress {
    clicks: native::aim::Clicks,
    release: Cell<Option<exact_engine_api::MouseRelease>>,
}

fn label_press(input: &Widget) -> Option<&LabelPress> {
    // SAFETY: input() sets this key once, to a LabelPress that lives as long as the widget.
    unsafe { input.data::<LabelPress>(LABEL_RELEASE).map(|p| p.as_ref()) }
}

pub(super) fn label_click(row: &Widget) {
    fn control(row: &Widget) -> Option<Widget> {
        let mut next = row.first_child();
        while let Some(child) = next {
            if child.is::<gtk4::CheckButton>()
                || child.is::<gtk4::Switch>()
                || child.is::<DropDown>()
                || child.is::<Entry>()
                || child.is::<gtk4::TextView>()
                || child.is::<gtk4::Range>()
                || child.is::<Button>()
            {
                return Some(child);
            }
            if let Some(found) = control(&child) {
                return Some(found);
            }
            next = child.next_sibling();
        }
        None
    }
    fn label_target(click: &gtk4::GestureClick, x: f64, y: f64) -> Option<Widget> {
        let row = click.widget()?;
        let input = control(&row).filter(|w| w.is_sensitive() && w.is_mapped())?;
        let hit = row.pick(x, y, gtk4::PickFlags::DEFAULT)?;
        (hit != input && !hit.is_ancestor(&input)).then_some(input)
    }
    let click = gtk4::GestureClick::new();
    click.set_button(1);
    let pressed = Rc::new(Cell::new(None));
    let start = pressed.clone();
    click.connect_pressed(move |click, _, x, y| {
        let input = label_target(click, x, y);
        if let Some(state) = input.as_ref().and_then(label_press) {
            state.clicks.pressed(click);
        }
        start.set(input.map(|w| w.downgrade()));
    });
    let held = pressed.clone();
    let moved = move |click: &gtk4::GestureClick, _: Option<&_>| {
        let input = held.take();
        let widget = input.as_ref().and_then(|w| w.upgrade());
        if let Some(state) = widget.as_ref().and_then(label_press) {
            state.clicks.moved(click);
        }
        held.set(input);
    };
    click.connect_update(moved.clone());
    click.connect_cancel(moved);
    click.connect_released(move |click, _, x, y| {
        let Some(input) = pressed.take().and_then(|w| w.upgrade()) else {
            return;
        };
        if label_target(click, x, y).as_ref() != Some(&input) {
            return;
        }
        input.grab_focus();
        if let Some(state) = label_press(&input) {
            state.release.set(state.clicks.release(click, &input));
            input.activate();
            state.release.take();
        } else if !input.is::<gtk4::Editable>() && !input.is::<gtk4::TextView>() {
            input.activate();
        }
    });
    row.add_controller(click);
}

#[derive(Default)]
struct Display {
    frame: u64,
    choices: Option<Arc<Choices>>,
}

pub(super) struct Select {
    pub widget: DropDown,
    selection: gtk4::glib::SignalHandlerId,
    display: Rc<RefCell<Display>>,
}

impl Select {
    pub fn new(target: Target, tx: Sender<Action>) -> Self {
        let widget = DropDown::builder().build();
        let display = Rc::new(RefCell::new(Display::default()));
        let factory = SignalListItemFactory::new();
        factory.connect_setup(|_, object| {
            let row = object.downcast_ref::<ListItem>().unwrap();
            let lines = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
            lines.append(&turning_label());
            let line = turning_label();
            line.add_css_class("dim-label");
            line.add_css_class("caption");
            lines.append(&line);
            lines.connect_map(|lines| {
                if let Some(item) = lines
                    .parent()
                    .filter(|w| w.accessible_role() == gtk4::AccessibleRole::ListItem)
                {
                    item.update_state(&[gtk4::accessible::State::Disabled(!lines.is_sensitive())]);
                }
            });
            row.set_child(Some(&lines));
        });
        let current = display.clone();
        factory.connect_bind(move |_, object| {
            let row = object.downcast_ref::<ListItem>().unwrap();
            let state = current.borrow();
            let Some(item) = state
                .choices
                .as_ref()
                .and_then(|c| c.options.get(row.position() as usize))
            else {
                return;
            };
            row.set_activatable(item.enabled);
            row.set_selectable(item.enabled);
            let lines = row.child().unwrap();
            let label = lines.first_child().and_downcast::<Label>().unwrap();
            let under = lines.last_child().and_downcast::<Label>().unwrap();
            let (title, line) = item.lines();
            row.set_accessible_label(title);
            row.set_accessible_description(line.unwrap_or_default());
            label.set_text(title);
            under.set_text(line.unwrap_or_default());
            under.set_visible(line.is_some());
            lines.set_sensitive(item.enabled);
        });
        widget.set_list_factory(Some(&factory));
        let current = display.clone();
        let selection = widget.connect_selected_notify(move |menu| {
            let state = current.borrow();
            let Some(choices) = state.choices.as_ref() else {
                return;
            };
            let index = menu.selected() as usize;
            if Some(index) == choices.selected {
                return;
            }
            if let Some(choice) = choices
                .options
                .get(index)
                .filter(|c| c.enabled && menu.is_sensitive())
            {
                let _ = tx.send(Action::Choose(
                    target,
                    state.frame,
                    Box::new(choice.clone()),
                ));
            } else {
                let previous = choices.selected;
                drop(state);
                menu.set_selected(previous.map_or(gtk4::INVALID_LIST_POSITION, |i| i as u32));
            }
        });
        Self {
            widget,
            display,
            selection,
        }
    }

    pub fn update(&self, choices: Arc<Choices>, frame: u64, name: &str) {
        // The stock dropdown uses its current title as the accessible name.
        // Keep the authored name stable and expose the selection separately.
        if !name.is_empty() {
            self.widget
                .reset_relation(gtk4::AccessibleRelation::LabelledBy);
        }
        let title = choices
            .selected
            .map_or("", |i| choices.options[i].lines().0);
        self.widget
            .update_property(&[Property::ValueText(title), Property::Description(title)]);
        let replace = self
            .display
            .borrow()
            .choices
            .as_ref()
            .is_none_or(|old| old.options != choices.options || old.groups != choices.groups);
        let index = choices
            .selected
            .map_or(gtk4::INVALID_LIST_POSITION, |i| i as u32);
        let model = replace.then(|| {
            self.widget
                .set_header_factory(self.headings(&choices).as_ref());
            sections(&choices)
        });
        self.display.replace(Display {
            frame,
            choices: Some(choices),
        });
        // Replacing the model can select its first item synchronously.
        self.widget.block_signal(&self.selection);
        if let Some(model) = model {
            self.widget.set_model(Some(&model));
        }
        self.widget.set_selected(index);
        self.widget.unblock_signal(&self.selection);
    }

    /// The label over each group, and a line over the options that follow one.
    fn headings(&self, choices: &Choices) -> Option<SignalListItemFactory> {
        if choices.groups.is_empty() {
            return None;
        }
        let factory = SignalListItemFactory::new();
        let current = Rc::downgrade(&self.display);
        factory.connect_bind(move |_, object| {
            let header = object.downcast_ref::<ListHeader>().unwrap();
            let Some(choices) = current
                .upgrade()
                .and_then(|display| display.borrow().choices.clone())
            else {
                return;
            };
            let start = header.start() as usize;
            let group = choices.groups.iter().find(|g| g.options.start == start);
            let top: Option<Widget> = match group {
                Some(group) => {
                    let label = turning_label();
                    label.set_text(&group.label);
                    Some(label.upcast())
                }
                None if start == 0 => None,
                None => Some(gtk4::Separator::new(gtk4::Orientation::Horizontal).upcast()),
            };
            header.set_child(top.as_ref());
        });
        Some(factory)
    }
}

/// A label in the menu, which takes the menu's direction when GTK shows it.
fn turning_label() -> Label {
    let label = Label::builder().xalign(0.).build();
    label.connect_map(|label| {
        if let Some(menu) = label.ancestor(DropDown::static_type()) {
            label.set_direction(menu.direction());
        }
    });
    label
}

/// The titles, with a section for each group and for the options between groups.
fn sections(choices: &Choices) -> gio::ListModel {
    let titles = |options: &[Choice]| {
        let titles: Vec<_> = options.iter().map(|c| c.lines().0).collect();
        StringList::new(&titles)
    };
    if choices.groups.is_empty() {
        return titles(&choices.options).upcast();
    }
    let lists = gio::ListStore::new::<StringList>();
    let mut start = 0;
    let ends = choices.groups.iter().map(|g| &g.options);
    for cut in ends
        .flat_map(|g| [g.start, g.end])
        .chain([choices.options.len()])
    {
        if cut > start {
            lists.append(&titles(&choices.options[start..cut]));
            start = cut;
        }
    }
    FlattenListModel::new(Some(lists)).upcast()
}

use exact_core_engine::forms::{ControlEdit, FormState};
use exact_core_engine::PointerHandlers;
use exact_engine_api::{Contact, ContactEdge, PointerType};

pub(super) fn input(
    c: &Control,
    tx: Sender<Action>,
    applying: Rc<Cell<bool>>,
) -> Result<Widget, String> {
    let target = c.target;
    match c.kind {
        Kind::Checkbox => {
            let button = gtk4::CheckButton::new();
            let release = native::aim::button_release(&button, c)?;
            if release.is_some() {
                // SAFETY: See label_press. Only a checkbox that reads MouseEvent needs it.
                unsafe { button.set_data(LABEL_RELEASE, LabelPress::default()) }
            }
            button.connect_toggled(move |button| {
                if !applying.get() {
                    let sample = release.as_ref().and_then(|read| {
                        read().or_else(|| label_press(button.upcast_ref())?.release.take())
                    });
                    let _ = tx.send(Action::Check(target, sample));
                }
            });
            Ok(button.upcast())
        }
        Kind::Switch => {
            let switch = gtk4::Switch::new();
            switch.connect_state_set(move |_, _| {
                if applying.get() {
                    return glib::Propagation::Proceed;
                }
                let _ = tx.send(Action::Control(target, ControlEdit::Toggle));
                glib::Propagation::Stop
            });
            Ok(switch.upcast())
        }
        _ => unreachable!(),
    }
}

/// What a control keeps beside its widget.
pub(super) enum Kept {
    Select(Select),
    Range(Rc<Slide>),
}

impl Kept {
    pub fn new(
        c: &Control,
        tx: &Sender<Action>,
        applying: &LazyCell<Rc<Cell<bool>>>,
    ) -> Option<Self> {
        let target = c.target;
        match c.kind {
            Kind::Select => Some(Self::Select(Select::new(target, tx.clone()))),
            Kind::Range => Some(Self::Range(Slide::new(
                target,
                tx.clone(),
                Rc::clone(applying),
                c.meta.pointer,
            ))),
            _ => None,
        }
    }

    pub fn widget(&self) -> Widget {
        match self {
            Self::Select(select) => select.widget.clone().upcast(),
            Self::Range(slide) => slide.widget.clone().upcast(),
        }
    }
}

/// The pointer that holds a thumb.
#[derive(PartialEq)]
pub(super) enum Holder {
    Button(u32),
    Touch(gdk::EventSequence),
}

/// How much shorter than the slider the line of its marks is, in pixels.
const MARK_INSET: f64 = 30.;

/// What a checkbox, a switch or a slider shows.
pub(super) struct Form {
    pub state: FormState,
    /// The suggestions of a slider that it can hold.
    pub marks: Vec<f64>,
}

struct Drag {
    holder: Holder,
    from: f64,
    offered: f64,
    /// Where the pointer was last, for a pointer that the app hears.
    contact: Option<Contact>,
}

/// A slider moves between the values that the range can hold. A drag sends `input` as it reaches
/// each one, and `change` once if it ends at another value. The app hears the start and the end of
/// a press of the primary button or a finger, and no pointer event for a key.
pub(super) struct Slide {
    pub widget: gtk4::Scale,
    shown: Cell<Option<FormState>>,
    marks: RefCell<Vec<f64>>,
    padding: RefCell<native::Background>,
    drag: RefCell<Option<Drag>>,
    pub trail: Rc<contacts::Trail>,
    hears: PointerHandlers,
    target: Target,
    tx: Sender<Action>,
}

fn scale() -> gtk4::Scale {
    let scale = gtk4::Scale::new(gtk4::Orientation::Horizontal, None::<&gtk4::Adjustment>);
    scale.set_draw_value(false);
    scale
}

/// The height that the theme gives a slider.
pub(super) fn slider_height() -> f32 {
    scale().measure(gtk4::Orientation::Vertical, -1).0 as f32
}

impl Slide {
    pub fn new(
        target: Target,
        tx: Sender<Action>,
        applying: Rc<Cell<bool>>,
        hears: PointerHandlers,
    ) -> Rc<Self> {
        let widget = scale();
        widget.set_round_digits(-1);
        // Leave scrolling to the list containing the range.
        for c in widget
            .observe_controllers()
            .iter::<glib::Object>()
            .flatten()
            .filter_map(|c| c.downcast::<gtk4::EventControllerScroll>().ok())
        {
            c.set_propagation_phase(gtk4::PropagationPhase::None);
        }
        let slide = Rc::new(Self {
            widget,
            shown: Cell::new(None),
            marks: RefCell::default(),
            padding: RefCell::default(),
            drag: RefCell::new(None),
            trail: Rc::default(),
            hears,
            target,
            tx,
        });
        let weak = Rc::downgrade(&slide);
        slide.widget.connect_change_value(move |widget, _, value| {
            let shown = weak.upgrade().and_then(|s| s.shown.get());
            widget.set_value(shown.map_or(value, |shown| shown.stop(value)));
            glib::Propagation::Stop
        });
        let weak = Rc::downgrade(&slide);
        let shows = applying.clone();
        slide.widget.connect_value_changed(move |widget| {
            if let Some(slide) = weak.upgrade().filter(|_| !shows.get()) {
                slide.moved(widget.value());
            }
        });
        // A disabled or hidden slider hears no release.
        let weak = Rc::downgrade(&slide);
        let lose = move |lost: bool| {
            if let Some(slide) = weak.upgrade().filter(|_| lost) {
                let outer = applying.replace(true);
                slide.cancel();
                applying.set(outer);
            }
        };
        let lost = lose.clone();
        slide
            .widget
            .connect_state_flags_changed(move |widget, _| lost(!widget.is_sensitive()));
        let lost = lose.clone();
        slide.widget.connect_unmap(move |_| lost(true));
        let events = gtk4::EventControllerLegacy::new();
        // Without a listener of its own, the element around the slider hears its press.
        events.set_name(slide.hears.any().then_some(native::yields::PRESSES));
        events.set_propagation_phase(gtk4::PropagationPhase::Capture);
        let weak = Rc::downgrade(&slide);
        events.connect_event(move |_, event| {
            use gdk::EventType::*;
            let Some(slide) = weak.upgrade() else {
                return glib::Propagation::Proceed;
            };
            match event.event_type() {
                ButtonPress | TouchBegin => slide.press(event),
                MotionNotify | TouchUpdate => slide.follow(event, true),
                ButtonRelease | TouchEnd if slide.held_by(event) => {
                    slide.follow(event, false);
                    slide.release();
                }
                TouchCancel if slide.held_by(event) => lose(true),
                GrabBroken => lose(true),
                _ => {}
            }
            glib::Propagation::Proceed
        });
        slide.widget.add_controller(events);
        slide
    }

    /// Mark the suggestions while each has room beside the next one.
    fn mark(&self, form: &Form, width: f64) {
        let marks = form.state.spaced(&form.marks, width - MARK_INSET);
        if *self.marks.borrow() != marks {
            self.widget.clear_marks();
            for &at in marks {
                self.widget.add_mark(at, gtk4::PositionType::Bottom, None);
            }
            // Put the spare padding above the thumb. The marks already leave room below it.
            let padding = if marks.is_empty() {
                ""
            } else {
                "padding-top: 4px; padding-bottom: 0;"
            };
            self.padding
                .borrow_mut()
                .apply(&self.widget, padding.into());
            self.marks.replace(marks.to_vec());
        }
    }

    fn send(&self, edit: ControlEdit) {
        let _ = self.tx.send(Action::Control(self.target, edit));
    }

    fn moved(&self, value: f64) {
        let mut drag = self.drag.borrow_mut();
        if let Some(drag) = drag.as_mut() {
            drag.offered = value;
        }
        let commit = drag.is_none();
        self.send(ControlEdit::Adjust { value, commit });
    }

    fn press(&self, event: &gdk::Event) {
        let mut drag = self.drag.borrow_mut();
        if let (None, Some(holder)) = (drag.as_ref(), holder(event)) {
            let from = self.widget.value();
            let told = matches!(holder, Holder::Button(1) | Holder::Touch(_));
            let contact = told.then(|| contact(self.widget.upcast_ref(), event));
            let contact = contact.flatten();
            *drag = Some(Drag {
                holder,
                from,
                offered: from,
                contact,
            });
            self.tell(contact, ContactEdge::Down);
        }
    }

    fn follow(&self, event: &gdk::Event, tells: bool) {
        let mut drag = self.drag.borrow_mut();
        let Some(drag) = drag.as_mut() else { return };
        // A motion names no button. Another finger on the slider moves no thumb.
        let follows = drag.holder.moves(event);
        if let Some(at) = drag.contact.as_mut().filter(|_| follows) {
            let before = at.at.client;
            *at = contact(self.widget.upcast_ref(), event).unwrap_or(*at);
            if tells && at.at.client != before {
                self.tell(Some(*at), ContactEdge::Move);
            }
        }
    }

    fn tell(&self, contact: Option<Contact>, edge: ContactEdge) {
        if let Some(contact) = contact.filter(|_| self.hears.any()) {
            // As in a browser, the slider holds the pointer. The engine reads what a press is on.
            let aim = contact.aim.filter(|_| edge == ContactEdge::Down);
            let contact = Contact {
                edge,
                aim,
                ..contact
            };
            (self.trail).tell(self.hears, self.target, &self.tx, contact);
        }
    }

    fn held_by(&self, event: &gdk::Event) -> bool {
        let drag = self.drag.borrow();
        drag.as_ref()
            .is_some_and(|drag| Some(&drag.holder) == holder(event).as_ref())
    }

    fn release(&self) {
        let Some(drag) = self.drag.take() else { return };
        // As in a browser, the pointer event comes before `change`.
        self.tell(drag.contact, ContactEdge::Up);
        // A repaint can show another value between the last move and the release.
        if drag.offered != drag.from {
            self.send(ControlEdit::Commit(drag.offered));
        }
    }

    /// End a drag that the system or the app took. The thumb returns to the app's value.
    fn cancel(&self) {
        if let Some(drag) = self.drag.take() {
            self.tell(drag.contact, ContactEdge::Cancel);
            if let Some(FormState::Range { value, .. }) = self.shown.get() {
                self.widget.set_value(value);
            }
        }
    }
}

impl Holder {
    /// Whether an event is a move of this button or finger.
    pub fn moves(&self, event: &gdk::Event) -> bool {
        match holder(event) {
            Some(holder) => holder == *self,
            None => matches!(self, Holder::Button(_)),
        }
    }
}

pub(super) fn holder(event: &gdk::Event) -> Option<Holder> {
    match event.downcast_ref::<gdk::ButtonEvent>() {
        Some(button) => Some(Holder::Button(button.button())),
        None => event
            .is::<gdk::TouchEvent>()
            .then(|| Holder::Touch(event.event_sequence())),
    }
}

/// The pointer of an event, pressed.
pub(super) fn contact(widget: &Widget, event: &gdk::Event) -> Option<Contact> {
    let at = native::aim::place(widget, event, 1)?;
    let pen = event
        .device()
        .is_some_and(|device| device.source() == gdk::InputSource::Pen);
    let pointer = match holder(event) {
        Some(Holder::Touch(_)) => PointerType::Touch,
        _ if pen => PointerType::Pen,
        _ => PointerType::Mouse,
    };
    // A device without a sensor reports half (https://www.w3.org/TR/pointerevents3/#dom-pointerevent-pressure).
    // GTK can give zero for a mouse.
    let pressure = event
        .axis(gdk::AxisUse::Pressure)
        .filter(|_| pointer != PointerType::Mouse);
    Some(Contact {
        edge: ContactEdge::Down,
        at,
        pointer,
        pressure: pressure.map_or(0.5, |p| p.clamp(0., 1.) as f32),
        moved: [0.; 2],
        aim: at.border,
    })
}

pub(super) fn apply(w: &Widget, form: &Form, width: i32, kept: Option<&Kept>) {
    match form.state {
        FormState::Toggle { checked, mixed } => {
            if let Some(check) = w.downcast_ref::<gtk4::CheckButton>() {
                check.set_inconsistent(mixed);
                check.set_active(checked);
            } else if let Some(switch) = w.downcast_ref::<gtk4::Switch>() {
                // Each of these ends the slide of a switch that was pressed, which toggles it only
                // at its end.
                if switch.is_active() != checked {
                    switch.set_active(checked);
                }
                if switch.state() != checked {
                    switch.set_state(checked);
                }
            }
        }
        FormState::Range {
            value,
            min,
            max,
            step,
        } => {
            let Some(Kept::Range(slide)) = kept else {
                unreachable!("a range keeps its slider")
            };
            slide.shown.set(Some(form.state));
            let step = step.unwrap_or_else(|| ((max - min) / 100.).max(f64::EPSILON));
            slide
                .widget
                .adjustment()
                .configure(value, min, max, step, step * 10., 0.);
            slide.mark(form, width.into());
        }
    }
}

#[cfg(test)]
#[path = "forms_tests.rs"]
pub(super) mod tests;
