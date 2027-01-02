//! A reader of the hybrid delta wire that keeps the node table `Scene.kt` keeps, so a hostless
//! test reads what the Android view receives rather than the session's own snapshot.

#![allow(dead_code)]

use exact_android::fields::CARET_COLOURED_BIT;
use std::collections::{HashMap, HashSet};

const MASK_GEOM: u8 = 1 << 0;
pub const MASK_PAINT: u8 = 1 << 1;
const MASK_TEXT_STYLE: u8 = 1 << 2;
const MASK_CLIP: u8 = 1 << 3;
const MASK_SCROLL: u8 = 1 << 4;
const MASK_CHILDREN: u8 = 1 << 5;
const MASK_TEXT_STR: u8 = 1 << 6;
const MASK_META_STR: u8 = 1 << 7;
const ENTRIES_MAGIC: u32 = 0x454E_5452;
const KIND_SCROLL: u8 = 5;
const AX_VALUE_TAIL_MAGIC: u32 = exact_android::AX_VALUE_TAIL_MAGIC;
const GLYPH_TAIL_MAGIC: u32 = 0x4C47_5845;
const VIDEO_TAIL_MAGIC: u32 = 0x4558_5644;
const VECTOR_TAIL_MAGIC: u32 = 0x4558_5643;
const TRANSFORM_TAIL_MAGIC: u32 = 0x4558_5446;
#[cfg(all(exact_native, exact_gradients))]
pub mod gradients;
const DIALOG_TAIL_MAGIC: u32 = 0x4558_4447;
const NATIVE_VIEW_TAIL_MAGIC: u32 = 0x4558_4E56;

pub const PRESSABLE: u32 = 1 << 0;
pub const EDITABLE: u32 = 1 << 1;
pub const SCROLLS: u32 = 1 << 3;
pub const DISABLED: u32 = 1 << 4;
pub const COVERED: u32 = exact_android::FLAG_COVERED;
pub const DIALOG_ROOT: u32 = exact_android::FLAG_DIALOG_ROOT;

/// One node as the Android view holds it.
#[derive(Clone, Debug, Default)]
pub struct Node {
    pub generation: u32,
    pub kind: u8,
    pub role: u8,
    pub flags: u32,
    pub parent: u32,
    pub frame: [f32; 4],
    pub inert: bool,
    pub autofocus: bool,
    pub windowed: bool,
    pub sticky: bool,
    pub reports_scroll_x: bool,
    pub requested_scroll: [Option<f32>; 2],
    pub snap_runs: Option<String>,
    pub snap_port: Option<(u8, u8, [f32; 4])>,
    pub snap_area: Option<(u32, [u8; 2], u8, [f32; 4])>,
    pub ax_value: u32,
    pub clip: Option<[f32; 4]>,
    pub content_width: f32,
    pub content_height: f32,
    pub max_zoom: Option<f32>,
    pub zoom_state: Option<[f32; 4]>,
    pub background: u32,
    pub light_icons: Option<bool>,
    pub light_navigation: Option<bool>,
    pub glyph_shadow: Option<([f32; 4], u32)>,
    /// Whether each layer is inset, its lengths and its ink. The first layer is on top.
    pub shadows: Vec<(bool, [f32; 4], u32)>,
    /// One pattern tag a byte: the top side in the lowest, then clockwise.
    pub border_patterns: u32,
    pub image_blur: Option<f32>,
    /// The fade in milliseconds and the source of an image's stand-in.
    pub stand_in: Option<(f32, String)>,
    pub hit_slop: Option<[f32; 4]>,
    /// Whether a long press runs an action, and the menu it opens or zero.
    pub context: Option<(bool, u32)>,
    /// Whether the pointer's moves are heard too, on a box that hears its presses.
    pub pointer: Option<bool>,
    /// The buttons whose presses the element offers.
    pub actions: Vec<u32>,
    /// The position, the totals and the indexes in an app's own list, tree or grid, whether
    /// people can select several items, and the name of the role.
    pub set: Option<([i32; 6], u32, String)>,
    pub shared_element: String,
    /// The keys that press the button, each with its modifier bits.
    pub chords: Vec<(u8, String)>,
    pub press: Option<(u8, [f32; 2], u32)>,
    /// The control whose press the row shows, or zero for the node itself.
    pub press_control: u32,
    /// Flags, the elements whose hover shows the paint and the text colour, `[opacity, scale x,
    /// scale y]`, and the background, the four border sides and the text colour in ARGB.
    pub hover: Option<(u32, [u32; 2], [f32; 3], [u32; 6])>,
    pub backdrop: f32,
    pub solid: u32,
    pub radii: [f32; 4],
    /// The vertical radii, where a corner is not a circle.
    pub radii_y: Option<[f32; 4]>,
    /// The keyframes that the box plays.
    pub keyframes: Option<String>,
    pub border_widths: [f32; 4],
    pub border_colors: [u32; 4],
    pub text_color: u32,
    pub has_text_color: bool,
    pub text_flags: u8,
    pub text_align: u8,
    pub font_size: f32,
    pub hint_size: u32,
    pub hint_choices: bool,
    pub hint_line: f32,
    pub letter_spacing: f32,
    pub language: String,
    /// The colours of the underline and of the line through a text.
    pub line_inks: Option<[u32; 2]>,
    /// How far the underline is below the baseline, where the font does not decide it.
    pub underline_offset: Option<f32>,
    pub strike_start: u8,
    /// Whether the underline lies over that of a text around it.
    pub underlines_again: bool,
    /// Whether it is out of the flow of an underlined box and shows its own underline alone.
    pub underlines_apart: bool,
    /// How far a scroller draws past its edges, sideways and up and down.
    pub clip_past: Option<[f32; 2]>,
    /// Whether a line that is too long keeps both of its ends.
    pub cuts_middle: bool,
    pub max_lines: u32,
    pub pointer_none: bool,
    pub opacity: Option<f32>,
    pub children: Vec<u32>,
    pub reading_children: Vec<u32>,
    pub text: String,
    pub label: String,
    pub test_id: String,
    pub image_url: String,
    pub object_fit: u8,
    pub placeholder: String,
    pub interest: u32,
    pub description: String,
    pub picker: Option<(u8, i32, i32)>,
    /// The flags of a file input. Its text is the `accept`.
    pub file: Option<u32>,
    /// Whether a time has a date, its bounds and its step.
    pub time: Option<(bool, [i64; 2], i32)>,
    /// A select's chosen index, then the row, title, value and state of each option.
    pub choices: Option<(i32, Vec<(i64, String, String, bool)>)>,
    /// A slider's value, minimum, maximum and step.
    pub range: Option<[f32; 4]>,
    /// The words of a slider's styled parts: the colours of its track, fill and thumb, the height
    /// of the track and the width of the thumb.
    pub slider_parts: [Option<u32>; 5],
    pub field_insets: [f32; 4],
    pub field_margins: [f32; 2],
    pub field_dark: bool,
    pub markdown: bool,
    pub caret_color: Option<u32>,
    pub max_length: Option<u32>,
    pub field_hints: Option<exact_android::fields::DecodedFieldHints>,
}

