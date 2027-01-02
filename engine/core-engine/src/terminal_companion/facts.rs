//! What a host reads of one node beside the scene, and how it is read from the row.
use super::*;
use exact_core::scene_delta::columns::Set;
use exact_core_plan::native_tables::placeholder_choices;

pub(super) type Columns<'a> = Option<&'a dyn Set>;

pub(super) fn text(columns: Columns<'_>, key: PropId) -> Option<String> {
    carried::column_text(columns?, key)?.try_string().ok()
}

pub(super) fn horizontal(columns: Columns<'_>) -> bool {
    let way = columns.and_then(|set| carried::column_text(set, PropId::AccessibilityOrientation));
    way.is_some_and(|way| way.with_str(|way| way == "horizontal"))
}

/// Optional settings carried alongside a control’s value.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FieldPreferences {
    #[cfg(feature = "painted-range")]
    pub radio_group: Option<String>,
    pub autofocus: bool,
    pub autocorrect: Option<String>,
    pub spellcheck: Option<bool>,
    pub writing_suggestions: Option<bool>,
    pub text_replacement: Option<bool>,
    pub input_mode: Option<String>,
    pub max_length: Option<u32>,
    pub capitalization: Option<String>,
    pub completion: Option<String>,
    pub enter_key: Option<String>,
    pub read_only: bool,
    pub invalid: Option<String>,
    pub placeholder_colour: Option<[u32; 2]>,
    /// The hints to choose from, one on each line, for a system control with a font and a box of its
    /// own. The field's `placeholder` is the choice for those of the layout.
    pub hints: Option<String>,
    /// The painted ranges of the text. Later ones win.
    #[cfg(feature = "field-decorations")]
    pub decorations: Option<Box<[FieldDecoration]>>,
}

/// A range of a field's text and its paint (LLP 1114.007).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldDecoration {
    /// UTF-16 offsets. The range stops before the second.
    pub range: [u32; 2],
    /// As in the scene's `FieldSpan`.
    pub flags: u32,
    /// The light and the dark colour, each 0xRRGGBBAA.
    pub colour: [u32; 2],
    pub background: [u32; 2],
}

/// The start of `inserted` that a field's `maxlength` leaves room for between the two parts
/// of its text that stay. The limit counts UTF-16 units and never cuts inside a character.
pub fn fit_field<'a>(limit: Option<u32>, kept: [&str; 2], inserted: &'a str) -> &'a str {
    let Some(limit) = limit else { return inserted };
    let units = |s: &str| s.encode_utf16().count();
    let mut room = (limit as usize).saturating_sub(kept.into_iter().map(units).sum());
    let past = inserted.char_indices().find(|(_, c)| {
        let left = room.checked_sub(c.len_utf16());
        room = left.unwrap_or(0);
        left.is_none()
    });
    past.map_or(inserted, |(end, _)| &inserted[..end])
}

pub(super) fn preferences(
    columns: Columns<'_>,
    control: Option<&str>,
    colour: Option<[u32; 2]>,
    placeholder: Option<String>,
) -> Option<Box<FieldPreferences>> {
    let flag = |prop: PropId| match columns?.get(prop as u16)? {
        Column::Bool(value) => Some(*value),
        _ => None,
    };
    let prefs = FieldPreferences {
        #[cfg(feature = "painted-range")]
        radio_group: if control == Some("radio") {
            text(columns, PropId::Name).filter(|name| !name.is_empty())
        } else {
            None
        },
        autofocus: carried_bool(columns, PropId::Autofocus),
        autocorrect: text(columns, PropId::Autocorrect),
        spellcheck: text(columns, PropId::Spellcheck).and_then(|v| v.parse().ok()),
        writing_suggestions: text(columns, PropId::WritingSuggestions).and_then(|v| v.parse().ok()),
        text_replacement: flag(PropId::TextReplacement),
        input_mode: text(columns, PropId::InputMode),
        max_length: carried_int(columns, PropId::Maxlength).and_then(|n| {
            let bound = text(columns, PropId::Type);
            let ty = bound.as_deref().or(control).unwrap_or("text");
            let limit = exact_schema::control::text_maxlength(&ty.to_ascii_lowercase(), n)?;
            u32::try_from(limit).ok()
        }),
        capitalization: text(columns, PropId::Autocapitalize),
        completion: text(columns, PropId::Autocomplete),
        enter_key: text(columns, PropId::EnterKeyHint),
        read_only: flag(PropId::Editable) == Some(false),
        invalid: text(columns, PropId::AccessibilityInvalid),
        placeholder_colour: colour,
        hints: text(columns, PropId::Dataset)
            .filter(|data| placeholder_choices(data))
            .and(placeholder),
        #[cfg(feature = "field-decorations")]
        decorations: None,
    };
    (prefs != FieldPreferences::default()).then(|| Box::new(prefs))
}

