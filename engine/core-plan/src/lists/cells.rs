//! A cells list supplies the padding its row's author left unsaid. Compile that
//! decision against the host's metric column once for each row declaration.
use super::*;
use crate::{Declaration, RegionLinks, StyleColumn};
use alloc::{boxed::Box, vec::Vec};
use core::any::Any;
use exact_core::keyed::tree::Node;
use exact_core::scene_delta::Field;
use exact_core::style_ir::{StylePropId as P, StyleRule, StyleValue};
use exact_core_eval::Trap;

// The same bits select the static rules and the fields of each rendered occurrence.
const DEFAULTS: &[(u8, StyleId, P)] = &[
    (1, StyleId::FlexShrink, P::SHRINK),
    (2, StyleId::PaddingLeft, P::PAD_LEFT),
    (4, StyleId::PaddingRight, P::PAD_RIGHT),
    (8, StyleId::BoxSizing, P::BOX_SIZING),
    #[cfg(exact_inline_sides)]
    (16, StyleId::PaddingInlineStart, P::PAD_INLINE_START),
    #[cfg(exact_inline_sides)]
    (32, StyleId::PaddingInlineEnd, P::PAD_INLINE_END),
];
const PHYSICAL: u8 = 2 | 4;
const INLINE: u8 = 16 | 32;
const MASK_PAD_ALL: u8 = PHYSICAL | 8;
const SECTION: u8 = 64;

fn properties(mask: u8) -> impl Iterator<Item = P> {
    DEFAULTS
        .iter()
        .filter_map(move |&(bit, _, prop)| (mask & bit != 0).then_some(prop))
}

pub(crate) fn pads_rows(p: &Plan, parent: NodesId) -> bool {
    bindings(p, parent).any(|b| {
        option(&b, PropId::ListRows) && crate::literal_value(p, &b) == Some(Value::Bool(true))
    })
}

fn parent_flags(p: &Plan, parent: NodesId, host: &crate::Links, has_inset: bool) -> u8 {
    u8::from(enabled(p, parent) && fallback_eager(p, parent, host))
        | (u8::from(has_inset && pads_rows(p, parent)) * MASK_PAD_ALL)
}

fn node_mask(p: &Plan, id: NodesId, mut mask: u8) -> u8 {
    let n = p.node(id);
    if n.node_type == NodeType::TextInput as u8
        || (n.node_type == NodeType::Control as u8 && !crate::sites::button(p, &n))
    {
        mask &= !MASK_PAD_ALL;
    }
    for b in bindings(p, id).filter(|b| b.written && b.kind == BindingKind::Style) {
        if let Some((bit, _, _)) = DEFAULTS.iter().find(|(_, style, _)| *style as u16 == b.id) {
            // A conditional side still reserves its edge when it evaluates to none.
            if cfg!(exact_inline_sides) && bit & INLINE != 0 && mask & PHYSICAL != 0 {
                mask = (mask & !PHYSICAL) | INLINE;
            }
            mask &= !bit;
        }
    }
    mask
}

fn host_inset(host: &crate::Links) -> Option<f64> {
    let col = host.style_column.unwrap_or(StyleColumn::Web);
    if col == StyleColumn::Terminal {
        return None;
    }
    crate::vocab::list_row_inset(col).map(f64::from)
}

// Keep the default insets inside the content's width so the buttons sit
// outside the closed viewport. Leading actions precede the content.
fn cell(
    p: &Plan,
    node: &exact_plan::NodesRow,
    parent: impl Fn(&exact_plan::NodesRow) -> Option<NodesId>,
) -> Option<(NodesId, u8)> {
    let owner = parent(node)?;
    let row = p.node(owner);
    let swipe = |n: &exact_plan::NodesRow| {
        n.node_type == NodeType::ScrollView as u8
            && (crate::swipes::is_delete_row(p, n)
                || cfg!(exact_swipe_groups)
                    && crate::sites::node_bindings(p, n)
                        .any(|b| crate::swipes::swipe_group(p, &b).is_some()))
    };
    if row.node_type == NodeType::List as u8 {
        Some((owner, if swipe(node) { !PHYSICAL } else { u8::MAX }))
    } else if (node.order == 0 || cfg!(exact_swipe_groups)) && swipe(&row) {
        #[cfg(exact_swipe_groups)]
        if crate::swipes::swipe_content(p, owner) != Some(node.order as usize) {
            return None;
        }
        let keep = if cfg!(exact_swipe_groups) {
            MASK_PAD_ALL
        } else {
            PHYSICAL
        };
        let list = parent(&row)?;
        (p.node(list).node_type == NodeType::List as u8).then_some((list, keep))
    } else {
        None
    }
}

