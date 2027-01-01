//! The scene painted into a frame (LLP 1231 D3). One walk over the applied snapshot and
//! its companion: it holds no tree of its own and asks the engine nothing (P12).
//!
//! What an author wrote is painted as written. What a control leaves unsaid is drawn
//! plainly, as a small display's own interface draws it: black ink on a white ground, a
//! one pixel frame, and the control the keys are on shown with ink and ground swapped.

use crate::font;
use crate::frame::{faded, inner, pixel, Clip, Frame, Picture, Radii, Rect, SQUARE};
use crate::navigation::Navigation;
use exact_core_engine::{TerminalCompanion, TerminalNodeMeta};
use exact_scene::scroll_rows::ScrollRows;
use exact_scene::text::{
    line_offer,
    WhiteSpace::{Nowrap, Pre},
};
use exact_scene::{flag, state, Authored, ClipRect, Font, Heading, Kind, Paint, PaintOrder};
use exact_scene::{Snapshot, Text, TextColour, TextStyle};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

#[cfg(feature = "artwork")]
pub(crate) mod artwork;
#[cfg(feature = "dialogs")]
mod card;
mod extent;
mod face;
#[cfg(feature = "native-fields")]
mod fields;
mod fixed;
mod inline;
#[cfg(any(feature = "line-looks", feature = "desktop"))]
mod lines;
mod native;
mod palette;
pub use inline::{fill_inline, Run};
#[cfg(any(feature = "line-looks", feature = "desktop"))]
pub use lines::{Around, LineLook, Lined, Underline};
pub use palette::{Contrast, Desktop, Palette, Tone};
mod offsets;
#[cfg(feature = "pages")]
mod pages;
#[cfg(feature = "poses")]
mod posed;
#[cfg(feature = "slider")]
mod slider;
mod solid;
#[cfg(feature = "toggles")]
mod toggles;
#[cfg(feature = "desktop-video")]
mod video;
#[cfg(feature = "video-feed")]
pub use video::video_key;
#[cfg(feature = "video-feed")]
pub(crate) use video::video_keys;
#[cfg(feature = "desktop-video")]
pub use video::VideoBox;
mod words;
use face::{destination, face};
#[cfg(feature = "native-fields")]
pub use fields::{bullets, field_content};
#[cfg(feature = "glass")]
pub use native::Glass;
#[cfg(feature = "desktop")]
pub(crate) use native::Scoped;
pub use native::{Label, Native};
pub use offsets::Effects;
#[cfg(feature = "pages")]
pub use pages::PageBox;
#[cfg(feature = "poses")]
pub use posed::Pose;
#[cfg(feature = "slider")]
pub(crate) use slider::slider_track;
#[cfg(feature = "slider")]
pub use slider::Suggestions;
#[cfg(feature = "drawn-elsewhere")]
use solid::hide;
use solid::{boxed, corners, has_own_box, solid};
pub(crate) use words::field_value;
#[cfg(test)]
use words::wrapped_for_paint;
pub use words::{button_symbol, label, named_apart, read_apart, single_caption};
use words::{field_tail, lines, text_scale};

/// The display's ground and ink, and the pair a disabled control is drawn in.
pub const GROUND: u32 = 0xffff_ffff;
pub const INK: u32 = 0x0000_00ff;
pub const DISABLED_GROUND: u32 = 0xcccc_ccff;
pub const DISABLED_INK: u32 = 0x9999_99ff;
/// The wash an open dialog puts over what is behind it.
pub const SCRIM: u32 = if cfg!(feature = "dialogs") {
    0x0000_004d
} else {
    0xffff_ffbf
};
/// The corner a control's own frame is drawn with, and the gap inside a field's frame.
const CONTROL_RADII: Radii = [(3, 3); 4];
const FIELD_PAD: i32 = 3;

pub(crate) fn text_action(kind: Kind, meta: Option<&TerminalNodeMeta>) -> bool {
    matches!(kind, Kind::Text | Kind::Box)
        && meta.is_some_and(|m| m.has_press || cfg!(feature = "text-links") && m.href.is_some())
}

#[cfg(feature = "app-surfaces")]
pub(crate) fn canvas_source(node: u32, generation: u32) -> String {
    format!("\0canvas/{node}/{generation}")
}

/// A node that a key can reach, where the frame shows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Control {
    pub node: u32,
    /// Its whole box at the scroll offsets painted, which may reach outside `clip`.
    pub rect: Rect,
    /// What its clipping ancestors let through.
    pub clip: Rect,
    /// Pointer input skips this control even when the keyboard can reach it.
    pub pointer_ignored: bool,
    #[cfg(feature = "pointing")]
    pub(crate) cover_only: bool,
}

impl Control {
    fn new(node: u32, rect: Rect, clip: Rect, pointer_ignored: bool) -> Self {
        Self {
            node,
            rect,
            clip,
            pointer_ignored,
            #[cfg(feature = "pointing")]
            cover_only: false,
        }
    }

    /// Whether pointer input at a point of the frame reaches this control.
    pub fn covers(&self, x: i32, y: i32) -> bool {
        !self.pointer_ignored && self.holds(x, y)
    }

    /// Whether its visible part holds a point of the frame.
    pub(crate) fn holds(&self, x: i32, y: i32) -> bool {
        self.rect.intersect(self.clip).contains(x, y)
    }
}

/// A scrolling box: its port on the display, and its content's size and painted offset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scroller {
    pub node: u32,
    pub port: Rect,
    pub content: f32,
    pub offset: f32,
    /// The width of the content and the offset across it.
    #[cfg(feature = "pointing")]
    pub width: f32,
    #[cfg(feature = "pointing")]
    pub across: f32,
}

/// Whether the box of `id` changes under a pointer, with the keyboard's focus or while pressed. A
/// native control then draws the box, and the canvas leaves it out.
pub(crate) fn hover_paints(
    scene: &Snapshot,
    companion: &exact_core_engine::TerminalCompanion,
    id: u32,
) -> bool {
    use exact_scene::motion::hover_flag::{HAS_INK, INK_SIDE_SHIFT};
    let hover = scene.row::<exact_scene::HoverFeedback>(id);
    let held = companion
        .held(id)
        .map_or(0, |h| h.focus.flags | h.press.flags);
    let flags = hover.map_or(0, |(row, _)| row.flags) | held;
    if flags == 0 {
        return false;
    }
    let inked = flags >> INK_SIDE_SHIFT & 15;
    let edges = scene
        .row::<Paint>(id)
        .map_or([0.; 4], |(p, _)| [p.top, p.right, p.bottom, p.left]);
    flags & !(HAS_INK | 15 << INK_SIDE_SHIFT) != 0
        || (0..4).any(|side| inked & 1 << side != 0 && edges[side] > 0.)
}

pub(crate) fn scroll_limit(scene: &Snapshot, owner: &exact_scene::Node) -> f32 {
    scene
        .row::<exact_scene::ScrollExtent>(owner.node)
        .map_or(0., |(extent, _)| (extent.height - owner.height).max(0.))
}

