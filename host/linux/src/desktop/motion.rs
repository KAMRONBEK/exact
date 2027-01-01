//! Play `transition` and `animation` on the window's frame clock. A step moves the widget
//! that layout has placed, so it draws again and takes the pointer there without a layout.
use super::*;
use exact_core_engine::{MotionStyle, TerminalCompanion, TimelineStyle};
use exact_core_plan::paint::Calculation;
use exact_motion::transform::{invert, Affine, TransformList, IDENTITY};
use exact_motion::{
    engine::TransformTrack, named_drag, Animations, Change, Engine, NamedTimeline,
    Property as Slot, Transitions, Value,
};
use gtk4::graphene::Point;
use std::fmt::Write;
use std::rc::Weak;

use crate::host::motion_ends::{tracks, Ends, Tracks};

#[cfg(feature = "uniform")]
mod drawn;
mod start;
mod turn;
pub(super) use start::{zero, Clock};
use start::{Follow, Timeline};
use turn::Place;

/// The values a box is styled with, and how it comes to them.
#[derive(Clone, PartialEq)]
pub(super) struct Motion {
    translate: Value,
    calculation: Calculation,
    scale: Value,
    degrees: f64,
    /// Its own `visibility`, `None` when it takes that of `within`.
    visible: Option<bool>,
    /// In an app that nests, the nearest element around it that can have a `visibility`.
    nest: Option<Box<Option<Element>>>,
    /// `None` where neither the box nor its keyframes have a `transform`.
    list: Option<TransformList>,
    /// From the center: pixels across and down, then percentages of the box.
    origin: [f32; 4],
    transitions: Transitions,
    skip: bool,
    animations: Animations,
    exit: Animations,
    timeline: Timeline,
    /// Only for an element with an exit.
    place: Option<Box<Place>>,
}

/// A node of the scene and its generation.
pub(super) type Element = (u32, u32);

/// The element around `node` that its exit needs. A list has an item of its own around each
/// row, and it goes with the row.
fn around(
    scene: &exact_scene::Snapshot,
    companion: &exact_core_engine::TerminalCompanion,
    node: u32,
) -> Option<Element> {
    let id = scene.parent(node)?;
    let mut around = scene.item(id)?;
    let style = companion.nodes.get(&id).and_then(|m| m.motion.as_ref());
    let exit = style.and_then(|m| m.exit.as_deref());
    if scene.role(id) == Some(exact_scene::Role::Listitem)
        && around.children == [node]
        && exit.is_none_or(|list| list == "none")
    {
        around = scene.item(scene.parent(id)?)?;
    }
    Some((around.node.node, around.node.generation))
}

impl Motion {
    /// A box that plays nothing and only shows or hides.
    pub fn still(visible: Option<bool>) -> Self {
        Self {
            translate: Value::ZERO,
            calculation: Default::default(),
            scale: Value::new(1., 1.),
            degrees: 0.,
            visible,
            nest: None,
            list: None,
            origin: [0.; 4],
            transitions: Transitions::NONE,
            skip: false,
            animations: Animations::NONE,
            exit: Animations::NONE,
            timeline: Timeline::Frame,
            place: None,
        }
    }

    pub fn inside(mut self: Box<Self>, within: Option<Element>, nests: bool) -> Box<Self> {
        self.nest = nests.then(|| Box::new(within));
        self
    }

    pub fn scale(&self) -> [f64; 2] {
        [self.scale.x, self.scale.y]
    }

    /// Note where the element stands, if it has an exit.
    pub fn place(
        mut self: Box<Self>,
        scene: &exact_scene::Snapshot,
        companion: &exact_core_engine::TerminalCompanion,
        node: u32,
        address: impl FnOnce() -> Option<Vec<u8>>,
    ) -> Box<Self> {
        if !self.exit.0.is_empty() {
            let around = around(scene, companion, node);
            self.place = around.map(|around| {
                Box::new(Place {
                    around,
                    address: address(),
                })
            });
        }
        self
    }

    pub fn around(&self) -> Option<Element> {
        self.place.as_ref().map(|place| place.around)
    }

    pub fn transitions(&self) -> &Transitions {
        &self.transitions
    }

    #[cfg(test)]
    pub fn timeline(&self) -> Option<NamedTimeline> {
        self.timeline.drag().map(Follow::binding)
    }

    pub fn read(
        style: MotionStyle,
        plan: &exact_plan::Plan,
        scene: &exact_scene::Snapshot,
        companion: &TerminalCompanion,
        node: u32,
        skip: bool,
        zero: Clock,
    ) -> Result<Box<Self>, String> {
        let timeline = style.timeline.as_deref();
        let follows = timeline.and_then(|t| Follow::read(scene, companion, node, t));
        let [x, y, across, down] = style.translate.map(f64::from);
        let [wide, high] = style.scale.map(f64::from);
        // GTK also uses the declared timing for later hover and focus changes.
        let transitions = style
            .transition
            .as_deref()
            .map(Transitions::parse)
            .transpose()
            .map_err(|e| e.to_string())?
            .unwrap_or(Transitions::NONE);
        let list = |text: Option<&str>| {
            let Some(text) = text else {
                return Ok(Animations::NONE);
            };
            exact_core_plan::named_animations(plan, text)
                .ok_or_else(|| format!("Linux cannot read the animation {text:?}"))
        };
        let animations = list(style.animation.as_deref())?;
        let exit = list(style.exit.as_deref())?;
        let listed = style.list.map(|text| {
            TransformList::parse(&text)
                .ok_or_else(|| format!("Linux cannot read the transform {text:?}"))
        });
        let mut played = animations.0.iter();
        // The element can come back from another exit, which moved it.
        let moved = !exit.0.is_empty() || played.any(|a| a.keyframes.transforms().next().is_some());
        Ok(Box::new(Self {
            list: listed.transpose()?.or(moved.then(TransformList::default)),
            origin: style.origin,
            translate: Value::four(x, y, across, down),
            calculation: style.calculation,
            scale: Value::new(wide, high),
            degrees: style.degrees.into(),
            visible: style.visible,
            nest: None,
            transitions,
            skip,
            animations,
            place: None,
            exit,
            timeline: match (follows, style.start) {
                (Some(drag), _) => Timeline::Drag(drag),
                (_, Some(at)) => Timeline::Session { at, zero },
                _ => Timeline::Frame,
            },
        }))
    }
}