/// Resolved paragraph facts for hosts using the compact scene catalogue.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ParagraphFacts {
    pub size: f32,
    pub family: u16,
    pub weight: u16,
    pub numeric: u8,
    pub line_height: Option<f32>,
    pub spacing: f32,
    pub clamp: u32,
    pub balance: bool,
    pub break_words: bool,
    pub rtl: Option<bool>,
}

impl ParagraphFacts {
    /// Resolve the ordered runs and emergency wrap policy together. Break-word
    /// keeps a word's intrinsic minimum, while anywhere can shrink it.
    pub fn measurement<'a>(request: &'a TextMeasureRequest<'_>) -> (Cow<'a, str>, bool) {
        let text = match request.runs {
            [run] => Cow::Borrowed(run.text.as_ref()),
            runs => Cow::Owned(runs.iter().map(|run| run.text.as_ref()).collect()),
        };
        let split = match request.paragraph.overflow_wrap {
            OverflowWrap::Normal => false,
            OverflowWrap::BreakWord => matches!(request.width, AxisOffer::Definite(_)),
            OverflowWrap::Anywhere => true,
        };
        (text, split)
    }

    /// Apply the same Markdown whitespace default when painting and measuring.
    pub fn wrapping(meta: Option<&TerminalNodeMeta>) -> (WhiteSpace, bool) {
        let Some(meta) = meta else {
            return Default::default();
        };
        let authored = viewport::compact_white_space(meta.white_space);
        let space = viewport::text_white_space(false, meta.markup_markdown, authored);
        (space, meta.paragraph.is_some_and(|p| p.break_words))
    }

    /// Hard lines with the same spaces for bitmap and platform labels.
    pub fn lines(text: &str, space: WhiteSpace) -> impl Iterator<Item = Cow<'_, str>> {
        let breaks = space.preserves() || space == WhiteSpace::PreLine;
        text.split(move |c| breaks && c == '\n').map(move |line| {
            if space.preserves() {
                return Cow::Borrowed(line);
            }
            let line = line.trim_ascii();
            // After trimming, every collapsible byte has a following byte.
            let collapse = line.as_bytes().windows(2).any(|pair| match pair[0] {
                b' ' => pair[1] == b' ',
                byte => byte.is_ascii_whitespace(),
            });
            if !collapse {
                return Cow::Borrowed(line);
            }
            let mut out = String::with_capacity(line.len());
            exact_core_plan::presentation::append_caption(&mut out, line, 0);
            Cow::Owned(out)
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NavigationFacts {
    pub bar: String,
    pub scroll: Option<String>,
}

pub(super) fn navigation(row: &TextNode) -> Option<Box<NavigationFacts>> {
    let bar = string(row, StringProperty::NavigationBar)?;
    let scroll = string(row, StringProperty::NavigationScroll);
    Some(Box::new(NavigationFacts { bar, scroll }))
}

pub(super) fn tint(
    row: &TextNode,
    paint: Option<&exact_core_plan::paint::PaintInputs<'_>>,
    source: Option<&str>,
) -> (Option<[u32; 2]>, Option<u8>) {
    use exact_core_plan::paint::Tint;
    match paint
        .and_then(|p| p.tint)
        .map(|t| crate::border::resolved_tint(row, t))
    {
        Some(Tint::Pair(pair)) => (Some(pair), None),
        // A symbol takes its ink from its artwork row, which a colour change repaints alone.
        Some(Tint::Role(id)) => {
            let picture = source.is_some_and(|source| !source.starts_with("symbol:"));
            (None, picture.then_some(id))
        }
        Some(Tint::Current) | None => (None, None),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SnapFacts {
    pub axes: (bool, bool, bool),
    pub align: [u8; 2],
    /// Whether a swipe stops here rather than pass this element (`scroll-snap-stop`).
    pub always: bool,
    /// Whether this container's inline axis starts at the right.
    pub rtl: bool,
    pub margin: [i32; 4],
    pub padding: [i32; 4],
}

pub(super) fn presentation<const SPARSE: bool>(
    core: &exact_core::CoreSession,
    row: &TextNode,
    style: &exact_core::style_ir::ComputedStyle,
    typed: bool,
    meta: &mut TerminalNodeMeta,
) {
    use exact_core::style_ir::literal::{scroll_snap_align_along, scroll_snap_type_axes};
    let snap = style.snap();
    if snap != 0 {
        meta.snap = Some(SnapFacts {
            axes: scroll_snap_type_axes(snap & 15),
            margin: exact_core_plan::native_tables::scroll_edges(core, row.id, true),
            padding: exact_core_plan::native_tables::scroll_edges(core, row.id, false),
            align: [false, true].map(|y| scroll_snap_align_along(snap >> 4, y)),
            always: snap & exact_core::style_ir::literal::SNAP_STOP_ALWAYS != 0,
            rtl: style.direction == exact_core_plan::Direction::Rtl,
        });
    }
    meta.sticky = row
        .layout
        .is_some_and(|l| l.sticky() && l.sticky_top_edge());
    meta.pointer_ignored = style.interactive() == Some(false);
    meta.font_slant = style.text.face.slant;
    meta.text_decoration_line = style.effective_decoration();
    meta.white_space = style.white_space();
    meta.text_overflow = style.text_overflow();
    // A field needs the type for its placeholder and editor. An empty run can give its
    // paragraph the line height, and a paragraph of runs its wrapping. A box that underlines
    // the text inside it places that line.
    let typed = typed || style.text_decoration_line() & 1 != 0;
    if let Some(layout) = row
        .layout
        .filter(|l| !SPARSE || typed || row.text != "" || l.parent.is_none() && l.text.directed())
    {
        let text = layout.text;
        let size = text.size(layout.font_size);
        let typo = style.measurement_typography().unwrap_or_default();
        meta.paragraph = Some(ParagraphFacts {
            size,
            family: text.face.family,
            weight: text.scene_weight(false),
            numeric: text.face.numeric,
            line_height: text.start.line_height(size),
            spacing: f32::from_bits(typo.spacing),
            clamp: typo.clamp,
            balance: typo.text_wrap_style == 1,
            break_words: typo.overflow_wrap != 0,
            rtl: text.directed().then_some(layout.direction() as u32 != 0),
        });
    }
}

/// Per-node presentation facts read by `host/terminal` alongside `exact_scene::Snapshot`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TerminalNodeMeta {
    pub id: Option<String>,
    pub test_id: Option<String>,
    pub href: Option<String>,
    pub head_title: Option<String>,
    pub live: Option<String>,
    pub dataset: Option<String>,
    pub has_gesture: bool,
    pub height_drag: bool,
    pub height_owner: bool,
    pub translation: Option<[f32; 2]>,
    pub scale: Option<f32>,
    pub controls: Option<String>,
    pub active_descendant: Option<String>,
    /// The id of the hint that hover or keyboard focus opens.
    pub interest: Option<String>,
    /// The ids of the elements whose text describes this one.
    pub described_by: Option<String>,
    pub navigation: Option<Box<NavigationFacts>>,
    pub background_material: Option<String>,
    pub glass_tint: Option<[u32; 2]>,
    pub tint: Option<[u32; 2]>,
    pub tint_role: Option<u8>,
    pub placeholder: Option<String>,
    pub preferences: Option<Box<FieldPreferences>>,
    pub destructive: bool,
    /// One plus the index of `buttonStyle` in `BUTTON_STYLES`, or 0 for none.
    pub button_style: u8,
    pub popover: Option<Box<terminal_menus::Popover>>,
    /// A popover can name this box.
    pub anchor_name: bool,
    #[cfg(feature = "shortcut-menu")]
    pub context_popover: Option<String>,
    #[cfg(feature = "shortcut-menu")]
    pub auto_menu: bool,
    pub dialog_command: Option<(String, String)>,
    pub toggle: bool,
    pub value: Option<String>,
    pub image_source: Option<String>,
    pub object_fit: u32,
    pub semantic_tag: Option<String>,
    pub aria_keyshortcuts: Option<String>,
    pub secure: bool,
    pub role_log: bool,
    pub aria_busy: bool,
    pub markup_markdown: bool,
    pub has_press: bool,
    pub mouse_press: bool,
    pub has_hover: bool,
    #[cfg(feature = "pointer-events")]
    pub pointer: PointerHandlers,
    #[cfg(feature = "contact-input")]
    pub hears_selection: bool,
    pub sticky: bool,
    pub has_key: bool,
    /// A `keydown`, `keycapture` or `keyup` action, which turns off the keys of the group around it.
    pub supplies_keys: bool,
    /// `aria-orientation="horizontal"`.
    pub horizontal: bool,
    pub has_submit: bool,
    #[cfg(feature = "contact-input")]
    pub has_select: bool,
    /// The authored `tabindex`.
    pub tab_index: Option<i64>,
    pub retain_focus: bool,
    pub border_style: [u8; 4],
    pub opacity: f32,
    /// The declaration can give this node another opacity later. A node without children has this
    /// only in an app with motion, where the exit of its last child can still play in it.
    pub opacity_varies: bool,
    /// The author drew the disabled state, so a host does not fade it.
    pub disabled_styled: bool,
    /// The lines of the node and of the boxes around it.
    pub text_decoration_line: u8,
    pub font_slant: u8,
    pub white_space: u8,
    pub text_overflow: u8,
    pub content_bottom: Option<f32>,
    pub pointer_ignored: bool,
    pub paragraph: Option<ParagraphFacts>,
    pub snap: Option<SnapFacts>,
    pub motion: Option<Box<crate::MotionStyle>>,
    /// The declaration gives this node a color of its own, which can equal the one around it.
    /// Read only in an app with motion.
    pub own_ink: bool,
    /// The looks with the keyboard's focus and while pressed. Their rows name no node.
    #[cfg(not(any(target_os = "ios", target_os = "android", exact_no_scene_colours)))]
    pub held: Option<Box<HeldLooks>>,
    /// The place of this element in an app's own list, tree or grid.
    pub widget: Option<Box<carried::WidgetFacts>>,
}

/// The pointer events that an element handles.
#[cfg(feature = "pointer-events")]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PointerHandlers {
    #[cfg(feature = "windows-cursor")]
    pub cursor: exact_schema::Cursor,
    pub down: bool,
    /// It hears a press before the elements in it do, and holds none.
    pub captures: bool,
    pub moves: bool,
    pub up: bool,
    pub cancel: bool,
    /// `touch-action="none"`: a finger on the element scrolls nothing.
    pub keeps_touch: bool,
    /// Its `hover` action takes a `PointerEvent`.
    pub crosses: bool,
    /// It has a `contextmenu` action.
    pub menu: bool,
    /// It has a `contextPopover`, which an empty name also sets.
    #[cfg(feature = "shortcut-menu")]
    pub opens: bool,
    /// It handles `pan`, which no condition has turned off.
    pub pan: bool,
    /// The directions of [`exact_core_plan::presentation::open_pans`], from which a drag of a
    /// `pan` stays away.
    pub scrolls: u8,
}

#[cfg(feature = "pointer-events")]
impl PointerHandlers {
    /// A cursor alone leaves the press to the element underneath.
    pub fn takes_pointer(self) -> bool {
        self.any() || self.crosses
    }

    pub fn any(self) -> bool {
        self.listens() || self.pan
    }

    /// Whether a press on it is not for a control under it.
    pub fn takes_press(self) -> bool {
        self.any() || self.captures
    }

    /// Whether a secondary click on it runs an action or opens a menu.
    pub fn asks(self) -> bool {
        #[cfg(feature = "shortcut-menu")]
        return self.menu || self.opens;
        #[cfg(not(feature = "shortcut-menu"))]
        self.menu
    }

    /// Whether it handles one of the four pointer events.
    pub fn listens(self) -> bool {
        self.down || self.moves || self.up || self.cancel
    }
}

/// A mouse over an element, in layout pixels.
#[cfg(feature = "pointer-events")]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PointerSample {
    /// From the corner of the element's border box.
    pub border: [f32; 2],
    /// From the corner of the window's content.
    pub client: [f32; 2],
    /// Whether the primary button is down.
    pub pressed: bool,
    /// Bits 0 through 3 are Shift, Control, Alt and Meta.
    pub modifiers: u8,
}

/// A scene command and the chords this owner wins on one desktop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopCommand<K> {
    pub node: u32,
    pub generation: u32,
    pub placement: String,
    pub help: String,
    pub title: String,
    pub enabled: bool,
    pub checked: bool,
    /// The shortcuts this owner can actually use, in declaration order.
    pub keys: Vec<K>,
    /// Its shortcuts that an earlier command owns. It can answer them while keyframes hide that
    /// one, which only the presenter knows.
    pub shared: Vec<K>,
}

