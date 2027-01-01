//! A box or a text with a `press` and a role such as `option` or `switch`. It stays a box, so the controls inside
//! it keep their own presses, which a `GtkButton` would take, and a text keeps its lines. GTK gives AT-SPI the
//! actions of a widget's class, so only these have such a class.
use super::*;

/// The name that GTK gives the click of a button. Screen readers look for it.
const CLICK: &str = "click";

/// Whether a box can stay the widget of a control that has a press or has none.
pub(super) fn fits(w: &Widget, c: &Control) -> bool {
    !(w.is::<Group>() || w.is::<inline::Paragraph>()) || pressed(w) == c.presses_itself()
}

/// Whether the keys reach it. One without a role is there only for the pointer.
pub(super) fn stops(c: &Control) -> bool {
    c.presses_itself() && role(c).is_some()
}

/// Whether a box can have the focus.
pub(in crate::desktop) fn takes_focus(c: &Control) -> bool {
    c.kind == Kind::Box && c.meta.tab_index == Some(0) || stops(c)
}

#[derive(Default)]
struct Press(std::cell::OnceCell<Box<dyn Fn()>>);

impl Press {
    fn run(&self, widget: &Widget) {
        if let Some(press) = self
            .0
            .get()
            .filter(|_| widget.is_sensitive() && !concealed(widget))
        {
            press();
        }
    }
}

macro_rules! presses {
    ($(($box:ident, $data:ident, $name:literal, $parent:ty $(, $around:ty)*)),*) => {
        $(
            glib::wrapper! {
                struct $box(ObjectSubclass<$data>)
                    @extends $parent, $($around,)* Fixed, Widget,
                    @implements gtk4::Accessible, gtk4::Buildable, gtk4::ConstraintTarget;
            }

            #[derive(Default)]
            struct $data(Press);

            #[glib::object_subclass]
            impl ObjectSubclass for $data {
                const NAME: &'static str = $name;
                type Type = $box;
                type ParentType = $parent;

                fn class_init(class: &mut Self::Class) {
                    class.install_action(CLICK, None, |w, _, _| w.imp().0.run(w.upcast_ref()));
                }
            }

            impl AsRef<Press> for $data {
                fn as_ref(&self) -> &Press {
                    &self.0
                }
            }
            impl ObjectImpl for $data {}
            impl WidgetImpl for $data {}
            impl FixedImpl for $data {}
        )*

        /// Whether a widget is a box or a text that takes a press.
        pub(in crate::desktop) fn pressed(w: &Widget) -> bool {
            w.is::<PressedText>() $(|| w.is::<$box>())*
        }
    };
}

presses!(
    (Pressed, PressedData, "ExactDesktopPressed", Group),
    (
        FadingPressed,
        FadingPressedData,
        "ExactDesktopFadingPressed",
        fading::Fading,
        Group
    ),
    (
        RowPressed,
        RowPressedData,
        "ExactDesktopRowPressed",
        lined::Row,
        Group
    ),
    (
        FadingRowPressed,
        FadingRowPressedData,
        "ExactDesktopFadingRowPressed",
        lined::FadingRow,
        lined::Row,
        Group
    )
);

glib::wrapper! {
    struct PressedText(ObjectSubclass<PressedTextData>)
        @extends inline::Paragraph, Widget,
        @implements gtk4::Accessible, gtk4::Buildable, gtk4::ConstraintTarget;
}

#[derive(Default)]
struct PressedTextData {
    press: Press,
    mark: active::Mark,
}

#[glib::object_subclass]
impl ObjectSubclass for PressedTextData {
    const NAME: &'static str = "ExactDesktopPressedText";
    type Type = PressedText;
    type ParentType = inline::Paragraph;
    type Interfaces = (gtk4::Accessible,);

    fn class_init(class: &mut Self::Class) {
        class.install_action(CLICK, None, |w, _, _| w.imp().press.run(w.upcast_ref()));
    }
}

active::marked!(PressedTextData);
impl AsRef<Press> for PressedTextData {
    fn as_ref(&self) -> &Press {
        &self.press
    }
}
impl ObjectImpl for PressedTextData {}
impl WidgetImpl for PressedTextData {}

/// Where a text with a press notes that it is the active element.
pub(super) fn mark(w: &Widget) -> Option<&active::Mark> {
    w.downcast_ref::<PressedText>().map(|w| &w.imp().mark)
}

macro_rules! mount {
    ($box:ty, $c:expr, $tx:expr) => {{
        let made: $box = glib::Object::new();
        let (target, input) = ($c.target, $tx.clone());
        let send = move || {
            let _ = input.send(Action::Press(target));
        };
        let press: &Press = made.imp().as_ref();
        let _ = press.0.set(Box::new(send));
        made.upcast()
    }};
}

