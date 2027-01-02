pub use crate::model_names::display_name;
use crate::{
    ahem::{Ahem, FaceSizes, Font, GlyphMetric, DEFAULT_SERIF},
    document::{default_display, metadata, AhemLoad, Child, Document},
    input::Files,
    model_names::{
        atomic, bidi_name, blockify, browser_css, clear_name, display_from, flex, float_name,
        font_face, grid, heading, inline, intrinsic_keyword, overflow_name, size_keyword, Family,
    },
    mutations::ScriptAction,
    parity,
    replaced::{self, ReplacedInfo},
    values::{self, LineHeight, TextAlign, Units},
    VIEWPORT,
};
use compute::compute;
pub(crate) use controls::{field_metrics, select_size};
use exact_layout::*;
use exact_layout_block::BlockMarginTrim;
pub(crate) use grid_tracks::grid_area_parent;
use inline_spacing::css_whitespace;
use std::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

mod baseline;
mod boxes;
mod columns;
mod compute;
mod containment;
mod controls;
mod definite;
mod digits;
mod fieldset;
mod first_line;
mod flex_overlap;
mod flex_percentages;
mod flow;
mod grid_labels;
mod grid_tracks;
mod inline_spacing;
mod positioned;
mod replaced_flow;
mod subgrid;
mod tables;

#[derive(Clone, Copy)]
struct FontStyle {
    family: Family,
    absolute_size: bool,
    size: f32,
    weight: u16,
    line_height: LineHeight,
}

impl FontStyle {
    fn ready(self, doc: &Document<'_>) -> bool {
        self.family == Family::Ahem && self.weight == 400 && doc.ahem != AhemLoad::Unavailable
    }

    fn monospace(self) -> bool {
        self.family == Family::Monospace
    }
}

impl Default for FontStyle {
    fn default() -> Self {
        Self {
            family: Family::Serif,
            absolute_size: false,
            size: 16.,
            weight: 400,
            line_height: LineHeight::Normal,
        }
    }
}

struct Resolved {
    css: String,
    reading: String,
    unstyled: bool,
    only_margins: bool,
    digit_style: digits::Style,
    normal_flow_path: bool,
    nested_grid_box: Option<first_line::NestedGridBox>,
    font: FontStyle,
    display: Display,
    table: tables::TableStyle,
    writing: Writing,
    float: FloatSide,
    clear: ClearSide,
    text_align: TextAlign,
    vertical_align: VerticalAlign,
    bidi: UnicodeBidi,
    hidden: bool,
    positioned: bool,
    hypothetical_inline: bool,
    margin_trim: Option<BlockMarginTrim>,
    size_containment: Option<SizeContainment>,
    column_part: Option<columns::Part>,
    flex_item_keywords: FlexItemKeywords,
    basis_keyword: Option<SizeKeyword>,
    size_keywords: [Option<SizeKeyword>; 2],
    min_size_keywords: [Option<SizeKeyword>; 2],
    max_size_keywords: [Option<SizeKeyword>; 2],
    grid_areas: Option<Vec<String>>,
    grid_lines: [grid_tracks::AxisLines; 2],
    grid_placement_raw: [[String; 2]; 2],
    track_lists: [Option<String>; 4],
    subgrid: Option<subgrid::SharedTracks>,
    abspos_align_self: Option<GridAlignment>,
    abspos_justify_self: Option<GridAlignment>,
    replaced: Option<ReplacedInfo>,
    authored_aspect_ratio: Option<String>,
    unboxed: bool,
    intrinsic_box: Option<containment::Contents>,
}

mod trim;

pub struct Case {
    pub anchors: crate::anchors::Queries,
    tree: SimpleTree,
    quirks_percentage_heights: bool,
    buttons: BTreeSet<NodeKey>,
    pub lines: flow::LineChecks,
    pub nodes: Vec<NodeKey>,
    pub hidden: Vec<bool>,
    pub verified_font: Vec<bool>,
    pub flex_progress: Option<usize>,
    pub reading: crate::reading::Styles,
    /// The root or the body is right-to-left, so the viewport can scroll leftward.
    pub rtl: bool,
    pub shaper: Ahem,
    pub area: &'static str,
}