impl TerminalNodeMeta {
    /// The field's `maxlength` in UTF-16 units.
    pub fn maxlength(&self) -> Option<u32> {
        self.preferences.as_ref()?.max_length
    }

    /// Whether Tab passes the element. A press and `focus()` still reach it.
    pub fn negative_tab_index(&self) -> bool {
        self.tab_index.is_some_and(|n| n < 0)
    }

    /// An opaque box omitted from a sparse display.
    pub fn plain() -> Self {
        Self {
            opacity: 1.0,
            ..Default::default()
        }
    }
}

#[cfg(feature = "desktop-audio")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioTrack {
    pub node: u32,
    pub generation: u32,
    pub source: String,
    pub paused: bool,
}

/// Settings can change without replacing the track or its decoder.
#[cfg(feature = "desktop-audio")]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlaybackSettings {
    pub volume: Option<f64>,
    pub rate: Option<f64>,
    pub part: Option<VideoPart>,
}

#[cfg(feature = "desktop-audio")]
pub(super) fn playback_settings(row: &TextNode) -> Option<PlaybackSettings> {
    let settings = PlaybackSettings {
        volume: audio_volume(row),
        rate: audio_rate(row),
        part: video_part(row),
    };
    (settings != PlaybackSettings::default()).then_some(settings)
}

