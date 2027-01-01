//! Project the scene into GTK widgets. Each activation belongs to one shown target.
pub(super) mod aim;
pub(super) mod hover;
use super::*;
use exact_scene::{state, Role};
use gtk4::{
    accessible::State, AccessibleRole as Ar, AccessibleTristate as Tri, InputHints, InputPurpose,
    ProgressBar, ScrolledWindow, Spinner, StateFlags as Flags, TextView,
};
use std::cell::LazyCell;
use std::fmt::Write;

mod css;
#[cfg(feature = "glass-trial")]
mod glass;
use css::{push_fill, push_insets};
pub(super) use css::{push_radii, Background};

/// GTK keeps a direction for each widget, so the parts of a control do not follow it by themselves.
fn turn(widget: &Widget, direction: gtk4::TextDirection) {
    widget.set_direction(direction);
    let mut next = widget.first_child();
    while let Some(child) = next {
        turn(&child, direction);
        next = child.next_sibling();
    }
}

pub(super) struct DialogSlot {
    root: gtk4::Overlay,
    widgets: std::cell::OnceCell<DialogWidgets>,
    /// The dialog of the last frame.
    pub shown: Cell<Option<Target>>,
}

pub(super) struct DialogWidgets {
    pub card: gtk4::Frame,
    pub content: gtk4::Overlay,
    /// The dialog's `::backdrop`, whose events belong to the dialog. GTK draws the page's text and
    /// controls as widgets, over the painted frame, so its colour needs a widget above them.
    pub backdrop: gtk4::Box,
    popup: Fixed,
    heard: Cell<Option<Heard>>,
}

/// The dialog whose events the widgets report.
struct Heard {
    target: Target,
    ignored: bool,
    widgets: Vec<(Widget, Option<glib::SignalHandlerId>)>,
}

impl DialogWidgets {
    /// Report what the dialog itself hears. All dialogs share these widgets.
    pub(super) fn listen(&self, modal: &worker::Modal, mounts: &Mounts, tx: &Sender<Action>) {
        let (target, meta) = (modal.target, &modal.meta);
        let ignored = meta.pointer_ignored;
        let popup = self.popup.downcast_ref::<Group>().unwrap().imp();
        popup.ignored.set(ignored);
        popup.single.set(false);
        let last = self.heard.take();
        let same = |last: &Heard| last.target == target && last.ignored == ignored;
        if last.as_ref().is_some_and(same) {
            return self.heard.set(last);
        }
        for (widget, unmap) in last.into_iter().flat_map(|last| last.widgets) {
            let old = widget.observe_controllers();
            let old: Vec<_> = old.iter::<glib::Object>().flatten().collect();
            for controller in old {
                let controller = controller.downcast::<gtk4::EventController>().unwrap();
                // This ends a press.
                controller.reset();
                widget.remove_controller(&controller);
            }
            unmap.map(|unmap| widget.disconnect(unmap));
        }
        let hovered = Rc::<crossing::Crossing>::default();
        #[cfg(feature = "commands")]
        let trail = Rc::<contacts::Trail>::default();
        // A press on them is in this dialog, also if the dialog itself does not hear it.
        #[cfg(feature = "commands")]
        for widget in [self.card.upcast_ref(), self.backdrop.upcast_ref()] {
            contacts::show(widget, target, self.content.upcast_ref());
        }
        // With `pointer-events="none"`, the pointer is only over what the dialog holds.
        let widgets: Vec<Widget> = match ignored {
            true => vec![self.popup.clone().upcast()],
            false => vec![self.card.clone().upcast(), self.backdrop.clone().upcast()],
        };
        let queue = || &mounts.pointer.get_or_init(Box::default).queue;
        let attach = |widget: &Widget| {
            if meta.has_hover {
                let content = self.content.downgrade();
                let shown = move |_: &Widget, _| Some(content.upgrade()?.upcast());
                let over = (target, layers::crosses(meta));
                watch_hover(
                    widget,
                    vec![(over, hovered.clone())],
                    queue().clone(),
                    shown,
                    tx.clone(),
                );
            }
            #[cfg(feature = "context-menus")]
            if layers::asks_context(meta) {
                layers::watch_context(widget, target, Some(self.content.upcast_ref()), false, tx);
            }
            #[cfg(feature = "commands")]
            if meta.pointer.captures {
                contacts::hear_early(widget, queue(), tx);
            }
            #[cfg(feature = "commands")]
            if meta.pointer.any() {
                let over = contacts::Over::Dialog(self.content.upcast_ref());
                return contacts::attach(
                    widget,
                    target,
                    meta.pointer,
                    over,
                    trail.clone(),
                    queue(),
                    tx.clone(),
                );
            }
            None
        };
        let attached = widgets.into_iter().map(|widget| {
            let unmap = attach(&widget);
            (widget, unmap)
        });
        self.heard.set(Some(Heard {
            target,
            ignored,
            widgets: attached.collect(),
        }));
    }
}

impl DialogSlot {
    pub(super) fn new(root: &gtk4::Overlay) -> Self {
        Self {
            root: root.clone(),
            widgets: Default::default(),
            shown: Default::default(),
        }
    }

    pub(super) fn is_open(&self) -> bool {
        self.widgets.get().is_some_and(|d| d.card.get_visible())
    }

    pub(super) fn popup(&self) -> &Fixed {
        &self.widgets.get().expect("modal frame").popup
    }

    pub(super) fn display(&self, page: &ScrolledWindow, visible: bool) -> Option<&DialogWidgets> {
        let dialog = if visible {
            self.widgets.get_or_init(|| {
                let popup: Fixed = glib::Object::new::<Group>().upcast();
                let content = dialog_content(&popup);
                let card = gtk4::Frame::builder()
                    .accessible_role(Ar::Dialog)
                    .child(&content)
                    .visible(false)
                    .halign(gtk4::Align::Center)
                    .valign(gtk4::Align::Center)
                    .build();
                card.add_css_class("background");
                let backdrop = gtk4::Box::builder()
                    .accessible_role(Ar::Presentation)
                    .visible(false)
                    .build();
                self.root.add_overlay(&backdrop);
                self.root.add_overlay(&card);
                // Menus and notices can already be above the page.
                card.insert_after(&self.root, Some(page));
                backdrop.insert_after(&self.root, Some(page));
                let over = card.downgrade();
                keep_unread(page.upcast_ref(), move || {
                    over.upgrade().is_some_and(|card| card.get_visible())
                });
                DialogWidgets {
                    card,
                    content,
                    backdrop,
                    popup,
                    heard: Cell::default(),
                }
            })
        } else {
            self.widgets.get()?
        };
        // A hidden parent must not prevent dismissal.
        if dialog.card.get_visible() != visible {
            dialog.card.set_visible(visible);
            dialog.backdrop.set_visible(visible);
            page.set_sensitive(!visible);
            page.update_state(&[State::Hidden(visible)]);
        }
        visible.then_some(dialog)
    }
}

// GtkFixed measures wrapped labels at their minimum width. The worker
// already sized the dialog using the line breaks at the displayed width.
pub(super) fn dialog_content(popup: &Fixed) -> gtk4::Overlay {
    let content = gtk4::Overlay::new();
    content.add_overlay(popup);
    content.set_margin_top(12);
    content.set_margin_bottom(12);
    content.set_margin_start(12);
    content.set_margin_end(12);
    content
}