pub fn convert(
    doc: &Document<'_>,
    doc_path: &str,
    files: &Files,
    font: &Font<'_>,
) -> Result<Case, String> {
    convert_with_overrides(
        doc,
        doc_path,
        files,
        font,
        &BTreeMap::new(),
        &mut FaceSizes::default(),
    )
}

pub fn convert_with_overrides(
    doc: &Document<'_>,
    doc_path: &str,
    files: &Files,
    font: &Font<'_>,
    overrides: &BTreeMap<usize, BTreeMap<String, String>>,
    faces: &mut FaceSizes,
) -> Result<Case, String> {
    let mut anchors = crate::anchors::Queries::default();
    let mut styles = compute(doc, doc_path, files, overrides, &mut anchors)?;
    grid_tracks::validate_placement_edits(doc, &styles)?;
    let mut tree = SimpleTree::default();
    let mut computed: Vec<parity::Computed> = Vec::new();
    let mut leaves: Vec<Option<Rc<dyn MeasureLeaf>>> = vec![None; styles.len()];
    for index in 0..styles.len() {
        if styles[index].unboxed {
            computed.push(parity::compute("display:none;", None, &mut tree.calc).unwrap());
            continue;
        }
        let parent_id = doc.elements[index].parent;
        let parent = parent_id.map(|id| &computed[id]);
        let mut style = styles[index].compute_with_columns(parent, &mut tree.calc)?;
        let document_box = matches!(doc.elements[index].name.as_str(), "html" | "body");
        if style.style.position == Position::Sticky
            && (document_box
                || matches!(styles[index].display, Display::Inline | Display::Contents)
                || style.style.margin.contains(&LengthValue::Auto))
        {
            return Err("sticky placement".into());
        }
        if doc.inline_call
            && document_box
            && !matches!(
                style.text.white_space,
                WhiteSpace::Normal | WhiteSpace::Nowrap
            )
        {
            return Err("script with trailing preserved whitespace".into());
        }
        if document_box
            && !anchors.is_empty()
            && !doc.checks_during_parse()
            && matches!(
                styles[index].margin_trim,
                Some(BlockMarginTrim::End | BlockMarginTrim::Both)
            )
        {
            return Err("anchor harness geometry".into());
        }
        if index == 0
            && (style.style.margin != [LengthValue::Px(0.); 4]
                || style.style.inset != [LengthValue::Auto; 4]
                || styles[index].positioned
                || styles[index].float != FloatSide::None
                || !matches!(styles[index].display, Display::Block | Display::FlowRoot))
        {
            return Err("root placement".into());
        }
        style.style.display = styles[index].display;
        style.style.hypothetical_inline = styles[index].hypothetical_inline;
        style.style.float = styles[index].float;
        style.style.clear = styles[index].clear;
        style.style.flex_item_keywords = styles[index].flex_item_keywords;
        if let Some(kw) = styles[index].basis_keyword {
            style.style.flex_basis = LengthValue::Keyword(kw);
        }
        for a in 0..2 {
            if let Some(kw) = styles[index].size_keywords[a] {
                style.style.size[a] = LengthValue::Keyword(kw);
            }
            if let Some(kw) = styles[index].min_size_keywords[a] {
                style.style.min_size[a] = LengthValue::Keyword(kw);
            }
            if let Some(kw) = styles[index].max_size_keywords[a] {
                style.style.max_size[a] = LengthValue::Keyword(kw);
            }
        }
        styles[index].apply_positioned_alignment(&mut style.style, parent)?;
        let font = styles[index].font;
        style.text.font.weight = font.weight;
        style.text.font.font = match (font.family, font.weight, styles[index].writing.mode) {
            (Family::Serif, 400, WritingMode::HorizontalTb) => DEFAULT_SERIF,
            _ if font.ready(doc) => faces.record(font.size)?,
            _ => FontId(index.try_into().unwrap()),
        };
        let align = styles[index].text_align;
        style.text.text_align = align.line();
        style.style.grid_container.legacy_text_align = align.legacy();
        style.text.vertical_align = styles[index].vertical_align;
        style.text.unicode_bidi = styles[index].bidi;

        let parent_display = parent_id.map(|id| styles[id].display);
        styles[index].apply_grid_tracks(&mut style.style, parent_display, &mut tree.calc)?;
        if let Some(pid) =
            grid_area_parent(doc, index, style.style.position, |p| &computed[p].style)
        {
            style.style.grid_item.placement =
                styles[index].grid_placement(&styles[pid], &computed[pid].style.grid)?;
        }
        if let Some(ref rep) = styles[index].replaced {
            leaves[index] = Some(rep.measurement(
                &mut style.style,
                doc.ancestors(index).map(|i| &computed[i].style),
                styles[index].authored_aspect_ratio.as_deref(),
            )?);
        }
        computed.push(style);
    }
    tables::validate_positioned(doc, &computed)?;
    let mut before_boxes: Vec<Option<(parity::Computed, String)>> =
        (0..styles.len()).map(|_| None).collect();
    let rem = styles.first().map_or(16., |r| r.font.size);
    for (index, maybe_before) in doc.sheet_cascades(crate::css::Subject::Before).enumerate() {
        let Some(before_cascade) = maybe_before? else {
            continue;
        };
        if styles[index].hidden {
            continue;
        }
        let b_units = Units {
            em: (!crate::document::form_control(&doc.elements[index].name))
                .then_some(styles[index].font.size),
            rem,
            ahem: styles[index].font.ready(doc),
        };
        before_boxes[index] = crate::model_names::resolve_before_box(
            before_cascade,
            styles[index].writing,
            b_units,
            &computed[index],
            &mut tree.calc,
        )?;
    }
    for &i in &anchors.identity_transforms {
        computed[i].style.contains_fixed = true;
    }
    fieldset::prepare(doc, &styles, &mut computed)?;
    let generated = before_boxes.iter().any(Option::is_some);
    let formatted = first_line::prepare(doc, &styles, &computed, generated, &tree.calc)?;
    anchors.validate(doc, &computed, generated)?;
    let intrinsic_boxes = styles.iter().any(|s| s.intrinsic_box.is_some());
    let mut independent_text = if styles.iter().any(|s| s.column_part.is_some()) {
        columns::labels(doc, &styles, &computed, generated)?
    } else if intrinsic_boxes {
        containment::intrinsic_boxes(doc, &styles, &mut computed, &before_boxes)?
    } else if doc.elements.iter().any(|node| node.name == "select") {
        controls::selects(doc, &styles, &mut computed, &mut leaves, generated)?
    } else {
        let mut labels = controls::prepare(
            doc,
            &styles,
            &mut computed,
            &mut leaves,
            generated,
            &formatted.grid_fields,
        )?;
        flex_percentages::prepare(doc, &styles, &computed, &mut labels)?;
        labels.extend(containment::labels(doc, &styles, &computed, &before_boxes)?);
        labels
    };
    if let Some(labels) = flow::scroll_labels(doc, &styles, &computed, generated) {
        independent_text.extend(labels);
    } else if doc.elements.iter().any(|node| node.name == "em") {
        // The browser supplies the italic face. Its advances must be unobserved.
        return Err("element em".into());
    } else if formatted.lines.is_empty() {
        independent_text.extend(flow::labels(doc, &styles, &computed, generated)?);
    } else {
        independent_text.extend(formatted.labels);
    }
    if styles
        .iter()
        .zip(&doc.elements)
        .any(|(s, node)| node.name == "body" && s.display == Display::Flex)
    {
        independent_text
            .extend(flow::flex_body_labels(doc, &styles, &computed, generated).ok_or("body box")?);
    }
    let mut nodes = vec![NodeKey::default(); styles.len()];
    let mut glyphs = BTreeMap::new();
    let mut buttons = BTreeSet::new();
    let mut add = Build {
        doc,
        buttons: &mut buttons,
        first_float: styles
            .iter()
            .position(|s| !s.hidden && s.float != FloatSide::None),
        checks_sticky_offset: crate::compare::may_check_offset(doc, |i| {
            !styles[i].hidden && computed[i].style.position == Position::Sticky
        }),
        independent_text,
        digit_paragraphs: digits::paragraphs(doc, &styles, generated)?,
        flex_progress: None,
        lines: flow::line_checks(doc, &styles, generated),
        styles: &styles,
        computed: &computed,
        before_boxes: &before_boxes,
        split_sizes_only: !generated && boxes::split_sizes_only(doc, &styles, &computed),
        group_sizes_only: intrinsic_boxes
            || !generated && inline_spacing::group_sizes_only(doc, &styles, &computed),
        table_widths_only: !generated && tables::independent_widths(doc, &computed),
        leaves: &leaves,
        font,
        glyphs: &mut glyphs,
        tree: &mut tree,
        nodes: &mut nodes,
        fixed_grids: vec![false; styles.len()],
        fixed_lines: BTreeMap::new(),
        overlap_span: None,
        single_lines: &formatted.lines,
        atomic_tables: BTreeSet::new(),
    };
    add.fixed_lines = add.baseline_lines().unwrap_or_default();
    if doc
        .actions
        .iter()
        .any(|action| matches!(action, ScriptAction::SetText { .. }))
    {
        add.flex_overlap().ok_or("script")?;
    }
    add.atomic_tables = add.atomic_table_offsets().unwrap_or_default();
    add.validate_stretched_parts()?;
    add.flex_progress = add.flex_progress_log();
    add.node(0, None, false)?;
    add.validate_inline_wrapping(0)?;
    let (lines, flex_progress) = (add.lines, add.flex_progress);
    controls::validate_box_sizing_edits(doc, &styles)?;
    trim::apply(doc, &styles, &nodes, &mut tree)?;
    subgrid::apply(doc, &styles, &nodes, &mut tree)?;
    let before_reading = before_boxes
        .into_iter()
        .map(|b| b.map(|(_, css)| css))
        .collect();
    let winning_area =
        |f: fn(&Resolved) -> bool| styles.iter().any(|style| !style.hidden && f(style));
    let area = if winning_area(|s| s.positioned) {
        "positioned"
    } else if winning_area(|s| self::grid(s.display)) {
        "grid"
    } else if winning_area(|s| flex(s.display)) {
        "flex"
    } else {
        "block"
    };
    let verified_font = styles.iter().map(|style| style.font.ready(doc)).collect();
    let hidden = styles.iter().map(|style| style.hidden).collect();
    let elements = styles.iter().map(|style| style.reading.clone()).collect();
    let rtl = styles.iter().enumerate().any(|(index, style)| {
        matches!(doc.elements[index].name.as_str(), "html" | "body")
            && (style.writing.direction == Direction::Rtl
                || style.writing.mode == WritingMode::VerticalRl)
    });
    Ok(Case {
        anchors,
        tree,
        quirks_percentage_heights: doc.quirks,
        buttons,
        lines,
        nodes,
        hidden,
        verified_font,
        flex_progress,
        reading: crate::reading::Styles {
            elements,
            before: before_reading,
            first: formatted.rules,
        },
        rtl,
        area,
        shaper: Ahem::new(glyphs),
    })
}

