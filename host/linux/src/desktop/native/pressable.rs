//! A button whose face the app draws.
use super::*;

glib::wrapper! {
    pub(super) struct Pressable(ObjectSubclass<PressableData>)
        @extends Button, Widget,
        @implements gtk4::Accessible, gtk4::Buildable, gtk4::ConstraintTarget, gtk4::Actionable;
}

#[derive(Default)]
pub(super) struct PressableData {
    pub(super) click: std::cell::OnceCell<Box<dyn Fn(&Button)>>,
    fill: Cell<u32>,
    pub(super) caption: RefCell<Option<(String, pango::AttrList, Option<text::Run>)>>,
    mark: active::Mark,
}

#[glib::object_subclass]
impl ObjectSubclass for PressableData {
    const NAME: &'static str = "ExactDesktopPressable";
    type Type = Pressable;
    type ParentType = Button;
    type Interfaces = (gtk4::Accessible,);

    // The app draws the face. Keep native hover rules off this class.
    fn class_init(class: &mut Self::Class) {
        class.set_css_name("exact-pressable");
    }
}

active::marked!(PressableData);
impl ObjectImpl for PressableData {}
// SAFETY: A pressable has no class structure of its own, so its subclass inherits only that of
// `Button`.
unsafe impl IsSubclassable<lined::PressData> for Pressable {}
impl ButtonImpl for PressableData {
    fn clicked(&self) {
        self.parent_clicked();
        if let Some(click) = self.click.get() {
            click(self.obj().upcast_ref());
        }
    }
}
impl WidgetImpl for PressableData {
    fn contains(&self, x: f64, y: f64) -> bool {
        self.parent_contains(x, y) || sticks_out(self.obj().upcast_ref(), x, y)
    }

    #[allow(deprecated)]
    fn snapshot(&self, snapshot: &gtk4::Snapshot) {
        let w = self.obj();
        let rect = crate::Rect::new(0, 0, w.width(), w.height());
        raster::fill(snapshot, rect, self.fill.get());
        self.parent_snapshot(snapshot);
        // Rows can leave the list before GTK draws them. Shape text only here.
        let caption = self.caption.borrow();
        let Some((text, attrs, _)) = caption.as_ref() else {
            return;
        };
        let layout = w.create_pango_layout(Some(text));
        layout.set_attributes(Some(attrs));
        layout.set_ellipsize(pango::EllipsizeMode::End);
        text::draw_caption(snapshot, rect, &layout, &w.style_context().color());
    }
}

/// The GTK face that shows the `buttonStyle` of a native button.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum ButtonLook {
    Raised,
    Flat,
    Prominent,
}

impl ButtonLook {
    pub(super) fn of(c: &Control) -> Self {
        let style = usize::from(c.meta.button_style).checked_sub(1);
        match style.and_then(|at| exact_schema::BUTTON_STYLES.get(at).copied()) {
            _ if c.kind != Kind::Button => Self::Raised,
            Some("filled" | "bordered-prominent" | "prominent-glass" | "prominent-clear-glass") => {
                Self::Prominent
            }
            Some("plain" | "borderless") => Self::Flat,
            _ => Self::Raised,
        }
    }
}

// Keep a label when its words add to the accessible name, or for a line that Pango cannot place.
pub(in crate::desktop) fn plain_caption(c: &Control) -> bool {
    c.symbol.is_none()
        && !inline::moves_lines(c)
        && c.graphic.is_none()
        && c.photo.is_none()
        && !c.title.is_empty()
        && !c.title.contains(['\n', '\r', '\u{2028}', '\u{2029}'])
        && (c.name.is_empty()
            || c.name == c.title
            || c.name
                .split_ascii_whitespace()
                .eq(c.title.split_ascii_whitespace()))
}

pub(in crate::desktop) fn solid(c: &Control) -> Option<u32> {
    c.background
        .filter(|p| {
            c.material.is_none()
                && c.motion.is_none()
                && c.hover.is_none()
                && c.sticky.is_none()
                && [p.top, p.right, p.bottom, p.left] == [0.; 4]
                && [
                    (p.top_left_x, p.top_left_y),
                    (p.top_right_x, p.top_right_y),
                    (p.bottom_left_x, p.bottom_left_y),
                    (p.bottom_right_x, p.bottom_right_y),
                ] == [(0., 0.); 4]
        })
        .map(|p| p.background_light)
}