pub(crate) fn scroll_width(scene: &Snapshot, owner: &exact_scene::Node) -> f32 {
    scene
        .row::<exact_scene::ScrollExtent>(owner.node)
        .map_or(0., |(extent, _)| (extent.width - owner.width).max(0.))
}

/// Change a distance from the left edge of the content into one from its start, or back. Content
/// that continues to the left starts at the right edge.
pub(crate) fn from_start(owner: &exact_scene::Node, across: f32, most: f32) -> f32 {
    if owner.flags & flag::LAYOUTRTL != 0 {
        most - across
    } else {
        across
    }
}

/// What takes input, by its index in the lists of [`Painted`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Target {
    Control(usize),
    Scroller(usize),
    #[cfg(all(feature = "places", feature = "poses"))]
    Place(usize),
    #[cfg(feature = "toggles")]
    Label(usize),
    #[cfg(feature = "pointing")]
    Hover(usize),
    #[cfg(feature = "pointer-events")]
    Pointer(usize),
}

/// The upper left corner of a box, and the pose that the frame shows it in.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Corner {
    at: (i32, i32),
    #[cfg(feature = "poses")]
    upright: Option<posed::Upright>,
}

impl Corner {
    /// A point of the frame as a distance from this corner, without the pose, as `offsetX`
    /// and `offsetY` give it.
    pub fn offset(self, x: f32, y: f32) -> [f32; 2] {
        #[cfg(feature = "poses")]
        if let Some(upright) = self.upright {
            return upright.offset(x, y);
        }
        [x - self.at.0 as f32, y - self.at.1 as f32]
    }
}

/// One painted frame, with what input is aimed at while it is shown.
#[derive(Clone, Debug)]
pub struct Painted {
    pub frame: Frame,
    /// Every pressable, editable or focusable node shown that is not inert, enabled or
    /// not, in paint order: a later one is above an earlier one.
    pub controls: Vec<Control>,
    /// Label hits share the control's action without adding a keyboard stop.
    #[cfg(feature = "toggles")]
    pub(crate) labels: Vec<Control>,
    pub scrollers: Vec<Scroller>,
    /// What each posed box around a target lets through of it.
    #[cfg(feature = "poses")]
    posed: Vec<(Target, posed::Upright)>,
    /// Hover targets and the boxes that can cover them, in paint order.
    #[cfg(feature = "pointing")]
    pub hovers: Vec<Control>,
    /// Each pointer handler or cursor region and the number of controls painted before it.
    #[cfg(feature = "pointer-events")]
    pub pointers: Vec<(Control, usize)>,
    /// Each element painted, when the view asks for them.
    #[cfg(feature = "places")]
    pub places: Vec<Control>,
    /// The boxes that anchor open menus and players, with the part of each that shows.
    anchors: Vec<(u32, Rect, Rect)>,
    /// What the frame draws over the focused field.
    #[cfg(feature = "native-fields")]
    pub covers: Option<fields::Covers>,
    #[cfg(feature = "pages")]
    pub pages: Vec<PageBox>,
    #[cfg(feature = "desktop-video")]
    pub video: Option<VideoBox>,
    /// The surface of the topmost dialog.
    #[cfg(feature = "dialogs")]
    pub card: Option<Rect>,
    /// How many scene nodes the walk painted or passed through.
    pub visited: usize,
    rows: Option<Arc<RowRun>>,
}

/// Shared by the frames of one scroll.
#[derive(Debug)]
struct RowRun {
    revision: u64,
    palette: Palette,
    bitmap: bool,
    rows: ScrollRows,
    /// The control list of an earlier frame, kept for its allocation.
    spare: Mutex<Vec<Control>>,
}

impl Painted {
    #[cfg(any(feature = "native-fields", feature = "desktop-video"))]
    fn cover_native(&mut self, drawn: Rect) {
        #[cfg(feature = "native-fields")]
        if let Some(covers) = &mut self.covers {
            covers.add(drawn);
        }
        #[cfg(feature = "pages")]
        pages::cover(&mut self.pages, drawn);
        #[cfg(feature = "desktop-video")]
        if let Some(video) = &mut self.video {
            video.cover(drawn);
        }
    }

    /// Opposite turns can have the same bounds and different hit areas.
    #[cfg(feature = "poses")]
    pub fn same_target_poses(&self, other: &Self, hears: impl Fn(u32) -> bool) -> bool {
        self.target_poses(&hears).eq(other.target_poses(&hears))
    }

    #[cfg(feature = "poses")]
    fn target_poses<'a>(
        &'a self,
        _hears: &'a impl Fn(u32) -> bool,
    ) -> impl Iterator<Item = (Target, &'a posed::Upright)> + 'a {
        self.posed.iter().filter_map(|&(target, ref pose)| {
            // A cursor-only box can shift every later pointer index without moving a receiver.
            #[cfg(feature = "pointer-events")]
            if let Target::Pointer(i) = target {
                let node = self.pointers[i].0.node;
                return _hears(node).then_some((Target::Pointer(node as usize), pose));
            }
            Some((target, pose))
        })
    }

    pub(crate) fn control_covers(&self, at: usize, x: i32, y: i32) -> bool {
        self.controls[at].covers(x, y) && self.shows(Target::Control(at), x, y)
    }

    /// This frame's input rows were verified to contain no editors.
    pub fn has_only_readonly_rows(&self) -> bool {
        self.rows.is_some()
    }

    /// Whether the posed boxes around `_target` show it at this point of the frame. In a turned
    /// box, its rectangle holds more than what shows.
    pub(crate) fn shows(&self, _target: Target, _x: i32, _y: i32) -> bool {
        #[cfg(feature = "poses")]
        for (target, upright) in &self.posed {
            if *target == _target && !upright.contains(_x, _y) {
                return false;
            }
        }
        true
    }

    /// The corner of a target whose rectangle is `rect`.
    pub(crate) fn corner(&self, _target: Target, rect: Rect) -> Corner {
        Corner {
            at: (rect.x, rect.y),
            // The innermost pose closes first.
            #[cfg(feature = "poses")]
            upright: self
                .posed
                .iter()
                .find_map(|(target, upright)| (*target == _target).then_some(*upright)),
        }
    }

    /// Keep the allocation of an earlier frame's control list.
    pub(crate) fn recycle(&self, old: &mut Option<Painted>) {
        if let (Some(run), Some(old)) = (&self.rows, old) {
            if old.controls.capacity() <= 2 * self.controls.len() {
                old.controls.clear();
                *run.spare.lock().unwrap() = std::mem::take(&mut old.controls);
            }
        }
    }
}