/// A text that takes a press. A screen reader reads the text by the name of its widget, so its label is no
/// item of its own.
pub(super) fn text(
    c: &Control,
    label: Label,
    tx: &Sender<Action>,
    motion: Sender<Action>,
) -> Widget {
    label.set_accessible_role(Ar::Presentation);
    let paragraph: inline::Paragraph = mount!(PressedText, c, tx);
    let widget = paragraph.reading(label, motion).upcast();
    listen(&widget, c, tx);
    widget
}

pub(super) fn new(c: &Control, tx: &Sender<Action>) -> Widget {
    let widget: Widget = match (c.row.is_some(), c.fades) {
        (false, false) => mount!(Pressed, c, tx),
        (false, true) => mount!(FadingPressed, c, tx),
        (true, false) => mount!(RowPressed, c, tx),
        (true, true) => mount!(FadingRowPressed, c, tx),
    };
    listen(&widget, c, tx);
    widget
}

fn listen(widget: &Widget, c: &Control, tx: &Sender<Action>) {
    let gesture = gtk4::GestureClick::new();
    let clicks = Rc::<aim::Clicks>::default();
    let target = c.target;
    clicks.follow(&gesture);
    let (input, mouse) = (tx.clone(), aim::hears_mouse(c));
    gesture.connect_released(move |gesture, _, x, y| {
        let widget = gesture.widget().filter(|w| w.contains(x, y));
        let Some(widget) = widget.filter(|w| !concealed(w)) else {
            return;
        };
        // A box with a press around this one does not take the same click.
        gesture.set_state(gtk4::EventSequenceState::Claimed);
        let release = mouse.then(|| clicks.release(gesture, &widget)).flatten();
        let action = release.map_or(Action::Press(target), |r| Action::Click(target, r));
        let _ = input.send(action);
    });
    widget.add_controller(gesture);
    #[cfg(feature = "commands")]
    if c.apart {
        middle(widget, target, tx);
    }
    if stops(c) {
        press_by_key(widget, c.role != Role::Link);
    }
}

/// Hear a middle click on a link, which asks for its page in a new window.
#[cfg(feature = "commands")]
pub(super) fn middle(link: &Widget, target: Target, tx: &Sender<Action>) {
    let gesture = gtk4::GestureClick::new();
    gesture.set_button(gdk::BUTTON_MIDDLE);
    let input = tx.clone();
    gesture.connect_released(move |gesture, _, x, y| {
        let inside = gesture.widget().filter(|w| w.contains(x, y));
        if inside.is_some_and(|w| !concealed(&w)) {
            gesture.set_state(gtk4::EventSequenceState::Claimed);
            let _ = input.send(Action::Apart(target));
        }
    });
    link.add_controller(gesture);
}

/// Whether a key belongs to a shortcut of the app or the desktop.
fn modified(mods: gdk::ModifierType) -> bool {
    mods.intersects(gtk4::accelerator_get_default_mod_mask())
}

/// Enter, and Space where it presses, while the box itself has the focus. A held key presses once.
fn press_by_key(widget: &Widget, space: bool) {
    let keys = gtk4::EventControllerKey::new();
    let down = Rc::new(Cell::new(None));
    let (held, left) = (down.clone(), down.clone());
    keys.connect_key_pressed(move |keys, key, code, mods| {
        let enter = matches!(
            key,
            gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter
        );
        let presses = enter || space && matches!(key, gdk::Key::space | gdk::Key::KP_Space);
        let widget = keys.widget().filter(|w| presses && w.is_focus());
        let Some(widget) = widget.filter(|_| !modified(mods)) else {
            return glib::Propagation::Proceed;
        };
        if held.replace(Some(code)) != Some(code) {
            press(&widget);
        }
        glib::Propagation::Stop
    });
    keys.connect_key_released(move |_, _, code, _| {
        if down.get() == Some(code) {
            down.set(None);
        }
    });
    widget.add_controller(keys);
    // A press can move the focus, and then the box does not hear the key go up.
    let focus = gtk4::EventControllerFocus::new();
    focus.connect_leave(move |_| left.set(None));
    widget.add_controller(focus);
}

/// Keep Space from pressing a link, as in a browser. GTK presses every button with it. A control inside the
/// link still hears it.
pub(super) fn ignore_space(link: &Widget) {
    let keys = gtk4::EventControllerKey::new();
    keys.set_propagation_phase(gtk4::PropagationPhase::Capture);
    keys.connect_key_pressed(|keys, key, _, mods| {
        let space = matches!(key, gdk::Key::space | gdk::Key::KP_Space) && !modified(mods);
        (space && keys.widget().is_some_and(|link| link.is_focus())).into()
    });
    link.add_controller(keys);
}

/// Press a button or such a box or text, as a click does.
pub(in crate::desktop) fn press(widget: &Widget) {
    match button(widget) {
        Some(button) => button.emit_clicked(),
        None => {
            let _ = widget.activate_action(CLICK, None);
        }
    }
}
