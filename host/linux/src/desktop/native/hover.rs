//! What a control draws while it, or an element around it, is under the pointer, has the
//! keyboard's focus, or is pressed. GTK keeps the state and draws the look from the style sheet of
//! the widget, so the worker takes no turn.
use super::*;
use exact_core_engine::TerminalCompanion;
use exact_motion::{Easing, Property as Slot, StepPosition, TimingFunction, TransitionProperty};
use exact_scene::{motion::hover_flag as flag, ColourRole, HoverFeedback, Snapshot};

/// The looks under the pointer, with the keyboard's focus and while pressed. A later one covers an
/// earlier one.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::desktop) struct Hover([Look; 3]);

#[derive(Clone, Debug, Default, PartialEq)]
struct Look {
    /// The element whose state shows the paint, where that is not the control.
    over: Option<u32>,
    /// The same for the text colour.
    ink_over: Option<u32>,
    /// The same for the sides of the border that follow the control's own colour.
    edge_over: Option<u32>,
    /// `edge_over` is inside `over`.
    edge_inside: bool,
    flags: u32,
    opacity: f32,
    scale: [f32; 2],
    background: u32,
    borders: [u32; 4],
    ink: u32,
}

/// The element that is `up` levels above `node`.
fn above(scene: &Snapshot, node: u32, up: u32) -> Option<u32> {
    std::iter::successors(Some(node), |&id| scene.parent(id)).nth(up as usize)
}

/// The node whose colour the caption of a control takes: the first in it that shows, or itself.
pub(in crate::desktop) fn caption(scene: &Snapshot, kind: Kind, node: u32) -> u32 {
    let button = matches!(kind, Kind::Button | Kind::Pressable);
    let inner = scene.item(node).filter(|_| button);
    let mut shown = inner.iter().flat_map(|item| item.children.iter().copied());
    shown.find(|id| !scene.display_none(*id)).unwrap_or(node)
}

/// What `node` changes in each state. A row without flags changes nothing.
pub(crate) fn rows(
    scene: &Snapshot,
    companion: &TerminalCompanion,
    node: u32,
) -> [HoverFeedback; 3] {
    let hover = scene.row::<HoverFeedback>(node).map(|(row, _)| *row);
    let held = companion.held(node).copied().unwrap_or_default();
    [hover.unwrap_or_default(), held.focus, held.press]
}

/// The elements whose state changes something other than themselves.
pub(in crate::desktop) fn owners(
    scene: &Snapshot,
    companion: &TerminalCompanion,
) -> std::collections::HashSet<u32> {
    let hovers = scene.rows::<HoverFeedback>().values();
    let hovers = hovers.map(|(row, _)| (row.node, *row));
    let held = companion.nodes.iter();
    let held = held.filter_map(|(&node, m)| Some((node, m.held.as_deref()?)));
    let held = held.flat_map(|(node, held)| [(node, held.focus), (node, held.press)]);
    let rows = hovers.chain(held);
    rows.flat_map(|(node, row)| {
        let paint = (row.flags & !flag::HAS_INK != 0).then_some(row.up);
        let ink = (row.flags & flag::HAS_INK != 0).then_some(row.ink_up);
        [paint, ink].into_iter().flatten().map(move |up| (node, up))
    })
    .filter(|&(_, up)| up != 0)
    .filter_map(|(node, up)| above(scene, node, up))
    .collect()
}

/// The element that changes the colour of the text `node` in each state.
pub(in crate::desktop) fn ink_owners(
    scene: &Snapshot,
    companion: &TerminalCompanion,
    node: u32,
) -> [Option<u32>; 3] {
    rows(scene, companion, node)
        .map(|row| (row.flags & flag::HAS_INK != 0).then(|| above(scene, node, row.ink_up))?)
}

impl Hover {
    /// `text` is the node whose colour the caption takes: the control or a text inside it.
    pub fn read(
        scene: &Snapshot,
        companion: &TerminalCompanion,
        palette: crate::paint::Palette,
        node: u32,
        text: u32,
        owner: bool,
    ) -> Option<Box<Self>> {
        let own = rows(scene, companion, node);
        let captions = rows(scene, companion, text);
        let looks = std::array::from_fn(|state| {
            Look::read(scene, palette, (node, own[state]), (text, captions[state]))
        });
        let hover = Self(looks);
        (owner || hover.has(!0)).then(|| Box::new(hover))
    }