/// Only a presenter with the motion runner links the player.
pub(super) trait Play {
    /// Take the box's new values, and draw it where it is on the way there.
    fn place(&self, c: &Control, widget: &Widget);
    /// Whether the widget shows this box and its `visibility` hides it now, with all that it holds.
    fn hides(&self, target: Target, widget: &Widget) -> bool;
    /// Take the dialog's new opacity, and draw its card on the way there.
    fn fade(&self, dialog: &worker::Modal, card: &Widget);
    /// These elements are gone, and every exit inside them with them.
    fn lose(&self, gone: &[Element]);
    /// Whether the box plays an exit now that its element is gone.
    fn exits(&self, target: Target) -> bool;
    /// Play it. `root` is the box, or what a list has around it. It takes no input and stays over
    /// its siblings, with all `parts` in it.
    fn leave(&self, target: Target, root: Widget, parts: Vec<Native>);
    /// These menus are open, and each hides with the boxes around it.
    fn lift(&self, menus: Vec<Lifted>, widgets: &HashMap<Target, Native>);
    /// Every box of the frame is placed. It shows this revision.
    fn commit(&self, revision: u64);
    /// Tell the app when what the last frame started on each element has ended. Each ticket comes
    /// with its element.
    fn follow(&self, motions: Vec<(u32, u32)>);
    /// What a gesture calls with the translation it gives its element, also when it ends.
    fn dragged(&self) -> Dragged;
    /// What the uniform renderer asks for what boxes have on the way to what the page has.
    #[cfg(feature = "uniform")]
    fn plays(&self) -> Rc<dyn uniform::Plays>;
}

pub(super) type Dragged = Rc<dyn Fn(Target, [f64; 2], f64)>;

/// An open menu. The window lifts it out of the boxes around it, which can still hide it.
pub(super) struct Lifted {
    root: Target,
    /// Each of these boxes, and whether its style shows it.
    around: Vec<(u64, Option<bool>)>,
}

impl Lifted {
    pub fn read(surface: &backend::Surface<'_>, visit: u64) -> Vec<Self> {
        let (scene, companion) = (surface.view.snapshot, surface.view.companion);
        let menus = surface.view.menus.into_iter();
        let open = menus.flat_map(|m| m.stack.iter().chain(m.hint.as_deref()));
        open.filter_map(|b| {
            let around = companion.hiders(scene, b.root.node).filter_map(|id| {
                let style = companion.node(id)?.motion.as_ref()?;
                let generation = scene.item(id)?.node.generation;
                Some((numbered(generation, id), style.visible))
            });
            let around: Vec<_> = around.collect();
            let root = Target {
                visit,
                node: b.root.node,
                generation: b.root.generation,
            };
            (!around.is_empty()).then_some(Self { root, around })
        })
        .collect()
    }
}

/// The widget of a menu that its `visibility` or a box around it can hide.
struct Veiled {
    key: u64,
    widget: Widget,
    /// The GTK popover around a hint, which draws a surface of its own.
    surface: Option<Widget>,
    around: Vec<(u64, Option<bool>)>,
    /// The app keeps it from a screen reader, also while it is visible.
    unread: bool,
}

impl Veiled {
    /// A frame gives the widget its state again, so what is hidden hides again after each.
    fn hide(&self, hidden: bool) {
        // A menu that its keyframes hid while it was hidden here gets no focus back from them.
        if hidden || !self.widget.is_child_visible() || !self.widget.can_focus() {
            self.widget.set_child_visible(!hidden);
            self.widget.set_can_focus(!hidden);
            let state = gtk4::accessible::State::Hidden(hidden || self.unread);
            native::spoken(&self.widget).update_state(&[state]);
        }
        self.surface(hidden);
    }

    fn surface(&self, hidden: bool) {
        if let Some(surface) = &self.surface {
            surface.set_opacity(if hidden { 0. } else { 1. });
            surface.update_state(&[gtk4::accessible::State::Hidden(hidden)]);
        }
    }
}

pub(super) struct Moved {
    widget: Widget,
    size: (i32, i32),
    calculation: Calculation,
    animations: Animations,
    timeline: Timeline,
    paint: exact_scene::Paint,
    shown: [Value; 6],
    /// The color at rest of the text that the widget shows.
    ink: Option<Value>,
    list: Option<TransformTrack>,
    /// The matrix of the list that is drawn.
    matrix: Affine,
    origin: [f32; 4],
    /// The opacity and the scale at rest that the style sheet draws, because they change under
    /// the pointer.
    styled: [Option<Value>; 2],
    /// Where the states of elements put what the player brings there.
    #[cfg(feature = "uniform")]
    stated: Vec<uniform::End>,
    /// The opacity at rest.
    #[cfg(feature = "uniform")]
    opacity: Value,
    cover: native::Background,
    /// The `can-focus` that the widget gets back when its `visibility` no longer hides it.
    hidden: Option<bool>,
    /// Set in an app where something can show inside a hidden element.
    nest: Option<Box<Nest>>,
    /// The app keeps it from a screen reader, also while it is visible.
    unread: bool,
    /// GTK last placed the widget away from its layout.
    posed: Cell<bool>,
    /// The uniform renderer draws the box, and the widget shows nothing itself.
    drawn: bool,
    kept: bool,
    exit: Animations,
    place: Option<Box<Place>>,
    /// This frame is the first that has it.
    new: bool,
    leaving: Option<Box<Leaving>>,
}

/// `State::veil` decides whether such a box is `hidden` or `hollow`.
struct Nest {
    /// What its `visibility` is now.
    visible: bool,
    /// The box that it takes its `visibility` from.
    heir: Option<u64>,
    /// Set on a plain box.
    shell: Option<Shell>,
}

/// What a hidden box loses while something in it still shows: its own look, its place under the
/// pointer, the focus and its name.
struct Shell {
    hollow: bool,
    name: String,
    focusable: bool,
}

struct Leaving {
    #[allow(dead_code, reason = "a provider view goes blank with its record")]
    parts: Vec<Native>,
    root: Widget,
    /// Where the layout had the root.
    place: gsk::Transform,
}