pub(crate) fn paint_static<const HARDWARE: bool>(
    view: &View<'_>,
    sampling: crate::frame::Sampling,
    navigation: &Navigation,
    palette: Palette,
    pixels: Vec<u32>,
    quads: Option<&mut Vec<Quad>>,
    previous: Option<&Painted>,
) -> Painted {
    let bitmap = quads.is_none();
    let eligible = (HARDWARE || bitmap)
        && view.pictures.is_empty()
        && view.menus.is_none_or(|m| m.layers().next().is_none())
        && view.focus.is_none()
        && view.caret.is_none()
        && view.companion.open_modals.is_empty()
        && view.snapshot.roots().len() == 1;
    // A projected pane has its own origin and its controls stay still as the page scrolls.
    #[cfg(feature = "custom-sidebar")]
    let eligible =
        eligible && (view.sidebar_host.is_none() || view.companion.custom_sidebar().is_none());
    let reuse = previous.filter(|old| {
        eligible
            && old.rows.as_ref().is_some_and(|run| {
                run.revision == view.companion.revision
                    && run.palette == palette
                    && run.bitmap == bitmap
            })
            && (old.frame.width, old.frame.height) == view.size
            && old.scrollers.len() == 1
    });
    let mut painted = paint_with::<HARDWARE>(
        view,
        sampling,
        navigation,
        palette,
        None,
        pixels,
        &mut |_, _, _| false,
        quads,
        &|_| Effect::default(),
        #[cfg(feature = "motion-ends")]
        &[],
        reuse,
        None,
    );
    // A frame that paints only the exposed rows would miss the pages in the others.
    #[cfg(feature = "pages")]
    let eligible = eligible && painted.pages.is_empty();
    // The kept rows carry their controls, but not how many lie under each of these.
    #[cfg(feature = "pointer-events")]
    let eligible = eligible && painted.pointers.is_empty();
    #[cfg(feature = "pointing")]
    let eligible = eligible && painted.hovers.is_empty();
    #[cfg(feature = "desktop-video")]
    let eligible = eligible && painted.video.is_none();
    if eligible && painted.rows.is_none() && painted.scrollers.len() == 1 {
        // Kept rows move controls but cannot reconstruct inline hover and accessibility fragments.
        #[cfg(feature = "text-links")]
        if painted.controls.iter().any(|c| {
            let parent = view
                .snapshot
                .parent(c.node)
                .and_then(|p| view.snapshot.item(p));
            parent.is_some_and(|p| Kind::of(p.node.kind) == Some(Kind::Text))
        }) {
            return painted;
        }
        let port = painted.scrollers[0].node;
        let bounds = |n: &exact_scene::Node, _| extent::bounds(view, n);
        painted.rows = ScrollRows::read(view.snapshot, port, bounds).map(|rows| {
            Arc::new(RowRun {
                revision: view.companion.revision,
                palette,
                bitmap,
                rows,
                spare: Mutex::default(),
            })
        });
    }
    painted
}

/// Native host sidebar layout state shared by Linux GTK 4 (`separated: true`) and
/// Windows Win32 (`separated: false`).
#[cfg(feature = "custom-sidebar")]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SidebarHost {
    /// Logical pane width. Zero withdraws the pane and returns the aside to the page.
    pub width: u32,
    /// Logical height of the native sidebar pane (`0` falls back to `view.size.1`).
    pub height: u32,
    /// True when the host mounts the sidebar in a separate native container at `(0, 0)`
    /// (GTK 4 `Paned`); false when composited into one window frame at `[0..width]` (Win32).
    pub separated: bool,
}

/// What a frame is painted from: one applied revision and the host's presentation state.
pub struct View<'a> {
    pub snapshot: &'a Snapshot,
    pub companion: &'a TerminalCompanion,
    pub menus: Option<&'a exact_core_engine::terminal_menus::Menus>,
    /// Each scroller's offset down its content, in pixels.
    pub scroll: &'a HashMap<u32, f32>,
    /// Each scroller's offset across its content.
    #[cfg(feature = "pointing")]
    pub across: Option<&'a HashMap<u32, f32>>,
    /// The control the keys are on, where that is shown.
    pub focus: Option<u32>,
    /// The field that takes each key as it is typed: its caret is drawn.
    pub caret: Option<u32>,
    /// A field's text as last typed, until the engine publishes it.
    pub typed: &'a HashMap<u32, String>,
    /// The captured slider and pointer fraction before release.
    #[cfg(feature = "slider")]
    pub slider: Option<(u32, f32)>,
    /// Reads the marks of a slider.
    #[cfg(feature = "slider")]
    pub suggestions: Option<&'a dyn Suggestions>,
    /// The scrollers that show the sign of a refresh.
    #[cfg(feature = "pull-refresh")]
    pub pulls: Option<&'a crate::host::pull::Pulls>,
    /// The picture the app last gave for each image source.
    pub pictures: &'a HashMap<String, Picture>,
    #[cfg(feature = "artwork")]
    pub artwork: Option<(
        &'a crate::host::artwork::Artwork,
        &'a crate::host::artwork::Drawings,
    )>,
    /// The box that holds the topmost alert's buttons.
    #[cfg(feature = "dialogs")]
    pub actions: Option<u32>,
    /// The tokens that a dialog's `::backdrop` can name.
    pub plan: &'a exact_plan::Plan,
    #[cfg(feature = "places")]
    pub places: bool,
    pub size: (u32, u32),
    #[cfg(feature = "custom-sidebar")]
    pub sidebar_host: Option<SidebarHost>,
}

/// High contrast keeps the host's dimming and skips the filter.
pub(crate) fn veil(view: &View<'_>, id: u32, own: Palette, blur: impl FnOnce(f32)) -> Option<u32> {
    if own.contrast().is_some() {
        return None;
    }
    let dataset = view.companion.nodes.get(&id)?.dataset.as_deref()?;
    let backdrop = exact_core_plan::backdrops::backdrop(view.plan, dataset)?;
    if backdrop.blur > 0. {
        blur(backdrop.blur);
    }
    Some(own.pick(backdrop.color?))
}

/// What a subtree inherits from above it.
#[derive(Clone, Copy)]
struct Inherited {
    sampling: crate::frame::Sampling,
    palette: Palette,
    /// The palette of the whole scene.
    #[cfg(feature = "line-looks")]
    page: Palette,
    surface: Option<Surface>,
    moving: bool,
    #[cfg(feature = "poses")]
    posed: bool,
    origin: (f32, f32),
    /// The top of the nearest scroll port, and the bottom of the parent box.
    #[cfg(feature = "pointing")]
    edges: (Option<f32>, f32),
    clip: Clip,
    ink: Option<u32>,
    alpha: u32,
}

pub fn paint(view: &View<'_>) -> Painted {
    paint_surface(view, None, &mut |_, _, _| false)
}

/// Presentation choices for one applied revision.
#[derive(Clone, Copy, Default)]
pub struct Surface {
    /// A visible box that clears its clipped bounds before its children and
    /// later siblings paint. Resolve the node in the current snapshot.
    pub backdrop: Option<u32>,
    /// Select the dark values of authored colours and neutral roles.
    pub dark: bool,
}

/// Paint the current view into a CPU frame with the platform's label painter.
pub fn paint_native(view: &View<'_>, surface: Surface, native: &mut impl Native) -> Painted {
    paint_surface(view, Some(surface), native)
}

/// The whole pixels in which layout measured the lines of a label `width` pixels wide. Its
/// snapped edges can be a pixel nearer or farther apart, depending on where the label starts.
fn content_width(width: f32, [_, right, _, left]: [f32; 4]) -> u32 {
    let units = (width - left - right) * 64.;
    font::pixels(line_offer(units.round() as i32) as f32 / 64.)
}