pub(crate) fn rules(p: &Plan, id: NodesId, host: &crate::Links, out: &mut Vec<StyleRule>) {
    let Some((list, keep)) = cell(p, &p.node(id), |node| p.layout_parent(node)) else {
        return;
    };
    let inset = host_inset(host);
    let mask = node_mask(p, id, parent_flags(p, list, host, inset.is_some()) & keep);
    for property in properties(mask) {
        let value = match property {
            P::SHRINK => StyleValue::Factor(0.0f32.to_bits()),
            P::BOX_SIZING => StyleValue::Keyword(1),
            _ => StyleValue::Length((inset.unwrap_or(0.0) * 64.) as i32),
        };
        crate::tags::implied(out, property, value);
    }
}

fn mask_for(fields: &[(u32, u8)], id: u32) -> Option<u8> {
    let at = fields.binary_search_by_key(&id, |&(d, _)| d).ok()?;
    Some(fields[at].1)
}

type Program = Box<dyn Any>;
struct Cells {
    program: Program,
    links: RegionLinks,
    inset: f64,
    fields: Box<[(u32, u8)]>,
    sections: Vec<(u32, SectionSpace)>,
}
impl Cells {
    fn get(program: &dyn Any) -> Result<&Self, Trap> {
        program.downcast_ref().ok_or(Trap::Malformed { pc: 0 })
    }
    fn apply(&self, nodes: &mut [Node<Value>]) {
        if self.fields.is_empty() {
            return;
        }
        for node in nodes {
            // A kept row brings its implied fields, which are its last.
            let last = node.fields.last().map(|(field, _)| *field);
            let mask = mask_for(&self.fields, node.declaration)
                .filter(|&mask| last != properties(mask).last().map(|p| Field::Style(p, false)));
            if let Some(mask) = mask {
                for prop in properties(mask) {
                    let value = match prop {
                        P::SHRINK => Value::Number(0.0),
                        P::BOX_SIZING => Value::str("border-box"),
                        _ => Value::Number(self.inset),
                    };
                    node.fields.push((Field::Style(prop, false), Some(value)));
                }
            }
            self.apply(&mut node.children);
        }
    }
}

pub(crate) fn authored(program: &dyn Any) -> &dyn Any {
    program
        .downcast_ref::<Cells>()
        .map_or(program, |c| c.program.as_ref())
}

/// Supply the implied fields of `nodes`, which the authored program rendered.
pub(crate) fn pad(program: &dyn Any, nodes: &mut [Node<Value>]) {
    if let Some(cells) = program.downcast_ref::<Cells>() {
        cells.apply(nodes);
    }
}

/// The margins of a windowed section between two others. No margin collapses across the slots.
#[derive(Clone, Copy)]
pub(crate) enum SectionSpace {
    /// The top margin of a section after the first.
    Following(f64),
    /// A flex slot keeps the last child's margin inside the section. Move it outside
    /// so the section ends at the footer and the next slot counts only the remaining gap.
    Footer { following: f64, bottom: f64 },
    /// Only the part of the chosen top margin beyond the preceding bottom remains.
    Header {
        bottom: f64,
        fold_footer: bool,
        parse: crate::computed::StyleLink,
    },
    /// Each section's footer chooses its bottom margin. Every section but the last holds the
    /// whole space to the next one, so that no slot reads another section's footer.
    Chosen {
        top: f64,
        parse: crate::computed::StyleLink,
    },
}

impl SectionSpace {
    /// Whether the last section has another margin than it would have before a section.
    pub(crate) fn follows_end(&self) -> bool {
        matches!(self, Self::Chosen { .. })
    }

    /// Whether the section at `index` takes other margins than its own.
    pub(crate) fn places(&self, index: usize) -> bool {
        index != 0 || !matches!(self, Self::Following(_))
    }

