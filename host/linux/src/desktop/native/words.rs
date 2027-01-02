//! A word with a `press` of its own inside a text. It is a widget over the boxes of the word in the
//! lines of the label, so the keys and a screen reader find it too.
use super::*;
use crate::Rect;
use exact_scene::{flag, Authored};
use pressed::{Keys, Press, CLICK};

/// What a text says of a word in it.
#[derive(Clone, PartialEq)]
pub(in crate::desktop) struct Word {
    role: Role,
    name: String,
    state: u32,
    enabled: bool,
    /// `aria-disabled`, here or on an element around it.
    off: bool,
    hidden: bool,
    /// `aria-pressed` is there, also when it is false.
    toggle: bool,
    /// Its action takes a `MouseEvent`.
    mouse: bool,
    /// The pointer passes through it.
    passes: bool,
    /// A click leaves the focus where it is.
    keeps_focus: bool,
}

impl Word {
    /// `text` is the text that the word is in.
    pub fn read(
        scene: &exact_scene::Snapshot,
        item: &exact_scene::Item,
        text: u32,
        companion: &exact_core_engine::TerminalCompanion,
    ) -> Option<Self> {
        let id = item.node.node;
        let meta = companion.node(id).filter(|m| m.has_press)?;
        let authored = scene.row::<Authored>(id);
        let state = authored.map_or(0, |(row, _)| row.state);
        let name = scene.name(id).filter(|name| !name.is_empty());
        let hides = |id: u32| {
            let authored = scene.row::<Authored>(id);
            authored.is_some_and(|(row, _)| row.state & state::HIDDEN != 0)
        };
        let around = std::iter::successors(Some(id), |&id| scene.parent(id));
        let off = item.node.flags & flag::DISABLED != 0 || companion.authored_inert(scene, id);
        Some(Self {
            role: scene.role(id).unwrap_or(Role::None),
            name: name.unwrap_or_else(|| crate::paint::label(scene, id)),
            state,
            enabled: !off,
            off: crate::focus_group::turned_off(scene, id),
            hidden: around.take_while(|&id| id != text).any(hides),
            toggle: meta.toggle,
            mouse: meta.mouse_press,
            passes: meta.pointer_ignored,
            keeps_focus: companion.retains_focus(scene, id),
        })
    }

    /// Screen readers skip the text it is in.
    pub fn hide(&mut self) {
        self.hidden = true;
    }

    /// Whether the keys reach it. `aria-hidden` leaves it to the pointer.
    fn stops(&self) -> bool {
        roles::pressed_role(self.role).is_some() && !self.hidden
    }

    /// Whether it can take the focus.
    pub fn takes_focus(&self) -> bool {
        self.enabled && self.stops()
    }

    /// Whether `widget` can stay the widget of this word.
    pub fn fits(&self, widget: &Widget, target: Target) -> bool {
        let shown = widget.downcast_ref::<Shown>().map(|w| w.imp().kind.get());
        super::target(widget) == Some(target) && shown == Some(Some((self.role, self.mouse)))
    }

    pub fn mount(&self, target: Target, input: &Sender<Action>) -> Widget {
        let shown: Shown = glib::Object::new();
        let data = shown.imp();
        data.kind.set(Some((self.role, self.mouse)));
        data.press.sends(target, input);
        let widget: Widget = shown.upcast();
        let role = roles::pressed_role(self.role);
        if let Some(role) = role {
            widget.set_accessible_role(role);
        }
        let keys = role.map(|_| Keys::of(self.role));
        pressed::listen(&widget, target, self.mouse, keys, input);
        if role.is_some() {
            pressed::take_focus_on_click(&widget);
        }
        let shown = widget.downgrade();
        keep_unread(&widget, move || {
            let shown = shown.upgrade().and_downcast::<Shown>();
            shown.is_some_and(|shown| shown.imp().unread.get())
        });
        name_node(&widget, target);
        widget
    }