    fn has(&self, flags: u32) -> bool {
        self.0.iter().any(|look| look.has(flags))
    }

    pub fn inks(&self) -> bool {
        self.has(flag::HAS_INK)
    }

    pub fn fades(&self) -> bool {
        self.has(flag::HAS_OPACITY)
    }

    pub fn scales(&self) -> bool {
        self.has(flag::HAS_SCALE)
    }

    /// The scale alone, and the opacity if it `fades`, if a state changes one of them.
    fn pose(&self, fades: bool) -> Option<Self> {
        let pose = flag::HAS_SCALE | if fades { flag::HAS_OPACITY } else { 0 };
        let look = |look: &Look| Look {
            flags: look.flags & pose,
            ..look.clone()
        };
        self.has(pose).then(|| Self(self.0.each_ref().map(look)))
    }

    /// The style sheet of a control whose resting look is `rest`.
    fn sheet(&self, c: &Control, mut rest: String, accented: bool) -> String {
        let timing = transitions(c.motion.as_deref());
        if self.fades() {
            write!(rest, " opacity: {};", c.meta.opacity.clamp(0., 1.)).unwrap();
        }
        if self.scales() {
            let [x, y] = c.motion.as_ref().map_or([1.; 2], |m| m.scale());
            write!(rest, " transform: scale({x}, {y});").unwrap();
        }
        let washes = if accented { ACCENT_STATES } else { "" };
        let mut css = format!("* {{{rest} transition: {timing};}}{washes}");
        for (look, state) in self.0.iter().zip([":hover", KEYED_SELECTOR, ":active"]) {
            look.rules(&mut css, c, state, &timing);
        }
        css
    }
}

impl Look {
    fn read(
        scene: &Snapshot,
        palette: crate::paint::Palette,
        (node, own): (u32, HoverFeedback),
        (text, caption): (u32, HoverFeedback),
    ) -> Self {
        // The system's colours replace the app's in each state too.
        let colours = palette.contrast().is_none();
        let pick = |light, dark, role: u32| {
            let role = ColourRole::of(role & 255).and_then(|role| palette.role(role));
            role.unwrap_or_else(|| palette.pick([light, dark]))
        };
        let mut look = Self {
            flags: own.flags & !flag::HAS_INK | caption.flags & flag::HAS_INK,
            opacity: own.opacity,
            scale: [own.scale_x, own.scale_y],
            ..Self::default()
        };
        if !colours {
            look.flags &= flag::HAS_OPACITY | flag::HAS_SCALE;
        }
        if look.flags == 0 {
            return look;
        }
        let over = |id, up| above(scene, id, up).filter(|&id| id != node && id != text);
        look.over = over(node, own.up);
        look.ink_over = over(text, caption.ink_up);
        look.edge_over = over(node, own.ink_up);
        look.edge_inside = own.ink_up < own.up;
        look.ink = pick(caption.ink_light, caption.ink_dark, caption.roles >> 8);
        look.background = pick(own.bg_light, own.bg_dark, own.roles);
        let sides = [
            (own.top_light, own.top_dark),
            (own.right_light, own.right_dark),
            (own.bottom_light, own.bottom_dark),
            (own.left_light, own.left_dark),
        ];
        let own_ink = pick(own.ink_light, own.ink_dark, own.roles >> 8);
        for (side, (light, dark)) in sides.into_iter().enumerate() {
            look.borders[side] = if own.flags & 1 << (flag::INK_SIDE_SHIFT + side as u32) != 0 {
                own_ink
            } else {
                pick(light, dark, own.border_roles >> (8 * side))
            };
        }
        look
    }

    fn has(&self, flag: u32) -> bool {
        self.flags & flag != 0
    }