    pub(crate) fn place<'a>(
        self,
        p: &Plan,
        section: u32,
        (first, last): (bool, bool),
        fields: impl Iterator<Item = &'a mut (Field, Option<Value>)>,
        children: &mut [Node<Value>],
    ) {
        if matches!(
            self,
            Self::Footer { .. }
                | Self::Header {
                    fold_footer: true,
                    ..
                }
        ) {
            if let Some(footer) = children.last_mut() {
                for (field, value) in &mut footer.fields {
                    if matches!(field, Field::Style(P::MARGIN_BOTTOM, _)) {
                        *value = Some(Value::Number(0.));
                    }
                }
            }
        }
        for (field, value) in fields {
            let length = |parse: crate::computed::StyleLink, id| {
                let b = style(p, NodesId(section), id)?;
                match parse(p, &b, value.as_ref()?)? {
                    Declaration::Set(length) => points(length),
                    _ => None,
                }
            };
            match field {
                Field::Style(P::MARGIN_TOP, _) if !first => {
                    let remaining = match self {
                        Self::Header { bottom, parse, .. } => {
                            let Some(top) = length(parse, StyleId::MarginTop) else {
                                continue;
                            };
                            (top - bottom).max(0.)
                        }
                        Self::Following(top) | Self::Footer { following: top, .. } => top,
                        Self::Chosen { .. } => 0.,
                    };
                    *value = Some(Value::Number(remaining));
                }
                Field::Style(P::MARGIN_BOTTOM, _) => match self {
                    Self::Footer { bottom, .. } | Self::Header { bottom, .. } => {
                        *value = Some(Value::Number(bottom))
                    }
                    Self::Chosen { top, parse } if !last => {
                        if let Some(bottom) = length(parse, StyleId::MarginBottom) {
                            *value = Some(Value::Number(bottom.max(top)));
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }
    }
}

fn points(length: StyleValue) -> Option<f64> {
    let units = match length {
        StyleValue::ControllerMargin(default) => default,
        _ => length.length(0).ok()??,
    };
    Some(f64::from(units) / 64.)
}

fn section_space(
    p: &Plan,
    id: NodesId,
    host: &crate::Links,
    footer: Option<&BindingsRow>,
) -> Option<SectionSpace> {
    use crate::translate::{binding, Binding};

    let margin = |b: &BindingsRow| {
        let value = Scan::scalar(&p.code_at(b.expr))?;
        let rule = crate::rule_of(b, None)?;
        match binding::<{ crate::STYLED }>(p, b, rule, value, *host)? {
            Binding::Style(_, length) | Binding::Linked(_, length) => points(length),
            _ => None,
        }
    };
    let top = style(p, id, StyleId::MarginTop)?;
    let bottom = style(p, id, StyleId::MarginBottom)?;
    if crate::literal_value(p, &bottom).is_none() {
        let parse = host.styles?.parse;
        return Some(SectionSpace::Chosen {
            top: margin(&top)?,
            parse,
        });
    }
    // The preceding section already paid its full bottom margin inside its own flex wrapper.
    let footer = footer.and_then(margin).unwrap_or(0.);
    let bottom = margin(&bottom)?.max(footer);
    if crate::literal_value(p, &top).is_none() {
        return Some(SectionSpace::Header {
            bottom,
            fold_footer: footer > 0.,
            parse: host.styles?.parse,
        });
    }
    let top = margin(&top)?;
    let following = (top - bottom).max(0.);
    if footer > 0. {
        Some(SectionSpace::Footer { following, bottom })
    } else {
        (top > 0. && bottom > 0.).then_some(SectionSpace::Following(following))
    }
}

/// Calls can share a list while their loops supply sections with different margins.
pub(crate) fn section_spacing(program: &dyn Any, region: u32) -> Option<SectionSpace> {
    Cells::get(program)
        .ok()?
        .sections
        .iter()
        .find(|(id, _)| *id == region)
        .map(|(_, space)| *space)
}

/// Keep platform spacing with the region program. Only cell lists
/// need a pass over the rendered nodes to supply implied fields.
pub(crate) fn select(
    p: &Plan,
    host: &crate::Links,
    mut links: RegionLinks,
    program: Program,
) -> (RegionLinks, Program) {
    let inset = host_inset(host);
    let mut lists = Vec::new();
    for (i, node) in p.nodes.iter().enumerate() {
        if node.node_type == NodeType::List as u8 {
            let id = NodesId(i as u32);
            let mut mask = parent_flags(p, id, host, inset.is_some());
            if enabled(p, id) && super::has_style(p, id) {
                mask |= SECTION;
            }
            if mask != 0 {
                lists.push((i as u32, mask));
            }
        }
    }
    if lists.is_empty() {
        return (links, program);
    }
    let parent = p.layout_parents();
    let mut fields = Vec::new();
    let grouped = lists.iter().any(|(_, mask)| mask & SECTION != 0);
    let mut roots = Vec::new();
    let mut footers = Vec::new();
    for (i, node) in p.nodes.iter().enumerate().filter(|(_, n)| n.arm.is_some()) {
        let Some((list, keep)) = cell(p, &node, &parent) else {
            if let Some(section) = node.parent.filter(|_| grouped) {
                if let Some(bottom) = section_footer_margin(p, &node) {
                    footers.push((section, bottom));
                }
            }
            continue;
        };
        if let Some(mask) = mask_for(&lists, list.0) {
            if mask & keep & SECTION != 0 {
                let region = p.arm(node.arm.unwrap()).region;
                roots.push((NodesId(i as u32), region.0, None));
            }
            let mask = node_mask(p, NodesId(i as u32), mask & keep & !SECTION);
            if mask != 0 {
                fields.push((i as u32, mask));
            }
        }
    }
    // Only a permanent footer is a direct child of the section in the plan.
    for (section, bottom) in footers {
        if let Ok(i) = roots.binary_search_by_key(&section, |&(id, ..)| id) {
            roots[i].2 = Some(bottom);
        }
    }
    let sections: Vec<_> = roots
        .into_iter()
        .filter_map(|(id, region, footer)| {
            Some((region, section_space(p, id, host, footer.as_ref())?))
        })
        .collect();
    if fields.is_empty() && sections.is_empty() {
        return (links, program);
    }
    let cells = Box::new(Cells {
        program,
        links,
        inset: inset.unwrap_or(0.0),
        fields: fields.into_boxed_slice(),
        sections,
    });
    links.render = |erased, p, scope, previous, writes, hook| {
        let cells = Cells::get(erased)?;
        let (mut nodes, live) =
            (cells.links.render)(&*cells.program, p, scope, previous, writes, hook)?;
        cells.apply(&mut nodes);
        Ok((nodes, live))
    };
    if let Some(k) = links.kept.as_mut() {
        k.rows = |erased| {
            let c = Cells::get(erased).ok()?;
            (c.links.kept?.rows)(&*c.program)
        };
        k.occurrences = |erased, p, region, scope, kept| {
            let c = Cells::get(erased)?;
            (c.links.kept.expect("keyed cell").occurrences)(&*c.program, p, region, scope, kept)
        };
        k.occurrence = |erased, input, scope, live, hook| {
            let c = Cells::get(erased)?;
            let render = c.links.kept.expect("keyed cell").occurrence;
            let mut row = render(&*c.program, input, scope, live, hook)?;
            c.apply(&mut row.nodes);
            Ok(row)
        };
    }
    (links, cells)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cell_insets_belong_inside_the_swipe_content() {
        let plan = contract::compile(
            r#"component App:
  state selected: string[] = []
  action archive(e: ListActionEvent):
    selected = e.keys
  view:
    column:
      column id="menu" role="menu" popover="auto":
        button "Archive" id="archive" press=archive
      list virtualized=true bind=selected contextPopover="menu" height=120:
        for item in ["A", "B"] key=item:
          scroll swipeContent="body" swipeLeading=SwipeActions(ids=["archive"]):
            row id="body" width="100%" flex-shrink=0:
              text item
"#,
        )
        .unwrap();
        let mut host = crate::tests::DYNAMIC;
        host.style_column = Some(StyleColumn::Ios);
        let mut padded = Vec::new();
        for (i, node) in plan.nodes.iter().enumerate() {
            let mut out = Vec::new();
            rules(&plan, NodesId(i as u32), &host, &mut out);
            if out.iter().any(|rule| rule.property == P::PAD_LEFT) {
                assert!(out.iter().any(|rule| rule.property == P::PAD_RIGHT));
                assert!(out.iter().any(|rule| rule.property == P::BOX_SIZING));
                padded.push((node.node_type, node.order));
            }
        }
        assert_eq!(padded, [(NodeType::View as u8, 1)]);
    }

    #[test]
    fn sibling_actions_keep_the_scroll_padding_on_the_content() {
        let source = r#"component App:
  state saved = ""
  action save(key: string):
    saved = key
  view:
    list virtualized=true height=120:
      for item in ["A", "B"] key=item:
        scroll padding=0 swipeContent="body" swipeTrailing=SwipeActions(ids=["save"]):
          row id="body" width="100%" flex-shrink=0:
            text item
          button "Save" id="save" press=save(item)
"#;
        let mut host = crate::tests::DYNAMIC;
        host.style_column = Some(StyleColumn::Ios);
        for padding in [0, 9] {
            let app = source.replace("padding=0", &format!("padding={padding}"));
            let plan = contract::compile(&app).unwrap();
            let mut edges = Vec::new();
            for (i, node) in plan.nodes.iter().enumerate() {
                let id = NodesId(i as u32);
                let mut out = Vec::new();
                rules(&plan, id, &host, &mut out);
                assert!(
                    !out.iter()
                        .any(|r| matches!(r.property, P::PAD_LEFT | P::PAD_RIGHT)),
                    "unexpected default inset on node {i}"
                );
                for side in [StyleId::PaddingLeft, StyleId::PaddingRight] {
                    if let Some(b) = style(&plan, id, side).filter(|b| b.written) {
                        assert_eq!(
                            crate::literal_value(&plan, &b),
                            Some(Value::Number(padding as f64))
                        );
                        edges.push((node.node_type, side));
                    }
                }
            }
            let content = NodeType::View as u8;
            assert_eq!(
                edges,
                [
                    (content, StyleId::PaddingLeft),
                    (content, StyleId::PaddingRight)
                ]
            );
        }
    }

    /// The fields that a section's place in its list makes a render visit, and their values.
    fn placed(space: SectionSpace, index: usize) -> (usize, Vec<f64>) {
        let plan = contract::compile("component App\n  view\n    text \"x\"").unwrap();
        let mut fields = [P::MARGIN_TOP, P::MARGIN_BOTTOM, P::SHRINK]
            .map(|prop| (Field::Style(prop, false), Some(Value::Number(8.))));
        let mut visited = 0;
        if space.places(index) {
            let fields = fields.iter_mut().inspect(|_| visited += 1);
            space.place(&plan, 0, (index == 0, false), fields, &mut []);
        }
        let values = fields.map(|(_, value)| value.unwrap().as_number().unwrap());
        (visited, values.to_vec())
    }

    /// A section without a footer margin or a condition only adjusts a following top.
    #[test]
    fn fixed_section_margins_visit_only_later_sections() {
        fn unread(_: &Plan, _: &BindingsRow, _: &Value) -> Option<Declaration> {
            panic!("the plan has no section")
        }
        let fixed = SectionSpace::Following(3.);
        assert_eq!(placed(fixed, 0), (0, vec![8., 8., 8.]));
        assert_eq!(placed(fixed, 1), (3, vec![3., 8., 8.]));
        let chosen = SectionSpace::Chosen {
            top: 5.,
            parse: unread,
        };
        assert_eq!(placed(chosen, 0), (3, vec![8., 8., 8.]));
        assert_eq!(placed(chosen, 1), (3, vec![0., 8., 8.]));
    }

    #[test]
    fn a_section_without_a_footer_leaves_the_card_margin_alone() {
        let plan = contract::compile("component App\n  view\n    text \"x\"").unwrap();
        let mut card = Node {
            row: exact_core_regions::Row {
                key: "card".into(),
                text: None,
                test_id: None,
            },
            declaration: crate::lists::VIEW,
            kind: exact_core::layout_seam::LayoutKind::Container,
            fields: vec![(
                Field::Style(P::MARGIN_BOTTOM, false),
                Some(Value::Number(7.)),
            )],
            children: vec![],
        };
        let space = SectionSpace::Header {
            bottom: 16.,
            fold_footer: false,
            parse: |_, _, _| None,
        };
        space.place(
            &plan,
            0,
            (true, true),
            core::iter::empty(),
            core::slice::from_mut(&mut card),
        );
        assert_eq!(card.fields[0].1.as_ref().unwrap().as_number(), Some(7.));
    }
}
