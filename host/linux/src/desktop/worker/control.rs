//! What a frame says about each widget and each dialog.
use super::*;

#[cfg(feature = "providers")]
impl Control {
    pub fn child_data(&self) -> Result<(&str, &str), String> {
        self.child
            .as_deref()
            .and_then(|data| data.split_once('\0'))
            .ok_or_else(|| "invalid Linux view payload".into())
    }
}

pub(in crate::desktop) struct Control {
    pub palette: paint::Palette,
    pub around: Option<Box<Around>>,
    #[cfg(feature = "providers")]
    pub(super) child: Option<String>,
    #[cfg(feature = "commands")]
    pub picker: Option<std::sync::Arc<exact_core_engine::forms::Picker>>,
    #[cfg(feature = "commands")]
    pub files: Option<exact_core_engine::forms::FileInput>,
    #[cfg(feature = "commands")]
    pub form: Option<Box<forms::Form>>,
    #[cfg(feature = "commands")]
    pub choices: Option<std::sync::Arc<exact_core_engine::forms::Choices>>,
    #[cfg(feature = "transfers")]
    pub transfer: Option<Box<drag::Site>>,
    #[cfg(feature = "reader")]
    pub document: Option<Box<reader::Packet>>,
    #[cfg(feature = "surfaces")]
    pub drawn: Option<Box<surface::Packet>>,
    #[cfg(feature = "videos")]
    pub video: Option<Box<video::Packet>>,
    #[cfg(feature = "showcase")]
    pub region: Option<Box<regions::Packet>>,
    pub port: Option<Port>,
    pub sticky: Option<scroll::Sticky>,
    /// It stays in place while the window's own content scrolls.
    pub pinned: bool,
    pub material: Option<u32>,
    pub background: Option<exact_scene::Paint>,
    pub row: Option<lines::Row>,
    /// For a presenter that composes every box, and for GTK text areas.
    pub inner: Option<Box<Inner>>,
    /// The width its text was measured with, before it moved to whole pixels.
    #[cfg_attr(not(feature = "wayland-desktop"), allow(dead_code))]
    pub span: f32,
    pub target: Target,
    pub kind: Kind,
    pub rect: Rect,
    pub enabled: bool,
    pub title: String,
    pub runs: Vec<text::Run>,
    /// The lines of a text, as layout placed them.
    #[cfg(feature = "uniform")]
    pub words: String,
    pub name: String,
    /// The text of the elements in `aria-describedby`.
    pub description: String,
    pub meta: exact_core_engine::TerminalNodeMeta,
    pub motion: Option<Box<motion::Motion>>,
    pub hover: Option<Box<native::hover::Hover>>,
    /// What moves inside can leave this box without being cut off.
    pub spills: bool,
    /// Its opacity is below 1 or can change, so its widget draws it and its contents as one.
    pub fades: bool,
    pub menu: Option<Box<layers::Command>>,
    #[cfg(all(feature = "commands", feature = "origin"))]
    pub link: Option<std::sync::Arc<origin::links::Link>>,
    pub handle: Option<Box<height::Handle>>,
    pub role: Role,
    /// The role that the author wrote. A link keeps it for the keys of the grid around it.
    pub written: Role,
    /// The keys that Exact supplies in a toolbar or a grid. A listbox or a tree has `items` too.
    pub keys: Option<exact_core_engine::recovery::GroupKeys>,
    pub items: Option<std::sync::Arc<crate::focus_group::Choices>>,
    pub state: u32,
    pub value: u32,
    pub symbol: Option<&'static str>,
    /// The line runs right to left, so a theme icon that points along it is mirrored.
    pub rtl: bool,
    pub graphic: Option<vector::Graphic>,
    pub photo: Option<raster::Photo>,
    pub multiline: bool,
    pub hidden: bool,
    /// A button with `aria-actions`.
    pub acts: bool,
    /// A link whose page the person can open in another window.
    pub apart: bool,
    pub parent: Option<Target>,
    pub group: bool,
    pub passive: bool,
    /// A text in a button that the app leaves to the pointer. A press on it is the button's.
    pub in_button: bool,
    pub modal: bool,
    #[cfg(feature = "custom-sidebar")]
    pub sidebar: bool,
    pub font: Option<f32>,
    pub ink: Option<u32>,
    pub language: exact_schema::Language,
    pub style: Option<exact_scene::TextStyle>,
}

/// Where a box shows its content, as whole-pixel or authored insets from its
/// top, right, bottom and left edges.
#[derive(Clone, PartialEq, Default)]
pub(in crate::desktop) struct Inner {
    pub parts: inline::Parts,
    /// The border of a box that clips what it contains, or of a field that clips its hint.
    pub clip: Option<[i32; 4]>,
    /// The padding and border around the box's own text.
    pub text: [f32; 4],
}

pub(in crate::desktop) struct Modal {
    pub target: Target,
    pub palette: paint::Palette,
    pub opacity: f32,
    pub motion: Option<Box<motion::Motion>>,
    pub veil: Option<u32>,
    pub material: Option<u32>,
    pub radius: f32,
    pub title: String,
    pub rect: Rect,
    pub alert: bool,
    /// Where the focus can go when the dialog opens, the best first. Only its first frame says.
    pub stops: Option<Vec<Target>>,
    /// What the dialog itself hears.
    pub meta: Box<exact_core_engine::TerminalNodeMeta>,
}

pub(in crate::desktop) enum Background {
    Pixels(Vec<u8>),
    Fills(std::sync::Arc<[paint::Quad]>),
}