/// What a box looks like at rest, apart from what its `Motion` holds.
struct Look {
    size: (i32, i32),
    paint: exact_scene::Paint,
    opacity: Value,
    /// The color of a text.
    ink: Option<Value>,
    styled: [Option<Value>; 2],
    dark: bool,
    unread: bool,
    shell: Option<Shell>,
    drawn: bool,
}

impl Look {
    fn opacity(value: f32) -> Value {
        Value::scalar(value.clamp(0., 1.).into())
    }
}

fn key(target: Target) -> u64 {
    numbered(target.generation, target.node)
}

fn numbered(generation: u32, node: u32) -> u64 {
    u64::from(generation) << 32 | u64::from(node)
}

const SLOTS: [Slot; 7] = [
    Slot::Opacity,
    Slot::Translate,
    Slot::Scale,
    Slot::Rotate,
    Slot::BackgroundColor,
    Slot::Color,
    Slot::Visibility,
];

fn colour(rgba: u32) -> Value {
    let [r, g, b, a] = rgba.to_be_bytes();
    Value::rgba8(r, g, b, a)
}

/// The color that a text without one of its own takes from the box around it.
#[allow(deprecated)]
fn inherited(c: &Control, widget: &Widget) -> u32 {
    let Some(around) = widget.parent() else {
        return c.palette.canvas_text();
    };
    let ink = around.style_context().color();
    let parts = [ink.red(), ink.green(), ink.blue(), ink.alpha()];
    u32::from_be_bytes(parts.map(|part| (part * 255.).round() as u8))
}

impl Moved {
    fn within(&self, boxes: &[Widget]) -> bool {
        boxes
            .iter()
            .any(|b| self.widget == *b || self.widget.is_ancestor(b))
    }

    fn show(&mut self, slot: Slot, value: Value) {
        if slot == Slot::Visibility {
            let visible = value != Value::ZERO;
            match &mut self.nest {
                Some(nest) => nest.visible = visible,
                None => self.hide(!visible),
            }
            return;
        }
        let Some(at) = SLOTS.iter().position(|s| *s == slot) else {
            return;
        };
        self.shown[at] = value;
        match slot {
            Slot::Opacity => {
                let shown = if self.styled[0] == Some(value) {
                    1.
                } else {
                    value.x
                };
                self.widget.set_opacity(shown.clamp(0., 1.));
                self.recover();
            }
            Slot::BackgroundColor | Slot::Color => self.recover(),
            Slot::Scale => {
                self.reveal();
                self.recover();
            }
            _ => {}
        }
    }

    /// GTK can focus and read out a widget that it does not draw.
    fn hide(&mut self, hidden: bool) {
        if self.hidden.is_some() == hidden {
            return;
        }
        let can = self.hidden.take().unwrap_or_else(|| {
            self.hidden = Some(self.widget.can_focus());
            false
        });
        self.reveal();
        if self.leaving.is_none() {
            self.take_focus(can);
            let state = gtk4::accessible::State::Hidden(hidden || self.unread);
            native::spoken(&self.widget).update_state(&[state]);
        }
    }

    fn visible(&self) -> bool {
        (self.nest.as_ref()).map_or(self.hidden.is_none(), |nest| nest.visible)
    }

    fn shell(&self) -> Option<&Shell> {
        self.nest.as_ref()?.shell.as_ref()
    }

    /// Take away what the box itself shows, or give it back. A frame that has `placed` the box has
    /// given its widget the name and the focus again.
    fn empty(&mut self, hollow: bool, placed: bool) {
        let shell = self.nest.as_mut().and_then(|nest| nest.shell.as_mut());
        let Some(shell) = shell else { return };
        if hollow == shell.hollow && !(hollow && placed) {
            return;
        }
        shell.hollow = hollow;
        native::hollow(&self.widget, hollow);
        if hollow || !placed {
            let name = if hollow { "" } else { &shell.name };
            native::take_name(&self.widget, hollow, name, shell.focusable);
        }
        self.recover();
    }

    /// A label sets its own `can-focus`, and Tab passes over one that is not drawn.
    fn take_focus(&self, can: bool) {
        if !self.widget.is::<gtk4::Label>() {
            self.widget.set_can_focus(can);
        }
    }

    /// GTK still picks a box that its transform leaves no area.
    fn reveal(&self) {
        let scale = self.scale();
        let seen = self.hidden.is_none()
            && scale.x != 0.
            && scale.y != 0.
            && invert(self.matrix).is_some();
        self.widget.set_child_visible(seen);
    }

    /// Take the list that plays now. Returns whether it changed.
    fn turn(&mut self, engine: &Engine, key: u64) -> bool {
        let Some(track) = &self.list else {
            return false;
        };
        let matrix = track.sample(engine, key).matrix();
        if matrix == self.matrix {
            return false;
        }
        self.matrix = matrix;
        self.reveal();
        true
    }

    /// Draw over the widget's style sheet what is on the way to it.
    fn recover(&mut self) {
        let [opacity, _, scale, _, colour, ink] = self.shown;
        let fill = u32::from_be_bytes(colour.to_rgba8());
        let mut cover = String::new();
        if fill != self.paint.background_light && !self.drawn {
            write!(cover, "background: #{fill:08x};").unwrap();
            // A box at rest without a fill has no corners of its own.
            native::push_radii(&mut cover, &self.paint);
        }
        if self
            .ink
            .is_some_and(|rest| rest.to_rgba8() != ink.to_rgba8())
            && !self.drawn
        {
            let ink = u32::from_be_bytes(ink.to_rgba8());
            write!(cover, "color: #{ink:08x};").unwrap();
        }
        let [faded, scaled] = self.styled;
        if faded.is_some_and(|rest| rest != opacity) {
            cover.push_str("opacity: 1;");
        }
        if scaled.is_some_and(|rest| rest != scale) {
            cover.push_str("transform: none;");
        }
        if self.shell().is_some_and(|s| s.hollow) {
            cover.push_str("background: none; box-shadow: none; border-color: transparent; outline-color: transparent;");
        }
        if !cover.is_empty() {
            cover.push_str("transition: none;");
        }
        self.cover.cover(native::front(&self.widget), cover);
    }

    /// The scale that the style sheet does not draw.
    fn scale(&self) -> Value {
        if self.styled[1] == Some(self.shown[2]) {
            Value::new(1., 1.)
        } else {
            self.shown[2]
        }
    }