impl Pressable {
    pub(super) fn update_caption(&self, c: &Control, sources: &mut raster::Sources) -> bool {
        let caption = &self.imp().caption;
        if !plain_caption(c) {
            if caption.take().is_some() {
                self.queue_draw();
            }
            return false;
        }
        if self.child().is_some() {
            self.set_child(None::<&Widget>);
        }
        // A run does not hold the looks of its lines, so equal runs can differ in them.
        let alone = |run: &&text::Run| c.runs.len() == 1 && run.decoration & text::OWN_LINES == 0;
        let run = c.runs.first().filter(alone).copied();
        let attrs = LazyCell::new(|| sources.caption(c, run));
        if !caption.borrow().as_ref().is_some_and(|(title, list, old)| {
            *title == c.title && (run.is_some() && run == *old || list == &*attrs)
        }) {
            caption.replace(Some((c.title.clone(), attrs.clone(), run)));
            self.queue_draw();
        }
        true
    }

    // A solid face needs only a paint invalidation. Keep shaped faces in CSS.
    pub(super) fn update_face(&self, c: &Control) -> bool {
        let fill = solid(c);
        let rgba = fill.unwrap_or(0);
        if self.imp().fill.replace(rgba) != rgba {
            self.queue_draw();
        }
        fill.is_some()
    }
}

/// Whether something in a button is at this place outside it. What a button holds takes no pointer,
/// so GTK asks only the button.
fn sticks_out(button: &Widget, x: f64, y: f64) -> bool {
    fn holds(around: &Widget, at: &gtk4::graphene::Point) -> bool {
        let children = std::iter::successors(around.first_child(), |w| w.next_sibling());
        children.filter(|w| w.is_mapped()).any(|child| {
            let Some(at) = around.compute_point(&child, at) else {
                return false;
            };
            let within = |wide: i32, high: i32| {
                (0. ..wide as f32).contains(&at.x()) && (0. ..high as f32).contains(&at.y())
            };
            let group = child.downcast_ref::<Group>();
            let ignored = !child.can_target()
                || group.is_some_and(|w| w.imp().ignored.get() || w.imp().hollow.get());
            // A `Fixed` grows around a child that sticks out, and its box does not.
            let (wide, high) = child.size_request();
            let shown = within(child.width(), child.height());
            !ignored && within(wide, high)
                || (shown || child.overflow() == gtk4::Overflow::Visible) && holds(&child, &at)
        })
    }
    let content = button.downcast_ref::<Button>().and_then(|b| b.child());
    let at = gtk4::graphene::Point::new(x as f32, y as f32);
    button.overflow() == gtk4::Overflow::Visible
        && content.is_some_and(|content| {
            let inner = button.compute_point(&content, &at);
            inner.is_some_and(|at| holds(&content, &at))
        })
}

glib::wrapper! {
    /// A button whose face the theme draws.
    struct Themed(ObjectSubclass<ThemedData>)
        @extends Button, Widget,
        @implements gtk4::Accessible, gtk4::Buildable, gtk4::ConstraintTarget, gtk4::Actionable;
}

#[derive(Default)]
struct ThemedData {
    mark: active::Mark,
}

#[glib::object_subclass]
impl ObjectSubclass for ThemedData {
    const NAME: &'static str = "ExactDesktopThemed";
    type Type = Themed;
    type ParentType = Button;
    type Interfaces = (gtk4::Accessible,);
}

active::marked!(ThemedData);
impl ObjectImpl for ThemedData {}
impl WidgetImpl for ThemedData {
    fn contains(&self, x: f64, y: f64) -> bool {
        self.parent_contains(x, y) || sticks_out(self.obj().upcast_ref(), x, y)
    }
}
impl ButtonImpl for ThemedData {}

pub(super) fn framed(frame: bool) -> Button {
    let button = glib::Object::builder::<Themed>().property("has-frame", frame);
    button.build().upcast()
}

/// Where a box, a button or a text with a press notes that it is the active element.
pub(in crate::desktop) fn marker(w: &Widget) -> Option<&active::Mark> {
    let group = w.downcast_ref::<Group>().map(|w| &w.imp().mark);
    let own = || w.downcast_ref::<Pressable>().map(|w| &w.imp().mark);
    let themed = || w.downcast_ref::<Themed>().map(|w| &w.imp().mark);
    let text = || pressed::mark(w);
    group.or_else(own).or_else(themed).or_else(text)
}