const MAX_QUADS: usize = 65536;
const MAX_EDGE: i32 = 16384;

/// A fill or one cell of the bitmap strike. Clipping preserves the original origin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Quad {
    pub rect: Rect,
    pub clip: Rect,
    pub radius: u16,
    pub glyph: Option<u8>,
    pub rgba: u32,
}

impl Quad {
    pub fn rasterize(&self, frame: &mut Frame) {
        self.replay::<true>(frame)
    }

    fn replay<const HARDWARE: bool>(&self, frame: &mut Frame) {
        let clip = Clip::to(self.clip);
        if let Some(index) = self.glyph.filter(|_| HARDWARE) {
            let ch = char::from_u32(font::FIRST + u32::from(index)).unwrap();
            frame.text(
                ch.encode_utf8(&mut [0; 4]),
                self.rect.x,
                self.rect.y,
                self.rect.w as u32 / u16::BITS,
                clip,
                self.rgba,
            );
        } else {
            let r = i32::from(self.radius);
            frame.fill(self.rect, [(r, r); 4], clip, self.rgba);
        }
    }
}

/// One word stands for the whole surface until something draws on part of it, so an
/// opaque root background replaces the ground instead of covering it. A colour without
/// alpha leaves the frame clear.
fn ground(frame: &mut Frame, color: u32) {
    frame.pixels.clear();
    frame.pixels.reserve((frame.width * frame.height) as usize);
    frame.pixels.push(match color & 0xff {
        0 => 0,
        _ => crate::frame::opaque(color),
    });
}

/// On the first unsupported operation, finish the prefix on the CPU and
/// keep the remainder of this walk there, unless the painter records throughout.
/// No second traversal or reordering.
pub fn finish<const HARDWARE: bool>(
    frame: &mut Frame,
    batch: &mut Option<&mut Vec<Quad>>,
    native: &mut impl Native,
) {
    if native.records() {
        if let Some(quads) = batch {
            native.replay(frame, quads);
            quads.clear();
        }
    } else if !native.pending() {
        flush::<HARDWARE>(frame, batch);
    } else if let Some(quads) = batch.take() {
        ground(frame, GROUND);
        native.replay(frame, quads);
        quads.clear();
    }
}

/// Drop the quads under the last opaque one that covers the whole frame.
/// Say whether there is such a quad, which is then the first.
pub(crate) fn uncover(frame: &Frame, quads: &mut Vec<Quad>) -> bool {
    let last = quads.iter().rposition(|q| {
        q.radius == 0 && q.glyph.is_none() && q.clip == frame.bounds() && q.rgba & 255 == 255
    });
    quads.drain(..last.unwrap_or(0));
    last.is_some()
}

fn flush<const HARDWARE: bool>(frame: &mut Frame, batch: &mut Option<&mut Vec<Quad>>) {
    if let Some(quads) = batch.take() {
        uncover(frame, quads);
        ground(frame, GROUND);
        for quad in quads.drain(..) {
            quad.replay::<HARDWARE>(frame);
        }
    }
}

/// Presentation changes for one node in the current snapshot.
/// Translation carries descendants. Background replaces an existing fill only.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Effect {
    pub dx: i16,
    pub dy: i16,
    /// Red in the high byte and alpha in the low byte.
    pub background: Option<u32>,
    /// The node's own opacity, in place of the one in its revision.
    #[cfg(feature = "motion")]
    pub opacity: Option<f32>,
    /// A place that whole layout pixels cannot give, in place of `dx` and `dy`.
    #[cfg(feature = "poses")]
    pub pose: Option<Pose>,
}

#[cfg(feature = "motion")]
impl Effect {
    /// `alpha`, unless this effect gives the node an opacity over its `parent`.
    fn alpha(
        self,
        palette: Palette,
        alpha: u32,
        parent: u32,
        node: &exact_scene::Node,
        meta: Option<&TerminalNodeMeta>,
    ) -> u32 {
        self.opacity.map_or(alpha, |own| {
            palette.faded(parent, node, meta.is_some_and(|m| m.disabled_styled), own)
        })
    }
}

mod paint_scene;
pub use paint_scene::part_of_source;
pub(crate) use paint_scene::*;