    fn rests(&self) -> bool {
        [self.shown[1], self.scale(), self.shown[3]]
            == [Value::ZERO, Value::new(1., 1.), Value::ZERO]
            && self.matrix == IDENTITY
    }

    /// GTK draws and picks with the transform of the last allocation.
    #[allow(deprecated)]
    fn pose(&self) {
        let rests = self.rests() && self.leaving.is_none();
        if rests && !self.posed.get() {
            return;
        }
        self.posed.set(!rests);
        let w = &self.widget;
        let Some(parent) = w.parent().and_downcast::<Fixed>() else {
            return;
        };
        let [_, by, _, turn, ..] = self.shown;
        let scale = self.scale();
        let (wide, high) = (self.size.0 as f32, self.size.1 as f32);
        let part =
            |pixels: f64, percent: f64, side: f32| pixels as f32 + percent as f32 / 100. * side;
        let [x, y, across, down] = self.origin.map(f64::from);
        let origin = [part(x, across + 50., wide), part(y, down + 50., high)];
        let mut placed = parent.child_transform(w).unwrap_or_default();
        if let Some(Leaving { root, place, .. }) = self.leaving.as_deref() {
            if root == w {
                placed = place.clone();
            } else {
                let (width, height) = (root.allocated_width(), root.allocated_height());
                root.allocate(width, height, -1, Some(place.clone()));
            }
        }
        let transform = placed
            .translate(&Point::new(
                part(by.x, by.z, wide) + origin[0],
                part(by.y, by.w, high) + origin[1],
            ))
            .rotate(turn.x as f32)
            .scale(scale.x as f32, scale.y as f32);
        let transform = turned(transform, self.matrix);
        let transform = transform.translate(&Point::new(-origin[0], -origin[1]));
        let (width, height) = (w.allocated_width(), w.allocated_height());
        w.allocate(width, height, w.allocated_baseline(), Some(transform));
        parent.queue_draw();
    }
}

/// Adds a matrix to a transform.
pub(super) fn turned(at: gsk::Transform, matrix: Affine) -> gsk::Transform {
    let [a, b, c, d, x, y] = matrix;
    let area = a * d - b * c;
    // `reveal` hides a box without an area.
    if matrix == IDENTITY || area == 0. {
        return at;
    }
    let (angle, wide) = (b.atan2(a), a.hypot(b));
    // GTK draws these sharp, and a bare matrix through a texture.
    at.translate(&Point::new(x, y))
        .rotate(angle.to_degrees())
        .skew(((a * c + b * d) / area).atan().to_degrees(), 0.)
        .scale(wide, area / wide)
}

struct State {
    engine: Engine,
    boxes: HashMap<u64, Moved>,
    /// The session clock has already advanced the engine for this batch of boxes.
    sampled: bool,
    /// The dragged elements that an animation follows.
    sources: std::collections::HashSet<u64>,
    menus: Vec<Veiled>,
    still: bool,
    /// Only for an app with an action that awaits a motion.
    ends: Option<Box<(Sender<Action>, Ends)>>,
    /// A test steps the clock itself.
    #[cfg(test)]
    now: Option<Clock>,
}

/// What the box plays now.
fn played(engine: &Engine, boxes: &HashMap<u64, Moved>, key: u64) -> Tracks {
    let moved = boxes.get(&key);
    moved.map_or_else(Tracks::default, |m| {
        tracks(engine, key, &SLOTS, m.list.as_ref())
    })
}

impl State {
    fn drag(&mut self, source: u64, [x, y]: [f64; 2]) {
        let (property, value) = (Slot::Translate, Value::new(x, y));
        let _ = self.engine.observe(Change {
            node: source,
            property,
            value,
            velocity: None,
        });
        let _ = self.engine.snap(source, property, value);
    }

    /// Draw what changed, and return whether a box is away from its layout.
    fn draw(&mut self) -> bool {
        let mut moved = false;
        for value in self.engine.frame() {
            if let Some(shown) = self.boxes.get_mut(&value.node) {
                shown.show(value.property, value.value);
                moved |= shown.posed.get() || !shown.rests();
            }
        }
        for (key, shown) in &mut self.boxes {
            moved |= shown.turn(&self.engine, *key);
        }
        moved
    }

    /// Pass each change of `visibility` on to the boxes that inherit it. One with a transition of
    /// its own starts it `now`, as a browser does. A new state of the app has no `now`, and starts
    /// it with the next frame.
    fn inherit(&mut self, now: Option<f64>) {
        loop {
            let State { engine, boxes, .. } = self;
            let heirs = boxes.iter().filter_map(|(key, m)| {
                let around = boxes.get(&m.nest.as_ref()?.heir?);
                let visible = around.is_none_or(Moved::visible);
                let value = Value::scalar(f64::from(visible));
                (engine.target(*key, Slot::Visibility) != Some(value)).then_some((*key, value))
            });
            let heirs: Vec<_> = heirs.collect();
            if heirs.is_empty() {
                break;
            }
            let played: Vec<_> = heirs.iter().map(|(key, _)| self.tracks(*key)).collect();
            let engine = &mut self.engine;
            for &(node, value) in &heirs {
                let _ = engine.observe(Change {
                    node,
                    property: Slot::Visibility,
                    value,
                    velocity: None,
                });
            }
            if let Some(now) = now {
                let _ = engine.present_frame(now).and_then(|_| engine.advance(now));
            }
            for ((key, _), played) in heirs.into_iter().zip(played) {
                let value = self.engine.sampled_value(key, Slot::Visibility);
                if let Some((value, moved)) = value.zip(self.boxes.get_mut(&key)) {
                    moved.show(Slot::Visibility, value);
                }
                self.changed(key, played);
            }
        }
        self.veil(now.is_none());
        self.veil_menus();
    }

    /// Hide each box that its `visibility` hides. A plain box with something in it that still
    /// shows stays, empty. Anything else goes with all that it holds.
    fn veil(&mut self, placed: bool) {
        let nested = |m: &&Moved| m.nest.is_some();
        let hidden = self.boxes.values().filter(nested).filter(|m| !m.visible());
        let hidden: HashMap<_, _> = hidden
            .map(|m| (m.widget.clone(), m.shell().is_some()))
            .collect();
        let mut kept = std::collections::HashSet::new();
        let shown = self.boxes.values().filter(nested).filter(|m| m.visible());
        for moved in shown.filter(|_| !hidden.is_empty()) {
            let around = std::iter::successors(moved.widget.parent(), |w| w.parent());
            let around: Vec<_> = around.filter(|w| hidden.contains_key(w)).collect();
            if around.iter().all(|w| hidden[w]) {
                kept.extend(around);
            }
        }
        for moved in self.boxes.values_mut().filter(|m| m.nest.is_some()) {
            let hollow = kept.contains(&moved.widget);
            moved.hide(!moved.visible() && !hollow);
            moved.empty(hollow, placed);
        }
    }

