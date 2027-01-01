//! What a platform's painter supplies: labels, focus marks and faces drawn elsewhere.
use super::{Palette, Quad, Run, View};
#[cfg(any(feature = "dialogs", feature = "artwork"))]
use crate::font;
#[cfg(feature = "native-fields")]
use crate::frame::inner;
use crate::frame::{Clip, Frame, Grid, Radii, Rect};
#[cfg(feature = "native-fields")]
use exact_core_engine::TerminalNodeMeta;
use exact_scene::text::WhiteSpace;
use exact_scene::Kind;

/// The backdrop under a glass box's tint and fill.
#[cfg(feature = "glass")]
#[derive(Clone, Copy)]
pub enum Glass {
    Canvas,
    Filter,
}

/// The current label in paint order. Button titles follow their background
/// and precede the focus indicator.
#[derive(Clone, Copy)]
pub struct Label<'a> {
    pub id: u32,
    /// The node with the font: `id`, or the first run of a joined paragraph.
    pub face: u32,
    pub text: &'a str,
    pub runs: &'a [Run],
    pub rect: Rect,
    /// Break lines at this width. Align and clip them to `rect`.
    pub width: u32,
    pub clip: Clip,
    pub ink: u32,
    pub button: bool,
    pub white_space: WhiteSpace,
    pub break_words: bool,
}

impl Label<'_> {
    pub fn field(&self, view: &View<'_>) -> bool {
        view.snapshot
            .item(self.id)
            .and_then(|item| Kind::of(item.node.kind))
            .is_some_and(|kind| {
                kind == Kind::Field || cfg!(feature = "toggles") && kind == Kind::Select
            })
    }

    /// The size of the hint that an empty field shows, if it is not that of the field's text.
    /// `meta` is the companion's row of this label.
    #[cfg(feature = "native-fields")]
    pub fn hint_size(&self, view: &View<'_>, meta: &TerminalNodeMeta) -> Option<u8> {
        let data = meta.dataset.as_deref().filter(|_| self.field(view))?;
        let size = exact_core_plan::native_tables::placeholder_size(data)?;
        let value = super::field_value(view.snapshot, view.companion, view.typed, self.id);
        value.is_empty().then_some(size)
    }
}

pub trait Native {
    /// A later control or opaque surface intercepts selection on earlier labels.
    #[cfg(windows)]
    fn cover_selection(&mut self, _seen: Rect) {}

    /// Additional visible boxes that expose the same system backdrop as the panel.
    fn is_backdrop(&self, _node: u32) -> bool {
        false
    }

    /// Return `Some(Glass::Filter)` to soften the current CPU frame or
    /// `Some(Glass::Canvas)` when effects are off. `None` ignores the material.
    #[cfg(feature = "glass")]
    fn glass(&self) -> Option<Glass> {
        None
    }

    /// Mark focus on an authored face after its contents have reached the frame.
    fn focus(&self, frame: &mut Frame, rect: Rect, radii: Radii, clip: Clip, _palette: Palette) {
        frame.invert(rect, radii, clip);
        // Only the edge changes. A native editor takes its colour from the middle.
        #[cfg(feature = "native-fields")]
        {
            let (rect, radii) = inner(rect, radii, [4; 4]);
            frame.invert(rect, radii, clip);
        }
    }

    /// A scaled surface supplies all its own text. Controls and scroll
    /// ports keep their layout coordinates for input.
    fn grid(&self) -> Grid {
        Grid::ONE
    }

    /// Draw on another grid from here on.
    #[cfg(feature = "poses")]
    fn set_grid(&mut self, _grid: Grid) {}

    /// Whether drawing follows a shifted grid origin with no other use of layer coordinates.
    #[cfg(feature = "poses")]
    fn trims_layers(&self) -> bool {
        false
    }

    /// A separate surface takes the whole face.
    fn delegate(&mut self, _id: u32, _kind: Kind, _rect: Rect) -> bool {
        false
    }

    fn delegate_scoped(&mut self, id: u32, kind: Kind, rect: Rect, _palette: Palette) -> bool {
        self.delegate(id, kind, rect)
    }

    /// A native painter owns every label or none. It may record a label
    /// at the current position in the batch until the first CPU draw.
    fn label(
        &mut self,
        _view: &View<'_>,
        _frame: &mut Frame,
        _label: Label<'_>,
        _batch: &mut Option<&mut Vec<Quad>>,
    ) -> bool {
        false
    }

    /// A field can paint ranges whose colours have their own alpha.
    fn field_label(
        &mut self,
        view: &View<'_>,
        frame: &mut Frame,
        label: Label<'_>,
        _opacity: u32,
        batch: &mut Option<&mut Vec<Quad>>,
    ) -> bool {
        self.label(view, frame, label, batch)
    }

    /// The height of a dialog's title in a column of this width.
    #[cfg(feature = "dialogs")]
    fn title_height(&mut self, _view: &View<'_>, _id: u32, _text: &str, _width: f32) -> f32 {
        font::LINE as f32
    }

    /// Draw a dialog's title. A painter with several weights sets it apart.
    #[cfg(feature = "dialogs")]
    fn title(
        &mut self,
        view: &View<'_>,
        frame: &mut Frame,
        label: Label<'_>,
        batch: &mut Option<&mut Vec<Quad>>,
    ) -> bool {
        self.label(view, frame, label, batch)
    }