#[allow(clippy::too_many_arguments)]
fn node<'scene, const HARDWARE: bool>(
    view: &View<'scene>,
    out: &mut Painted,
    id: u32,
    from: Inherited,
    top_root: bool,
    navigation: &Navigation,
    native: &mut impl Native,
    batch: &mut Option<&mut Vec<Quad>>,
    index: &std::cell::OnceCell<paint_scene::Index<'scene>>,
    sample: &mut impl FnMut(u32) -> (Effect, Option<&'scene Paint>),
    #[cfg(feature = "motion-ends")] exits: &[crate::host::motion::exits::Leaving],
    previous: Option<&Painted>,
) {
    let snapshot = view.snapshot;
    let Some(item) = snapshot.item(id) else {
        return;
    };
    let row = index.get().and_then(|rows| rows.get(id));
    let meta = row.map_or_else(|| view.companion.node(id), |r| r.meta);
    let menu = meta.is_some_and(|m| m.popover.is_some()) && view.companion.menu_root(id);
    let dialog = meta.is_some_and(|m| m.semantic_tag.as_deref() == Some("dialog"));
    #[cfg(feature = "custom-sidebar")]
    let custom_sidebar = view.sidebar_host.is_some() && view.companion.custom_sidebar() == Some(id);
    #[cfg(not(feature = "custom-sidebar"))]
    let custom_sidebar = false;
    // The paint walk stops at hidden ancestors. A lifted layer starts a new walk.
    let hidden = if top_root {
        navigation.covered(snapshot, id)
    } else {
        navigation.hidden.contains(&id)
    };
    let absent = row.is_none_or(|r| r.authored) && snapshot.display_none(id);
    if absent || hidden || (!top_root && (dialog || menu || custom_sidebar)) {
        return;
    }
    out.visited += 1;
    let record = item.node;
    let (change, fill) = sample(id);
    #[cfg(feature = "poses")]
    let mut from = from;
    #[cfg(feature = "poses")]
    let layer = (change.pose).map(|pose| {
        finish::<HARDWARE>(&mut out.frame, batch, native);
        #[cfg(feature = "drawn-elsewhere")]
        if !from.posed && native.composes() {
            let seen = posed::seen(pose, &record, &from);
            if native.shows_posed(id, seen, solid::paints(snapshot, id)) {
                native.turn(&mut out.frame);
            }
        }
        posed::open(pose, &record, &mut from, out, native)
    });
    #[cfg(feature = "motion")]
    let blank = Paint::default();
    // A background can fade in on a box that has no paint of its own.
    #[cfg(feature = "motion")]
    let fill = fill.or(change.background.map(|_| &blank));
    let (x, y) = (
        from.origin.0 + record.x + f32::from(change.dx),
        from.origin.1 + record.y + f32::from(change.dy),
    );
    let (w, h) = (record.width, record.height);
    // A sticky box rests at the top of its port while its parent is still there.
    #[cfg(feature = "pointing")]
    let y = match from.edges {
        (Some(top), bottom) if meta.is_some_and(|m| m.sticky) => {
            let at = top.min(bottom - h).max(y);
            #[cfg(feature = "drawn-elsewhere")]
            if at != y {
                native.sticks(id, y, at);
            }
            at
        }
        _ => y,
    };
    let rect = Rect::snap(x, y, w, h);
    let kind = Kind::of(record.kind).unwrap_or(Kind::Box);
    let flags = record.flags;
    let palette = from.palette.enter(view.companion, id);
    #[cfg(feature = "contrast")]
    let palette = match kind {
        Kind::Pressable if flags & flag::DISABLED != 0 => palette.quiet(),
        _ => palette,
    };
    let alpha = palette.opacity(from.alpha, &record, meta);
    #[cfg(feature = "motion")]
    let alpha = change.alpha(palette, alpha, from.alpha, &record, meta);
    let ink = || {
        if row.is_some_and(|r| !r.ink) && snapshot.rows::<exact_scene::ColourRoles>().is_empty() {
            return from.ink;
        }
        palette.text_ink(snapshot, id).or(from.ink)
    };
    let label_ink = || ink().unwrap_or_else(|| palette.canvas_text());
    let delegated = native.delegate_scoped(id, kind, rect, palette);
    let grid = native.grid();
    // GTK composes the controls over a canvas, and moves or fades a subtree as one.
    // Baking the same backgrounds underneath would double their opacity.
    let moving = from.moving
        || (delegated
            && (menu
                || native.blends()
                || matches!(kind, Kind::Canvas | Kind::Pressable)
                || meta.is_some_and(|m| m.has_gesture || m.height_owner || m.motion.is_some())
                || hover_paints(snapshot, view.companion, id)));
    // The corners of the node's own shape, and its padding edge if it has a border.
    let (mut radii, mut widths) = (SQUARE, [0; 4]);
    #[cfg(feature = "glass")]
    if let Some((material, glass)) = meta
        .filter(|m| {
            from.surface.is_some()
                && !HARDWARE
                && !moving
                && !delegated
                && alpha == 255
                && m.background_material.as_deref() == Some("glass")
                && !navigation.transparent(id)
        })
        .and_then(|m| native.glass().map(|glass| (m, glass)))
    {
        finish::<HARDWARE>(&mut out.frame, batch, native);
        // A material with no colour, border or corners has no paint row.
        let area = grid.rect(rect);
        let corners = grid.radii(fill.map_or(SQUARE, corners));
        let clip = grid.clip(from.clip);
        if matches!(glass, Glass::Canvas) || !out.frame.glass((area, corners), clip, grid) {
            out.frame.fill(area, corners, clip, palette.canvas());
        }
        if let Some(tint) = material.glass_tint {
            out.frame.fill(area, corners, clip, palette.pick(tint));
        }
    }
    let source = meta.and_then(|m| m.image_source.as_deref());
    #[cfg(feature = "video-feed")]
    let key = (kind == Kind::Video)
        .then(|| view.companion.audio.get(&id).map(video_key))
        .flatten();
    #[cfg(feature = "video-feed")]
    let source = if let Some(key) = key.as_deref() {
        let poster = view
            .companion
            .videos
            .get(&id)
            .and_then(|v| v.poster.as_deref());
        Some(
            poster
                .filter(|_| !view.pictures.contains_key(key))
                .unwrap_or(key),
        )
    } else {
        source
    };
    #[cfg(feature = "app-surfaces")]
    let canvas = (kind == Kind::Canvas).then(|| canvas_source(id, record.generation));
    #[cfg(feature = "app-surfaces")]
    let source = canvas.as_deref().or(source);
    // A delegate that shows the boxes shows the pictures that it takes too.
    let elsewhere = cfg!(feature = "artwork") && delegated && moving;
    let drawn = alpha != 0 && !elsewhere;
    let picture = source.and_then(|key| view.pictures.get(key).filter(|_| drawn));
    let mut background = 0;
    // A box that is drawn elsewhere still clips what is in it. That of a control is drawn here.
    let clips = cfg!(feature = "drawn-elsewhere") && native.composes();
    let own = fill.filter(|_| !navigation.transparent(id) && (!moving || clips));
    #[cfg(feature = "drawn-elsewhere")]
    let (mut box_shows, mut hides) = (false, false);
    let own = own.map(|p| {
        let mut paint = palette.resolve(snapshot, id, *p);
        radii = corners(&paint);
        paint.background_light = change.background.unwrap_or(paint.background_light);
        widths = [paint.top, paint.right, paint.bottom, paint.left].map(pixel);
        #[cfg(feature = "drawn-elsewhere")]
        {
            box_shows = paint.background_light & 255 != 0 || widths != [0; 4];
            hides = alpha == 255 && paint.background_light & 255 == 255;
        }
        paint
    });
    #[cfg(feature = "drawn-elsewhere")]
    if clips && alpha != 0 {
        #[cfg(feature = "poses")]
        let upright = !from.posed;
        #[cfg(not(feature = "poses"))]
        let upright = true;
        // A plain box shows nothing itself.
        let shows = box_shows || !matches!(kind, Kind::Box | Kind::Pressable | Kind::Scroll);
        let seen = rect.intersect(from.clip.rect);
        if upright && shows && native.shows(id, kind, seen, hides) {
            finish::<HARDWARE>(&mut out.frame, batch, native);
            native.turn(&mut out.frame);
        }
    }
    #[cfg(windows)]
    if alpha != 0
        && (kind.drawn_by_role()
            || matches!(kind, Kind::Pressable | Kind::Svg)
            || source.is_some()
            || alpha == 255 && own.is_some_and(|p| p.background_light & 255 == 255))
    {
        native.cover_selection(grid.rect(rect.intersect(from.clip.rect)));
    }
    if let Some(paint) = own {
        if cfg!(feature = "smooth-pictures") && picture.is_some() && widths == [0; 4] {
            background = paint.background_light;
        } else if moving && !(clips && has_own_box(kind)) {
            #[cfg(feature = "drawn-elsewhere")]
            if hides {
                hide::<HARDWARE>(&mut out.frame, (rect, radii), from.clip, batch, native);
            }
        } else {
            boxed::<HARDWARE>(
                &mut out.frame,
                &paint,
                (rect, radii, widths),
                from.clip,
                alpha,
                batch,
                native,
            );
        }
    }
    if kind == Kind::Box
        && from
            .surface
            .and_then(|s| s.backdrop)
            .is_some_and(|panel| panel == id || native.is_backdrop(id))
        && !delegated
        && alpha != 0
    {
        finish::<HARDWARE>(&mut out.frame, batch, native);
        out.frame
            .clear(grid.rect(rect), grid.radii(radii), grid.clip(from.clip));
    }
    if let Some(picture) = picture {
        finish::<HARDWARE>(&mut out.frame, batch, native);
        // Fit in layout units. Clip to the same physical edges that the border uses.
        let outer = (grid.rect(rect), grid.radii(radii));
        let mask: &[_] = if widths == [0; 4] {
            &[outer]
        } else {
            &[outer, inner(outer.0, outer.1, grid.widths(rect, widths))]
        };
        let rect = rect.inset(widths);
        let fit = meta.map_or(0, |m| m.object_fit);
        #[cfg_attr(not(feature = "artwork"), expect(unused_mut))]
        let (mut iw, mut ih) = (picture.width.into(), picture.height.into());
        // The file gives the size, which can have more pixels than the picture.
        #[cfg(feature = "artwork")]
        if let Some(((artwork, _), source)) = view.artwork.zip(source) {
            if let Some(Ok((w, h))) = artwork.artist.borrow_mut().outcome(source) {
                (iw, ih) = (w.into(), h.into());
            }
        }
        let dest = grid.rect(destination(rect, fit, iw, ih));
        let clip = grid.clip(from.clip);
        let tint = meta.and_then(|m| palette.tint(m.tint, m.tint_role));
        out.frame.blit(
            picture,
            dest,
            mask,
            clip,
            (alpha, background, tint),
            from.sampling,
        );
    }
    #[cfg(feature = "artwork")]
    if drawn && (source.is_some() || kind == Kind::Svg) {
        finish::<HARDWARE>(&mut out.frame, batch, native);
        let (inside, at) = (rect.inset(widths), (grid, from.clip));
        artwork::draw(
            view,
            &mut out.frame,
            id,
            inside,
            at,
            alpha,
            (palette, label_ink()),
        );
    }
    #[cfg(any(feature = "native-fields", feature = "desktop-video"))]
    if alpha != 0
        && (source.is_some()
            || kind.drawn_by_role()
            || matches!(kind, Kind::Text | Kind::Svg)
            || fill.is_some_and(|p| {
                let mut paint = palette.resolve(snapshot, id, *p);
                paint.background_light = change.background.unwrap_or(paint.background_light);
                shows(&paint)
            }))
    {
        out.cover_native(rect.intersect(from.clip.rect));
    }
    #[cfg(feature = "desktop-video")]
    if kind == Kind::Video && source.is_some() && alpha != 0 {
        let (rect, radii) = inner(rect, radii, widths);
        #[cfg(feature = "video-feed")]
        if view.companion.audio.len() > 1 {
            out.anchor_video(view.companion, id, rect, rect.intersect(from.clip.rect));
        }
        out.video = Some(VideoBox {
            node: id,
            rect,
            clip: from.clip.within(rect),
            radii,
            alpha,
            fit: meta.map_or(0, |m| m.object_fit),
            covered: false,
        });
    }
    #[cfg(feature = "pages")]
    if kind == Kind::WebView && alpha != 0 {
        out.pages.push(PageBox {
            node: id,
            rect: rect.inset(widths),
            clip: from.clip.rect,
            above: Vec::new(),
        });
    }
    if !HARDWARE && !native.records() && (kind.drawn_by_role() || kind == Kind::Text) {
        finish::<HARDWARE>(&mut out.frame, batch, native);
    }
    let content_clip = |radii| {
        let clip = row.map_or_else(|| snapshot.row::<ClipRect>(id).map(|r| &r.0), |r| r.clip)?;
        let port = Rect::snap(x + clip.x, y + clip.y, clip.width, clip.height);
        let mut clip = from.clip.within(port);
        let padding = inner(rect, radii, widths);
        if padding.1 != SQUARE {
            clip.round = Some(padding);
        }
        Some(clip)
    };
    #[cfg(any(feature = "slider", feature = "toggles"))]
    let look = (palette, alpha, flags);
    #[cfg(feature = "slider")]
    let delegated = if kind == Kind::Range && !delegated {
        slider::draw::<HARDWARE>(
            view,
            &mut out.frame,
            id,
            rect,
            from.clip,
            look,
            batch,
            native,
        );
        true
    } else {
        delegated
    };
    #[cfg(feature = "toggles")]
    let delegated = if matches!(kind, Kind::Checkbox | Kind::Switch | Kind::Radio) && !delegated {
        finish::<HARDWARE>(&mut out.frame, batch, native);
        let authored = snapshot.row::<Authored>(id);
        let on = authored.is_some_and(|(row, _)| row.state & state::CHECKED != 0);
        let shape = (kind, on);
        toggles::draw(&mut out.frame, grid, rect, from.clip, shape, look);
        true
    } else if kind == Kind::Select && !delegated {
        finish::<HARDWARE>(&mut out.frame, batch, native);
        toggles::select(view, &mut out.frame, id, rect, from.clip, look, native);
        true
    } else if kind == Kind::Progress && !delegated {
        finish::<HARDWARE>(&mut out.frame, batch, native);
        let row = snapshot.row::<Authored>(id).map(|(row, _)| *row);
        let row = row.filter(|row| row.state & state::VALUED != 0);
        let done = row.map(|row| row.value.min(1_000_000) as f32 / 1_000_000.);
        toggles::progress(&mut out.frame, grid, rect, from.clip, done, look);
        true
    } else {
        delegated
    };
    let ignored = meta.is_some_and(|m| m.pointer_ignored);
    let target = || Control::new(id, rect, from.clip.rect, ignored);
    #[cfg(feature = "pointer-events")]
    if meta.is_some_and(|m| m.pointer != Default::default())
        && !navigation.inert(snapshot, view.companion, id)
    {
        out.pointers.push((target(), out.controls.len()));
    }
    let reachable = flag::PRESSABLE | flag::EDITABLE | flag::FOCUSABLE;
    if out.rows.is_none()
        && (flags & reachable != 0
            // The empty parts of a panel shield the page below it.
            || (menu && view.companion.panel(id).is_some())
            || text_action(kind, meta)
            || (cfg!(feature = "app-surfaces") && kind == Kind::Canvas))
        && !navigation.inert(snapshot, view.companion, id)
    {
        out.controls.push(target());
    }
    #[cfg(feature = "toggles")]
    if kind == Kind::Box && meta.is_some_and(|m| m.semantic_tag.as_deref() == Some("label")) {
        out.labels.push(target());
    }
    for named in out.anchors.iter_mut().filter(|b| b.0 == id) {
        *named = (id, rect, rect.intersect(from.clip.rect));
    }
    #[cfg(feature = "places")]
    if view.places {
        out.places
            .push(Control::new(id, rect, from.clip.rect, false));
    }
    #[cfg(feature = "pointing")]
    let hovers = meta.is_some_and(|m| m.has_hover);
    #[cfg(feature = "drawn-elsewhere")]
    let hovers = hovers || native.hovers(id);
    #[cfg(feature = "pointing")]
    if hovers || !ignored && !out.hovers.is_empty() {
        let mut hit = target();
        hit.cover_only = !hovers;
        // A pose can move a box over a listener when its layer closes.
        #[cfg(feature = "poses")]
        let moving = from.posed;
        #[cfg(not(feature = "poses"))]
        let moving = false;
        // Bound the search so painting a list of listeners stays linear.
        let overlaps = || {
            let visible = rect.intersect(hit.clip);
            !visible.is_empty()
                && (out.hovers.len() > 8
                    || out.hovers.iter().any(|c| {
                        !c.cover_only && !visible.intersect(c.rect).intersect(c.clip).is_empty()
                    }))
        };
        if (hovers || moving || overlaps()) && !navigation.inert(snapshot, view.companion, id) {
            out.hovers.push(hit);
        }
    }
    // A drawing holds its parts. They are not boxes of the scene.
    let mut composed = cfg!(feature = "artwork") && kind == Kind::Svg;
    #[cfg(feature = "native-fields")]
    let covered = kind == Kind::Field && !delegated;
    #[cfg(not(feature = "native-fields"))]
    let covered = false;
    if covered {
        #[cfg(feature = "native-fields")]
        {
            let ink = (palette, label_ink());
            let face = fields::field::<HARDWARE>(
                view, out, id, rect, from.clip, alpha, flags, ink, batch, native,
            );
            if flags & flag::FIELDBARE == 0 {
                radii = face;
            }
        }
    } else if kind.drawn_by_role() && !delegated {
        let idle = kind == Kind::Field && view.focus != Some(id) && view.caret != Some(id);
        let own = palette.window && flags & flag::FIELDBARE != 0;
        let field = (idle && (own || from.surface.is_some())).then(|| (palette, label_ink()));
        radii = face::<HARDWARE>(
            view, out, id, kind, rect, &from, alpha, flags, field, palette, batch, native,
        );
    } else if kind == Kind::Text && !delegated {
        let shapes = native.shapes();
        #[cfg(feature = "text-links")]
        let shapes = shapes || inline::has_action(view, &item.children);
        let flat = if shapes {
            inline::own_text(view, id, &item.children)
        } else {
            snapshot.row::<Text>(id).map(|(_, text)| text.as_str())
        };
        if flat.is_some() || !item.children.is_empty() {
            let insets = view.companion.insets.get(&id).copied().unwrap_or_default();
            let [t, r, b, l] = insets;
            let (white_space, break_words) = font::ParagraphFacts::wrapping(meta);
            let mut joined = None;
            if flat.is_none() {
                let below = Inherited {
                    palette,
                    ink: ink(),
                    alpha,
                    ..from
                };
                joined = inline::paragraph(view, id, below, white_space, shapes, sample);
                out.visited += joined.as_ref().map_or(0, |p| p.visited);
            }
            composed = joined.is_some() || shapes && !item.children.is_empty();
            #[cfg(feature = "line-looks")]
            if let Some(text) = flat.filter(|_| shapes) {
                let colours = (from.page, palette, faded(label_ink(), alpha), alpha);
                joined = inline::inked(view, id, text, white_space, colours);
            }
            if let Some(text) = joined.as_ref().map(|p| p.text.as_str()).or(flat) {
                let runs = joined.as_ref().map_or(&[][..], |p| p.runs.as_slice());
                let label = Label {
                    id,
                    face: joined.as_ref().and_then(|p| p.face).unwrap_or(id),
                    text,
                    rect: Rect::snap(x + l, y + t, w - l - r, h - t - b),
                    width: content_width(w, insets),
                    clip: content_clip(radii).unwrap_or(from.clip),
                    ink: runs
                        .first()
                        .map_or_else(|| faded(label_ink(), alpha), |r| r.ink),
                    button: false,
                    white_space,
                    break_words,
                    runs,
                };
                if !native.label(view, &mut out.frame, label, batch) {
                    lines::<HARDWARE>(view.snapshot, &mut out.frame, label, batch, native);
                }
                #[cfg(feature = "text-links")]
                if !runs.is_empty() {
                    let start = out.controls.len();
                    inline::fragments(view, label, navigation, out);
                    for part in &out.controls[start..] {
                        if view.focus == Some(part.node) {
                            finish::<HARDWARE>(&mut out.frame, batch, native);
                            native.focus(
                                &mut out.frame,
                                grid.rect(part.rect),
                                SQUARE,
                                grid.clip(label.clip),
                                palette,
                            );
                        }
                    }
                }
            }
        }
    }
    #[cfg(feature = "motion-ends")]
    let leaving = exits.iter().any(|l| l.parent == id);
    #[cfg(not(feature = "motion-ends"))]
    let leaving = false;
    if !kind.drawn_by_role()
        && !composed
        && (leaving || !item.children.is_empty() || record.flags & flag::SCROLLS != 0)
    {
        let mut below = Inherited {
            palette,
            moving,
            origin: (x, y),
            #[cfg(feature = "pointing")]
            edges: (from.edges.0, y + h),
            ink: ink(),
            alpha,
            ..from
        };
        below.clip = content_clip(radii).unwrap_or(from.clip);
        if flags & flag::SCROLLS != 0 {
            let most = scroll_limit(snapshot, &record);
            let offset = view
                .scroll
                .get(&id)
                .copied()
                .unwrap_or(0.0)
                .clamp(0.0, most);
            let wide = scroll_width(snapshot, &record);
            #[cfg(feature = "pointing")]
            let across = view.across.and_then(|all| all.get(&id));
            #[cfg(not(feature = "pointing"))]
            let across = None::<&f32>;
            let across = from_start(&record, across.map_or(0., |x| x.clamp(0., wide)), wide);
            out.scrollers.push(Scroller {
                node: id,
                port: rect.intersect(from.clip.rect),
                content: record.height + most,
                offset,
                #[cfg(feature = "pointing")]
                width: record.width + wide,
                #[cfg(feature = "pointing")]
                across,
            });
            if delegated {
                // A native viewport moves its own backgrounds together with its children.
                below.clip = Clip::to(Rect::default());
            } else {
                below.origin.0 -= across.round();
                below.origin.1 -= offset.round();
                #[cfg(feature = "pointing")]
                {
                    below.edges = (Some(y), y + h + most - offset.round());
                }
            }
        }
        let order = snapshot.rows::<PaintOrder>();
        let rank = |&c: &u32| order.get(&u64::from(c)).map_or(0, |(row, _)| row.rank);
        let mut children = exact_scene::fixed::drawn(&navigation.fixed, id, &item.children);
        if children.len() > 1 && !order.is_empty() && !children.iter().map(rank).is_sorted() {
            children.to_mut().sort_by_key(rank);
        }
        let mut range = 0..children.len();
        // Kept rows can only move up and down.
        #[cfg(feature = "pointing")]
        let previous = previous.filter(|old| old.scrollers[0].across == out.scrollers[0].across);
        if let Some(old) = previous {
            let run = old.rows.as_ref().unwrap();
            let port = out.scrollers[0];
            if let (Some(before), Some(now)) = (
                ScrollRows::offset(old.scrollers[0].offset),
                ScrollRows::offset(port.offset),
            ) {
                let shift = before - now;
                out.rows = Some(run.clone());
                // Keep offscreen controls for Tab and accessibility. Their clip
                // stays at the port even when painting only an exposed strip.
                out.controls.extend(old.controls.iter().map(|target| {
                    let mut moved = *target;
                    moved.rect.y += shift;
                    moved
                }));
                // The old pixels hold the bar where it was.
                #[cfg(feature = "pointing")]
                let barred = crate::bars::bars(snapshot, &port)
                    .iter()
                    .any(Option::is_some);
                #[cfg(not(feature = "pointing"))]
                let barred = false;
                #[cfg(feature = "pull-refresh")]
                let barred = barred || view.pulls.is_some();
                // Rows whose pixels are copied would have no places.
                #[cfg(feature = "places")]
                let whole = barred || view.places;
                #[cfg(not(feature = "places"))]
                let whole = barred;
                if batch.is_none()
                    && !whole
                    && rect == out.frame.bounds()
                    && below.clip == Clip::to(rect)
                    && widths == [0; 4]
                    && radii == SQUARE
                    && old.frame.pixels.len() == (rect.w * rect.h) as usize
                    && shift.abs() < rect.h
                {
                    out.frame.materialize();
                    out.frame.mark(rect);
                    let n = shift.unsigned_abs() as usize * rect.w as usize;
                    let len = out.frame.pixels.len() - n;
                    let (from, to) = if shift < 0 { (n, 0) } else { (0, n) };
                    out.frame.pixels[to..to + len]
                        .copy_from_slice(&old.frame.pixels[from..from + len]);
                    below.clip.rect.y = if shift < 0 { rect.h + shift } else { 0 };
                    below.clip.rect.h = shift.abs();
                }
                let clip = below.clip.rect;
                range = run.rows.visible(now, clip.y..clip.y + clip.h);
            }
        }
        #[cfg(feature = "pointing")]
        let port =
            (flags & flag::SCROLLS != 0 && !delegated).then(|| *out.scrollers.last().unwrap());
        #[cfg(feature = "poses")]
        let rounded = posed::Targets::clip(out, from, below.clip);
        for &child in &children[range] {
            let from = fixed::inherit(
                view,
                navigation,
                child,
                below,
                #[cfg(feature = "motion")]
                &mut |id| sample(id).0,
            );
            let Some(from) = from else {
                continue;
            };
            node::<HARDWARE>(
                view,
                out,
                child,
                from,
                false,
                navigation,
                native,
                batch,
                index,
                sample,
                #[cfg(feature = "motion-ends")]
                exits,
                None,
            );
        }
        #[cfg(feature = "motion-ends")]
        if leaving {
            for l in exits.iter().filter(|l| l.parent == id) {
                draw_exit::<HARDWARE>(view, out, l, below, native, batch);
            }
        }
        #[cfg(feature = "poses")]
        if let Some(record) = rounded {
            record(out);
        }
        #[cfg(feature = "pointing")]
        if let Some(port) = port {
            let ink = faded(palette.tone(Tone::Edge, [0x00000073, 0xffffff8c]), alpha);
            for (_, bar) in crate::bars::bars(snapshot, &port).into_iter().flatten() {
                finish::<HARDWARE>(&mut out.frame, batch, native);
                let part = grid.rect(bar.ink());
                let r = part.w.min(part.h) / 2;
                let clip = grid.clip(from.clip);
                out.frame.fill(part, [(r, r); 4], clip, ink);
                #[cfg(feature = "pages")]
                pages::cover(&mut out.pages, bar.ink());
                #[cfg(feature = "desktop-video")]
                if let Some(video) = &mut out.video {
                    video.cover(bar.ink());
                }
            }
            #[cfg(feature = "pull-refresh")]
            if let Some(part) = view.pulls.and_then(|pulls| pulls.sign(id)) {
                finish::<HARDWARE>(&mut out.frame, batch, native);
                let disc = toggles::refresh_disc(rect, part);
                let clip = from.clip.within(rect);
                #[cfg(feature = "drawn-elsewhere")]
                {
                    #[cfg(feature = "poses")]
                    let upright = !from.posed;
                    #[cfg(not(feature = "poses"))]
                    let upright = true;
                    let seen = disc.intersect(clip.rect);
                    if upright && native.shows(id, Kind::Progress, seen, false) {
                        native.turn(&mut out.frame);
                    }
                }
                toggles::refresh(out, grid, disc, clip, part, (palette, alpha, flags));
            }
        }
    }
    if view.focus == Some(id) {
        #[cfg(feature = "desktop-video")]
        if let Some(video) = &mut out.video {
            video.focus(rect);
        }
        finish::<HARDWARE>(&mut out.frame, batch, native);
        let (rect, radii, clip) = (grid.rect(rect), grid.radii(radii), grid.clip(from.clip));
        if palette::REVERSED && kind.drawn_by_role() && kind != Kind::Range && !covered {
            out.frame.invert(rect, radii, clip);
        } else {
            native.focus(&mut out.frame, rect, radii, clip, palette);
        }
    }
    #[cfg(feature = "poses")]
    if let Some(layer) = layer {
        finish::<HARDWARE>(&mut out.frame, batch, native);
        posed::close(layer, out, native);
    }
}