/// Absolute times in the source. A missing bound follows that end of the file.
#[cfg(feature = "desktop-audio")]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VideoPart {
    pub start: Option<f64>,
    pub end: Option<f64>,
    pub repeat: bool,
    pub current: Option<f64>,
}

#[cfg(feature = "desktop-audio")]
pub(super) fn video_part(row: &TextNode) -> Option<VideoPart> {
    let set = row.properties.carried()?;
    use PropId::{CurrentTime, EndTime, Loop, StartTime};
    // A false loop can become true on the same load.
    [StartTime, EndTime, Loop, CurrentTime]
        .iter()
        .any(|id| set.get(*id as u16).is_some())
        .then(|| VideoPart {
            start: crate::carried::number(set.as_ref(), StartTime),
            end: crate::carried::number(set.as_ref(), EndTime),
            repeat: carried_bool(Some(set.as_ref()), Loop),
            current: crate::carried::number(set.as_ref(), CurrentTime),
        })
}

#[cfg(feature = "desktop-audio")]
pub enum AudioEvent {
    Play,
    Playing(f64),
    Pause,
    Seeked,
    Ended,
    Error,
    RateChanged(f64),
    RateRefused,
    TimeUpdate(f64),
    DurationChange(f64),
}

/// The source of a Markdown text. A host reads it only when it draws the text.
#[cfg(feature = "markdown-pieces")]
#[derive(Clone, Debug, PartialEq)]
pub struct MarkdownText {
    source: String,
    transform: u8,
    hyphens: exact_schema::Hyphens,
}