/// One navigation entry row of the optional tail.
#[derive(Clone, Copy, Debug)]
pub struct Entry {
    pub node: u32,
    pub modal_group: u32,
    pub presentation: u8,
    pub selected: bool,
}

/// One `audio` of the optional `EXAU` list.
#[cfg(all(exact_native, exact_audio))]
#[derive(Clone, Debug, PartialEq)]
pub struct Audio {
    pub node: u32,
    pub generation: u32,
    pub flags: u32,
    pub volume: f32,
    pub rate: f32,
    #[cfg(exact_media_seek)]
    pub position: f32,
    pub src: String,
    #[cfg(exact_audio_level)]
    pub id: String,
}

/// What one delta carried, beside its effect on the table.
#[derive(Clone, Debug, Default)]
pub struct Applied {
    pub revision: u64,
    pub whole: bool,
    pub encoded: usize,
    pub removed: usize,
    pub masks: HashMap<u32, u8>,
    #[cfg(all(exact_native, exact_video))]
    pub video: Option<exact_android::video::VideoTail>,
    #[cfg(all(exact_native, exact_audio))]
    pub audio: Option<Vec<Audio>>,
    /// The players that `fastSeek` moved, with the milliseconds.
    pub seeks: Vec<(u32, u32)>,
    /// The node of the video that floats, or 0 to close its window.
    pub picture: Option<u32>,
    /// The canvases to save, each with its file, its clip and whether it has a surface.
    pub captures: Vec<(u32, String, Option<[f32; 4]>, bool)>,
    pub pickers: Vec<u32>,
    pub still: bool,
    /// The tickets of the motions that actions await, each with its element.
    pub awaited: Vec<(u32, u32)>,
}

/// The node table built from every delta applied in order.
#[cfg(all(exact_native, any(exact_markdown_labels, exact_field_decorations)))]
pub type SchemedRows = (Vec<u32>, Vec<(u32, bool, String)>);

#[derive(Clone, Debug, Default)]
pub struct Mirror {
    pub revision: u64,
    pub roots: Vec<u32>,
    pub nodes: HashMap<u32, Node>,
    /// The elements that the last change took out and that play an exit, each with its keyframes.
    pub leaving: Vec<(Node, String)>,
    pub entries: Vec<Entry>,
    pub reveals: Vec<[u32; 6]>,
    /// Each toolbar row names its text in the tail.
    pub formats: Vec<String>,
    pub glyph_lines: HashMap<u32, String>,
    #[cfg(all(exact_native, exact_gradients))]
    pub gradients: Option<gradients::GradientTail>,
    /// The removals and the rows of the last `ATOM` tail: node, dark scheme and runs with pills.
    #[cfg(all(exact_native, exact_markdown_labels))]
    pub atoms: Option<SchemedRows>,
    /// The removals and the rows of the last `DECO` tail: node, dark scheme and painted ranges.
    #[cfg(all(exact_native, exact_field_decorations))]
    pub decorations: Option<SchemedRows>,
    #[cfg(all(exact_native, exact_android_placement))]
    pub placements: HashMap<u32, [u32; 5]>,
    #[cfg(all(exact_native, exact_dialogs))]
    pub dialogs: Option<exact_android::dialogs::DialogTail>,
    #[cfg(all(exact_native, exact_native_views))]
    pub native_views: Option<exact_android::native_views::NativeViewTail>,
    /// The views whose colours the last delta sent: whether each is dark, and its authored accent.
    #[cfg(all(exact_native, exact_native_views))]
    pub native_colours: Vec<(u32, bool, Option<u32>)>,
}

pub(super) fn field_hints_len(bytes: &[u8]) -> usize {
    let tag = bytes[0] & 15;
    let limit = matches!(tag, 9 | 11 | 13 | 14);
    let tag = if limit { tag - 8 } else { tag };
    let words = &bytes[if limit { 5 } else { 1 }..];
    let len = match tag {
        0 => 0,
        1 | 2 => 8,
        3 | 7 => 24,
        4 | 5 => 16,
        6 => 32,
        tag => panic!("unexpected field_hints tag {tag}"),
    };
    let caret = matches!(tag, 1 | 3 | 5 | 6)
        && u32::from_le_bytes(words[..4].try_into().unwrap()) & CARET_COLOURED_BIT != 0;
    bytes.len() - words.len() + len + if caret { 4 } else { 0 }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> &[u8] {
        let out = &self.bytes[self.at..self.at + n];
        self.at += n;
        out
    }
    fn u8(&mut self) -> u8 {
        self.take(1)[0]
    }
    fn u32(&mut self) -> u32 {
        u32::from_le_bytes(self.take(4).try_into().unwrap())
    }
    fn u64(&mut self) -> u64 {
        u64::from_le_bytes(self.take(8).try_into().unwrap())
    }
    fn f32(&mut self) -> f32 {
        f32::from_le_bytes(self.take(4).try_into().unwrap())
    }
    fn ids(&mut self) -> Vec<u32> {
        let n = self.u32() as usize;
        (0..n).map(|_| self.u32()).collect()
    }
    fn string(&mut self) -> String {
        let n = self.u32() as usize;
        String::from_utf8(self.take(n).to_vec()).expect("utf-8 string on the wire")
    }
    #[cfg(all(exact_native, any(exact_markdown_labels, exact_field_decorations)))]
    fn schemed_rows(&mut self, magic: &[u8; 4]) -> Option<SchemedRows> {
        if !self.bytes[self.at..].starts_with(magic) {
            return None;
        }
        self.u32();
        let removals = self.ids();
        let rows = (0..self.u32())
            .map(|_| (self.u32(), self.u8() != 0, self.string()))
            .collect();
        Some((removals, rows))
    }
}