pub(super) fn wheel_step(
    shift: i32,
    mut events: impl Iterator<Item = (gdk::ScrollUnit, bool)>,
) -> bool {
    // A shifted document still needs its rows from the worker.
    shift == 0 && events.any(|(unit, stop)| unit == gdk::ScrollUnit::Wheel && !stop)
}

#[cfg(test)]
#[path = "../../tests/desktop/native.rs"]
mod tests;

pub(super) struct Native {
    #[cfg(feature = "providers")]
    pub child: Option<views::Mount>,
    pub widget: Widget,
    #[cfg(feature = "commands")]
    pub kept: Option<forms::Kept>,
    #[cfg(feature = "commands")]
    picker: Option<forms::picker::Field>,
    #[cfg(feature = "commands")]
    markdown: Option<markdown::Editor>,
    #[cfg(feature = "reader")]
    reader: Option<reader::Mount>,
    #[cfg(feature = "showcase")]
    pub(super) region: Option<Box<regions::Mount>>,
    pub parent: Option<Target>,
    content: Option<Fixed>,
    pub scroll: Option<scroll::Scroll>,
    background: Background,
    owners: hover::Owners,
    drawing: raster::Drawing,
    pub rest: Option<Rc<gesture::Rest>>,
    pub menu: Option<Box<layers::Command>>,
    #[cfg(all(feature = "commands", feature = "origin"))]
    pub link: Option<std::sync::Arc<origin::links::Link>>,
    handle: Option<Box<height::Mount>>,
    dataset: Option<String>,
    pub kind: Kind,
    pub role: Role,
    /// The role that the author wrote.
    pub written: Role,
    /// Whether it has an address, so Space does not press it.
    addressed: bool,
    mouse_press: bool,
    asks_context: bool,
    pressed_state: bool,
    /// None until the control first says whether it is expanded.
    expanded_state: Option<bool>,
    described: bool,
    /// What the player shows of its `visibility` hides it.
    pub unseen: bool,
    /// Whether the app hides it from a screen reader, from the first time that it does.
    unread: Option<Rc<Cell<bool>>>,
    widget_facts: Option<Box<exact_core_engine::WidgetFacts>>,
    applying: LazyCell<Rc<Cell<bool>>>,
    edit: Option<Rc<FieldEdit>>,
    hint: Option<Rc<hints::Line>>,
}

/// A picture of what a widget shows now.
pub(super) fn image(widget: &Widget) -> gdk::Paintable {
    #[cfg(feature = "uniform")]
    if let Some(image) = uniform::image(widget) {
        return image;
    }
    gtk4::WidgetPaintable::new(Some(widget)).current_image()
}

/// The widget that a screen reader reads: one that takes a press, the label of another paragraph, whose own text has its spacers,
/// and the editor of a text area, which is in a scroller.
pub(super) fn spoken(widget: &Widget) -> Widget {
    if pressed(widget) {
        return widget.clone();
    }
    let text = || Some(inline::label(widget)?.clone().upcast());
    let field = editor(widget).map(|field| field.upcast());
    field.or_else(text).unwrap_or_else(|| widget.clone())
}

/// The part of a widget that holds the focus: the text in a field, the button of a `select`, the
/// label of a paragraph, or the first link in a text that the uniform renderer draws.
pub(super) fn keeper(widget: &Widget) -> Widget {
    let line = || Some(widget.downcast_ref::<Entry>()?.delegate()?.upcast());
    let holds = widget.is::<gtk4::DropDown>();
    #[cfg(feature = "uniform")]
    let holds = holds || widget.is::<uniform::Words>();
    let inner = || widget.first_child().filter(|_| holds);
    let held = || button(widget).map(|button| button.clone().upcast());
    line()
        .or_else(inner)
        .or_else(held)
        .unwrap_or_else(|| spoken(widget))
}

/// The part that holds the focus, if it can take it now.
pub(super) fn stop(widget: &Widget) -> Option<Widget> {
    let part = keeper(widget);
    (part.is_focusable() && part.is_sensitive() && !concealed(&part)).then_some(part)
}

/// GTK takes the hidden state away from a widget right after its `map` signal. Set it again before
/// the frame is drawn.
pub(super) fn keep_unread(widget: &Widget, unread: impl Fn() -> bool + 'static) {
    let unread = Rc::new(unread);
    widget.connect_map(move |widget| {
        let (widget, unread) = (widget.downgrade(), unread.clone());
        glib::idle_add_local_full(glib::Priority::HIGH, move || {
            if let Some(widget) = widget.upgrade().filter(|_| unread()) {
                spoken(&widget).update_state(&[State::Hidden(true)]);
            }
            glib::ControlFlow::Break
        });
    });
}

fn label(halign: gtk4::Align) -> Label {
    Label::builder()
        .halign(halign)
        .ellipsize(pango::EllipsizeMode::End)
        .build()
}

/// Show the caption of a button in `held`, or in a new widget that `hold` takes.
fn caption(held: Option<Widget>, c: &Control, hold: impl FnOnce(&Widget)) {
    let moves = inline::moves_lines(c);
    let fits = |w: &Widget| inline::label(w).is_some() && w.is::<inline::Paragraph>() == moves;
    let held = held.filter(fits).unwrap_or_else(|| {
        // The label fills its paragraph, which draws the underline from its own corner.
        let new: Widget = match moves {
            true => inline::Paragraph::caption(label(gtk4::Align::Fill)).upcast(),
            false => label(gtk4::Align::Center).upcast(),
        };
        new.set_halign(gtk4::Align::Center);
        hold(&new);
        new
    });
    let text = inline::label(&held).unwrap();
    text.set_text(&c.title);
    text::apply(text, c);
    if let Some(paragraph) = held.downcast_ref::<inline::Paragraph>() {
        paragraph.update(c);
    }
}

fn captioned_symbol(button: &Button, c: &Control) {
    let row = button
        .child()
        .and_downcast::<gtk4::Box>()
        .filter(|row| {
            row.first_child()
                .is_some_and(|w| w.is::<gtk4::Image>() == c.symbol.is_some())
        })
        .unwrap_or_else(|| {
            let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 4);
            let icon: Widget = if c.symbol.is_some() {
                gtk4::Image::new().upcast()
            } else {
                DrawingArea::new().upcast()
            };
            icon.set_accessible_role(gtk4::AccessibleRole::Presentation);
            icon.set_halign(gtk4::Align::Center);
            icon.set_valign(gtk4::Align::Center);
            row.append(&icon);
            row.set_can_target(false);
            row.set_halign(gtk4::Align::Center);
            button.set_child(Some(&row));
            row
        });
    let tab = c.role == Role::Tab;
    row.set_orientation(if tab {
        gtk4::Orientation::Vertical
    } else {
        gtk4::Orientation::Horizontal
    });
    row.set_spacing(if tab { 0 } else { 4 });
    let icon = row.first_child().unwrap();
    if let Some(name) = c.symbol {
        icon.downcast_ref::<gtk4::Image>()
            .unwrap()
            .set_icon_name(Some(name));
    } else if let Some(graphic) = &c.graphic {
        graphic.apply(&icon, c.palette.dark);
    }
    icon.set_size_request(16, 16);
    let text = icon.next_sibling();
    caption(text.clone(), c, |new| {
        text.inspect(|old| row.remove(old));
        row.append(new);
    });
}