    /// Hide each menu that a box around it hides now. The style answers for a box without a record.
    fn veil_menus(&self) {
        for menu in &self.menus {
            // `veil` has hidden or emptied a menu that nests.
            if (self.boxes.get(&menu.key)).is_some_and(|m| m.nest.is_some()) {
                menu.surface(!menu.widget.is_child_visible());
                continue;
            }
            // A nested box already carries the visibility it inherits, even when hollow.
            let visible = menu.around.iter().find_map(|(key, style)| {
                let Some(moved) = self.boxes.get(key) else {
                    return *style;
                };
                (moved.nest.is_some() || style.is_some() || !moved.visible())
                    .then(|| moved.visible())
            });
            menu.hide(visible == Some(false));
        }
    }

    fn show(&mut self, key: u64) {
        let Some(moved) = self.boxes.get_mut(&key) else {
            return;
        };
        for slot in SLOTS {
            if let Some(value) = self.engine.sampled_value(key, slot) {
                moved.show(slot, value);
            }
        }
        moved.turn(&self.engine, key);
    }

    /// What the box plays, if an action can await it.
    fn tracks(&self, key: u64) -> Tracks {
        match self.ends {
            Some(_) => played(&self.engine, &self.boxes, key),
            None => Tracks::default(),
        }
    }

    /// Note what a change of the box started or took over.
    fn changed(&mut self, key: u64, before: Tracks) {
        let after = self.tracks(key);
        if let Some(ends) = &mut self.ends {
            ends.1.change(key, before, after);
        }
    }

    fn report(&mut self) {
        if let Some(ends) = &mut self.ends {
            let (engine, boxes) = (&self.engine, &self.boxes);
            for ended in ends.1.report(|key| played(engine, boxes, key)) {
                let _ = ends.0.send(Action::Moved(ended));
            }
        }
    }

    /// When the list of a box can change next.
    fn next_turn(&self) -> Option<f64> {
        let boxes = self.boxes.iter();
        let next = boxes.filter_map(|(key, m)| m.list.as_ref()?.next_change(&self.engine, *key));
        next.reduce(f64::min)
    }

    /// Take out the boxes whose exit is over, and what is inside them.
    fn release(&mut self, over: impl Fn(&Engine, u64, &Moved) -> bool) -> Vec<Moved> {
        let State { engine, boxes, .. } = self;
        let gone: Vec<_> = boxes
            .iter()
            .filter(|(key, m)| over(engine, **key, m))
            .filter_map(|(_, m)| Some(m.leaving.as_ref()?.root.clone()))
            .collect();
        if gone.is_empty() {
            return Vec::new();
        }
        let out = boxes.extract_if(|_, moved| moved.within(&gone));
        out.map(|(key, moved)| {
            engine.remove(key);
            moved
        })
        .collect()
    }
}

/// The player is not borrowed here: a widget that goes can call back.
fn discard(gone: Vec<Moved>) {
    for left in gone.iter().filter_map(|m| m.leaving.as_ref()) {
        if let Some(parent) = left.root.parent().and_downcast::<Fixed>() {
            parent.remove(&left.root);
        }
    }
}

pub(super) struct Player {
    window: glib::WeakRef<Window>,
    groups: Rc<groups::Groups>,
    state: RefCell<State>,
    tick: Cell<Option<gtk4::TickCallbackId>>,
    wake: Cell<Option<glib::SourceId>>,
    /// A test steps the clock itself.
    #[cfg(test)]
    pub(super) held: Cell<bool>,
    settings: Cell<Option<(gtk4::Settings, glib::SignalHandlerId)>>,
}

/// With a sender, the player tells the app when a motion that an action awaits has ended.
pub(super) type Install = fn(&Window, Rc<groups::Groups>, Option<Sender<Action>>) -> Box<dyn Play>;

pub(super) fn install(
    window: &Window,
    groups: Rc<groups::Groups>,
    ends: Option<Sender<Action>>,
) -> Box<dyn Play> {
    Box::new(player(window, groups, ends))
}

pub(super) fn player(
    window: &Window,
    groups: Rc<groups::Groups>,
    ends: Option<Sender<Action>>,
) -> Rc<Player> {
    let settings = window.settings();
    let mut engine = Engine::new();
    engine
        .set_start_on_frame(true, 0.)
        .expect("zero is a finite time");
    let still = !settings.is_gtk_enable_animations();
    engine.set_still(still);
    let player = Rc::new(Player {
        window: window.downgrade(),
        groups,
        state: RefCell::new(State {
            engine,
            boxes: HashMap::new(),
            sampled: false,
            sources: Default::default(),
            menus: Vec::new(),
            still,
            ends: ends.map(|input| Box::new((input, Ends::default()))),
            #[cfg(test)]
            now: None,
        }),
        tick: Cell::default(),
        wake: Cell::default(),
        #[cfg(test)]
        held: Cell::default(),
        settings: Cell::default(),
    });
    let on = |act: fn(&Rc<Player>)| {
        let weak = Rc::downgrade(&player);
        move || {
            if let Some(player) = Weak::upgrade(&weak) {
                act(&player);
            }
        }
    };
    let setting = on(Player::settle);
    let (shown, hidden) = (on(Player::run), on(Player::stop));
    window.connect_map(move |_| shown());
    window.connect_unmap(move |_| hidden());
    let changed = settings.connect_gtk_enable_animations_notify(move |_| setting());
    player.settings.set(Some((settings, changed)));
    // The window has a clock once it is realized, and GTK gives it its own handlers first.
    let watch = {
        let weak = Rc::downgrade(&player);
        move |window: &Window| {
            let Some(clock) = window.frame_clock() else {
                return;
            };
            let pose = weak.clone();
            clock.connect_local("layout", true, move |_| {
                pose.upgrade()?.pose();
                None
            });
        }
    };
    if window.is_realized() {
        watch(window);
    } else {
        window.connect_realize(watch);
    }
    player
}

