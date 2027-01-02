//! The language, face, colour and lines of a node's text.
use super::*;

/// What the projection of a node knows about its text.
pub(super) struct Typeset<'a> {
    pub(super) kind: Kind,
    #[cfg(exact_typography)]
    pub(super) site: Site,
    pub(super) row: &'a TextNode,
    pub(super) carried_ref: Option<&'a dyn exact_core::scene_delta::columns::Set>,
    pub(super) extended: Option<exact_core::layout_seam::Extended>,
    pub(super) computed_style: Option<&'a exact_core::style_ir::ComputedStyle>,
    pub(super) typography: Option<exact_core::scene_delta::Typography>,
    /// The node has a heading row, which keeps its own size.
    pub(super) headed: bool,
    pub(super) is_markdown: bool,
    /// The node has a label that a screen reader speaks.
    #[cfg(any(
        exact_text_language,
        not(any(target_os = "android", target_os = "ios", exact_no_scene_colours))
    ))]
    pub(super) labelled: bool,
    #[cfg(any(
        exact_text_language,
        not(any(target_os = "android", target_os = "ios", exact_no_scene_colours))
    ))]
    pub(super) picker: bool,
    /// The role that a selected item gives the text, and whether the text is a run of another.
    #[cfg(exact_host_appkit)]
    pub(super) ink: (u8, bool),
}

impl<const SELECT: u32> Sites<SELECT> {
    pub(super) fn typeset(
        &self,
        #[cfg_attr(not(exact_host_appkit), allow(unused_variables))]
        core: &exact_core_plan::paint::Reader<'_>,
        sides: &mut exact_scene::Sides,
        node: u32,
        of: Typeset<'_>,
    ) -> Result<(), String> {
        #[cfg_attr(
            any(target_os = "android", target_os = "ios", exact_no_scene_colours),
            allow(unused_variables)
        )]
        let Typeset {
            kind,
            #[cfg(exact_typography)]
            site,
            row,
            carried_ref,
            extended,
            computed_style,
            typography,
            headed,
            is_markdown,
            #[cfg(any(
                exact_text_language,
                not(any(target_os = "android", target_os = "ios", exact_no_scene_colours))
            ))]
            labelled,
            #[cfg(any(
                exact_text_language,
                not(any(target_os = "android", target_os = "ios", exact_no_scene_colours))
            ))]
            picker,
            #[cfg(exact_host_appkit)]
                ink: (selection_ink, run),
        } = of;
        #[cfg(any(
            exact_text_language,
            not(any(target_os = "android", target_os = "ios", exact_no_scene_colours))
        ))]
        {
            // UIKit and AppKit keep the text of an editor in the system's language.
            let typeset = typography.is_some()
                && (kind != Kind::Field || cfg!(not(any(target_os = "ios", exact_host_appkit))));
            // A screen reader also reads the name, and on Android the description, of an element
            // that shows no text of its own.
            let named = cfg!(any(
                target_os = "ios",
                exact_host_appkit,
                exact_android_canvas
            )) && labelled
                || cfg!(exact_android_canvas)
                    && carried_ref.is_some_and(|set| {
                        carried::column_text(set, PropId::AccessibilityHint).is_some()
                    });
            if let Some(row) = extended.filter(|_| typeset || named || picker) {
                let language = exact_schema::Language::from_bytes(row.typography.language.bytes());
                if !language.tag().is_empty() {
                    let row = exact_scene::TextLanguage::new(node);
                    insert(sides, row, language.tag().into());
                }
            }
        }
        #[cfg(any(
            exact_text_size_limit,
            not(any(target_os = "android", target_os = "ios", exact_no_scene_colours))
        ))]
        if kind.drawn_by_role() || kind == Kind::NativeView {
            let limit = row.layout.map_or(0, |l| l.text_limit());
            if limit != 0 {
                side(sides, exact_scene::TextSizeLimit::new(node, limit.into()));
            }
        }
        #[cfg(any(
            exact_text_line_ink,
            not(any(target_os = "android", target_os = "ios", exact_no_scene_colours))
        ))]
        if let Some(style) = computed_style {
            line_ink(sides, node, kind, style);
            // The host follows a line through boxes that have no letters of their own.
            if typography.is_none() && underlines_inside(kind, style) {
                let owner = row.layout.filter(|_| style.text_decoration_line() & 1 != 0);
                #[cfg(exact_typography)]
                let text = owner.map(|layout| layout.text).unwrap_or_default();
                #[cfg(exact_typography)]
                side(
                    sides,
                    TextStyle {
                        node,
                        decoration: u32::from(style.effective_decoration()),
                        weight: text.scene_weight(false).into(),
                        own_weight: text.own_weight().into(),
                        family: text.face.family.into(),
                        slant: text.face.slant.into(),
                        numeric: text.face.numeric.into(),
                        ..Default::default()
                    },
                );
                if let Some(layout) = owner {
                    side(sides, Font::new(node, layout.text.size(layout.font_size)));
                    if layout.text.colour() {
                        let [light, dark] = layout.text.ink(layout.color, layout.dark);
                        side(sides, TextColour::new(node, light, dark));
                    }
                }
            }
        }
        if let Some(text) = typography {
            // Android draws text and sets up its editors with the size layout measured.
            // Native headings keep their own size, even with an app-defined root.
            let resolved = cfg!(exact_android_canvas)
                || (SELECT & exact_core_plan::ROOT_FONT != 0 && self.root_font);
            #[cfg(exact_host_appkit)]
            let resolved = resolved
                && (core.body_font().app_selected()
                    || match kind {
                        Kind::Field | Kind::Select => computed_style
                            .as_deref()
                            .is_none_or(|style| style.button_configuration()[1] == 0),
                        Kind::Text => row
                            .layout
                            .and_then(|layout| layout.parent)
                            .and_then(|parent| core.computed_style(parent))
                            .is_none_or(|style| style.button_configuration()[1] == 0),
                        _ => true,
                    });
            let size = text.font.or_else(|| {
                row.layout
                    .filter(|_| resolved && !headed)
                    .map(|layout| layout.text.size(layout.font_size))
            });
            if let Some(font) = size {
                side(sides, Font::new(node, font));
            }
            if let Some([l, d]) = text.color {
                #[cfg(exact_host_appkit)]
                let [l, d] = if kind == Kind::Text && !run {
                    crate::border::appkit_colour(selection_ink, [l, d])
                } else {
                    [l, d]
                };
                side(sides, TextColour::new(node, l, d));
            }
            if text.weight != 0 || text.alignment != 0 || is_markdown || cfg!(exact_typography) {
                let style = TextStyle {
                    node,
                    alignment: text.alignment,
                    weight: text.weight,
                    own_weight: text.own_weight,
                    ..Default::default()
                };
                #[cfg(exact_typography)]
                let style = {
                    let t = extended.map_or_else(Default::default, |r| r.typography);
                    let ws = exact_schema::WhiteSpace::from_wire(t.whitespace)
                        .ok_or("publish a valid white-space operand")?;
                    TextStyle {
                        direction: text.direction,
                        clamp: t.clamp,
                        hyphens: crate::viewport::paragraph_hyphens(t.hyphens) as u32,
                        trim: t.text_box_trim().into(),
                        edge: t.text_box_edge().into(),
                        overflow: t.overflow.into(),
                        spacing: f32::from_bits(t.spacing),
                        decoration: extended.map_or(0, |r| u32::from(r.decoration))
                            | crate::vertical_text_bit(t.writing_mode()),
                        slant: text.face.slant.into(),
                        numeric: {
                            let bits = u32::from(text.face.numeric);
                            #[cfg(exact_numerals)]
                            let bits = bits | (u32::from(t.content_transition()) << 6);
                            bits
                        },
                        family: text.face.family.into(),
                        whitespace: crate::viewport::text_white_space(
                            site.node_type == NodeType::TextInput as u8,
                            is_markdown,
                            ws,
                        ) as u32,
                        baseline: text.baseline,
                        line_height_set: text.has_line_height.into(),
                        line_height: text.line_height,
                        ..style
                    }
                };
                side(sides, style);
            }
        }
        Ok(())
    }
}