// A semantic container must leave its empty space available to controls
// underneath it. Disabling targeting on the whole widget also blocks children.
glib::wrapper! {
    struct Group(ObjectSubclass<GroupData>)
        @extends Fixed, Widget,
        @implements gtk4::Accessible, gtk4::Buildable, gtk4::ConstraintTarget;
}

#[derive(Default)]
struct GroupData {
    #[cfg(feature = "glass-trial")]
    surface: Cell<glass::Surface>,
    passive: Cell<bool>,
    /// The app takes it from the pointer, and something in it can still hear.
    ignored: Cell<bool>,
    /// Its `visibility` hides it, and something in it still shows.
    hollow: Cell<bool>,
    single: Cell<bool>,
    // A previous frame may have installed a controller that stays attached.
    bound: Cell<bool>,
    mark: active::Mark,
}

#[glib::object_subclass]
impl ObjectSubclass for GroupData {
    const NAME: &'static str = "ExactDesktopGroup";
    type Type = Group;
    type ParentType = Fixed;
    type Interfaces = (gtk4::Accessible,);
}

active::marked!(GroupData);
impl ObjectImpl for GroupData {}
impl FixedImpl for GroupData {}
// SAFETY: A group has no class structure of its own, so its subclass inherits only that of `Fixed`.
unsafe impl<T: FixedImpl> IsSubclassable<T> for Group {}
impl WidgetImpl for GroupData {
    #[cfg(feature = "glass-trial")]
    fn snapshot(&self, frame: &gtk4::Snapshot) {
        if self.hollow.get() || glass::snapshot(&self.obj(), frame).is_none() {
            self.parent_snapshot(frame);
        }
    }

    #[cfg(feature = "uniform")]
    fn snapshot(&self, frame: &gtk4::Snapshot) {
        uniform::paint_others(&*self.obj(), frame);
    }

    fn contains(&self, x: f64, y: f64) -> bool {
        // A `Fixed` grows around a child that sticks out, and the box does not.
        let (wide, high) = self.obj().size_request();
        let boxed = |at: f64, size: i32| size < 0 || at < size.into();
        !self.passive.get()
            && !self.ignored.get()
            && !self.hollow.get()
            && boxed(x, wide)
            && boxed(y, high)
            && self.parent_contains(x, y)
    }
}

/// A container for the controls of a page, a dialog or a button.
pub(super) fn container() -> Fixed {
    #[cfg(feature = "uniform")]
    return glib::Object::new::<uniform::Board>().upcast();
    #[cfg(not(feature = "uniform"))]
    Fixed::new()
}

fn gesture_data(c: &Control) -> Option<&String> {
    c.meta.dataset.as_ref().filter(|_| c.meta.has_gesture)
}

// Input methods can use the surface's unmap notification to dismiss their
// popups. Keep the editor realized until those handlers have returned.
pub(super) async fn destroy(window: &Window) {
    // GTK still uses the window of a file dialog that has just opened (`files::Chooser::open`).
    window.set_sensitive(false);
    glib::timeout_future_with_priority(glib::Priority::LOW, std::time::Duration::ZERO).await;
    if let Some(surface) = window.surface() {
        let (send, unmapped) = futures_channel::oneshot::channel();
        let send = Cell::new(Some(send));
        let handler = surface.connect_mapped_notify(move |surface| {
            if !surface.is_mapped() {
                if let Some(send) = send.take() {
                    let _ = send.send(());
                }
            }
        });
        // Closing before the first map can cancel both notifications.
        let limit = if surface.is_mapped() { 250 } else { 0 };
        window.set_visible(false);
        let timeout = glib::timeout_future(std::time::Duration::from_millis(limit));
        let _ = select(unmapped, timeout).await;
        surface.disconnect(handler);
    }
    window.destroy();
}

pub(super) type Siblings = HashMap<Fixed, (Widget, Vec<Widget>)>;

// A lone bare button has no projected descendants to retire. If a later
// sibling arrives this frame, the button still heads the physical children.
pub(super) fn record(order: &mut Siblings, parent: &Fixed, child: &Widget) {
    if let Some(group) = parent.downcast_ref::<Group>() {
        let only = &group.imp().single;
        if only.take() {
            order.insert(parent.clone(), (parent.first_child().unwrap(), Vec::new()));
        } else if child.is::<Pressable>()
            && child.next_sibling().is_none()
            && parent.first_child().as_ref() == Some(child)
        {
            only.set(true);
            return;
        }
    }
    if let Some((_, rest)) = order.get_mut(parent) {
        rest.push(child.clone());
    } else {
        order.insert(parent.clone(), (child.clone(), Vec::new()));
    }
}

pub(super) fn restack<'a>(
    siblings: Siblings,
    retired: impl IntoIterator<Item = &'a Widget, IntoIter: Clone>,
    root: &gtk4::Overlay,
    editors: &Editors,
) {
    // GTK picks the next pointer target at unmap. A button can leave before
    // its row, so find the surviving container while the tree is intact.
    let retired = retired.into_iter();
    let mut pending = HashMap::new();
    for gone in retired.clone() {
        let front = front(gone);
        let flags = front.state_flags();
        if !flags.intersects(Flags::PRELIGHT | Flags::ACTIVE | Flags::FOCUSED) {
            continue;
        }
        if let Some(parent) = std::iter::successors(gone.parent(), WidgetExt::parent)
            .filter_map(|w| w.downcast::<Fixed>().ok())
            .find(|parent| siblings.contains_key(parent))
        {
            if front.is::<Button>() && front.is_focus() {
                scroll::retire_press(front, &parent);
            }
            *pending.entry(parent).or_insert(Flags::empty()) |=
                flags & (Flags::PRELIGHT | Flags::ACTIVE);
        }
    }
    for (parent, flags) in pending {
        if flags == Flags::PRELIGHT {
            let layout = parent.layout_manager().unwrap();
            layout.allocate(&parent, parent.width(), parent.height(), parent.baseline());
        }
    }
    for gone in retired {
        editors.forget(gone);
        let parent = gone.parent();
        if parent.as_ref() == Some(root.upcast_ref()) {
            root.remove_overlay(gone);
        } else if let Some(parent) = parent.and_downcast::<Fixed>() {
            parent.remove(gone);
        }
    }
    // A departing sibling can make every following child look out of order.
    for (container, (first, children)) in siblings {
        let mut previous = None;
        for child in std::iter::once(&first).chain(&children) {
            if child.prev_sibling().as_ref() != previous {
                child.insert_after(&container, previous);
            }
            previous = Some(child);
        }
    }
}