/// Decode a single Kotlin operation and return its ticket and activation.
#[cfg(all(exact_native, exact_local_calls))]
pub fn local_call(
    bytes: &[u8],
    package: &str,
    operation: &str,
    args: exact_plan::Value,
) -> (u64, u64) {
    let mut r = Reader { bytes, at: 0 };
    assert_eq!(r.u32() as usize + 4, bytes.len(), "one local call");
    let ticket = r.u64();
    let activation = r.u64();
    assert_eq!(r.string(), package);
    assert_eq!(r.string(), operation);
    // A script's call can have arrays before its value, here none.
    let sent = &bytes[r.at..];
    let sent = sent.strip_prefix(&[0xfe, 0, 0, 0, 0]).unwrap_or(sent);
    assert_eq!(exact_plan::Value::from_bytes(sent).unwrap(), args);
    (ticket, activation)
}

impl Mirror {
    /// Apply one delta as `Scene.applyDelta` does; panics on a malformed buffer.
    pub fn apply(&mut self, bytes: &[u8]) -> Applied {
        let mut r = Reader { bytes, at: 0 };
        let revision = r.u64();
        let _generation = r.u32();
        let frame_kind = r.u8();
        self.leaving = (0..if frame_kind == 3 { r.u32() } else { 0 })
            .map(|_| {
                let id = r.u32();
                let owner = r.u32();
                if owner != id {
                    assert_eq!(self.nodes[&id].children, [owner]);
                }
                (self.nodes[&id].clone(), r.string())
            })
            .collect();
        let mut awaited = Vec::new();
        if bytes[r.at..].starts_with(b"AMXE") {
            r.u32();
            awaited.extend((0..r.u32()).map(|_| (r.u32(), r.u32())));
            assert!(!awaited.is_empty());
        }
        if frame_kind == 2 {
            assert_eq!(r.u32(), exact_android::POSN_MAGIC, "POSN frame magic");
            let count = r.u32() as usize;
            let mut masks = HashMap::with_capacity(count);
            for _ in 0..count {
                let id = r.u32();
                let x = r.f32();
                let y = r.f32();
                let node = self.nodes.get_mut(&id).expect("POSN node exists");
                node.frame[0] = x;
                node.frame[1] = y;
                masks.insert(id, MASK_GEOM);
            }
            assert_eq!(r.at, bytes.len(), "POSN frame read to end");
            self.revision = revision;
            return Applied {
                revision,
                whole: false,
                encoded: count,
                removed: 0,
                masks,
                #[cfg(all(exact_native, exact_video))]
                video: None,
                #[cfg(all(exact_native, exact_audio))]
                audio: None,
                seeks: Vec::new(),
                picture: None,
                captures: Vec::new(),
                pickers: Vec::new(),
                still: false,
                awaited: Vec::new(),
            };
        }
        let whole = frame_kind == 1;
        if whole {
            self.nodes.clear();
            self.glyph_lines.clear();
            #[cfg(all(exact_native, exact_dialogs))]
            {
                self.dialogs = None;
            }
        }
        self.revision = revision;
        self.roots = r.ids();
        let removed = r.ids();
        for id in &removed {
            self.nodes.remove(id);
            self.glyph_lines.remove(id);
        }
        let _renewed = r.ids();
        let count = r.u32() as usize;
        let mut seen_nodes: HashSet<u32> = HashSet::with_capacity(count);
        let mut expected_valued: HashSet<u32> = HashSet::new();
        let mut masks = HashMap::with_capacity(count);
        for _ in 0..count {
            let id = r.u32();
            assert!(
                seen_nodes.insert(id),
                "duplicate node record {id} in wire delta"
            );
            let mask = r.u8();
            masks.insert(id, mask);
            if !self.nodes.contains_key(&id) {
                assert!(
                    mask & MASK_GEOM != 0,
                    "unknown partial node {id} arrived without MASK_GEOM (mask={mask:#x})"
                );
            }
            let node = self.nodes.entry(id).or_default();
            if mask & MASK_GEOM != 0 {
                node.generation = r.u32();
                node.kind = r.u8();
                node.role = r.u8();
                node.flags = r.u32();
                assert_ne!(
                    node.flags
                        & (exact_android::FLAG_AX_EXPANDED | exact_android::FLAG_AX_COLLAPSED),
                    exact_android::FLAG_AX_EXPANDED | exact_android::FLAG_AX_COLLAPSED,
                    "contradictory FLAG_AX_EXPANDED and FLAG_AX_COLLAPSED for node {id}"
                );
                node.parent = r.u32();
                node.frame = [r.f32(), r.f32(), r.f32(), r.f32()];
                let geometry = r.u8();
                node.inert = geometry & 1 != 0;
                node.autofocus = geometry & 16 != 0;
                node.reports_scroll_x = geometry & 2 != 0;
                node.windowed = node.flags & SCROLLS != 0 && geometry & 128 != 0;
                node.sticky = node.flags & SCROLLS == 0 && geometry & 128 != 0;
                node.requested_scroll = [4, 8].map(|bit| (geometry & bit != 0).then(|| r.f32()));
                node.snap_port = (geometry & 32 != 0)
                    .then(|| (r.u8(), r.u8(), std::array::from_fn(|_| r.f32())));
                node.snap_runs = node.snap_port.as_mut().and_then(|(_, flags, _)| {
                    let present = *flags & 2 != 0;
                    *flags &= !2;
                    present.then(|| r.string())
                });
                node.snap_area = (geometry & 64 != 0).then(|| {
                    let owner = r.u32();
                    let align = [r.u8(), r.u8()];
                    let stop = r.u8();
                    (owner, align, stop, std::array::from_fn(|_| r.f32()))
                });
                if node.flags & exact_android::FLAG_AX_VALUED != 0 {
                    expected_valued.insert(id);
                } else {
                    expected_valued.remove(&id);
                    node.ax_value = 0;
                }
            }
            if mask & MASK_PAINT != 0 {
                node.background = r.u32();
                node.border_widths = std::array::from_fn(|_| r.f32());
                node.border_colors = [r.u32(), r.u32(), r.u32(), r.u32()];
                node.radii = std::array::from_fn(|_| r.f32());
                node.radii_y =
                    (node.radii[0].is_sign_negative()).then(|| std::array::from_fn(|_| r.f32()));
                node.radii[0] = node.radii[0].abs();
                node.backdrop = 0.0;
                node.solid = 0;
            }
            if mask & MASK_TEXT_STYLE != 0 {
                // Colour, size, weight, line height, alignment, text flags, opacity, fit, font_family.
                node.text_color = r.u32();
                node.font_size = r.f32();
                r.take(2 + 4);
                let alignment = r.u8();
                node.text_align = alignment & 3;
                node.cuts_middle = alignment & 0x40 != 0;
                node.text_flags = r.u8();
                node.has_text_color = (node.text_flags & 16) != 0;
                node.pointer_none = (node.text_flags & 32) != 0;
                node.opacity = Some(r.f32());
                node.object_fit = r.u8();
                r.take(2);
                node.max_lines = if node.text_flags & 0xc0 == 0x80 {
                    r.u32()
                } else {
                    u32::from(node.text_flags & 0x40 != 0)
                };
                node.letter_spacing = if alignment & 0x80 != 0 { r.f32() } else { 0. };
                node.language = if alignment & 0x20 != 0 {
                    r.string()
                } else {
                    String::new()
                };
                let look = (alignment & 0x10 != 0).then(|| ([r.u32(), r.u32()], r.f32()));
                node.line_inks = look.map(|(inks, _)| inks);
                node.underline_offset = look.map(|(_, at)| at).filter(|at| !at.is_nan());
                let starts = if alignment & 28 == 28 {
                    r.u8()
                } else {
                    alignment & 12
                };
                node.strike_start = starts >> 5;
                node.underlines_again = starts & 8 != 0;
                node.underlines_apart = starts & 4 != 0;
            }
            if mask & MASK_CLIP != 0 {
                let bits = r.u8();
                let rect = [r.f32(), r.f32(), r.f32(), r.f32()];
                node.clip = (bits & 1 != 0).then_some(rect);
                node.clip_past = (bits & 2 != 0).then(|| [r.f32(), r.f32()]);
            }
            if mask & MASK_SCROLL != 0 {
                let (w, h, _lo, _hi) = (r.f32(), r.f32(), r.f32(), r.f32());
                node.content_width = w;
                node.content_height = h;
                let zooms =
                    node.kind == KIND_SCROLL && node.flags & exact_android::FLAG_SCROLL_ZOOM != 0;
                node.max_zoom = zooms.then(|| r.f32());
                node.zoom_state = zooms.then(|| [r.f32(), r.f32(), r.f32(), r.f32()]);
            }
            if mask & MASK_CHILDREN != 0 {
                let count = r.u32();
                let n = count & 0x7fff_ffff;
                node.children = (0..n).map(|_| r.u32()).collect();
                node.reading_children = if count == n {
                    node.children.clone()
                } else {
                    (0..n).map(|_| r.u32()).collect()
                };
            }
            if mask & MASK_TEXT_STR != 0 {
                node.text = r.string();
            }
            if mask & MASK_META_STR != 0 {
                node.label = r.string();
                node.test_id = r.string();
                node.image_url = r.string();
                node.placeholder = r.string();
                let mut has_hints = r.u8();
                node.light_icons = match has_hints {
                    0x40 | 0x41 => {
                        let light = has_hints == 0x41;
                        has_hints = r.u8();
                        Some(light)
                    }
                    _ => None,
                };
                node.light_navigation = (0x42..=0x43).contains(&has_hints).then(|| {
                    let light = has_hints == 0x43;
                    has_hints = r.u8();
                    light
                });
                node.shadows.clear();
                while matches!(has_hints, 0x80 | 0x81) {
                    let lengths = std::array::from_fn(|_| r.f32());
                    node.shadows.push((has_hints == 0x81, lengths, r.u32()));
                    has_hints = r.u8();
                }
                node.glyph_shadow = (has_hints == 0x82).then(|| {
                    let lengths = std::array::from_fn(|_| r.f32());
                    let color = r.u32();
                    has_hints = r.u8();
                    (lengths, color)
                });
                node.border_patterns = 0;
                if has_hints == 0x21 {
                    node.border_patterns = r.u32();
                    has_hints = r.u8();
                }
                node.image_blur = (has_hints == 0x22).then(|| {
                    let radius = r.f32();
                    has_hints = r.u8();
                    radius
                });
                node.stand_in = (has_hints == 0x2e).then(|| {
                    let stand_in = (r.f32(), r.string());
                    has_hints = r.u8();
                    stand_in
                });
                node.hit_slop = (has_hints == 0x20).then(|| {
                    let edges = std::array::from_fn(|_| r.f32());
                    has_hints = r.u8();
                    edges
                });
                node.context = (has_hints & 0xfe == 0x24).then(|| {
                    let context = (has_hints & 1 != 0, r.u32());
                    has_hints = r.u8();
                    context
                });
                node.pointer = matches!(has_hints, 0x2a | 0x2b | 0x2f).then(|| {
                    let moves = has_hints == 0x2b;
                    has_hints = r.u8();
                    moves
                });
                let named = has_hints & 0xf0 == 0x30;
                node.press_control = if named { r.u32() } else { 0 };
                node.press = (named || has_hints & 0xf0 == 0x10).then(|| {
                    let flags = has_hints & 0x0f;
                    let press = (flags, [r.f32(), r.f32()], r.u32());
                    has_hints = r.u8();
                    press
                });
                node.hover = (has_hints == 0x29).then(|| {
                    let (flags, owners) = (r.u32(), [r.u32(), r.u32()]);
                    let factors = [r.f32(), r.f32(), r.f32()];
                    let look = (flags, owners, factors, std::array::from_fn(|_| r.u32()));
                    has_hints = r.u8();
                    look
                });
                node.actions = Vec::new();
                if has_hints == 0x23 {
                    node.actions = r.ids();
                    has_hints = r.u8();
                }
                node.set = (has_hints == 0x28).then(|| {
                    let numbers = std::array::from_fn(|_| r.u32() as i32);
                    let set = (numbers, r.u32(), r.string());
                    has_hints = r.u8();
                    set
                });
                node.interest = if has_hints == 0x2d {
                    let id = r.u32();
                    has_hints = r.u8();
                    id
                } else {
                    0
                };
                node.description = String::new();
                if has_hints == 0x2c {
                    node.description = r.string();
                    has_hints = r.u8();
                }
                node.shared_element = String::new();
                if has_hints == 0x26 {
                    node.shared_element = r.string();
                    has_hints = r.u8();
                }
                node.chords = Vec::new();
                if has_hints == 0x27 {
                    node.chords = (0..r.u8()).map(|_| (r.u8(), r.string())).collect();
                    has_hints = r.u8();
                }
                node.hint_choices = has_hints & 0xf0 == 0x50;
                if node.hint_choices {
                    has_hints &= 15;
                }
                let has_limit = matches!(has_hints, 9 | 11 | 13 | 14);
                node.max_length = has_limit.then(|| r.u32());
                if has_limit {
                    has_hints -= 8;
                }
                node.picker = None;
                node.file = None;
                node.time = None;
                node.choices = None;
                node.range = None;
                node.field_dark = false;
                node.markdown = false;
                node.hint_size = 0;
                node.hint_line = 0.;
                node.caret_color = None;
                node.field_hints = match has_hints {
                    0 | 4 => None,
                    1 | 3 | 5 | 6 => {
                        let traits = r.u32();
                        let hints = exact_android::fields::unpack_traits(traits, r.u32());
                        node.field_dark = traits & (1 << 21) != 0;
                        node.hint_size = traits >> 25;
                        node.markdown = traits & (1 << 24) != 0;
                        node.caret_color = (traits & CARET_COLOURED_BIT != 0).then(|| r.u32());
                        if hints.content_sizing && node.hint_size != 0 {
                            node.hint_line = r.f32();
                        }
                        Some(hints)
                    }
                    15 => {
                        node.file = Some(r.u32());
                        None
                    }
                    2 => {
                        node.picker = Some((has_hints, r.u32() as i32, r.u32() as i32));
                        None
                    }
                    12 => {
                        let dated = r.u8() != 0;
                        node.time = Some((dated, [r.u64() as i64, r.u64() as i64], r.u32() as i32));
                        None
                    }
                    8 => {
                        let chosen = r.u32() as i32;
                        let options = (0..r.u32())
                            .map(|_| (r.u64() as i64, r.string(), r.string(), r.u8() != 0))
                            .collect();
                        node.choices = Some((chosen, options));
                        None
                    }
                    10 => {
                        node.range = Some(std::array::from_fn(|_| r.f32()));
                        let set = r.u8();
                        node.slider_parts =
                            std::array::from_fn(|i| (set & 1 << i != 0).then(|| r.u32()));
                        None
                    }
                    7 => {
                        let _ = (r.u32(), r.f32());
                        None
                    }
                    other => panic!("unexpected field_hints tag {other}"),
                };
                node.field_margins = if matches!(has_hints, 5 | 6) {
                    [r.f32(), r.f32()]
                } else {
                    [0.; 2]
                };
                node.field_insets = if matches!(has_hints, 3 | 4 | 6 | 7) {
                    std::array::from_fn(|_| r.f32())
                } else {
                    [0.; 4]
                };
            }
        }
        if bytes[r.at..].starts_with(b"MOTN") {
            r.take(4);
            let count = r.u32() as usize;
            for _ in 0..count {
                let id = r.u32();
                r.take(28);
                let timing = r.u32();
                for _ in 0..(1 + (timing & 14).count_ones()) {
                    let curve = r.u32();
                    r.take(if curve == 6 { 24 } else { 20 });
                }
                if timing & (8 | 32) != 0 {
                    r.take(8);
                }
                if timing & 64 != 0 {
                    let curve = r.u32();
                    r.take(if curve == 6 { 24 } else { 20 });
                }
                if timing & (64 | 256) != 0 {
                    r.take(4);
                }
                if timing & 2048 != 0 {
                    let len = r.u32();
                    r.take(len as usize);
                }
                let keyframes = (timing & 128 != 0).then(|| r.string());
                if let Some(node) = self.nodes.get_mut(&id) {
                    node.keyframes = keyframes;
                }
            }
        }
        let gestures = r.u32() as usize;
        for _ in 0..gestures {
            let _ = r.u32();
            let _ = r.string();
        }
        let _removed_gestures = r.ids();
        let styles = r.u32() as usize;
        for _ in 0..styles {
            r.take(4 + 1 + 24);
        }
        let reorders = r.u32() as usize;
        for _ in 0..reorders {
            r.take(4 + 1 + 1 + 4 * 4);
            let _ = r.string();
        }
        self.entries.clear();
        if r.at + 4 <= bytes.len()
            && u32::from_le_bytes(bytes[r.at..r.at + 4].try_into().unwrap()) == ENTRIES_MAGIC
        {
            let _ = r.u32();
            let n = r.u32() as usize;
            for _ in 0..n {
                let _visit = r.u64();
                let node = r.u32();
                let _outlet = r.u32();
                let _col = (r.f32(), r.f32());
                let _order = r.u32();
                let modal_group = r.u32();
                let (_column, presentation, flags, _pad) = (r.u8(), r.u8(), r.u8(), r.u8());
                self.entries.push(Entry {
                    node,
                    modal_group,
                    presentation,
                    selected: flags & 1 != 0,
                });
            }
        }
        #[cfg(exact_native)]
        if bytes[r.at..]
            .starts_with(&exact_android::entries_delta::ROUTE_SOURCES_TAIL_MAGIC.to_le_bytes())
        {
            r.u32();
            for _ in 0..r.u32() {
                let (node, _source) = (r.u32(), r.u32());
                // Without the Android canvas the engine pairs shared elements here too.
                let page = self.entries.iter().any(|entry| entry.node == node);
                assert!(page || !self.nodes[&node].shared_element.is_empty());
            }
        }
        #[cfg(exact_native)]
        if bytes[r.at..]
            .starts_with(&exact_android::page_motion::PAGE_MOTION_TAIL_MAGIC.to_le_bytes())
        {
            r.u32();
            for _ in 0..r.u32() {
                let node = r.u32();
                assert!(self.entries.iter().any(|entry| entry.node == node));
                for _ in 0..2 {
                    let (_length, size) = (r.f32(), r.u32() as usize);
                    r.at += size;
                }
            }
        }
        let mut seen_valued: HashSet<u32> = HashSet::new();
        if r.at + 4 <= bytes.len()
            && u32::from_le_bytes(bytes[r.at..r.at + 4].try_into().unwrap()) == AX_VALUE_TAIL_MAGIC
        {
            let _ = r.u32();
            let n = r.u32() as usize;
            assert!(n > 0, "empty AXVL tail must not be emitted");
            assert_eq!(
                n,
                expected_valued.len(),
                "AXVL tail count {n} does not match valued nodes {}",
                expected_valued.len()
            );
            for _ in 0..n {
                let id = r.u32();
                let val = r.u32();
                assert!(
                    val <= exact_android::AX_VALUE_MAX,
                    "ax_value {val} exceeds AX_VALUE_MAX for node {id}"
                );
                assert!(
                    expected_valued.contains(&id) && seen_valued.insert(id),
                    "unexpected or duplicate AXVL entry for node {id}"
                );
                self.nodes.get_mut(&id).expect("AXVL node exists").ax_value = val;
            }
        }
        assert_eq!(
            seen_valued.len(),
            expected_valued.len(),
            "missing AXVL tail for valued nodes"
        );
        if bytes[r.at..].starts_with(b"BLUR") {
            r.take(4);
            for _ in 0..r.u32() {
                let id = r.u32();
                assert_ne!(masks[&id] & MASK_PAINT, 0);
                let node = self.nodes.get_mut(&id).unwrap();
                node.backdrop = r.f32();
                node.solid = r.u32();
                assert_eq!(node.solid >> 24, 255);
            }
        }
        if bytes[r.at..].starts_with(b"DROP") {
            r.take(4);
            for _ in 0..r.u32() {
                assert!(self.nodes.contains_key(&r.u32()));
                assert!(!r.string().is_empty());
            }
        }
        if r.at + 4 <= bytes.len()
            && u32::from_le_bytes(bytes[r.at..r.at + 4].try_into().unwrap()) == GLYPH_TAIL_MAGIC
        {
            let _ = r.u32();
            let faces = r.u32() as usize;
            for _ in 0..faces {
                let _idx = r.u32();
                let _key = r.string();
            }
            let updates = r.u32() as usize;
            for _ in 0..updates {
                let id = r.u32();
                let wire = r.string();
                self.glyph_lines.insert(id, wire);
            }
            let removed_glyphs = r.u32() as usize;
            for _ in 0..removed_glyphs {
                let id = r.u32();
                self.glyph_lines.remove(&id);
            }
        }
        #[cfg(all(exact_native, exact_video))]
        let video_start = r.at;
        if r.at + 4 <= bytes.len()
            && u32::from_le_bytes(bytes[r.at..r.at + 4].try_into().unwrap()) == VIDEO_TAIL_MAGIC
        {
            let _ = r.u32();
            let _whole_v = r.u8();
            let removed_videos = r.u32() as usize;
            for _ in 0..removed_videos {
                let _id = r.u32();
            }
            let upserts = r.u32() as usize;
            for _ in 0..upserts {
                let _id = r.u32();
                let _flags = r.u32();
                let _fit = r.u8();
                let _volume_rate_position = [r.f32(), r.f32(), r.f32()];
                let _src = r.string();
            }
        }
        #[cfg(all(exact_native, exact_video))]
        let video = (r.at != video_start).then(|| {
            exact_android::video::decode_video_tail(&bytes[video_start..r.at])
                .expect("valid EXVD video tail")
        });
        #[cfg(all(exact_native, exact_audio))]
        let audio = bytes[r.at..]
            .starts_with(&exact_android::audio::AUDIO_TAIL_MAGIC.to_le_bytes())
            .then(|| {
                let _ = r.u32();
                let size = r.u32() as usize;
                let end = r.at + size;
                let mut list = Vec::new();
                while r.at < end {
                    list.push(Audio {
                        node: r.u32(),
                        generation: r.u32(),
                        flags: r.u32(),
                        volume: r.f32(),
                        rate: r.f32(),
                        #[cfg(exact_media_seek)]
                        position: r.f32(),
                        src: r.string(),
                        #[cfg(exact_audio_level)]
                        id: r.string(),
                    });
                }
                assert_eq!(r.at, end, "the EXAU list has the length it names");
                list
            });
        let mut seeks = Vec::new();
        if bytes[r.at..].starts_with(b"KSXE") {
            let _ = r.u32();
            let count = r.u32();
            assert!(count > 0, "the EXSK tail has a move");
            seeks.extend((0..count).map(|_| (r.u32(), r.u32())));
        }
        let picture = bytes[r.at..].starts_with(b"PPXE").then(|| {
            let _ = r.u32();
            r.u32()
        });
        let mut captures = Vec::new();
        if bytes[r.at..].starts_with(b"PCXE") {
            let _ = r.u32();
            let count = r.u32();
            assert!(count > 0, "the EXCP tail has a request");
            for _ in 0..count {
                let (node, path) = (r.u32(), r.string());
                let flags = r.u8();
                let clip = (flags & 1 != 0).then(|| [(); 4].map(|()| r.f32()));
                captures.push((node, path, clip, flags & 2 != 0));
            }
        }
        let mut pickers = Vec::new();
        if bytes[r.at..].starts_with(b"PSXE") {
            let _ = r.u32();
            let count = r.u32();
            assert!(count > 0, "the EXSP tail has an input");
            pickers.extend((0..count).map(|_| r.u32()));
        }
        if r.at + 4 <= bytes.len()
            && u32::from_le_bytes(bytes[r.at..r.at + 4].try_into().unwrap()) == VECTOR_TAIL_MAGIC
        {
            let _ = r.u32();
            let _whole_vec = r.u8();
            let rems = r.u32() as usize;
            for _ in 0..rems {
                let _ = r.u32();
            }
            let upserts = r.u32() as usize;
            for _ in 0..upserts {
                let _id = r.u32();
                let _site = r.u32();
                let _flags = r.u8();
                let _cur = r.u32();
                let ovs = r.u32() as usize;
                for _ in 0..ovs {
                    let _rel = r.u32();
                    let pflags = r.u8();
                    let _fill = r.u32();
                    let _stroke = r.u32();
                    let _pcur = r.u32();
                    if pflags & 8 != 0 {
                        let _scalars = [r.f32(), r.f32(), r.f32()];
                        let _outline = r.string();
                    }
                    if pflags & 16 != 0 {
                        let _offset = r.f32();
                        for _ in 0..r.u32() {
                            let _length = r.f32();
                        }
                    }
                    if pflags & 32 != 0 {
                        let _place = [r.u32(), r.u32(), r.u32()];
                    }
                }
            }
        }
        if r.at + 4 <= bytes.len()
            && u32::from_le_bytes(bytes[r.at..r.at + 4].try_into().unwrap()) == TRANSFORM_TAIL_MAGIC
        {
            let _ = r.u32();
            let flags = r.u8();
            assert!(flags <= 7);
            let rems = r.u32() as usize;
            for _ in 0..rems {
                let _ = r.u32();
            }
            let upserts = r.u32() as usize;
            for _ in 0..upserts {
                let _id = r.u32();
                let _ = (r.f32(), r.f32(), r.f32(), r.f32(), r.f32());
                if flags & 2 != 0 {
                    r.f32();
                }
                if flags & 4 != 0 {
                    assert!(r.u32() <= 1);
                    for _ in 0..8 {
                        assert!(r.f32().is_finite());
                    }
                }
            }
        }
        #[cfg(all(exact_native, exact_gradients))]
        {
            self.gradients = None;
            if r.at + 4 <= bytes.len()
                && u32::from_le_bytes(bytes[r.at..r.at + 4].try_into().unwrap())
                    == gradients::GRADIENT_TAIL_MAGIC
            {
                let (tail, consumed) = gradients::decode_gradient_tail_prefix(&bytes[r.at..])
                    .expect("valid EXGR gradient tail");
                self.gradients = Some(tail);
                r.at += consumed;
            }
        }
        #[cfg(all(exact_native, exact_markdown_labels))]
        {
            self.atoms = r.schemed_rows(b"ATOM");
        }
        #[cfg(all(exact_native, exact_field_decorations))]
        {
            self.decorations = r.schemed_rows(b"DECO");
        }
        #[cfg(all(exact_native, exact_dialogs))]
        if r.at + 4 <= bytes.len()
            && u32::from_le_bytes(bytes[r.at..r.at + 4].try_into().unwrap()) == DIALOG_TAIL_MAGIC
        {
            let (tail, consumed) =
                exact_android::dialogs::decode_dialog_tail_prefix(&bytes[r.at..])
                    .expect("valid EXDG dialog tail");
            self.dialogs = Some(tail);
            r.at += consumed;
        }
        let still = bytes[r.at..].starts_with(b"TMXE");
        if still {
            r.u32();
        }
        self.reveals.clear();
        self.formats.clear();
        if bytes[r.at..].starts_with(&0x4558_5256_u32.to_le_bytes()) {
            r.u32();
            let count = r.u32();
            assert!(count > 0);
            let rows = r.at;
            for _ in 0..count {
                self.reveals.push(std::array::from_fn(|_| r.u32()));
            }
            for row in self.reveals.iter().filter(|row| (7..=11).contains(&row[1])) {
                assert_eq!(row[2] as usize, r.at - rows);
                let text = String::from_utf8(r.take(row[3] as usize).to_vec());
                self.formats.push(text.unwrap());
            }
        }
        #[cfg(all(exact_native, exact_android_placement))]
        {
            assert_eq!(r.take(4), b"EXLP");
            self.placements.clear();
            for _ in 0..r.u32() {
                let id = r.u32();
                assert_eq!(self.nodes[&id].generation, r.u32());
                let sequence = r.u32();
                if sequence != 0 {
                    let row = [sequence, r.u32(), r.u32(), r.u32(), r.u32()];
                    assert!(self.placements.insert(id, row).is_none());
                }
            }
        }
        #[cfg(all(exact_native, exact_native_views))]
        {
            self.native_views = None;
            self.native_colours.clear();
            let colours = exact_android::native_views::NATIVE_COLOURS_TAIL_MAGIC.to_le_bytes();
            if bytes[r.at..].starts_with(&colours) {
                r.at += 4;
                for _ in 0..r.u32() {
                    let (node, flags, argb) = (r.u32(), r.u8(), r.u32());
                    let accent = (flags & 2 != 0).then_some(argb);
                    self.native_colours.push((node, flags & 1 != 0, accent));
                }
            }
            if r.at + 4 <= bytes.len()
                && u32::from_le_bytes(bytes[r.at..r.at + 4].try_into().unwrap())
                    == NATIVE_VIEW_TAIL_MAGIC
            {
                let tail = exact_android::native_views::decode_native_views_tail(&bytes[r.at..])
                    .expect("valid EXNV native-view tail");
                self.native_views = Some(tail);
                r.at = bytes.len();
            }
        }
        assert_eq!(r.at, bytes.len(), "the delta is read to its end");
        Applied {
            revision,
            whole,
            encoded: count,
            removed: removed.len(),
            masks,
            #[cfg(all(exact_native, exact_video))]
            video,
            #[cfg(all(exact_native, exact_audio))]
            audio,
            seeks,
            picture,
            captures,
            pickers,
            still,
            awaited,
        }
    }