struct Build<'a, 'doc, 'font> {
    doc: &'a Document<'doc>,
    buttons: &'a mut BTreeSet<NodeKey>,
    first_float: Option<usize>,
    checks_sticky_offset: bool,
    independent_text: BTreeSet<usize>,
    digit_paragraphs: bool,
    flex_progress: Option<usize>,
    lines: flow::LineChecks,
    styles: &'a [Resolved],
    computed: &'a [parity::Computed],
    before_boxes: &'a [Option<(parity::Computed, String)>],
    split_sizes_only: bool,
    group_sizes_only: bool,
    table_widths_only: bool,
    leaves: &'a [Option<Rc<dyn MeasureLeaf>>],
    font: &'a Font<'font>,
    glyphs: &'a mut BTreeMap<char, GlyphMetric>,
    tree: &'a mut SimpleTree,
    nodes: &'a mut [NodeKey],
    fixed_grids: Vec<bool>,
    fixed_lines: BTreeMap<usize, LeafMetrics>,
    /// The span in a [`flex_overlap`] item. It shares the item's line metrics.
    overlap_span: Option<usize>,
    single_lines: &'a BTreeMap<usize, LeafMetrics>,
    atomic_tables: BTreeSet<usize>,
}

mod breaks;

impl Build<'_, '_, '_> {
    fn node(
        &mut self,
        index: usize,
        parent: Option<NodeKey>,
        unmeasured_text: bool,
    ) -> Result<(), String> {
        let node = &self.doc.elements[index];
        let style = &self.styles[index];
        let computed = &self.computed[index];
        let fieldset = node.name == "fieldset" && style.intrinsic_box.is_none();
        let flex_fieldset = fieldset && style.display == Display::Flex;
        let mut outer = computed.style.clone();
        if flex_fieldset {
            outer.display = Display::FlowRoot;
        }
        let key = self.tree.insert(parent, outer);
        if computed.style.leaf_sizing == LeafSizing::Button {
            self.buttons.insert(key);
        }
        self.nodes[index] = key;
        self.tree.set_text_style(key, computed.text.clone());
        if !style.hidden && style.display == Display::Table {
            return self.table(index, key);
        }
        // CSS Pseudo 4 §4.1 suppresses generated children of replaced elements.
        if let Some(leaf) = &self.leaves[index] {
            let epoch = self.tree.epoch(key);
            self.tree
                .set_measured_leaf(key, epoch, Some(Rc::clone(leaf)))
                .expect("fresh measured leaf");
            // SVG shapes retain DOM indices for checker visits but the
            // measured leaf must have no layout children.
            for child in &node.children {
                if let Child::Element(id) = child {
                    if !self.styles[*id].unboxed {
                        return Err("replaced content".into());
                    }
                    self.node(*id, None, false)?;
                }
            }
            return Ok(());
        }
        if style.display == Display::Inline && self.has_in_flow_block(index) {
            return self.split_inline(index, key, parent);
        }
        let key = if flex_fieldset {
            self.flex_content(index, key)
        } else {
            key
        };
        if style.intrinsic_box != Some(containment::Contents::Skipped) {
            self.insert_before_box(index, key);
        }
        let maintained_space = matches!(
            computed.text.white_space,
            WhiteSpace::Pre | WhiteSpace::PreWrap | WhiteSpace::PreLine | WhiteSpace::BreakSpaces
        );
        let digits = self.digit_paragraphs && style.digit_style != digits::Style::Other;
        let verified_font = style.font.ready(self.doc) || digits;
        let local_scroll =
            node.name == "body" && !maintained_space && self.local_scroll_checks(index);
        let mut independent_labels = self.independent_text.contains(&index)
            || (node.name == "body" && self.anonymous_body_lines(index));
        // Even an empty inline contributes its font's metrics. An unmeasured
        // paragraph must cover both the parent line and every inline in it.
        if !style.hidden
            && !verified_font
            && !independent_labels
            && style.display == Display::Inline
            && style.replaced.is_none()
            && node.name != "br"
            && self.overlap_span != Some(index)
        {
            return Err("font".into());
        }
        let labels_fit = self.labels_fit(index);
        if !style.hidden && !verified_font && !atomic(style.display) && !labels_fit {
            let line_height_zero = matches!(
                style.font.line_height,
                LineHeight::Factor(n) | LineHeight::Px(n) if n == 0.
            );
            let mut has_inline_atom = false;
            let mut needs_inline_font = false;
            let mut atom_dominates = true;
            for child in &node.children {
                if let Child::Element(id) = child {
                    let cs = &self.styles[*id];
                    let is_br = self.doc.elements[*id].name == "br";
                    if !cs.hidden
                        && !cs.positioned
                        && cs.float == FloatSide::None
                        && inline(cs.display)
                        && !is_br
                    {
                        if cs.display == Display::Inline && cs.replaced.is_none() {
                            if self.split_sizes_only && self.has_in_flow_block(*id) {
                                continue;
                            }
                            needs_inline_font |= (!independent_labels
                                || !self.independent_text.contains(id))
                                && self.overlap_span != Some(*id);
                        } else {
                            has_inline_atom = true;
                            if !(cs.font.ready(self.doc) && cs.font.size >= style.font.size) {
                                atom_dominates = false;
                            }
                        }
                    }
                }
            }
            // Even an empty atom shares a line with its parent's strut.
            // Floats and wrapping can turn its height into a horizontal shift.
            if needs_inline_font || (has_inline_atom && self.checks_sticky_offset) {
                return Err("font".into());
            }
            if has_inline_atom && !self.independent_text.is_empty() {
                self.check_unverified_row(index)?;
            }
            if has_inline_atom && !line_height_zero && !local_scroll {
                let has_visible_text = node.children.iter().any(|child| {
                    matches!(child, Child::Text(t) if !css_whitespace(t) || maintained_space)
                });
                if has_visible_text {
                    independent_labels = node.name == "body"
                        && computed.text.white_space == WhiteSpace::Normal
                        && self.independent_label_lines(index);
                    if !independent_labels {
                        return Err("font".into());
                    }
                } else if !atom_dominates {
                    if style.display == Display::TableCell && !self.table_widths_only {
                        return Err("font".into());
                    }
                    // A sibling block has its own lines. The strut supplies
                    // no glyph advances for text inside an atomic container.
                    let all_atoms_safe = node.children.iter().all(|child| match child {
                        Child::Text(t) => css_whitespace(t) && !maintained_space,
                        Child::Element(id) => {
                            !self.subtree_needs_text_metrics(*id)
                                || (self.styles[*id].font.ready(self.doc)
                                    && atomic(self.styles[*id].display))
                        }
                    });
                    if !all_atoms_safe {
                        return Err("font".into());
                    }
                }
            }
        }
        let mut children = Vec::new();
        let mut hidden = Vec::new();
        for child in &node.children {
            match child {
                Child::Element(id) if self.styles[*id].hidden => hidden.push((children.len(), *id)),
                Child::Element(id) => children.push(Child::Element(*id)),
                Child::Text(text) if !style.hidden && !independent_labels => {
                    match children.last_mut() {
                        Some(Child::Text(run)) => run.push_str(text),
                        _ => children.push(Child::Text(text.clone())),
                    }
                }
                Child::Text(_) => (),
            }
        }
        self.check_image_line(index, &children)?;
        if fieldset && !flex_fieldset {
            self.fieldset(index, &mut children, key)?;
        }
        self.break_text(index, &mut children, key)?;
        let rendered_children = children
            .iter()
            .any(|child| matches!(child, Child::Element(_)));
        // Hidden boxes do not separate text runs. Insert them in document
        // order so a later display change keeps the visible siblings in place.
        let mut hidden = hidden.into_iter().peekable();
        let independent_lines = !verified_font
            && node.name == "body"
            && children
                .iter()
                .any(|child| matches!(child, Child::Text(t) if !css_whitespace(t)))
            && self.independent_replaced_sizes(index);
        let atomic_gaps = local_scroll || (!maintained_space && self.atomic_gaps(index, &children));
        let measured_spaces = !verified_font
            && !atomic_gaps
            && (self.zero_grid_spaces(index, &children) || self.serif_spaces(index, &children));
        let body = node.name == "body" && !maintained_space;
        let local_geometry =
            body && self.styles[0].unstyled && style.unstyled && self.local_geometry_only(index);
        for (child_index, child) in children.iter().enumerate() {
            while let Some((_, next)) = hidden.next_if(|(position, next)| match child {
                Child::Element(id) => next < id,
                Child::Text(_) => *position <= child_index,
            }) {
                self.node(next, Some(key), false)?;
            }
            match child {
                Child::Element(id)
                    if node.name == "body"
                        && self.doc.elements[*id].name == "br"
                        && self.styles[*id].clear == ClearSide::None =>
                {
                    // A zero-height separator omits the break's line box.
                    if self.checks_sticky_offset {
                        return Err("br context".into());
                    }
                    let bkey = self.tree.insert(
                        Some(key),
                        BoxStyle {
                            display: Display::Block,
                            ..Default::default()
                        },
                    );
                    self.nodes[*id] = bkey;
                }
                Child::Element(id) => {
                    if verified_font
                        && self.styles[*id].float != FloatSide::None
                        && (style.display == Display::Inline
                            || self.between_inlines(&children, child_index, maintained_space))
                    {
                        return Err("inline float".into());
                    }
                    if local_geometry {
                        self.fixed_grids[*id] =
                            grid_labels::independent(self.doc, self.computed, *id);
                    }
                    let independent = labels_fit || local_scroll && self.plain_text_block(*id);
                    self.node(*id, Some(key), independent)?;
                    if self.doc.elements[*id].name == "br"
                        && self.styles[*id].clear == ClearSide::None
                    {
                        let control = '\u{2028}';
                        self.glyphs
                            .insert(control, self.font.glyph(control).unwrap());
                        self.tree.set_text(self.nodes[*id], control.to_string());
                    }
                }
                Child::Text(text) => {
                    let collapsible = css_whitespace(text) && !maintained_space;
                    if independent_lines
                        || atomic_gaps
                        || (atomic(style.display) && css_whitespace(text))
                        || (collapsible
                            && style.display != Display::Inline
                            && !self.between_inlines(&children, child_index, maintained_space))
                    {
                        continue;
                    }
                    if !verified_font && self.precedes_floats(index) {
                        continue;
                    }
                    if !verified_font && !measured_spaces {
                        if self.add_fixed_lines(index, key, text)? {
                            continue;
                        }
                        if unmeasured_text || node.parent.is_some_and(|p| self.fixed_grids[p]) {
                            continue;
                        }
                        return Err("font".into());
                    }
                    let synthetic_hyphen = text.contains('\u{ad}').then_some('\u{2010}');
                    for ch in text.chars().chain([' ']).chain(synthetic_hyphen) {
                        if self.glyphs.contains_key(&ch) {
                            continue;
                        }
                        let glyph = if digits && ch.is_ascii_digit() {
                            GlyphMetric::serif_digit(ch)
                        } else {
                            self.font.glyph(ch).ok_or("font missing glyph")?
                        };
                        self.glyphs.insert(ch, glyph);
                    }
                    let owner = if rendered_children || atomic(style.display) {
                        // Only collapsible whitespace needs an inline owner to
                        // survive the contents walk. An extra box edge changes
                        // where a preserved space or a positioned child wraps.
                        let display = if atomic(style.display) {
                            Display::Block
                        } else if collapsible
                            || computed.text.white_space == WhiteSpace::PreLine
                                && css_whitespace(text)
                        {
                            Display::Inline
                        } else {
                            Display::Contents
                        };
                        boxes::insert_anonymous(self.tree, key, display)
                    } else {
                        key
                    };
                    self.tree.set_text(owner, text.clone());
                }
            }
        }
        for (_, next) in hidden {
            self.node(next, Some(key), false)?;
        }
        Ok(())
    }
}