    pub fn apply(&self, widget: &Widget) {
        let Some(shown) = widget.downcast_ref::<Shown>() else {
            return;
        };
        let data = shown.imp();
        widget.set_sensitive(self.enabled);
        widget.set_focusable(self.stops());
        widget.set_can_target(!self.passes);
        widget.set_focus_on_click(!self.keeps_focus);
        let spoken = widget.upcast_ref();
        content::set_name(spoken, &self.name);
        data.unread.set(self.hidden);
        content::set_flags(spoken, self.hidden, self.state & state::BUSY != 0);
        let opens = self.state & (state::EXPANDED | state::COLLAPSED) != 0;
        if opens {
            let open = self.state & state::EXPANDED != 0;
            widget.update_state(&[State::Expanded(Some(open))]);
        } else if data.opens.get() {
            widget.reset_state(gtk4::AccessibleState::Expanded);
        }
        data.opens.set(opens);
        // GTK writes this state itself when the widget turns on or off.
        if self.off || data.off.get() {
            widget.update_state(&[State::Disabled(self.off || !self.enabled)]);
        }
        data.off.set(self.off);
        let mut said = data.pressed.get();
        roles::say_on(widget, self.role, self.state, self.toggle, &mut said);
        data.pressed.set(said);
    }
}

glib::wrapper! {
    struct Shown(ObjectSubclass<ShownData>)
        @extends Widget,
        @implements gtk4::Accessible, gtk4::Buildable, gtk4::ConstraintTarget;
}

#[derive(Default)]
struct ShownData {
    press: Press,
    kind: Cell<Option<(Role, bool)>>,
    opens: Cell<bool>,
    /// `aria-disabled` turned it off.
    off: Cell<bool>,
    /// A screen reader skips it.
    unread: Cell<bool>,
    pressed: Cell<bool>,
    /// The boxes of the word, from the corner of the widget.
    places: RefCell<Vec<Rect>>,
}

#[glib::object_subclass]
impl ObjectSubclass for ShownData {
    const NAME: &'static str = "ExactDesktopWord";
    type Type = Shown;
    type ParentType = Widget;

    fn class_init(class: &mut Self::Class) {
        class.install_action(CLICK, None, |w, _, _| w.imp().press.run(w.upcast_ref()));
    }
}

impl ObjectImpl for ShownData {}
impl WidgetImpl for ShownData {
    fn contains(&self, x: f64, y: f64) -> bool {
        let (x, y) = (x.floor() as i32, y.floor() as i32);
        self.places.borrow().iter().any(|r| r.contains(x, y))
    }

    fn state_flags_changed(&self, old: &Flags) {
        self.parent_state_flags_changed(old);
        self.obj().queue_draw();
    }

    /// The ring of the focus goes around each part of a word that a line break cuts.
    fn snapshot(&self, snapshot: &gtk4::Snapshot) {
        let widget = self.obj();
        if !widget.has_visible_focus() {
            return;
        }
        #[allow(deprecated)]
        let accent = widget
            .style_context()
            .lookup_color("theme_selected_bg_color");
        let ring = accent.unwrap_or_else(|| widget.color()).with_alpha(0.5);
        for r in self.places.borrow().iter() {
            let area = graphene::Rect::new(r.x as f32, r.y as f32, r.w as f32, r.h as f32);
            snapshot.append_border(&gsk::RoundedRect::from_rect(area, 0.), &[2.; 4], &[ring; 4]);
        }
    }
}

/// The boxes of a word with a press, from the corner of its widget.
pub(in crate::desktop) fn word(widget: &Widget) -> Option<Vec<Rect>> {
    let shown = widget.downcast_ref::<Shown>()?;
    Some(shown.imp().places.borrow().clone())
}

/// Put a word over these boxes of its text.
pub(in crate::desktop) fn place_word(widget: &Widget, mut places: Vec<Rect>) {
    let Some(shown) = widget.downcast_ref::<Shown>() else {
        return;
    };
    let whole = places.iter().copied().reduce(Rect::span);
    widget.set_child_visible(whole.is_some());
    if let Some(whole) = whole {
        for place in &mut places {
            (place.x, place.y) = (place.x - whole.x, place.y - whole.y);
        }
        let at = graphene::Point::new(whole.x as f32, whole.y as f32);
        // GTK asks for the size of a widget before it gives it one.
        widget.measure(gtk4::Orientation::Horizontal, -1);
        widget.allocate(
            whole.w,
            whole.h,
            -1,
            Some(gsk::Transform::new().translate(&at)),
        );
    }
    shown.imp().places.replace(places);
    widget.queue_draw();
}