#[cfg(feature = "markdown-pieces")]
impl MarkdownText {
    pub(super) fn new(row: &TextNode, style: &exact_core::style_ir::ComputedStyle) -> Self {
        Self {
            source: row.text.with_str(|text| text.into()),
            transform: style.text_transform(),
            hyphens: viewport::paragraph_hyphens(style.typography().hyphens),
        }
    }

    /// The styled runs that the text shows.
    pub fn pieces(&self) -> Vec<exact_markdown::Piece> {
        let mut pieces = carried::markdown_pieces(&self.source, self.transform);
        for piece in &mut pieces {
            let text = std::mem::take(&mut piece.text);
            piece.text = self.hyphens.shown(text.into()).into_owned();
        }
        pieces
    }

    /// The runs in a text of this face, as [`measure_points`](crate::viewport) measures them.
    pub fn runs(&self, face: ParagraphFacts) -> impl Iterator<Item = MarkdownRun> + '_ {
        let mut end = None;
        self.pieces().into_iter().map(move |piece| {
            // Only the marks of a style stand between two runs of one link.
            let marks = |(from, to): (u32, u32)| {
                let source = self.source.encode_utf16().take(to as usize);
                let mut between = source.skip(from as usize);
                between.all(|c| c != u16::from(b']') && c != u16::from(b'<'))
            };
            let start = piece.source.filter(|_| !piece.href.is_empty());
            let continues = end.zip(start.map(|range| range.start)).is_some_and(marks);
            end = piece.source.map(|range| range.end);
            let (size, weight, family, slant) =
                carried::piece_face(&piece, (face.size, face.weight, face.family, 0));
            MarkdownRun {
                face: ParagraphFacts {
                    size,
                    weight,
                    family,
                    ..face
                },
                italic: slant != 0,
                strike: piece.strike,
                link: Some(piece.href).filter(|href| carried::web_link(href)),
                continues,
                text: piece.text,
            }
        })
    }
}

/// A run of a Markdown text for a host with platform fonts.
#[cfg(feature = "markdown-pieces")]
pub struct MarkdownRun {
    pub text: String,
    pub face: ParagraphFacts,
    pub italic: bool,
    pub strike: bool,
    /// The HTTP or HTTPS address that the run opens.
    pub link: Option<String>,
    /// Whether no link ends or starts between the run before it and this one.
    pub continues: bool,
}

/// Windows reads selectable labels and native button captions from the companion (LLP 1258.003).
#[cfg(any(windows, test))]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CaptionFacts {
    pub selectable: bool,
    pub column: bool,
    pub alignment: Option<u32>,
    pub wrap: Option<bool>,
    pub clamp: Option<bool>,
}