impl Player {
    fn pose(&self) {
        self.state.borrow().boxes.values().for_each(Moved::pose);
    }

    /// Draw what moves at `now`, in seconds. Returns when it changes next.
    pub(super) fn step(&self, now: f64) -> Option<f64> {
        let mut borrowed = self.state.borrow_mut();
        let state = &mut *borrowed;
        let now = now.max(state.engine.now());
        state.engine.present_frame(now).ok()?;
        state.engine.advance(now).ok()?;
        for track in state.boxes.values_mut().filter_map(|m| m.list.as_mut()) {
            track.present(&state.engine);
        }
        // The stage of the uniform renderer looks after each layout for what has changed.
        if state.draw() || cfg!(feature = "uniform") {
            self.request_pose();
        }
        state.inherit(Some(now));
        let end = |engine: &Engine, key, m: &Moved| engine.exit_end(key, m.exit.0.len());
        let gone = state.release(|engine, key, m| end(engine, key, m).is_some_and(|at| at <= now));
        state.report();
        let leaving = state.boxes.iter().filter(|(_, m)| m.leaving.is_some());
        let ends = leaving.filter_map(|(key, m)| end(&state.engine, *key, m));
        let changes = state
            .engine
            .next_change()
            .into_iter()
            .chain(state.next_turn())
            .chain(state.ends.as_ref().and_then(|e| e.1.next(&state.engine)));
        let next = ends.chain(changes).reduce(f64::min);
        drop(borrowed);
        discard(gone);
        self.let_go();
        next
    }

    /// The animations that follow this element go where its drag is, without the clock.
    #[cfg(test)]
    pub(super) fn drag(&self, source: Target, translation: [f64; 2]) {
        self.drag_at(source, translation, 0.);
    }

    fn drag_at(&self, source: Target, translation: [f64; 2], percent: f64) {
        let source = key(source);
        let mut state = self.state.borrow_mut();
        if !state.sources.contains(&source) {
            return;
        }
        state.engine.set_swipe_percent(source, percent);
        state.drag(source, translation);
        if state.draw() {
            self.request_pose();
        }
        let now = state.engine.now();
        state.inherit(Some(now));
        drop(state);
        self.let_go();
    }

    /// What hides between two frames of the page cannot keep the focus.
    fn let_go(&self) {
        if let Some(window) = self.window.upgrade() {
            self.groups.let_go(&window, window.is_active());
        }
    }

    #[cfg(test)]
    pub(super) fn ticks(&self) -> bool {
        let tick = self.tick.take();
        let ticks = tick.is_some();
        self.tick.set(tick);
        ticks
    }

    #[cfg(test)]
    pub(super) fn idle(&self) -> bool {
        let wake = self.wake.take();
        let sleeps = wake.is_some();
        self.wake.set(wake);
        !sleeps && !self.ticks()
    }

    fn request_pose(&self) {
        if let Some(clock) = self.window.upgrade().and_then(|w| w.frame_clock()) {
            clock.request_phase(gdk::FrameClockPhase::LAYOUT);
        }
    }

    fn stop(self: &Rc<Self>) {
        if let Some(tick) = self.tick.take() {
            tick.remove();
        }
        if let Some(wake) = self.wake.take() {
            wake.remove();
        }
    }

    fn run(self: &Rc<Self>) {
        self.stop();
        #[cfg(test)]
        if self.held.get() {
            return;
        }
        let window = self.window.upgrade().filter(|w| w.is_mapped());
        // The engine rests while keyframes without a property play. Their box still has to go.
        let busy = {
            let state = self.state.borrow();
            !state.engine.quiescent()
                || state.boxes.values().any(|m| m.leaving.is_some())
                || state.next_turn().is_some()
                || state.ends.as_ref().is_some_and(|e| e.1.waits())
        };
        let Some(window) = window.filter(|_| busy) else {
            return;
        };
        let weak = Rc::downgrade(self);
        let tick = window.add_tick_callback(move |_, clock| {
            let Some(player) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let now = clock.frame_time() as f64 / 1e6;
            match player.step(now) {
                Some(next) if next <= now => return glib::ControlFlow::Continue,
                Some(next) => player.sleep(next - now),
                None => {}
            }
            player.tick.take();
            glib::ControlFlow::Break
        });
        self.tick.set(Some(tick));
    }

    /// A delay and the hold between two steps need no frames.
    fn sleep(self: &Rc<Self>, seconds: f64) {
        let weak = Rc::downgrade(self);
        let wait = std::time::Duration::from_secs_f64(seconds.min(3600.));
        let wake = glib::timeout_add_local_once(wait, move || {
            if let Some(player) = weak.upgrade() {
                player.wake.take();
                player.run();
            }
        });
        self.wake.set(Some(wake));
    }

    /// The person turned animations off or on.
    fn settle(self: &Rc<Self>) {
        let mut state = self.state.borrow_mut();
        let Some(window) = self.window.upgrade() else {
            return;
        };
        state.still = !window.settings().is_gtk_enable_animations();
        let still = state.still;
        state.engine.set_still(still);
        let gone = state.release(|_, _, _| still);
        let live = state.boxes.iter().filter(|(_, m)| m.leaving.is_none());
        let keys: Vec<_> = live.map(|(key, _)| *key).collect();
        for key in keys {
            let slots = SLOTS.into_iter();
            #[cfg(feature = "uniform")]
            let slots = slots.chain(uniform::SIDES);
            for slot in slots {
                if let Some(target) = state.engine.target(key, slot).filter(|_| still) {
                    let _ = state.engine.snap(key, slot, target);
                }
            }
            let track = state.boxes.get_mut(&key).and_then(|m| m.list.as_mut());
            if let Some(track) = track.filter(|_| still) {
                track.snap();
            }
            state.animate(key, false);
            state.show(key);
        }
        state.finish_sample();
        let now = state.engine.now();
        state.inherit(Some(now));
        state.report();
        drop(state);
        discard(gone);
        self.let_go();
        self.commit_poses();
    }

    fn commit_poses(self: &Rc<Self>) {
        self.request_pose();
        self.run();
    }