    /// Whether the view, walking down from its roots as it draws, hit-tests and builds
    /// accessibility, never reaches `id`: it is behind an inert node or detached.
    pub fn occluded(&self, id: u32) -> bool {
        !self.reachable().contains(&id)
    }

    /// Every node the view paints from its roots without crossing a covered route entry.
    pub fn painted(&self) -> Vec<u32> {
        let mut out = Vec::new();
        let mut stack: Vec<u32> = self.roots.iter().rev().copied().collect();
        while let Some(id) = stack.pop() {
            let Some(node) = self.nodes.get(&id) else {
                continue;
            };
            if node.flags & (COVERED | DIALOG_ROOT) != 0 {
                continue;
            }
            out.push(id);
            stack.extend(node.children.iter().rev().copied());
        }
        out
    }

    /// Every node the view reaches from its roots, descending through an authored-inert ancestor
    /// when an active modal entry escapes it while never exposing inert or dialog-root nodes.
    pub fn reachable(&self) -> Vec<u32> {
        let has_modal = self.entries.iter().any(|e| {
            e.modal_group != 0 || e.presentation == exact_scene::Presentation::Sheet as u8
        });
        let mut out = Vec::new();
        let mut stack: Vec<u32> = self.roots.iter().rev().copied().collect();
        while let Some(id) = stack.pop() {
            let Some(node) = self.nodes.get(&id) else {
                continue;
            };
            if node.flags & DIALOG_ROOT != 0 {
                continue;
            }
            if node.inert {
                if has_modal && node.flags & COVERED == 0 {
                    stack.extend(node.reading_children.iter().rev().copied());
                }
                continue;
            }
            out.push(id);
            stack.extend(node.reading_children.iter().rev().copied());
        }
        out
    }