mod acting;
pub(super) mod content;
pub(super) mod crossing;
mod fading;
mod fields;
mod hints;
mod hollow;
#[cfg_attr(not(feature = "field-decorations"), path = "native/no_ink.rs")]
pub(super) mod ink;
mod lined;
mod pressable;
mod pressed;
#[cfg(feature = "commands")]
pub(super) mod ranges;
mod roles;
mod rows;
mod selection;
mod sets;
mod spin;
pub(super) mod yields;
pub(super) use acting::{button, front};
use content::replace_entry;
pub(super) use content::{draw_input, mark_paint, replace_text};
use crossing::watch_hover;
pub(super) use fields::named;
#[cfg(feature = "commands")]
pub(super) use fields::target;
#[cfg(feature = "context-menus")]
pub(super) use fields::{around, name_around, node};
pub(super) use fields::{editor, focused_node, keep_language, name_node, Editors};
use fields::{field_hints, field_state, FieldEdit};
pub(super) use hollow::{concealed, hollow, hollowed, hollows, take_name};
pub(super) use pressable::{marker, plain_caption, solid};
use pressable::{ButtonLook, Pressable};
pub(super) use pressed::{press, pressed, takes_focus};
pub(super) use roles::structure;
#[cfg(feature = "wayland-desktop")]
pub(super) use roles::structures;
use roles::{role, standalone_image};
pub(super) use rows::{plain as plain_row, Mounts};
use selection::selection_keys;
pub(super) mod history;

/// Whether the uniform renderer draws what this control shows.
pub(super) fn drawn(_c: &Control) -> bool {
    #[cfg(feature = "uniform")]
    return uniform::draws(_c);
    #[cfg(not(feature = "uniform"))]
    false
}

impl Native {
    pub(super) fn hidden(&self) -> bool {
        self.unseen || self.unread.as_ref().is_some_and(|flag| flag.get())
    }

    /// Whether other controls can be inside this one.
    pub fn holds(&self) -> bool {
        self.content.is_some() || self.scroll.is_some() || self.widget.is::<Fixed>()
    }

    /// Whether it is a list that paints its rows without a widget for each.
    pub fn paints_rows(&self) -> bool {
        self.scroll
            .as_ref()
            .is_some_and(|scroll| scroll.paints_rows())
    }

    pub fn container(&self) -> &Fixed {
        self.scroll
            .as_ref()
            .map(|scroll| &scroll.content)
            .or(self.content.as_ref())
            .unwrap_or_else(|| self.widget.downcast_ref().unwrap())
    }

    fn is_picture(&self) -> bool {
        #[cfg(feature = "uniform")]
        if self.widget.is::<uniform::Quiet>() {
            return true;
        }
        self.widget.is::<DrawingArea>()
    }

    /// Whether the app hides it from a screen reader now.
    pub fn unread(&self) -> bool {
        self.unread.as_ref().is_some_and(|unread| unread.get())
    }

    pub fn holds_text(&self) -> bool {
        self.edit.is_some()
    }

    pub fn reusable(&self, c: &Control) -> bool {
        #[cfg(all(feature = "commands", feature = "origin"))]
        if self.link != c.link {
            return false;
        }
        #[cfg(feature = "providers")]
        if let Some(child) = &self.child {
            return self.parent == c.parent
                && c.child_data().is_ok_and(|(tag, _)| child.tag == tag);
        }
        #[cfg(feature = "showcase")]
        if !self.same_region(c) {
            return false;
        }
        let canvas =
            cfg!(any(feature = "canvas-trial", feature = "surfaces")) && c.kind == Kind::Canvas;
        (self.kind != Kind::Text
            || self.widget.is::<inline::Paragraph>() == inline::needs_paragraph(c))
            && self.menu == c.menu
            && self.addressed == c.meta.href.is_some()
            && self.mouse_press == c.meta.mouse_press
            && self.asks_context == layers::asks_context(&c.meta)
            && self.handle.as_ref().map(|m| &m.binding) == c.handle.as_ref().map(|h| &h.binding)
            && self.dataset.as_ref() == gesture_data(c)
            && self.content.is_some() == (c.group && (c.kind == Kind::Pressable || canvas))
            && self.kind == c.kind
            && self.role == c.role
            && self.written == c.written
            && (!canvas && standalone_image(c)) == self.is_picture()
            // A field holds a selection and its undo steps, so it moves to its new parent.
            && (self.parent == c.parent || self.holds_text())
            && (c.fades && c.port.is_none()) == fading::fades(&self.widget)
            && acting::fits(&self.widget, c)
            && lined::fits(front(&self.widget), c.row.is_some())
            && spin::fits(&self.widget, c)
            && pressed::fits(&self.widget, c)
            && (c.multiline || c.port.is_some()) == self.widget.is::<ScrolledWindow>()
            && (c.kind != Kind::Progress
                || self.widget.is::<ProgressBar>() == (c.state & state::VALUED != 0))
    }

    #[cfg(feature = "reader")]
    pub fn ask(&mut self, ask: crate::host::asks::Ask) {
        if let Some(reader) = &mut self.reader {
            reader.ask(ask);
        }
    }