    fn take(&self, target: Target, motion: &Motion, widget: &Widget, look: Look) {
        let Look {
            size,
            paint,
            opacity,
            ink,
            styled,
            dark,
            unread,
            mut shell,
            drawn,
        } = look;
        let key = key(target);
        let mut borrowed = self.state.borrow_mut();
        let state = &mut *borrowed;
        let played = state.tracks(key);
        let before = state.boxes.remove(&key);
        let new = before.is_none();
        let restart = before
            .as_ref()
            .is_none_or(|m| m.timeline != motion.timeline);
        let mut before = before.filter(|m| m.widget == *widget);
        let track = before.as_mut().and_then(|m| m.list.take());
        let hollow = (before.as_ref()).is_some_and(|m| m.shell().is_some_and(|s| s.hollow));
        if let Some(shell) = &mut shell {
            shell.hollow = hollow;
        }
        let within = (motion.nest.as_deref().copied().flatten())
            .map(|(node, generation)| numbered(generation, node));
        let visible = motion.visible.or_else(|| {
            let Some(around) = within else {
                return Some(true);
            };
            // The window can place that box later in this frame. `inherit` takes its value then.
            let around = state.boxes.get(&around).filter(|m| m.kept);
            around.map(Moved::visible)
        });
        // The viewport or the box moved it, and not the app.
        let resized = (before.as_ref()).is_some_and(|m| motion.calculation.stays(m.calculation))
            && state.engine.target(key, Slot::Translate) != Some(motion.translate);
        state.boxes.insert(
            key,
            Moved {
                widget: widget.clone(),
                size,
                calculation: motion.calculation,
                animations: motion.animations.clone(),
                exit: motion.exit.clone(),
                timeline: motion.timeline,
                place: motion.place.clone(),
                new,
                leaving: None,
                paint,
                styled,
                #[cfg(feature = "uniform")]
                stated: before
                    .as_mut()
                    .map_or(vec![], |m| std::mem::take(&mut m.stated)),
                #[cfg(feature = "uniform")]
                opacity,
                ink,
                hidden: before.as_ref().and_then(|m| m.hidden),
                nest: motion.nest.as_ref().map(|_| {
                    let heir = within.filter(|_| motion.visible.is_none());
                    Box::new(Nest {
                        visible: visible.unwrap_or(true),
                        heir,
                        shell,
                    })
                }),
                unread,
                posed: Cell::new(before.as_ref().is_some_and(|m| m.posed.get())),
                drawn,
                list: track,
                matrix: IDENTITY,
                origin: motion.origin,
                cover: before.map(|m| m.cover).unwrap_or_default(),
                shown: [
                    Value::scalar(1.),
                    Value::ZERO,
                    Value::new(1., 1.),
                    Value::ZERO,
                    Value::ZERO,
                    Value::ZERO,
                ],
                kept: true,
            },
        );
        let (transitions, restore) =
            crate::desktop_transitions(&motion.transitions, motion.skip, drawn);
        let _ = state.engine.set_transitions(key, transitions);
        let sides = (f64::from(size.0), f64::from(size.1));
        state.engine.set_translate_box(key, Some(sides));
        for (property, value) in SLOTS.into_iter().zip([
            opacity,
            motion.translate,
            motion.scale,
            Value::scalar(motion.degrees),
            colour(paint.background_light),
            ink.unwrap_or(Value::ZERO),
            Value::scalar(f64::from(visible.unwrap_or(true))),
        ]) {
            if property == Slot::Visibility && visible.is_none() {
                continue;
            }
            #[cfg(feature = "uniform")]
            let value = state.boxes[&key].stated(property).unwrap_or(value);
            let _ = state.engine.observe(Change {
                node: key,
                property,
                value,
                velocity: None,
            });
        }
        #[cfg(feature = "uniform")]
        state.edge(key);
        if resized {
            let _ = (state.engine).snap(key, Slot::Translate, motion.translate);
        }
        let moved = state.boxes.get_mut(&key).unwrap();
        match (&motion.list, &mut moved.list) {
            (None, list) => *list = None,
            (Some(to), list) => list
                .get_or_insert_with(|| TransformTrack::new(to.clone()))
                .observe(&mut state.engine, key, to.clone()),
        }
        if let Some(declared) = restore {
            let _ = state.engine.set_transitions(key, declared);
        }
        // An animation takes its `light-dark()` colors when it starts.
        state.engine.set_node_dark(key, Some(dark), false);
        if let Some(Follow {
            timeline: NamedTimeline::Source(source),
            horizontal,
            rest,
            ..
        }) = motion.timeline.drag()
        {
            state.sources.insert(source);
            state.engine.set_drag_timeline(source, Some(horizontal));
            // A frame ends the drag. A change of the setting does not.
            state.engine.set_swipe_percent(source, 0.);
            state.drag(source, rest);
        }
        state.animate(key, restart);
        let gone = if new {
            state.come_back(key)
        } else {
            Vec::new()
        };
        state.changed(key, played);
        state.show(key);
        drop(borrowed);
        discard(gone);
    }
}

impl Play for Rc<Player> {
    fn place(&self, c: &Control, widget: &Widget) {
        let Some(motion) = &c.motion else { return };
        // The surface that GTK draws around a hint cannot empty.
        let root = (c.meta.popover.as_ref()).is_some_and(|p| p.target.is_none());
        let hint = root && widget.ancestor(gtk4::Popover::static_type()).is_some();
        let hollows = c.kind == Kind::Box && !hint && native::hollows(widget);
        let opacity = Look::opacity(c.meta.opacity);
        let look = Look {
            size: (c.rect.w, c.rect.h),
            paint: c.background.unwrap_or_default(),
            opacity,
            ink: (c.kind == Kind::Text || native::drawn(c) && native::hover::inked(c))
                .then(|| colour(c.ink.unwrap_or_else(|| inherited(c, widget)))),
            styled: c.hover.as_ref().map_or([None; 2], |h| {
                [
                    native::hover::fades(c).then_some(opacity),
                    h.scales().then_some(motion.scale),
                ]
            }),
            dark: c.palette.dark,
            unread: c.hidden,
            shell: (motion.nest.is_some() && hollows).then(|| Shell {
                hollow: false,
                name: if c.name.is_empty() { &c.title } else { &c.name }.clone(),
                focusable: native::takes_focus(c) && !c.hidden,
            }),
            drawn: native::drawn(c),
        };
        self.take(c.target, motion, widget, look);
    }