    /// The reachable node carrying `test_id`.
    pub fn by_test_id(&self, test_id: &str) -> Option<u32> {
        self.reachable()
            .into_iter()
            .find(|id| self.nodes[id].test_id == test_id)
    }

    /// Any node carrying `test_id`, reachable or not.
    pub fn any_by_test_id(&self, test_id: &str) -> Vec<u32> {
        let mut out: Vec<u32> = self
            .nodes
            .iter()
            .filter(|(_, n)| n.test_id == test_id)
            .map(|(&id, _)| id)
            .collect();
        out.sort_unstable();
        out
    }

    /// Text under `id`, in order, as the view's accessibility reads a pressable's label.
    pub fn texts_under(&self, id: u32) -> Vec<String> {
        let mut out = Vec::new();
        let mut stack = vec![id];
        while let Some(at) = stack.pop() {
            let Some(node) = self.nodes.get(&at) else {
                continue;
            };
            if node.inert || node.flags & DIALOG_ROOT != 0 {
                continue;
            }
            if !node.text.is_empty() {
                out.push(node.text.clone());
            }
            stack.extend(node.reading_children.iter().rev().copied());
        }
        out
    }

    /// Test ids the view reaches, sorted.
    pub fn reachable_test_ids(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .reachable()
            .into_iter()
            .map(|id| self.nodes[&id].test_id.clone())
            .filter(|t| !t.is_empty())
            .collect();
        out.sort();
        out.dedup();
        out
    }