pub struct LaidOut {
    pub job: LayoutSession,
    pub root: FragmentId,
    pub lines: flow::LineChecks,
}

impl Case {
    pub fn tree(&self) -> &SimpleTree {
        &self.tree
    }

    pub fn run(self) -> Result<LaidOut, LayoutRefusal> {
        let solvers = || {
            let mut registry = SolverRegistry::new(exact_layout_block::block_factory);
            registry.register_measured_leaves();
            exact_layout_columns::register_columns(&mut registry);
            registry.flex = exact_layout_flex::balanced_flex_factory;
            exact_layout_grid::register_grid(&mut registry);
            registry.table = registry.grid;
            registry
        };
        let root = self.nodes[0];
        let question = [root_question(&self.tree, root)];
        let tree = crate::fast_path::check(self.tree, &question, solvers, || {
            Some(Box::new(self.shaper.clone()))
        });
        let mut registry = solvers();
        if self.quirks_percentage_heights {
            registry.flex = exact_layout_flex::quirks_flex_factory;
        }
        let (flex, grid) = (registry.flex, registry.grid);
        let metrics = self.shaper.clone();
        let registry = registry.with_configured_factory(move |question| match question.solver {
            Solver::Block => Some(Ok(Box::new(
                exact_layout_block::BlockFrame::new(&question.kind)
                    .with_block_alignment()
                    .with_quirks_percentage_heights(self.quirks_percentage_heights)
                    .with_font_services(Box::new(metrics.clone())),
            ))),
            Solver::Flex => controls::frame(&self.buttons, question, flex),
            Solver::Grid => controls::frame(&self.buttons, question, grid),
            _ => None,
        });
        let mut shaper = self.shaper;
        let releases = LayoutReleases::default();
        let mut job = releases.into_job(1, 1, tree, registry);
        job.set_shaper(Some(Box::new(shaper.clone())));
        let root_frag = relayout_session(&mut job, root, &mut shaper)?;
        Ok(LaidOut {
            job,
            root: root_frag,
            lines: self.lines,
        })
    }
}