    /// Add what the control draws in `state`, a suffix to the class of the element that is in it.
    fn rules(&self, css: &mut String, c: &Control, state: &str, timing: &str) {
        let border = c.background.unwrap_or_default();
        let sides = |shift| (self.flags >> shift) & 15;
        let mut paint = String::new();
        if self.has(flag::HAS_BG) {
            write!(paint, "background: #{:08x};", self.background).unwrap();
            if c.background.is_some_and(|p| p.background_light & 255 == 0) {
                push_radii(&mut paint, &border);
            }
        }
        if self.has(flag::HAS_OPACITY) {
            write!(paint, " opacity: {};", self.opacity).unwrap();
        }
        if self.has(flag::HAS_SCALE) {
            let [x, y] = self.scale;
            write!(paint, " transform: scale({x}, {y});").unwrap();
        }
        let (own, inked) = (sides(flag::HAS_SIDE_SHIFT), sides(flag::INK_SIDE_SHIFT));
        let mut ink = String::new();
        if self.has(flag::HAS_INK) {
            write!(ink, "color: #{:08x};", self.ink).unwrap();
        }
        // One property holds all four sides. The outer of two elements is under the pointer
        // whenever the inner one is, so the inner rule holds the sides of both and
        // comes last.
        let edges = |css: &mut String, changed: u32| {
            if changed != 0 {
                push_insets(css, &self.bordered(border, changed));
            }
        };
        let both = own | inked;
        edges(&mut paint, if self.edge_inside { own } else { both });
        let mut edge = String::new();
        if inked != 0 {
            edges(&mut edge, if self.edge_inside { both } else { inked });
        }
        let mut rules = [
            (self.ink_over, ink),
            (self.edge_over, edge),
            (self.over, paint),
        ];
        if self.edge_inside {
            rules.reverse();
        }
        for (over, properties) in rules {
            if properties.is_empty() {
                continue;
            }
            let id = over.unwrap_or(c.target.node);
            let inside = if over.is_some() { " *" } else { "" };
            // The inner editor gives a field its own focus, never the focus of an ancestor.
            let state = if state == KEYED_SELECTOR && over.is_none() && c.kind == Kind::Field {
                ":focus-within"
            } else {
                state
            };
            write!(
                css,
                "\n.{}{state}:not(:disabled){inside} {{{properties} transition: {timing};}}",
                class(id)
            )
            .unwrap();
        }
    }

    fn bordered(&self, mut paint: exact_scene::Paint, changed: u32) -> exact_scene::Paint {
        let sides = [
            &mut paint.top_light,
            &mut paint.right_light,
            &mut paint.bottom_light,
            &mut paint.left_light,
        ];
        for (side, colour) in sides.into_iter().enumerate() {
            if changed & 1 << side != 0 {
                *colour = self.borders[side];
            }
        }
        paint
    }
}

/// The style class that says which element a widget shows.
fn class(node: u32) -> String {
    format!("exact-over-{node}")
}

/// The elements that a fixed box is written in and that look different while the pointer is over it.
/// Their widgets do not hold it, so GTK gives them no state for it.
pub(super) struct Owners {
    now: Option<Rc<RefCell<Vec<Owner>>>>,
    holders: Rc<crossing::Shared<Holders>>,
}

type Owner = (Target, Rc<Holders>);

/// How many fixed boxes of an element the pointer is over, and how many are pressed.
#[derive(Default)]
pub(super) struct Holders([Cell<u32>; 2]);

impl Owners {
    pub fn new(mounts: &rows::Mounts) -> Self {
        Self {
            now: None,
            holders: mounts.holders.clone(),
        }
    }

    /// Take the elements of a new frame. A text that comes later can be the first that changes.
    pub fn follow(&mut self, fixed: &Widget, looks: &[Target]) {
        let same = |old: &Rc<RefCell<Vec<Owner>>>| {
            let old = old.borrow();
            old.iter().map(|(owner, _)| owner).eq(looks)
        };
        if self.now.as_ref().map_or(looks.is_empty(), same) {
            return;
        }
        let owners = self.now.get_or_insert_with(|| {
            let owners = Rc::<RefCell<Vec<Owner>>>::default();
            let read = owners.clone();
            fixed.connect_state_flags_changed(move |fixed, before| {
                pass(fixed, &read.borrow(), before, fixed.state_flags());
            });
            owners
        });
        let now = fixed.state_flags();
        pass(fixed, &owners.borrow(), now, Flags::empty());
        let next = looks.iter().map(|&owner| (owner, self.holders.of(owner)));
        owners.replace(next.collect());
        pass(fixed, &owners.borrow(), Flags::empty(), now);
    }
}