    /// `id`'s frame in view coordinates (scroll offsets taken as zero).
    pub fn absolute(&self, id: u32) -> [f32; 4] {
        let mut frame = self.nodes[&id].frame;
        let mut at = self.nodes[&id].parent;
        while let Some(p) = self.nodes.get(&at) {
            frame[0] += p.frame[0];
            frame[1] += p.frame[1];
            at = p.parent;
        }
        frame
    }

    /// Whether a later opaque sibling of `id` or of one of its ancestors (or an opaque node
    /// within four levels of one) covers `id`'s frame: the rule `SceneState.coveredByLaterSibling`
    /// gives the view's accessibility tree and native fields, so a covered control is neither
    /// exposed nor pressed through accessibility though it is reachable.
    pub fn covered(&self, id: u32) -> bool {
        let [x, y, w, h] = self.absolute(id);
        let rect = [x, y, x + w, y + h];
        let mut chain = vec![id];
        while let Some(p) = self.nodes.get(chain.last().unwrap()).map(|n| n.parent) {
            if p == 0 || !self.nodes.contains_key(&p) {
                break;
            }
            chain.push(p);
        }
        let mut origin = (0.0, 0.0);
        for (i, &child) in chain.iter().enumerate().rev() {
            let siblings = match chain.get(i + 1) {
                Some(parent) => &self.nodes[parent].children,
                None => &self.roots,
            };
            let later = siblings.iter().skip_while(|&&s| s != child).skip(1);
            if later
                .into_iter()
                .any(|&s| self.subtree_covers(s, origin, rect, 0))
            {
                return true;
            }
            let f = self.nodes[&child].frame;
            origin = (origin.0 + f[0], origin.1 + f[1]);
        }
        false
    }

    fn subtree_covers(&self, id: u32, origin: (f32, f32), rect: [f32; 4], depth: u32) -> bool {
        let Some(n) = self.nodes.get(&id) else {
            return false;
        };
        let opacity = n.opacity.unwrap_or(1.0);
        let [x, y, w, h] = n.frame;
        if n.inert
            || n.flags & (COVERED | DIALOG_ROOT) != 0
            || opacity <= 0.0
            || w <= 0.0
            || h <= 0.0
        {
            return false;
        }
        let (l, t) = (origin.0 + x, origin.1 + y);
        let (r, b) = (l + w, t + h);
        if r <= rect[0] || b <= rect[1] || l >= rect[2] || t >= rect[3] {
            return false;
        }
        let opaque = (n.background >> 24) >= 0xF0 && opacity >= 0.99;
        if opaque
            && l <= rect[0] + 1.0
            && t <= rect[1] + 1.0
            && r >= rect[2] - 1.0
            && b >= rect[3] - 1.0
        {
            return true;
        }
        depth < 4
            && n.children
                .iter()
                .any(|&c| self.subtree_covers(c, (l, t), rect, depth + 1))
    }
}