    pub(super) fn bind(
        c: &Control,
        tx: Sender<Action>,
        serial: Rc<Cell<u64>>,
        mounts: &Mounts,
        revealed: Option<Widget>,
        #[cfg(feature = "providers")] views: &views::Registry,
    ) -> Result<Self, String> {
        let applying: LazyCell<Rc<Cell<bool>>> = LazyCell::default();
        let edit = (c.kind == Kind::Field)
            .then(|| FieldEdit::new(c.target, serial.clone(), tx.clone(), mounts));
        let target = c.target;
        let motion = tx.clone();
        #[cfg(feature = "context-menus")]
        let context = tx.clone();
        #[cfg(feature = "commands")]
        let contacts = tx.clone();
        let drag = (tx.clone(), serial);
        let scroll = c
            .port
            .as_ref()
            .map(|_| scroll::Scroll::new(target, tx.clone()));
        let mut content = None;
        #[cfg(feature = "reader")]
        let reader =
            (c.kind == Kind::WebView).then(|| reader::Mount::new(tx.clone(), mounts.pages.clone()));
        #[cfg(feature = "commands")]
        let picker = c
            .picker
            .as_ref()
            .map(|_| forms::picker::Field::new(target, tx.clone()));
        #[cfg(feature = "commands")]
        let kept = forms::Kept::new(c, &tx, &applying);
        #[cfg(feature = "providers")]
        let mut child = None;
        let fresh = revealed.is_none();
        let widget: Widget = match c.kind {
            #[cfg(feature = "surfaces")]
            Kind::Canvas if let Some(drawn) = &c.drawn => {
                let view = mounts.surfaces.mount(c, drawn, &tx);
                content = Some(view.clone().upcast());
                view.upcast()
            }
            #[cfg(feature = "videos")]
            Kind::Video => video::View::new(tx.clone(), mounts.rates.clone()).upcast(),
            #[cfg(feature = "canvas-trial")]
            Kind::Canvas => {
                let layer = gtk4::Overlay::new();
                let drawing = DrawingArea::new();
                drawing.set_accessible_role(Ar::Presentation);
                drawing.set_can_target(false);
                layer.set_child(Some(&drawing));
                #[cfg(exact_canvas_draw)]
                let children = canvas::container();
                #[cfg(not(exact_canvas_draw))]
                let children = Fixed::new();
                layer.add_overlay(&children);
                layer.set_overflow(gtk4::Overflow::Hidden);
                content = Some(children);
                layer.upcast()
            }
            #[cfg(feature = "providers")]
            Kind::NativeView => {
                let mount = views.mount(c.child_data()?.0, target, tx.clone())?;
                let widget = mount.frame.clone().upcast();
                child = Some(mount);
                widget
            }
            #[cfg(feature = "commands")]
            Kind::Date | Kind::Time | Kind::File | Kind::Color => {
                picker.as_ref().unwrap().button.clone().upcast()
            }
            #[cfg(feature = "commands")]
            Kind::Select | Kind::Range => kept.as_ref().unwrap().widget(),
            #[cfg(feature = "commands")]
            Kind::Checkbox | Kind::Switch => forms::input(c, tx.clone(), applying.clone())?,
            #[cfg(feature = "reader")]
            Kind::WebView => reader.as_ref().unwrap().widget(),
            #[cfg(feature = "uniform")]
            _ if uniform::draws(c) && standalone_image(c) => uniform::quiet(),
            _ if standalone_image(c) => DrawingArea::new().upcast(),
            Kind::Scroll => scroll.as_ref().unwrap().window.clone().upcast(),
            Kind::Field if c.multiline => {
                let field = hints::new();
                let editor = edit.as_ref().unwrap();
                let observe = editor.observe(tx.clone(), field.upcast_ref(), applying.clone());
                field.connect_preedit_changed(move |_, text| observe(text));
                let (weak, writes) = (Rc::downgrade(editor), applying.clone());
                field.buffer().connect_insert_text(move |b, at, text| {
                    let Some(edit) = weak.upgrade() else { return };
                    let value = || b.text(&b.start_iter(), &b.end_iter(), true);
                    let Some(fits) = edit.cut(value, text, &writes) else {
                        return;
                    };
                    b.stop_signal_emission_by_name("insert-text");
                    b.insert(at, &text[..fits]);
                });
                editor.watch_buffer(&field.buffer(), applying.clone());
                ScrolledWindow::builder()
                    .child(&field)
                    .has_frame(true)
                    .build()
                    .upcast()
            }
            Kind::Field => {
                let field = Entry::new();
                field.set_width_chars(1);
                let text = field
                    .delegate()
                    .and_downcast::<gtk4::Text>()
                    .ok_or("GTK entry needs its text delegate")?;
                // GTK 4.14 uses the single-line drop length for its accessibility range.
                #[cfg(feature = "transfers")]
                text.set_truncate_multiline(true);
                let editor = edit.as_ref().unwrap();
                let observe = editor.observe(tx.clone(), text.upcast_ref(), applying.clone());
                text.connect_preedit_changed(move |_, text| observe(text));
                let (weak, writes) = (Rc::downgrade(editor), applying.clone());
                text.connect_insert_text(move |field, text, at| {
                    let Some(edit) = weak.upgrade() else { return };
                    let Some(fits) = edit.cut(|| field.text(), text, &writes) else {
                        return;
                    };
                    field.stop_signal_emission_by_name("insert-text");
                    field.insert_text(&text[..fits], at);
                });
                let changed = editor.changed(applying.clone());
                field.connect_changed(move |v| changed(v.text().into()));
                let submit = tx.clone();
                let weak = Rc::downgrade(editor);
                field.connect_activate(move |entry| {
                    let Some(editor) = weak.upgrade() else { return };
                    let _ = submit.send(Action::Submit(target, editor.focus_serial.get()));
                    if editor.advance.get() {
                        if let Some(root) = entry.root().and_then(|r| r.downcast::<Window>().ok()) {
                            root.emit_move_focus(gtk4::DirectionType::TabForward);
                        }
                    }
                });

                field.upcast()
            }
            #[cfg(feature = "uniform")]
            Kind::Text if !inline::needs_paragraph(c) => uniform::Words::new().upcast(),
            Kind::Text => {
                let text = label(gtk4::Align::Fill);
                text.set_xalign(0.);
                content::keep_measured(&text);
                if c.presses_itself() {
                    pressed::text(c, text, &tx, motion.clone())
                } else if inline::needs_paragraph(c) {
                    inline::Paragraph::new(text, motion.clone()).upcast()
                } else {
                    text.upcast()
                }
            }
            Kind::Progress if c.state & state::VALUED != 0 => ProgressBar::new().upcast(),
            Kind::Progress => {
                let spinner = Spinner::new();
                spinner.start();
                spinner.upcast()
            }
            _ if c.group && !matches!(c.kind, Kind::Pressable | Kind::Button) => revealed
                .unwrap_or_else(|| match spin::facts(c) {
                    Some(_) => spin::new(c, &tx),
                    None if c.presses_itself() => pressed::new(c, &tx),
                    None => mounts.group(c),
                }),
            _ if c.symbol.is_some() && !matches!(c.kind, Kind::Pressable | Kind::Button) => {
                gtk4::Image::from_icon_name(c.symbol.unwrap()).upcast()
            }
            _ => {
                let button = if c.kind == Kind::Pressable
                    && (c.row.is_some() || c.role == Role::Button && !c.group)
                {
                    let new = || mounts.button(c.row.is_some());
                    revealed.map_or_else(new, |w| w.downcast::<Button>().unwrap())
                } else {
                    pressable::framed(c.kind == Kind::Button)
                };
                if c.group {
                    // At the size of the button, also around a child that sticks out of it.
                    let child: Fixed = glib::Object::new::<fading::Fading>().upcast();
                    child.set_can_target(false);
                    button.set_child(Some(&child));
                    content = Some(child);
                }
                let release = aim::button_release(&button, c)?;
                let menu = c.menu.clone();
                #[cfg(all(feature = "commands", feature = "origin"))]
                let link = c.link.clone();
                let click = move |_button: &Button| {
                    let release = release.as_ref().and_then(|read| read());
                    #[cfg(all(feature = "commands", feature = "origin"))]
                    if let Some(link) = &link {
                        return link.activate(_button, target, release, &tx);
                    }
                    let action = match (&menu, release) {
                        (Some(cmd), release) => Action::Menu(target, cmd.clone(), release),
                        (None, Some(release)) => Action::Click(target, release),
                        (None, None) => Action::Press(target),
                    };
                    let _ = tx.send(action);
                };
                if let Some(bare) = button.downcast_ref::<Pressable>() {
                    bare.imp().click.get_or_init(|| Box::new(click));
                } else {
                    button.connect_clicked(click);
                }
                let widget = match c.acts {
                    true => acting::new(button),
                    false => button.upcast(),
                };
                if c.meta.href.is_some() {
                    pressed::ignore_space(front(&widget));
                }
                if c.parent.is_some() && matches!(c.role, Role::Radio | Role::Tab) {
                    selection_keys(&widget);
                }
                widget
            }
        };
        #[cfg(feature = "commands")]
        if c.meta.semantic_tag.as_deref() == Some("label") {
            forms::label_click(&widget);
        }
        let pointer = || mounts.pointer.get_or_init(Box::default);
        let own = c.meta.has_hover.then(|| (target, layers::crosses(&c.meta)));
        let mut hovered: Vec<_> = own.into_iter().collect();
        hovered.extend(c.around.iter().flat_map(|around| &around.hovers));
        if !hovered.is_empty() {
            let hovers = &pointer().hovers;
            let hovered = hovered.into_iter().map(|over| (over, hovers.of(over.0)));
            let hovered = hovered.collect();
            // A fixed box is not in the widget of an element that it is written in.
            let shown = move |widget: &Widget, over| match over == target {
                true => Some(widget.clone()),
                false => named(widget.root()?.upcast_ref(), over),
            };
            watch_hover(&widget, hovered, pointer().queue.clone(), shown, motion);
        }
        #[cfg(feature = "commands")]
        if c.meta.pointer.captures || c.around.as_ref().is_some_and(|around| around.captures) {
            contacts::hear_early(&widget, &pointer().queue, &contacts);
        }
        #[cfg(feature = "commands")]
        if c.meta.pointer.any() {
            let (over, trail) = match &kept {
                Some(forms::Kept::Range(slide)) => (contacts::Over::Slider, slide.trail.clone()),
                _ => (contacts::Over::Own, pointer().trails.of(target)),
            };
            contacts::attach(
                &widget,
                target,
                c.meta.pointer,
                over,
                trail,
                &pointer().queue,
                contacts.clone(),
            );
        }
        #[cfg(feature = "commands")]
        if let Some(paragraph) = widget.downcast_ref::<inline::Paragraph>() {
            if c.meta.hears_selection {
                paragraph.report_selection(target, contacts);
            }
        }
        #[cfg(feature = "commands")]
        if let Some((owner, hears)) = c.around.as_ref().and_then(|around| around.pointer) {
            contacts::attach(
                &widget,
                owner,
                hears,
                contacts::Over::Fixed,
                pointer().trails.of(owner),
                &pointer().queue,
                context.clone(),
            );
        }
        #[cfg(feature = "context-menus")]
        layers::watch_menus(&widget, target, c, &context);
        if pressed::stops(c) && matches!(c.role, Role::Radio | Role::Tab) {
            selection_keys(&widget);
        }
        if takes_focus(c) {
            mounts.focus_ring(&widget);
            let click = gtk4::GestureClick::new();
            click.set_propagation_phase(gtk4::PropagationPhase::Capture);
            click.connect_pressed(|click, _, x, y| {
                let Some(group) = click.widget() else { return };
                let hit = group.pick(x, y, gtk4::PickFlags::DEFAULT);
                // A selectable label reports focusable even when it cannot take focus.
                let mut path = std::iter::successors(hit, WidgetExt::parent);
                let owner = path.find(|w| w.can_focus() && w.is_focusable());
                if owner.as_ref() == Some(&group) && group.gets_focus_on_click() {
                    group.grab_focus();
                }
            });
            widget.add_controller(click);
        }
        fields::name_node(&widget, target);
        if let Some(role) = role(c).filter(|_| fresh) {
            let text = inline::label(&widget).filter(|_| !pressed(&widget));
            let text = text.map(|text| text.upcast_ref());
            text.unwrap_or(&widget).set_accessible_role(role);
        }
        Ok(Self {
            #[cfg(feature = "providers")]
            child,
            #[cfg(feature = "reader")]
            reader,
            #[cfg(feature = "commands")]
            kept,
            #[cfg(feature = "commands")]
            picker,
            #[cfg(feature = "commands")]
            markdown: None,
            handle: c
                .handle
                .as_ref()
                .map(|h| height::attach(&widget, h, target, drag)),
            widget,
            content,
            scroll,
            #[cfg(feature = "showcase")]
            region: None,
            background: Background::default(),
            owners: hover::Owners::default(),
            drawing: raster::Drawing::default(),
            parent: c.parent,
            rest: None,
            dataset: gesture_data(c).cloned(),
            kind: c.kind,
            addressed: c.meta.href.is_some(),
            mouse_press: c.meta.mouse_press,
            asks_context: layers::asks_context(&c.meta),
            menu: c.menu.clone(),
            #[cfg(all(feature = "commands", feature = "origin"))]
            link: c.link.clone(),
            role: c.role,
            written: c.written,
            pressed_state: false,
            expanded_state: None,
            described: false,
            unseen: false,
            unread: None,
            widget_facts: None,
            applying,
            edit,
            hint: None,
        })
    }