/// Give `owners` what changes in the states of the pointer over a fixed box. An owner keeps a state
/// until the last of its fixed boxes has lost it.
fn pass(fixed: &Widget, owners: &[Owner], before: Flags, now: Flags) {
    let changed = (before ^ now) & (Flags::PRELIGHT | Flags::ACTIVE);
    if changed.is_empty() {
        return;
    }
    let root = fixed.root();
    for (owner, holders) in owners {
        let widget = root
            .as_ref()
            .and_then(|root| named(root.upcast_ref(), *owner));
        let widget = widget.as_ref().map(front);
        for (flag, holders) in [Flags::PRELIGHT, Flags::ACTIVE].into_iter().zip(&holders.0) {
            if !changed.contains(flag) {
                continue;
            }
            let on = now.contains(flag);
            let count = holders.get();
            holders.set(if on {
                count + 1
            } else {
                count.saturating_sub(1)
            });
            match &widget {
                Some(widget) if on => widget.set_state_flags(flag, false),
                Some(widget) if holders.get() == 0 => widget.unset_state_flags(flag),
                _ => (),
            }
        }
    }
}

/// The class of a widget that took the focus after a key.
const KEYED: &str = "exact-keyed";
const KEYED_SELECTOR: &str = ".exact-keyed";

/// Whether the focus came to the widget by a key.
#[cfg(feature = "uniform")]
pub(in crate::desktop) fn keyed(widget: &Widget) -> bool {
    widget.has_css_class(KEYED)
}

/// GTK's focus indicator times out. Keep the app's look until the focus moves or a pointer presses.
pub(in crate::desktop) fn follow_focus(window: &gtk4::Window) {
    const NAME: &str = "exact-focus-origin";
    let present = window.observe_controllers();
    let mut present = present.iter::<glib::Object>().flatten();
    if present.any(|c| {
        let c = c.downcast::<gtk4::EventController>();
        c.is_ok_and(|c| c.name().as_deref() == Some(NAME))
    }) {
        return;
    }
    let keyed = Rc::new(Cell::new(false));
    let marked = Rc::new(glib::WeakRef::<Widget>::new());
    let mark = move |next: Option<Widget>| {
        if let Some(old) = marked.upgrade() {
            old.remove_css_class(KEYED);
        }
        if let Some(next) = &next {
            next.add_css_class(KEYED);
        }
        marked.set(next.as_ref());
    };
    let focus = mark.clone();
    let last = keyed.clone();
    window.connect_focus_widget_notify(move |window| {
        focus(gtk4::prelude::GtkWindowExt::focus(window).filter(|_| last.get()));
    });
    let events = gtk4::EventControllerLegacy::new();
    events.set_name(Some(NAME));
    events.set_propagation_phase(gtk4::PropagationPhase::Capture);
    events.connect_event(move |_, event| {
        use gdk::EventType::{ButtonPress, KeyPress, TouchBegin};
        match event.event_type() {
            KeyPress => {
                let key = event.downcast_ref::<gdk::KeyEvent>();
                keyed.set(keyed.get() || key.is_some_and(|key| !key.is_modifier()));
            }
            ButtonPress | TouchBegin => {
                if keyed.replace(false) {
                    mark(None);
                }
            }
            _ => (),
        }
        glib::Propagation::Proceed
    });
    window.add_controller(events);
}

/// The washes that libadwaita puts on an accent.
const ACCENT_STATES: &str = "
*:hover {background-image: image(alpha(currentColor, 0.1));}
*:active {background-image: image(alpha(currentColor, 0.2));}";