/// Whether the host itself draws the underline of this box under the text inside it.
pub(super) fn underlines_inside(kind: Kind, style: &exact_core::style_ir::ComputedStyle) -> bool {
    #[cfg(exact_canvas_images)]
    if kind == Kind::Image {
        return false;
    }
    cfg!(any(
        exact_text_line_ink,
        not(any(
            exact_native,
            target_os = "android",
            target_os = "ios",
            exact_no_scene_colours
        ))
    )) && kind != Kind::Text
        && style.effective_decoration() & 1 != 0
}

/// The look of the lines that a text shows. A host that draws the lines itself also reads the
/// underline of a box around an underlined text, which shows beneath the text's own.
#[cfg(any(
    exact_text_line_ink,
    not(any(target_os = "android", target_os = "ios", exact_no_scene_colours))
))]
fn line_ink(
    sides: &mut exact_scene::Sides,
    node: u32,
    kind: Kind,
    style: &exact_core::style_ir::ComputedStyle,
) {
    if kind != Kind::Text && !underlines_inside(kind, style) {
        return;
    }
    let [underline, through] = style.line_inks();
    let offset = style.underline_offset();
    let lines = u32::from(underline.is_some())
        | u32::from(through.is_some()) << 1
        | u32::from(offset.is_some()) << 2
        | u32::from(style.underline_start()) << 3;
    if lines == 0 {
        return;
    }
    let [underline_light, underline_dark] = underline.unwrap_or_default();
    let [through_light, through_dark] = through.unwrap_or_default();
    side(
        sides,
        exact_scene::TextLineInk {
            node,
            lines,
            underline_light,
            underline_dark,
            through_light,
            through_dark,
            underline_offset: offset.unwrap_or_default(),
        },
    );
}