#[cfg(any(windows, test))]
impl CaptionFacts {
    pub(super) fn read(
        kind: exact_scene::Kind,
        style: &exact_core::style_ir::ComputedStyle,
    ) -> Self {
        use exact_core::style_ir::{FlexDirection, StylePropId as P};
        use exact_scene::Kind;
        if !matches!(kind, Kind::Button | Kind::Text) {
            return Self::default();
        }
        Self {
            selectable: false,
            column: kind == Kind::Button && style.flex_direction == FlexDirection::Column,
            alignment: style
                .written(P::TEXT_ALIGN)
                .then(|| style.text.alignment(style.direction)),
            wrap: style
                .written(P::WHITE_SPACE)
                .then(|| !matches!(style.white_space(), 1 | 2)),
            clamp: style
                .written(P::LINE_CLAMP)
                .then(|| style.typography().clamp == 1),
        }
    }
}

/// Companion snapshot locked to a specific `exact_scene::Revision` sequence number.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TerminalCompanion {
    #[cfg(any(windows, test))]
    pub(super) captions: Option<Box<BTreeMap<u32, CaptionFacts>>>,
    pub revision: u64,
    pub open_modals: Vec<String>,
    /// Repeated sites can share equal facts while keeping distinct input targets.
    pub nodes: BTreeMap<u32, Arc<TerminalNodeMeta>>,
    #[cfg(feature = "desktop-audio")]
    pub audio: BTreeMap<u32, AudioTrack>,
    #[cfg(feature = "desktop-audio")]
    pub playback: BTreeMap<u32, Box<PlaybackSettings>>,
    /// What the app asks of the player of each video.
    #[cfg(feature = "gtk-video")]
    pub videos: BTreeMap<u32, super::VideoFacts>,
    /// Each Markdown text. Its `Text` row holds the words it shows without their looks.
    #[cfg(feature = "markdown-pieces")]
    pub markdown: BTreeMap<u32, MarkdownText>,
    /// The top, right, bottom and left distances from a box to its text. A field that has none
    /// gets the host's own margins.
    pub insets: BTreeMap<u32, [f32; 4]>,
    pub(super) presentation: Option<Box<Presentation>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Presentation {
    pub scopes: BTreeMap<u32, exact_core_plan::paint::ColourScope>,
    pub custom_sidebar: Option<u32>,
    pub still_transitions: bool,
}

impl TerminalCompanion {
    /// Whether this update jumps straight to changed transition targets.
    pub fn still_transitions(&self) -> bool {
        self.presentation
            .as_ref()
            .is_some_and(|p| p.still_transitions)
    }

    /// The visible aside selected for this revision.
    pub fn custom_sidebar(&self) -> Option<u32> {
        self.presentation.as_ref()?.custom_sidebar
    }

    pub fn has_colour_scopes(&self) -> bool {
        self.presentation
            .as_ref()
            .is_some_and(|p| !p.scopes.is_empty())
    }

    pub fn colour_scope(&self, id: u32) -> Option<exact_core_plan::paint::ColourScope> {
        self.presentation.as_ref()?.scopes.get(&id).copied()
    }

    #[cfg(any(windows, test))]
    pub fn caption(&self, id: u32) -> CaptionFacts {
        self.captions
            .as_ref()
            .and_then(|map| map.get(&id))
            .copied()
            .unwrap_or_default()
    }

    pub fn node(&self, id: u32) -> Option<&TerminalNodeMeta> {
        self.nodes.get(&id).map(Arc::as_ref)
    }

    /// The dialog with this `id`. Another element can have the same `id` or `testId`.
    pub fn dialog(&self, id: &str) -> Option<u32> {
        self.nodes.iter().find_map(|(&node, m)| {
            let dialog = m.semantic_tag.as_deref() == Some("dialog");
            (dialog && m.id.as_deref() == Some(id)).then_some(node)
        })
    }

    #[cfg(not(any(target_os = "ios", target_os = "android", exact_no_scene_colours)))]
    pub fn held(&self, node: u32) -> Option<&HeldLooks> {
        self.nodes.get(&node)?.held.as_deref()
    }

    /// Resolve neutral scene roles identically for a host and its drawing requests.
    #[cfg(not(any(target_os = "ios", exact_no_scene_colours)))]
    pub fn neutral_role(
        role: exact_scene::ColourRole,
        dark: bool,
        accent: Option<u32>,
    ) -> Option<u32> {
        let id = (role as u8).checked_sub(1)?;
        let r = exact_schema::metrics::role_of(id)?;
        let neutral = if dark {
            r.neutral_dark
        } else {
            r.neutral_light
        };
        if let Some(accent) = accent {
            use exact_scene::ColourRole::*;
            match role {
                AccentColor | LinkText | Link | Symbol | ButtonText => return Some(accent),
                Highlight => {
                    return Some((accent & !255) | ((accent & 255) * (neutral & 255) + 127) / 255)
                }
                AccentColorText => return Some(crate::border::contrast_ink(accent, dark)),
                _ => {}
            }
        }
        Some(neutral)
    }