    #[allow(deprecated)]
    pub fn apply(&mut self, c: &Control, ack: u64, sources: &mut raster::Sources) {
        let w = &self.widget;
        let front = front(w);
        if let Some(row) = c.row {
            // The uniform renderer draws the lines of the rows.
            lined::set(front, row.line.filter(|_| !cfg!(feature = "uniform")));
        }
        if let (Some(mount), Some(handle)) = (&self.handle, &c.handle) {
            mount.displayed.set((handle.height, handle.deliveries));
        }
        if takes_focus(c) && (w.is::<Group>() || pressed(w)) {
            w.set_focusable(!c.hidden);
            w.set_focus_on_click(!c.meta.retain_focus);
        }
        let content = self.content.and_downcast_ref::<Group>();
        content.inspect(|content| content.imp().single.set(false));
        if let Some(group) = w.downcast_ref::<Group>() {
            #[cfg(feature = "glass-trial")]
            glass::apply(group, c);
            if !rows::plain(c) {
                group.imp().bound.set(true);
            }
            group.imp().passive.set(c.passive);
            group.imp().ignored.set(c.meta.pointer_ignored);
            group.imp().single.set(false);
            // Fixed clips by default, including a child's shadow and focus ring.
            w.set_overflow(if (c.passive || c.spills) && !c.meta.height_owner {
                gtk4::Overflow::Visible
            } else {
                gtk4::Overflow::Hidden
            });
        } else if c.meta.height_owner {
            w.set_overflow(gtk4::Overflow::Hidden);
        }
        if let (Some(scroll), Some(port)) = (&self.scroll, &c.port) {
            scroll.apply(port);
        }
        let mut properties = String::new();
        let pressable = front.downcast_ref::<Pressable>();
        if front.is::<Button>() {
            front.set_focus_on_click(!c.meta.retain_focus);
            if pressable.is_none() {
                // The allocated box includes the authored padding.
                properties.push_str("padding: 0; min-width: 0; min-height: 0; border-width: 0;");
            }
        }
        if let Some(icon) = w.downcast_ref::<gtk4::Image>() {
            if icon.icon_name().as_deref() != c.symbol {
                icon.set_icon_name(c.symbol);
            }
            icon.set_pixel_size(c.rect.w.min(c.rect.h));
            icon.set_direction(if c.rtl {
                gtk4::TextDirection::Rtl
            } else {
                gtk4::TextDirection::None
            });
        }
        if matches!(
            c.kind,
            Kind::Range | Kind::Switch | Kind::Select | Kind::Progress
        ) {
            let direction = match c.rtl {
                true => gtk4::TextDirection::Rtl,
                false => gtk4::TextDirection::Ltr,
            };
            if w.direction() != direction {
                turn(w, direction);
            }
        }
        if self.content.is_some() {
            properties.push_str("padding: 0; border: 0;");
        }
        if c.kind == Kind::Field {
            if let Some(size) = c.font.filter(|&size| size > 0.) {
                write!(properties, "font-size: {size}px;").unwrap();
            }
            text::from_meta(&c.meta, 0, None, c.language).push_face(&mut properties);
            if let Some(inner) = c.inner.as_ref().filter(|_| !c.multiline) {
                let [top, right, bottom, left] = inner.text.map(|edge| edge.round() as i32);
                // Layout has the padding in the height, so the theme's least height goes.
                write!(
                    properties,
                    "padding: {top}px {right}px {bottom}px {left}px; min-height: 0;"
                )
                .unwrap();
            }
            if let Some(pair) = c.palette.caret {
                write!(properties, "caret-color: #{:08x};", c.palette.pick(pair)).unwrap();
            }
        }
        let look = ButtonLook::of(c);
        let prominent = look == ButtonLook::Prominent && c.enabled && !c.meta.destructive;
        let tinted = prominent && c.palette.accent.is_some();
        // GTK draws the face without an accent of the app, and the face of a disabled button.
        let themed = !tinted && (look == ButtonLook::Prominent || look == ButtonLook::Flat);
        if !themed && (c.palette.styled || (c.kind == Kind::Button && c.palette.accent.is_some())) {
            use exact_scene::ColourRole;
            let (face, label) = match c.kind {
                _ if tinted => (Some(ColourRole::AccentColor), ColourRole::AccentColorText),
                Kind::Button => (Some(ColourRole::ButtonFace), ColourRole::ButtonText),
                Kind::Field => (Some(ColourRole::Field), ColourRole::FieldText),
                _ => (None, ColourRole::CanvasText),
            };
            if let Some(fill) = face.and_then(|role| c.palette.role(role)) {
                write!(properties, "background: #{fill:08x};").unwrap();
            }
            if let Some(ink) = c.ink.or_else(|| c.palette.role(label)) {
                write!(properties, "color: #{ink:08x};").unwrap();
            }
        }
        if c.symbol.is_some() {
            let accent = c.palette.accent.filter(|_| look != ButtonLook::Prominent);
            if let Some(ink) = c
                .meta
                .tint
                .map(|pair| c.palette.pick(pair))
                .or(c.ink)
                .or_else(|| accent.map(|pair| c.palette.pick(pair)))
            {
                write!(properties, "color: #{ink:08x};").unwrap();
            }
        }
        if c.menu.as_ref().is_some_and(|m| m.opens()) {
            if c.menu.as_ref().is_some_and(|m| m.opens_menu()) {
                w.update_property(&[Property::HasPopup(true)]);
            }
            w.update_state(&[State::Expanded(Some(false))]);
        }
        let panel = || c.meta.popover.as_ref()?.panel.as_ref();
        if cfg!(feature = "context-menus") && panel().is_some_and(|p| p.default_surface) {
            properties.push_str(
                "background-color: @theme_bg_color; border-radius: 8px; box-shadow: 0 4px 12px #0003, 0 0 0 1px #0002;",
            );
        }
        if c.role == Role::Menu {
            properties.push_str(
                "background-color: @theme_bg_color; box-shadow: 0 4px 12px #0003, 0 0 0 1px #0002;",
            );
        }
        if let Some(colour) = c.material {
            properties.push_str(&format!(
                "background: #{colour:08x}; box-shadow: inset 0 0 0 1px #18224020, inset 0 1px #ffffffaa;"
            ));
        }
        let drawn = drawn(c);
        let solid = !drawn && pressable.is_some_and(|button| button.update_face(c));
        if let Some(p) = c.background.filter(|_| !solid && !drawn) {
            if p.background_light & 255 != 0 {
                push_fill(&mut properties, c.kind, p.background_light);
            }
            if c.material.is_some()
                || c.kind == Kind::Video
                || p.background_light & 255 != 0
                || p.top + p.right + p.bottom + p.left > 0.
            {
                push_radii(&mut properties, &p);
            }
            push_insets(&mut properties, &p);
        }
        if drawn {
            properties.clear();
            if let Some(p) = c.background.filter(|_| front.is::<Button>()) {
                // The ring around the focus has the box's corners.
                push_radii(&mut properties, &p);
            }
        }
        let looks = c.around.as_ref().map_or(&[][..], |around| &around.looks);
        self.owners.follow(w, looks);
        hover::apply(&mut self.background, front, c, properties, tinted && !drawn);
        w.set_sensitive(c.enabled);
        // A group can have a descendant that restores pointer-events:auto.
        w.set_can_target(c.group || c.in_button || !c.meta.pointer_ignored);
        let class = |name: &str, on| {
            if on {
                front.add_css_class(name)
            } else {
                front.remove_css_class(name)
            }
        };
        class("background", c.sticky.is_some() && !drawn);
        w.set_size_request(c.rect.w, c.rect.h);
        #[cfg(feature = "reader")]
        if let Some(reader) = &mut self.reader {
            reader.present(c.document.as_deref());
        }
        #[cfg(feature = "surfaces")]
        if let Some(view) = w.downcast_ref::<surface::View>() {
            view.apply(c);
        }
        #[cfg(feature = "videos")]
        if let Some(view) = w.downcast_ref::<video::View>() {
            view.apply(c, sources);
        }
        #[cfg(feature = "uniform")]
        class(uniform::DRAWN, drawn);
        w.set_opacity(hover::widget_opacity(c));
        let use_title = c.name.is_empty() && c.kind != Kind::Field;
        let name = if use_title { &c.title } else { &c.name };
        if let Some(unread) = &self.unread {
            unread.set(c.hidden);
        } else if c.hidden {
            let unread = Rc::new(Cell::new(true));
            self.unread = Some(unread.clone());
            keep_unread(w, move || unread.get());
        }
        let hidden = c.hidden || self.unseen;
        let spoken = &spoken(w);
        content::set_flags(spoken.upcast_ref(), hidden, c.state & state::BUSY != 0);
        let described = c.meta.described_by.is_some();
        if std::mem::replace(&mut self.described, described) && !described {
            spoken.reset_property(gtk4::AccessibleProperty::Description);
        }
        // GTK 4.14 collapses several distinct roles in the AT-SPI bridge.
        // Changing a region's name must not replace the editors it contains.
        match c.role {
            Role::Region if name.trim().is_empty() => {
                spoken.reset_property(gtk4::AccessibleProperty::Description)
            }
            Role::Columnheader => spoken.update_property(&[Property::Description("column header")]),
            Role::Contentinfo => spoken.update_property(&[Property::Description("content info")]),
            Role::Main
            | Role::Navigation
            | Role::Banner
            | Role::Complementary
            | Role::Code
            | Role::Region
            | Role::Feed => {
                spoken.update_property(&[Property::Description(c.role.name())]);
            }
            _ => {}
        }
        if described {
            spoken.update_property(&[Property::Description(&c.description)]);
        }
        if c.role == Role::Toolbar {
            let along = match c.state & state::VERTICAL != 0 {
                true => gtk4::Orientation::Vertical,
                false => gtk4::Orientation::Horizontal,
            };
            w.update_property(&[Property::Orientation(along)]);
        }
        sets::apply(spoken, &mut self.widget_facts, c.meta.widget.as_deref());
        let selected = c.state & state::SELECTED != 0;
        let checked = c.state & state::CHECKED != 0;
        let pressed = c.state & state::PRESSED != 0;
        let tri = |yes| if yes { Tri::True } else { Tri::False };
        if c.state & (state::EXPANDED | state::COLLAPSED) != 0 {
            if self.expanded_state.replace(true).is_none() && front.is::<Button>() {
                disclosure::press_once(front);
            }
            w.update_state(&[State::Expanded(Some(c.state & state::EXPANDED != 0))]);
        } else if self.expanded_state == Some(true) {
            w.reset_state(gtk4::AccessibleState::Expanded);
            self.expanded_state = Some(false);
        }
        match c.role {
            Role::Tab | Role::Treeitem | Role::Option => {
                w.update_state(&[State::Selected(Some(selected))])
            }
            Role::Row | Role::Gridcell if selected => {
                w.update_state(&[State::Selected(Some(true))])
            }
            Role::Row | Role::Gridcell => w.reset_state(gtk4::AccessibleState::Selected),
            Role::Radio | Role::Menuitemradio | Role::Menuitemcheckbox => {
                w.update_state(&[State::Checked(tri(checked))])
            }
            Role::Checkbox | Role::Switch if roles::toggles(c) => {
                w.update_state(&[State::Checked(tri(checked))])
            }
            _ if c.meta.toggle || pressed => {
                self.pressed_state = true;
                w.update_state(&[State::Pressed(tri(pressed))]);
            }
            _ if self.pressed_state => {
                // An unpressed toggle still has a state. An ordinary button has none.
                w.reset_state(gtk4::AccessibleState::Pressed);
                self.pressed_state = false;
            }
            _ => {}
        }
        class(
            "suggested-action",
            selected || checked || pressed || prominent,
        );
        if c.kind == Kind::Button {
            class("flat", look == ButtonLook::Flat);
        }
        class("destructive-action", c.meta.destructive);
        #[cfg(feature = "commands")]
        if let (Some(picker), Some(field)) = (&self.picker, &c.picker) {
            picker.update(c, field);
            return;
        }
        #[cfg(feature = "commands")]
        if let Some(form) = c.form.as_deref() {
            self.applying.set(true);
            forms::apply(w, form, c.rect.w, self.kept.as_ref());
            self.applying.set(false);
        }
        if drawn && !w.is::<inline::Paragraph>() {
            // The renderer shows its text and pictures.
            #[cfg(feature = "uniform")]
            if let Some(words) = w.downcast_ref::<uniform::Words>() {
                words.update(&c.words, text::links(c));
            }
        } else if pressable.is_some_and(|button| button.update_caption(c, sources)) {
            // The button draws this caption itself. It still needs its name below.
        } else if c.kind == Kind::Button
            && !c.title.is_empty()
            && (c.symbol.is_some() || c.graphic.is_some())
        {
            captioned_symbol(front.downcast_ref::<Button>().unwrap(), c);
        } else if let Some(photo) = &c.photo {
            // A button can replace its child. Only a direct drawing area keeps its callback.
            if !w.is::<DrawingArea>() || self.drawing.changed(photo) {
                photo.apply(w, c, sources);
            }
        } else if let Some(graphic) = &c.graphic {
            self.drawing = raster::Drawing::default();
            graphic.apply(w, c.palette.dark);
        } else if let Some(field) = w.downcast_ref::<Entry>() {
            field.set_editable(field_state(field, c));
            field.set_placeholder_text(c.meta.placeholder.as_deref());
            field.set_visibility(!c.meta.secure);
            let (purpose, hints) = field_hints(&c.meta);
            field.set_input_purpose(purpose);
            field.set_input_hints(hints);
            let edit = self.edit.as_ref().unwrap();
            edit.limit.set(c.meta.maxlength());
            edit.advance.set(
                c.meta
                    .preferences
                    .as_ref()
                    .and_then(|p| p.enter_key.as_deref())
                    == Some("next"),
            );
            if !edit.ink.borrow().any(c) {
                fields::speak_entry(field, c.language);
            }
            let inks = edit.ink.borrow().differs(c);
            let differs = || field.text().as_str() != c.title;
            if edit.ready(ack, || inks || differs()) {
                // Without its ranges, the field does not paint them in each step of the write.
                let ink = inks.then(|| edit.ink.take());
                if differs() {
                    self.applying.set(true);
                    history::invalidate(edit);
                    replace_entry(field, &c.title);
                    self.applying.set(false);
                }
                if let Some(mut ink) = ink {
                    ink.show(&ink::Editor::Entry(field), c, edit);
                    edit.ink.replace(ink);
                }
            }
            hints::line(&mut self.hint, field, c);
        } else if let Some(field) = &editor(w) {
            field.set_editable(field_state(field, c));
            let (purpose, hints) = field_hints(&c.meta);
            field.set_input_purpose(purpose);
            field.set_input_hints(hints);
            field.update_property(&[Property::MultiLine(true)]);
            let edit = self.edit.as_ref().unwrap();
            edit.limit.set(c.meta.maxlength());
            #[cfg(feature = "commands")]
            edit.markdown.set(c.meta.markup_markdown);
            hints::apply(field, c, edit);
            let buffer = field.buffer();
            fields::speak_area(field, c.language);
            let differs = || {
                let (a, b) = buffer.bounds();
                buffer.text(&a, &b, true).as_str() != c.title
            };
            #[cfg(feature = "commands")]
            let markdown = c.meta.markup_markdown || self.markdown.is_some();
            #[cfg(not(feature = "commands"))]
            let markdown = false;
            let inks = !markdown && edit.ink.borrow().differs(c);
            if edit.ready(ack, || markdown || inks || differs()) {
                self.applying.set(true);
                let ink = inks.then(|| edit.ink.take());
                if markdown {
                    #[cfg(feature = "commands")]
                    self.markdown
                        .get_or_insert_with(|| {
                            let tell = c.meta.has_select.then(|| edit.tell_formats());
                            markdown::Editor::new(field, tell)
                        })
                        .show(field, c.meta.markup_markdown, &c.title);
                } else if differs() {
                    replace_text(field, &c.title);
                }
                if let Some(mut ink) = ink {
                    ink.show(&ink::Editor::Area(&buffer), c, edit);
                    edit.ink.replace(ink);
                }
                self.applying.set(false);
            }
        } else if let Some(bar) = w.downcast_ref::<ProgressBar>() {
            bar.set_fraction(f64::from(c.value.min(1_000_000)) / 1_000_000.);
        } else if let Some(button) = front.downcast_ref::<Button>().filter(|_| !c.group) {
            if let Some(icon) = c.symbol {
                button.set_icon_name(icon);
            } else {
                caption(button.child(), c, |new| button.set_child(Some(new)));
            }
        } else if c.kind == Kind::Text {
            if let Some(text) = inline::label(w) {
                text::show(text, c);
            }
            if let Some(paragraph) = w.downcast_ref::<inline::Paragraph>() {
                paragraph.update(c);
            }
        }
        // Setting a label's text can replace its accessible name.
        content::set_name(spoken.upcast_ref(), name);
    }
}