fn root_question(tree: &SimpleTree, root: NodeKey) -> (NodeKey, ConstraintSpace, Solver) {
    let style = tree.style(root);
    let writing = style.writing;
    let vp = if writing.mode.is_vertical() {
        [VIEWPORT[1], VIEWPORT[0]]
    } else {
        VIEWPORT
    };
    let mut space = ConstraintSpace::root(
        vp.map(|px| Available::Definite(parity::unit(px))),
        EnvRevision(1),
    );
    space.writing = writing;
    let solver = match style.display {
        Display::Flex => Solver::Flex,
        Display::Grid => Solver::Grid,
        _ => Solver::Block,
    };
    (root, space, solver)
}

pub fn relayout_session(
    job: &mut LayoutSession,
    root: NodeKey,
    shaper: &mut Ahem,
) -> Result<FragmentId, LayoutRefusal> {
    let (root, space, solver) = root_question(job.tree(), root);
    job.start(root, space, solver)?;
    for _ in 0..100_000 {
        match job.step(&mut Budget::new(4096)) {
            Poll::Done(accepted) => return Ok(accepted.root),
            Poll::NeedsShaping(batch) => {
                for (ticket, input) in batch.requests {
                    job.deliver_shaping(ticket, Ok(shaper.shape(&input.request())))
                        .unwrap();
                }
            }
            Poll::Yielded => (),
            Poll::Refused(reason) => return Err(reason),
        }
    }
    panic!("layout did not finish within 100000 steps")
}