    pub fn retains_focus(&self, scene: &exact_scene::Snapshot, node: u32) -> bool {
        core::iter::successors(Some(node), |&n| scene.parent(n))
            .any(|n| self.nodes.get(&n).is_some_and(|meta| meta.retain_focus))
    }
}

pub(super) fn string(row: &TextNode, field: StringProperty) -> Option<String> {
    row.properties.owned(field).ok().flatten()
}

pub(super) fn href(row: &TextNode) -> Option<String> {
    string(row, StringProperty::Href).filter(|s| !s.is_empty())
}

pub(super) fn carried_str(row: &TextNode, prop: PropId) -> Option<String> {
    carried::owned_text(&row.properties, prop)
}

pub(super) fn button_style(set: Columns<'_>) -> u8 {
    carried::style_index(set, PropId::ButtonStyle, exact_schema::BUTTON_STYLES) as u8
}

pub(super) fn popover(
    plan: &Plan,
    site: u32,
    row: &TextNode,
    columns: Columns<'_>,
    windows: bool,
) -> Option<Box<terminal_menus::Popover>> {
    let (target, hide) = menu_action(columns)?;
    let root = target.is_none();
    let menu = root && row.properties.has_role_token("menu");
    // Other hosts with panels link them with context menus.
    let panels = windows || cfg!(feature = "shortcut-menu");
    let tooltip = root && row.properties.has_role_token("tooltip");
    let panels = panels && root && !menu && !tooltip;
    let kind = text(columns, PropId::Popover).filter(|_| root);
    let hint = tooltip || kind.as_deref() == Some("hint");
    let area = plan
        .node(exact_plan::NodesId(site))
        .bindings
        .iter()
        .find_map(|id| {
            let binding = plan.binding(id);
            if !binding.is_style(exact_schema::StyleId::PositionArea) {
                return None;
            }
            exact_schema::PositionArea::from_name(binding.direct_text(plan)?.trim())
        });
    Some(Box::new(terminal_menus::Popover {
        system_menu: windows && menu,
        anchored: root
            && (windows || panels)
            && columns.is_some_and(|set| set.get(PropId::PositionAnchor as u16).is_some()),
        panel: (panels && (windows || !hint)).then(|| terminal_menus::Panel {
            manual: kind.as_deref() == Some("manual"),
            default_surface: carried_bool(columns, PropId::DefaultSurface),
        }),
        site,
        target,
        hide,
        show: shows(columns),
        hint,
        anchor: None,
        area: area.unwrap_or_default(),
    }))
}

/// Whether the button's `popovertargetaction` is `show`.
pub(super) fn shows(columns: Columns<'_>) -> bool {
    text(columns, PropId::Popovertargetaction)
        .is_some_and(|a| exact_core_plan::native_tables::is_popover_show_action(&a))
}

pub(super) fn menu_action(columns: Columns<'_>) -> Option<(Option<String>, bool)> {
    let set = columns?;
    let text = |key| carried::column_text(set, key);
    let target = text(PropId::Popovertarget).and_then(|s| s.try_string().ok());
    if target.is_none() {
        text(PropId::Popover)?;
    }
    let hide = text(PropId::Popovertargetaction)
        .is_some_and(|s| s.with_str(exact_core_plan::native_tables::is_popover_hide_action));
    Some((target, hide))
}

pub(super) fn carried_int(columns: Columns<'_>, prop: PropId) -> Option<i64> {
    match columns?.get(prop as u16)? {
        Column::Int(n) => Some(*n),
        _ => None,
    }
}

#[cfg(feature = "desktop-audio")]
pub(super) fn audio_rate(row: &TextNode) -> Option<f64> {
    use exact_core::scene_delta::columns::Value;
    let rate = match row.properties.carried()?.get(PropId::PlaybackRate as u16)? {
        Value::Int(n) => *n as f64,
        Value::Float(bits) => f64::from_bits(*bits),
        _ => 1.,
    };
    Some(if rate.is_finite() {
        rate.clamp(0.25, 4.)
    } else {
        1.
    })
}

#[cfg(feature = "desktop-audio")]
pub(super) fn audio_volume(row: &TextNode) -> Option<f64> {
    use exact_core::scene_delta::columns::Value;
    let set = row.properties.carried()?;
    if carried_bool(Some(set.as_ref()), PropId::Muted) {
        return Some(0.);
    }
    let level = match set.get(PropId::Volume as u16) {
        Some(Value::Int(n)) => *n as f64,
        Some(Value::Float(bits)) => f64::from_bits(*bits),
        None => return set.get(PropId::Muted as u16).map(|_| 1.),
        _ => return Some(0.),
    };
    Some(if level.is_finite() {
        level.clamp(0., 1.)
    } else {
        0.
    })
}