    /// The platform shows this open dialog itself. The page under it still takes no input.
    fn presents(&self, _dialog: u32) -> bool {
        false
    }

    /// Whether a paragraph's label can hold runs of any kind, such as links.
    fn shapes(&self) -> bool {
        false
    }

    /// The width and height of a caption on one line, to centre it with its symbol.
    #[cfg(feature = "artwork")]
    fn caption_size(&self, _view: &View<'_>, _button: u32, text: &str) -> (f32, f32) {
        (font::width(text) as f32, font::LINE as f32)
    }

    fn pending(&self) -> bool {
        false
    }

    /// Labels cost this painter less when it draws several together. The walk records its fills
    /// and labels up to each thing that only the CPU draws, replays them there, and records again
    /// after it.
    fn records(&self) -> bool {
        false
    }

    /// The delegate shows every box, so this walk paints none of them.
    fn composes(&self) -> bool {
        false
    }

    /// The walk of one that composes starts the page, which has no boxes here, or the parts of an open
    /// dialog or a popover, each with the place of its left top corner. They are above all that was
    /// drawn so far.
    fn lift(&mut self, _frame: &mut Frame, _boxes: &[(u32, (f32, f32))]) {}

    /// Tells one that composes that a node shows something in this part of the page, and whether that hides all
    /// that is under it. The delegate says whether the frame has to [turn](Self::turn) before the node is drawn.
    #[cfg(feature = "drawn-elsewhere")]
    fn shows(&mut self, _id: u32, _kind: Kind, _seen: Rect, _hides: bool) -> bool {
        false
    }

    /// As [`Self::shows`], for a box that is turned, scaled or moved with all that is in it. `_paints` is whether
    /// the host paints some of that itself.
    #[cfg(all(feature = "drawn-elsewhere", feature = "poses"))]
    fn shows_posed(&mut self, _id: u32, _seen: Rect, _paints: bool) -> bool {
        false
    }

    /// Gives the frame the pixels that the node of the last [`Self::shows`] is drawn on.
    #[cfg(feature = "drawn-elsewhere")]
    fn turn(&mut self, _frame: &mut Frame) {}

    /// Tells one that composes that a sticky box shows at `to`, and not at `from`, where its scroller has it. Both
    /// are how far its top is from the window's.
    #[cfg(feature = "drawn-elsewhere")]
    fn sticks(&mut self, _id: u32, _from: f32, _to: f32) {}

    /// Tells one that composes that what comes next, until it is told so again, is a box that has left the page,
    /// or the page again.
    #[cfg(all(feature = "drawn-elsewhere", feature = "motion-ends"))]
    fn leaves(&mut self, _left: Option<&crate::host::motion::exits::Leaving>) {}

    /// Whether the delegate shows a node otherwise under the pointer.
    #[cfg(feature = "drawn-elsewhere")]
    fn hovers(&self, _id: u32) -> bool {
        false
    }

    /// Whether a label that this painter still has to draw shows in a box of the frame.
    #[cfg(feature = "drawn-elsewhere")]
    fn waits(&self, _area: Rect) -> bool {
        false
    }

    /// Filter the finished page before the dialog's tint. The radius is in layout pixels.
    fn blur_backdrop(&mut self, _frame: &mut Frame, _radius: f32) {}

    /// The host lays the colour of a dialog's `::backdrop` over the page, so the frame has none.
    fn veils(&self) -> bool {
        false
    }

    /// The delegate shows the last node it took as one picture with all that is in it.
    fn blends(&self) -> bool {
        false
    }

    /// Whether the delegate mounts a separated native sidebar in its own container.
    #[cfg(feature = "custom-sidebar")]
    fn separates_sidebar(&self) -> bool {
        false
    }

    /// Enter or leave the separated native sidebar walk.
    #[cfg(feature = "custom-sidebar")]
    fn set_sidebar(&mut self, _active: bool) {}

    fn replay(&mut self, _frame: &mut Frame, _quads: &[Quad]) {}
}

impl<F: FnMut(u32, Kind, Rect) -> bool> Native for F {
    fn delegate(&mut self, id: u32, kind: Kind, rect: Rect) -> bool {
        self(id, kind, rect)
    }
}

#[cfg(feature = "desktop")]
pub(crate) struct Scoped<'a, F> {
    pub composes: bool,
    pub blends: &'a std::cell::Cell<bool>,
    #[cfg(feature = "custom-sidebar")]
    pub sidebar: &'a std::cell::Cell<bool>,
    pub delegate: F,
}

#[cfg(feature = "desktop")]
impl<F: FnMut(u32, Kind, Rect, Palette) -> bool> Native for Scoped<'_, F> {
    fn delegate_scoped(&mut self, id: u32, kind: Kind, rect: Rect, palette: Palette) -> bool {
        (self.delegate)(id, kind, rect, palette)
    }

    fn composes(&self) -> bool {
        self.composes
    }

    fn veils(&self) -> bool {
        true
    }

    fn blends(&self) -> bool {
        self.blends.get()
    }

    #[cfg(feature = "custom-sidebar")]
    fn separates_sidebar(&self) -> bool {
        true
    }

    #[cfg(feature = "custom-sidebar")]
    fn set_sidebar(&mut self, active: bool) {
        self.sidebar.set(active);
    }
}