/// Give the widget its resting look and the one of each state.
/// `accented` is a face that hides what the theme shows under the pointer and while it is held.
pub(super) fn apply(
    background: &mut Background,
    w: &Widget,
    c: &Control,
    mut rest: String,
    accented: bool,
) {
    let drawn = drawn(c);
    if let Some(ink) = c.ink.filter(|_| inked(c) && !drawn) {
        write!(rest, " color: #{ink:08x};").unwrap();
    }
    let name = class(c.target.node);
    if c.hover.is_some() {
        w.add_css_class(&name);
    } else if w.has_css_class(&name) {
        w.remove_css_class(&name);
    }
    match c.hover.as_ref().filter(|h| h.has(!0)) {
        // The renderer shows the colors, and the widget has the place and what else is in it.
        Some(hover) if drawn => match hover.pose(fades(c)) {
            Some(pose) => background.style(w, pose.sheet(c, rest, false)),
            None => background.apply(w, rest),
        },
        Some(hover) => background.style(w, hover.sheet(c, rest, accented)),
        None if accented => background.style(w, format!("* {{{rest}}}{ACCENT_STATES}")),
        None => background.apply(w, rest),
    }
}

/// Whether the style sheet holds the colour of the text, because it can change.
pub(in crate::desktop) fn inked(c: &Control) -> bool {
    c.kind == Kind::Text && c.motion.is_some() || c.hover.as_ref().is_some_and(|h| h.inks())
}

/// Whether the style sheet holds the opacity, because a state changes it. The window's player has that
/// of a box that the uniform renderer draws, if a transition brings it there.
pub(in crate::desktop) fn fades(c: &Control) -> bool {
    #[cfg(feature = "uniform")]
    let eased = (c.motion.as_ref()).is_some_and(|m| drawn(c) && m.passes(Slot::Opacity));
    #[cfg(not(feature = "uniform"))]
    let eased = false;
    !eased && c.hover.as_ref().is_some_and(|h| h.fades())
}

/// The opacity of the widget itself.
pub(in crate::desktop) fn widget_opacity(c: &Control) -> f64 {
    if fades(c) {
        1.
    } else {
        c.meta.opacity.clamp(0., 1.).into()
    }
}

/// The element's `transition` for each property that a look changes.
fn transitions(motion: Option<&motion::Motion>) -> String {
    let Some(motion) = motion else {
        return "none".into();
    };
    let slots = [
        ("background-color", Some(Slot::BackgroundColor)),
        ("color", Some(Slot::Color)),
        ("opacity", Some(Slot::Opacity)),
        ("transform", Some(Slot::Scale)),
        // The sides of a border are inset shadows.
        ("box-shadow", None),
    ];
    let mut css = String::new();
    for (name, slot) in slots {
        let list = &motion.transitions().0;
        let row = list.iter().rev().find(|t| match slot {
            Some(slot) => t.property.covers(slot),
            None => {
                t.property == TransitionProperty::BorderColor
                    || t.property.covers(Slot::BorderTopColor)
            }
        });
        let Some(row) = row else { continue };
        let (duration, easing) = match &row.timing {
            TimingFunction::Easing(easing) => (row.duration, easing.clone()),
            TimingFunction::Spring(spring) => spring.easing(),
        };
        if duration + row.delay <= 0. {
            continue;
        }
        let comma = if css.is_empty() { "" } else { ", " };
        write!(
            css,
            "{comma}{name} {duration}s {} {}s",
            curve(&easing),
            row.delay
        )
        .unwrap();
    }
    if css.is_empty() {
        css.push_str("none");
    }
    css
}

/// GTK reads every CSS easing but `linear()`. Its nearest curve starts fast and settles.
fn curve(easing: &Easing) -> String {
    match easing {
        Easing::Linear => "linear".into(),
        Easing::Ease => "ease".into(),
        Easing::EaseIn => "ease-in".into(),
        Easing::EaseOut | Easing::PiecewiseLinear(_) => "ease-out".into(),
        Easing::EaseInOut => "ease-in-out".into(),
        Easing::CubicBezier { x1, y1, x2, y2 } => format!("cubic-bezier({x1}, {y1}, {x2}, {y2})"),
        Easing::Steps { count, position } => {
            let side = if *position == StepPosition::JumpStart {
                "start"
            } else {
                "end"
            };
            format!("steps({count}, {side})")
        }
    }
}
