//! A box with a `press` and a role such as `option` or `switch`. It stays a box, so the controls inside it keep
//! their own presses, which a `GtkButton` would take. GTK gives AT-SPI the actions of a widget's class, so only
//! these boxes have such a class.
use super::*;

/// The name that GTK gives the click of a button. Screen readers look for it.
const CLICK: &str = "click";

/// Whether a box can stay the widget of a control that has a press or has none.
pub(super) fn fits(w: &Widget, c: &Control) -> bool {
    !w.is::<Group>() || pressed(w) == c.pressed_box()
}

/// Whether the keys reach it. A box without a role is there only for the pointer.
pub(super) fn stops(c: &Control) -> bool {
    c.pressed_box() && role(c).is_some()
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

            impl ObjectImpl for $data {}
            impl WidgetImpl for $data {}
            impl FixedImpl for $data {}
        )*

        /// Whether a widget is a box that takes a press.
        pub(in crate::desktop) fn pressed(w: &Widget) -> bool {
            $(w.is::<$box>())||*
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

pub(super) fn new(c: &Control, tx: &Sender<Action>) -> Widget {
    let gesture = gtk4::GestureClick::new();
    let clicks = Rc::<aim::Clicks>::default();
    let target = c.target;
    let input = tx.clone();
    let send = move || {
        let _ = input.send(Action::Press(target));
    };
    macro_rules! mount {
        ($box:ty) => {{
            let made: $box = glib::Object::new();
            let _ = made.imp().0 .0.set(Box::new(send));
            made.upcast()
        }};
    }
    let widget: Widget = match (c.row.is_some(), c.fades) {
        (false, false) => mount!(Pressed),
        (false, true) => mount!(FadingPressed),
        (true, false) => mount!(RowPressed),
        (true, true) => mount!(FadingRowPressed),
    };
    let presses = clicks.clone();
    gesture.connect_pressed(move |gesture, n, _, _| presses.pressed(gesture, n));
    let (input, mouse) = (tx.clone(), c.meta.mouse_press);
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
    if stops(c) {
        press_by_key(&widget, c.role != Role::Link);
    }
    widget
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
        let modified = mods.intersects(gtk4::accelerator_get_default_mod_mask());
        let Some(widget) = widget.filter(|_| !modified) else {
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

/// Press a button or such a box, as a click does.
pub(in crate::desktop) fn press(widget: &Widget) {
    match button(widget) {
        Some(button) => button.emit_clicked(),
        None => {
            let _ = widget.activate_action(CLICK, None);
        }
    }
}