    fn hides(&self, target: Target, widget: &Widget) -> bool {
        let state = self.state.borrow();
        let moved = state.boxes.get(&key(target));
        moved.is_some_and(|m| m.hidden.is_some() && m.widget == *widget)
    }

    fn fade(&self, dialog: &worker::Modal, card: &Widget) {
        let Some(motion) = &dialog.motion else { return };
        let look = Look {
            size: (0, 0),
            paint: Default::default(),
            opacity: Look::opacity(dialog.opacity),
            ink: None,
            styled: [None; 2],
            dark: dialog.dark,
            unread: false,
            shell: None,
            drawn: false,
        };
        self.take(dialog.target, motion, card, look);
    }

    fn lose(&self, gone: &[Element]) {
        let mut state = self.state.borrow_mut();
        let state = &mut *state;
        let inside = |m: &Moved| {
            m.place
                .as_ref()
                .is_some_and(|place| gone.contains(&place.around))
        };
        if let Some(ends) = &mut state.ends {
            let lost = state.boxes.iter().filter(|(_, m)| inside(m));
            lost.for_each(|(key, _)| ends.1.cut(*key));
        }
        for moved in state.boxes.values_mut().filter(|m| inside(m)) {
            moved.exit = Animations::NONE;
        }
        let over = state.release(|_, _, m| inside(m));
        discard(over);
    }

    fn exits(&self, target: Target) -> bool {
        let state = self.state.borrow();
        let exit = state.boxes.get(&key(target)).map(|m| &m.exit);
        exit.is_some_and(|e| !state.still && !e.0.is_empty() && e.validate_ending().is_ok())
    }

    fn leave(&self, target: Target, root: Widget, parts: Vec<Native>) {
        let mut state = self.state.borrow_mut();
        let target = key(target);
        let played = state.tracks(target);
        let back = state.back(target);
        let State {
            engine,
            boxes,
            ends,
            ..
        } = &mut *state;
        let Some(moved) = boxes.get_mut(&target) else {
            return;
        };
        let Some(parent) = root.parent().and_downcast::<Fixed>() else {
            return;
        };
        if back.is_none() {
            let _ = engine.play_exit(target, &moved.exit);
            if let Some(ends) = ends {
                ends.1.cut(target);
            }
        }
        // GTK measures a container up to the far corner of each child, so it counts for nothing
        // out there. `restack` puts the siblings that stay before it, so it is drawn over them.
        let place = parent.child_transform(&root).unwrap_or_default();
        parent.move_(&root, -1e6, -1e6);
        root.set_can_target(false);
        root.set_can_focus(false);
        root.update_state(&[gtk4::accessible::State::Hidden(true)]);
        moved.leaving = Some(Box::new(Leaving { parts, root, place }));
        state.changed(target, played);
        let gone = back.map_or_else(Vec::new, |key| state.stay(target, key));
        drop(state);
        discard(gone);
    }

    fn follow(&self, motions: Vec<(u32, u32)>) {
        let mut state = self.state.borrow_mut();
        if let Some(ends) = &mut state.ends {
            ends.1.follow(motions);
        }
        state.report();
    }

    fn lift(&self, menus: Vec<Lifted>, widgets: &HashMap<Target, Native>) {
        let mut state = self.state.borrow_mut();
        let menus = menus.into_iter().filter_map(|menu| {
            let native = widgets.get(&menu.root)?;
            Some(Veiled {
                key: key(menu.root),
                widget: native.widget.clone(),
                surface: native.widget.ancestor(gtk4::Popover::static_type()),
                around: menu.around,
                unread: native.unread(),
            })
        });
        let last = std::mem::replace(&mut state.menus, menus.collect());
        for old in last {
            if state.menus.iter().all(|menu| menu.widget != old.widget) {
                old.hide(false);
            }
        }
    }

    fn commit(&self, revision: u64) {
        let mut state = self.state.borrow_mut();
        let State {
            engine,
            boxes,
            sources,
            ends,
            ..
        } = &mut *state;
        let leaving = boxes.values().filter_map(|m| m.leaving.as_ref());
        let leaving: Vec<_> = leaving.map(|l| l.root.clone()).collect();
        let gone = boxes.extract_if(|key, moved| {
            // The container of a box can go before the exit in it is over.
            let kept = std::mem::take(&mut moved.kept)
                || moved.widget.root().is_some() && moved.within(&leaving);
            if !kept {
                engine.remove(*key);
                if let Some(ends) = ends {
                    ends.1.cut(*key);
                }
                moved.empty(false, true);
                moved
                    .cover
                    .cover(native::front(&moved.widget), String::new());
                // The frame has set what a screen reader reads.
                if let Some(can) = moved.hidden {
                    moved.take_focus(can);
                }
                moved.widget.set_child_visible(true);
                if let Some(parent) = moved.widget.parent().filter(|_| moved.posed.get()) {
                    parent.queue_allocate();
                }
            }
            !kept
        });
        let gone: Vec<_> = gone.collect();
        sources.retain(|source| {
            let timeline = NamedTimeline::Source(*source);
            let mut follows = boxes.values().filter_map(|m| m.timeline.drag());
            let followed = follows.any(|f| f.timeline == timeline);
            if !followed {
                engine.remove(*source);
            }
            followed
        });
        state.finish_sample();
        // The window can place a fixed box before the box that it inherits from.
        state.inherit(None);
        let State { ends, .. } = &mut *state;
        if let Some(ends) = ends {
            ends.1.commit(revision);
        }
        state.report();
        drop(state);
        drop(gone);
        self.commit_poses();
    }

    fn dragged(&self) -> Dragged {
        let player = Rc::downgrade(self);
        Rc::new(move |source, translation, percent| {
            if let Some(player) = player.upgrade() {
                player.drag_at(source, translation, percent);
            }
        })
    }

    #[cfg(feature = "uniform")]
    fn plays(&self) -> Rc<dyn uniform::Plays> {
        Rc::new(Rc::downgrade(self))
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        if let Some((settings, changed)) = self.settings.take() {
            settings.disconnect(changed);
        }
        if let Some(tick) = self.tick.take() {
            tick.remove();
        }
        if let Some(wake) = self.wake.take() {
            wake.remove();
        }
    }
}