#[cfg(any(feature = "native-fields", feature = "desktop-video"))]
/// Whether a box leaves pixels of its own.
fn shows(paint: &Paint) -> bool {
    paint.background_light & 255 != 0
        || paint.background_dark & 255 != 0
        || [paint.top, paint.right, paint.bottom, paint.left] != [0.; 4]
}

fn caption<const HARDWARE: bool>(
    frame: &mut Frame,
    batch: &mut Option<&mut Vec<Quad>>,
    line: &str,
    (x, y): (i32, i32),
    scale: u32,
    clip: Clip,
    rgba: u32,
) {
    if let Some(quads) = batch.as_mut().filter(|_| HARDWARE) {
        let start = quads.len();
        if clip.round.is_none()
            && rgba & 255 == 255
            && scale <= MAX_EDGE as u32 / font::LINE.max(u16::BITS)
        {
            let (w, h) = (u16::BITS * scale, font::LINE * scale);
            let mut cell = Rect::new(x, y, w as i32, h as i32);
            if clip.rect.is_empty() || y >= clip.rect.y + clip.rect.h || y + cell.h <= clip.rect.y {
                return;
            }
            for ch in line.chars().filter(|&ch| !font::invisible(ch)) {
                if cell.x >= clip.rect.x + clip.rect.w {
                    break;
                }
                let index = font::glyph_index(ch);
                let seen = cell.intersect(clip.rect);
                if !seen.is_empty() && ch != ' ' {
                    if quads.len() >= MAX_QUADS || index > u8::MAX as usize {
                        // Replay earlier lines exactly once, then paint this whole line.
                        quads.truncate(start);
                        flush::<HARDWARE>(frame, batch);
                        return frame.text(line, x, y, scale, clip, rgba);
                    }
                    quads.push(Quad {
                        rect: cell,
                        clip: seen,
                        rgba,
                        radius: 0,
                        glyph: Some(index as u8),
                    });
                }
                cell.x += i32::from(font::GLYPHS[index].0) * scale as i32;
            }
            return;
        }
        flush::<HARDWARE>(frame, batch);
    }
    frame.text(line, x, y, scale, clip, rgba);
}

#[cfg(test)]
#[path = "paint_tests.rs"]
mod tests;