pub(super) fn carried_bool(columns: Columns<'_>, prop: PropId) -> bool {
    match columns.and_then(|set| set.get(prop as u16)) {
        Some(Column::Bool(value)) => *value,
        Some(Column::Str(text)) => text.with_str(|s| s.eq_ignore_ascii_case("true")),
        _ => false,
    }
}

/// The authored facts. The engine writes those of a virtualized list's own rows, whose
/// numbers a host reads with `widget_facts`.
pub(super) fn widget(columns: Columns<'_>) -> Option<Box<carried::WidgetFacts>> {
    let set = columns?;
    if set.get(PropId::ListItemKey as u16).is_some() {
        return None;
    }
    let mut facts = carried::WidgetFacts::read(set).map(Box::new);
    if let Some(spin) = carried::SpinFacts::read(set) {
        facts.get_or_insert_default().spin = Some(Box::new(spin));
    }
    facts
}

// List identity and accessibility ordinals belong to the scene. They do
// not carry extra companion fields. Unknown columns take the full path.
pub(super) fn carried_metadata(
    #[cfg(feature = "shortcut-menu")] row: &TextNode,
    columns: Columns<'_>,
    meta: &mut TerminalNodeMeta,
) -> bool {
    use PropId::{AccessibilityPosInSet, AccessibilitySetSize, ListItemKey};
    let Some(set) = columns else {
        return false;
    };
    meta.widget = widget(columns);
    if set.rows().iter().all(|(id, _)| {
        matches!(
            PropId::from_wire(*id),
            Some(AccessibilityPosInSet | AccessibilitySetSize | ListItemKey)
        )
    }) {
        return false;
    }
    meta.controls = text(columns, PropId::AccessibilityControls);
    meta.active_descendant = text(columns, PropId::AccessibilityActiveDescendant);
    meta.horizontal = horizontal(columns);
    meta.interest = text(columns, PropId::Interestfor);
    meta.described_by = text(columns, PropId::AccessibilityDescribedBy);
    #[cfg(feature = "shortcut-menu")]
    {
        meta.context_popover = text(columns, PropId::ContextPopover);
        meta.pointer.opens = meta.context_popover.is_some();
        meta.auto_menu = row.properties.has_role_token("menu")
            && text(columns, PropId::Popover).as_deref() == Some("auto");
    }
    meta.live = text(columns, PropId::AccessibilityLive);
    meta.dataset = text(columns, PropId::Dataset);
    meta.height_drag = text(columns, PropId::HeightDragFor).is_some();
    meta.head_title = text(columns, PropId::HeadTitle);
    meta.aria_keyshortcuts = text(columns, PropId::AccessibilityKeyShortcuts);
    meta.tab_index = carried_int(columns, PropId::TabIndex);
    meta.retain_focus = carried_bool(columns, PropId::RetainFocus);
    meta.aria_busy = carried_bool(columns, PropId::AccessibilityBusy);
    meta.markup_markdown = carried::markdown_in(columns);
    meta.background_material = text(columns, PropId::BackgroundMaterial);
    meta.dialog_command = text(columns, PropId::Command).zip(text(columns, PropId::Commandfor));
    meta.destructive = carried_bool(columns, PropId::Destructive);
    meta.button_style = button_style(columns);
    meta.disabled_styled = carried_bool(columns, PropId::DisabledStyled);
    meta.toggle = set.get(PropId::AccessibilityPressed as u16).is_some();
    true
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    pub(super) fn take_companion<const SPARSE: bool>(
        &mut self,
        previous: Option<&TerminalCompanion>,
    ) -> Result<Option<(Revision, TerminalCompanion)>, String> {
        // The first publication selects the presenter for this scene. Both
        // companion hosts resolve menu targets and track open modals themselves.
        #[cfg(exact_native)]
        if self.view.last.is_none() {
            self.view.sites.dialogs = false;
        }
        // Consume the policy even when this turn publishes nothing.
        let still = self.session.as_mut().is_some_and(|s| {
            !s.drain_matching_commands(|name| name == "motion")
                .is_empty()
        });
        let mut walked = false;
        let rev = match self.take_revision_observing_edits(|_| walked = true)? {
            Some(rev) => rev,
            None if walked
                && previous.is_some_and(|p| self.has_terminal_metadata_change::<SPARSE>(p)) =>
            {
                self.metadata_revision()?
            }
            None => return Ok(None),
        };
        let mut companion =
            self.extract_terminal_companion::<SPARSE>(rev.header.revision, previous);
        if still {
            companion
                .presentation
                .get_or_insert_default()
                .still_transitions = true;
        }
        Ok(Some((rev, companion)))
    }
}
