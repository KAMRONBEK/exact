use crate::sites::{node_bindings, BindingKey};
use crate::vocab::{NodeType, PropId, StyleId};
use crate::{
    support, Admission, AdmissionHost, Counts, Declaration, Links, Mounts, StyleColumn, StyleLink,
    StyleUnit,
};
use alloc::{format, string::String, vec, vec::Vec};
use exact_core::layout_seam::eligibility::BoxSummary;
use exact_core::layout_seam::MAX_LAYOUT_DEPTH;
use exact_plan::{
    ArmsId, BindingKind, BindingsId, BindingsRow, NodesId, NodesRow, Plan, SlotsId, Value,
};

/// The core operand for a schema style row, from the same table admission and mount read.
pub fn style_operand(id: StyleId) -> Option<exact_core::style_ir::StylePropId> {
    support::binding(BindingKind::Style, id as u16)
        .or_else(|| crate::terminal::style_name(id.name()))?
        .style()
}

/// Whether the whole table admits a schema style row and lowers nothing for it: a
/// declaration another host honours, which a product links no style for.
pub fn unread_style(id: StyleId) -> bool {
    support::unread_row(id as u16).is_some()
        || matches!(id, StyleId::Transform | StyleId::TouchCallout)
        || matches!(
            support::binding(BindingKind::Style, id as u16),
            Some(support::Lower::Metadata)
        )
}

/// The rows with no unit a plan declares, as the bits of [`UNREAD_ROWS`]: what the
/// plan's product selects of them. A product's links are made from its own plan, so a
/// plan that declares a row its product did not select is another plan than the
/// product's, and admission refuses it by the row's key.
pub fn unread_rows(p: &Plan) -> u32 {
    let rows = p.bindings.unique_iter();
    let styles = rows.filter(|b| b.kind == BindingKind::Style);
    styles.fold(0, |rows, b| rows | support::unread_row(b.id).unwrap_or(0))
}

fn layout_prop(id: u16) -> bool {
    matches!(
        PropId::from_wire(id),
        Some(
            PropId::SemanticTag | PropId::Popover | PropId::NavigationSplit | PropId::NavigationKey
        )
    )
}

// Switching to block changes how lists collapse margins and positioned children align.
// Numeric sizes avoid dependence on flex sizing or a percentage reference box.
fn flow_box(p: &Plan, node: &NodesRow) -> bool {
    use StyleId::*;
    node_bindings(p, node).all(|b| {
        if b.kind == BindingKind::Prop {
            return !layout_prop(b.id)
                && !(node.node_type == NodeType::Pressable as u8 && b.is_prop(PropId::Href));
        }
        match StyleId::from_bit(b.id.into()) {
            Some(PositionType) => {
                unthemed_literal(p, &b).is_some_and(|v| v.as_str() == Some("static"))
            }
            Some(FlexBasis) => false,
            Some(Width | Height | MinWidth | MaxWidth | MinHeight | MaxHeight) => {
                crate::literal_value(p, &b).is_some_and(|v| v.as_number().is_some())
            }
            _ => true,
        }
    })
}

fn local_display<const OPTIONAL: bool>(
    p: &Plan,
    b: &BindingsRow,
    column: Option<StyleColumn>,
) -> bool {
    use exact_plan::{Opcode, SlotsId, Value};
    let Some(slot) = crate::direct(&p.code_at(b.expr), Opcode::LoadSlot).map(SlotsId) else {
        return crate::code::local_display_guard::<OPTIONAL>(p, b);
    };
    // Terminal reload can carry a keyword outside the new plan's choices.
    column != Some(StyleColumn::Terminal)
        && !crate::code::external_slot(p, slot)
        && p.route_hold_slot() != Some(slot)
        // A decoded enum can admit the initial keyword and reject the next assignment.
        && ["block", "none"]
            .into_iter()
            .all(|word| Value::str(word).conforms(p, p.slot(slot).ty))
}

/// Block and flex have the same inner layout for a box measured whole.
/// A run inside a paragraph must stay on the surrounding line.
fn measured_whole(mounts: &Mounts<'_>, node: &NodesRow) -> bool {
    matches!(
        NodeType::from_wire(node.node_type),
        Some(
            NodeType::Text
                | NodeType::TextInput
                | NodeType::Control
                | NodeType::Image
                | NodeType::Svg
        )
    ) && !crate::runs::in_text(mounts, node)
}

/// For each binding that can select block, `choice` says whether it can also select none.
pub fn unsupported_blocks<const OPTIONAL: bool>(
    p: &Plan,
    choice: &dyn Fn(BindingsId) -> Option<bool>,
    column: Option<StyleColumn>,
    refuse: &mut dyn FnMut(BindingsId),
) {
    let block_token = crate::theme::any_token(p, "block").is_some();
    let none_token = crate::theme::any_token(p, "none").is_some();
    let mut cache = Default::default();
    let mounts: Mounts<'_> = Mounts::new(p, &mut cache);
    let mut panels = Vec::new();
    for (index, node) in p.nodes.iter().enumerate() {
        let Some((id, none)) = node
            .bindings
            .iter()
            .find_map(|id| choice(id).map(|n| (id, n)))
        else {
            continue;
        };
        let alone = !block_token
            && !(none && none_token)
            && !node
                .bindings
                .iter()
                .any(|o| o != id && p.binding(o).is_style(StyleId::Display));
        let local = local_display::<OPTIONAL>(p, &p.binding(id), column);
        // A terminal carries a keyword from another plan, and a saved or late string can hold one
        // that the app never writes.
        let foreign = column == Some(StyleColumn::Terminal) && !local
            || crate::code::value_expr(p, &p.binding(id))
                .and_then(|expr| crate::direct(&p.code_at(expr), exact_plan::Opcode::LoadSlot))
                .is_some_and(|slot| crate::code::external_slot(p, exact_plan::SlotsId(slot)));
        if alone && !foreign && measured_whole(&mounts, &node) {
            continue;
        }
        // A button choosing block lowers to a button box. One caption needs no
        // arrangement of children, unlike a button with a custom face.
        let button = node.node_type == NodeType::Pressable as u8;
        let guard = if button {
            !foreign
        } else {
            node.node_type == NodeType::View as u8 && local
        };
        let safe = alone && guard && flow_box(p, &node);
        panels.push((NodesId(index as u32), id, safe, button.then_some(false)));
    }
    if panels.is_empty() {
        return;
    }
    let direct = p.nodes.iter().filter_map(|n| Some((n.parent?, Some(n))));
    let dynamic = crate::sites::mount_parents(p).map(|parent| (parent, None));
    for (parent, child) in direct.chain(dynamic) {
        if let Ok(at) = panels.binary_search_by_key(&parent, |&(id, ..)| id) {
            let (_, _, safe, caption) = &mut panels[at];
            *safe &= child.is_some_and(|n| {
                if let Some(seen) = caption {
                    if *seen || n.node_type != NodeType::Text as u8 {
                        return false;
                    }
                    *seen = true;
                }
                matches!(
                    NodeType::from_wire(n.node_type),
                    Some(NodeType::View | NodeType::Text)
                ) && flow_box(p, &n)
            });
        }
    }
    for &(_, id, safe, caption) in &panels {
        if !safe || caption == Some(false) {
            refuse(id);
        }
    }
}

pub(super) fn opt_out_row(style: u16) -> bool {
    support::unread_style::<{ support::PLAIN_TEXT_NONE }>(style)
}

/// Share theme and component lookups across the style checks for one host.
pub struct StyleOptOuts<'p, const SELECT: u32> {
    pub mounts: Mounts<'p, SELECT>,
    host: AdmissionHost,
    pub(super) preview: bool,
    unthemed: core::cell::OnceCell<bool>,
}

impl<'p, const SELECT: u32> StyleOptOuts<'p, SELECT> {
    pub fn new(mounts: Mounts<'p, SELECT>, host: AdmissionHost) -> Self {
        Self {
            mounts,
            host,
            preview: false,
            unthemed: Default::default(),
        }
    }

    /// `Some(true)` means the host already honours the opt-out. For `Some(false)`,
    /// admission must find a presenter or refuse the value. Unselected and
    /// unrelated rows return `None`.
    pub fn for_node(
        &self,
        node: NodesRow,
    ) -> impl Fn(&BindingsRow) -> Option<bool> + use<'_, 'p, SELECT> {
        use AdmissionHost::{AppKit, UIKit};
        use NodeType::{Image, List, Pressable, ScrollView, Text, View};
        let p = self.mounts.plan;
        let passive = core::cell::LazyCell::new(move || passive(p, &node));
        move |b| {
            if b.kind != BindingKind::Style
                || !support::unread_style::<SELECT>(b.id)
                || !opt_out_row(b.id)
            {
                return None;
            }
            if !literal_none(p, b) || !self.unthemed.get_or_init(|| unthemed_none(p)) {
                return Some(false);
            }
            let kind = NodeType::from_wire(node.node_type);
            let uikit_control = self.host == UIKit && support::uikit_none(node.node_type, b.id);
            if outline_binding(b) {
                return Some(
                    self.host == AppKit
                        || uikit_control
                        || matches!(kind, Some(Text | View)) && *passive,
                );
            }
            let excluded = match (self.preview || matches!(self.host, AppKit | UIKit), kind) {
                (true, Some(Text)) if self.host != UIKit && self.host != AppKit => true,
                (wide, Some(Text)) => {
                    (wide || *passive) && !grouped_inline_run(&self.mounts, &node, self.host)
                }
                (true, Some(View | Image | ScrollView | List | Pressable)) => true,
                (_, Some(View)) => *passive,
                _ => uikit_control,
            };
            Some(excluded && !requests_text_selection(p, &node))
        }
    }
}

// A native reader selects a whole paragraph. It cannot omit one run.
fn grouped_inline_run<const SELECT: u32>(
    mounts: &Mounts<'_, SELECT>,
    node: &NodesRow,
    host: AdmissionHost,
) -> bool {
    let p = mounts.plan;
    use NodeType::{Control, List, Pressable, ScrollView, TextInput, View};
    let boundary = |id, _, _| {
        let n = &p.node(id);
        selection_boundary(p, id, true).is_some()
            || match NodeType::from_wire(n.node_type) {
                Some(View) => crate::sites::press_handler(p, n),
                Some(ScrollView | List | Pressable | Control | TextInput) => true,
                _ => false,
            }
    };
    let text = |id| p.node(id).node_type == NodeType::Text as u8;
    mounts
        .ancestors_until(node.parent, node.arm, Some(&text), boundary)
        .into_iter()
        .any(|at| {
            selection_boundary(p, at, true) == Some(true)
                && (host != AdmissionHost::AppKit
                    || crate::literal_text(p, &p.node(at), PropId::SemanticTag) != Some("article"))
        })
}

fn passive(p: &Plan, node: &NodesRow) -> bool {
    paragraph_handlers(p, node, false)
}

fn paragraph_handlers(p: &Plan, node: &NodesRow, menus: bool) -> bool {
    use exact_plan::EventKind;
    node.handlers.iter().all(|h| match p.handler(h).event {
        EventKind::Selectionchange => true,
        EventKind::Contextmenu => menus,
        EventKind::Atompress => support::ATOM_PRESS,
        _ => false,
    }) && !binds_focus_or_link(p, node)
}

pub fn binds_focus_or_link(p: &Plan, node: &NodesRow) -> bool {
    node_bindings(p, node).any(|prop| {
        prop.kind == BindingKind::Prop
            && matches!(
                PropId::from_wire(prop.id),
                Some(PropId::TabIndex | PropId::Href | PropId::Focusable | PropId::Autofocus)
            )
    })
}

pub fn selection_binding(p: &Plan, b: &BindingsRow) -> bool {
    b.is_style(StyleId::UserSelect) && b.direct_text(p) == Some("text")
}

fn requests_text_selection(p: &Plan, node: &NodesRow) -> bool {
    node_bindings(p, node).any(|b| selection_binding(p, &b))
}

pub fn uses_text_selection(p: &Plan) -> bool {
    p.bindings.unique_iter().any(|b| selection_binding(p, &b))
}

/// A single paragraph uses the native text view. An enclosing box needs an interaction shared by
/// several labels, and so does UIKit's label with the runs of a paragraph.
pub fn uses_selection_group(p: &Plan, uikit: bool) -> bool {
    uses_text_selection(p)
        && (0..p.nodes.len()).any(|i| selection_boundary(p, NodesId(i as u32), uikit) == Some(true))
}

/// Whether this paragraph is a label with the runs of its elements in UIKit.
fn labels_runs(p: &Plan, id: NodesId) -> bool {
    p.node(id).node_type == NodeType::Text as u8 && reads_runs(p, id) && !crate::leaf_test(p)(id)
}

pub fn uses_selectable_paragraph(p: &Plan, host: AdmissionHost) -> bool {
    paragraph_readers::<{ u32::MAX }>(p, host).next().is_some()
}

impl Links {
    /// A presenter can also load a plan that uses only passive exclusions.
    pub fn publishes_selectable_text<const SELECT: u32>(&self, p: &Plan, used: &Counts) -> bool {
        support::unread_style::<SELECT>(StyleId::UserSelect as u16)
            && self.native.is_some_and(|n| n.selectable_paragraphs)
            && used.contains_key("style.user_select")
            && uses_selectable_paragraph(p, AdmissionHost::CURRENT)
    }
}

pub fn selectable_group(
    p: &Plan,
    id: NodesId,
    b: &BindingsRow,
    leaf: impl Fn(NodesId) -> bool,
) -> bool {
    let node = p.node(id);
    selection_binding(p, b)
        && passive(p, &node)
        && !leaf(id)
        && (node.node_type == NodeType::View as u8
            || labels_runs(p, id) && !crate::tier2::needs_tier2_text(p))
}

/// Whether a list makes one selection of the text in its rows (LLP 1252.000 D4).
pub fn selects_rows(p: &Plan, node: &NodesRow) -> bool {
    node.node_type == NodeType::List as u8 && requests_text_selection(p, node)
}

pub fn uses_row_text(p: &Plan) -> bool {
    p.nodes.iter().any(|node| selects_rows(p, &node))
}

/// The lists whose selection has the text of this node. A scroller inside a row does not end it.
fn selecting_lists<'m, const SELECT: u32>(
    mounts: &'m Mounts<'_, SELECT>,
    node: &NodesRow,
) -> impl Iterator<Item = NodesId> + 'm {
    let p = mounts.plan;
    let boundary = |at, _, _| {
        use NodeType::{ScrollView, View};
        let node = p.node(at);
        !matches!(NodeType::from_wire(node.node_type), Some(View | ScrollView))
            || crate::sites::press_handler(p, &node)
            || selection_boundary(p, at, false).is_some()
    };
    mounts
        .ancestors_until(node.parent, node.arm, None, boundary)
        .into_iter()
        .filter(|&at| selects_rows(p, &p.node(at)))
}

/// The paragraphs in the selection of a list.
#[cfg(exact_list_text)]
pub(crate) fn list_paragraphs<const SELECT: u32>(
    p: &Plan,
    list: NodesId,
) -> alloc::collections::BTreeSet<u32> {
    let mut cache = Default::default();
    let mounts = Mounts::<SELECT>::new(p, &mut cache);
    let mut reader = reader_test::<SELECT>(p, AdmissionHost::AppKit, true);
    (0..p.nodes.len() as u32)
        .filter(|&i| {
            reader(NodesId(i)) && selecting_lists(&mounts, &p.node(NodesId(i))).any(|at| at == list)
        })
        .collect()
}

/// Explicit exclusions and inner groups stop traversal. A selectable
/// paragraph already has its own native presenter.
pub(super) fn selection_boundary(p: &Plan, id: NodesId, uikit: bool) -> Option<bool> {
    let node = p.node(id);
    node_bindings(p, &node).find_map(|b| {
        if !b.is_style(StyleId::UserSelect) {
            return None;
        }
        match b.direct_text(p) {
            Some("none") => Some(false),
            Some("text")
                if node.node_type == NodeType::View as u8
                    || uikit && labels_runs(p, id)
                    || !uikit && selects_rows(p, &node) =>
            {
                Some(true)
            }
            _ => None,
        }
    })
}

/// Whether a native text row should present a read-only selectable paragraph.
pub fn selectable_text<const SELECT: u32>(p: &Plan, id: NodesId, host: AdmissionHost) -> bool {
    reader_test::<SELECT>(p, host, false)(id)
}

pub fn paragraph_readers<const SELECT: u32>(
    p: &Plan,
    host: AdmissionHost,
) -> impl Iterator<Item = NodesId> + '_ {
    let mut reader = reader_test::<SELECT>(p, host, false);
    (0..p.nodes.len())
        .map(|i| NodesId(i as u32))
        .filter(move |&id| reader(id))
}

/// The AppKit group presenter needs at least one reader that inherits from a box.
pub fn uses_appkit_selection_group(p: &Plan) -> bool {
    let mut grouped = reader_test::<{ u32::MAX }>(p, AdmissionHost::AppKit, true);
    (0..p.nodes.len()).any(|i| grouped(NodesId(i as u32)))
}

// Share the paragraph and glyph analysis across all readers of a plan.
fn reader_test<const SELECT: u32>(
    p: &Plan,
    host: AdmissionHost,
    groups_only: bool,
) -> impl FnMut(NodesId) -> bool + '_ {
    use AdmissionHost::{AppKit, UIKit};
    let leaf = crate::leaf_test(p);
    let mut split = None;
    let mut glyphs = None;
    move |id| {
        if !support::unread_style::<SELECT>(StyleId::UserSelect as u16) {
            return false;
        }
        let node = p.node(id);
        if node.node_type != NodeType::Text as u8
            || !paragraph_handlers(
                p,
                &node,
                host == AdmissionHost::AndroidCanvas || host == AppKit && PARAGRAPH_MENUS,
            )
        {
            return false;
        }
        if requests_text_selection(p, &node) {
            return !groups_only && (host != UIKit || !labels_runs(p, id));
        }
        if !matches!(host, UIKit | AppKit)
            || selection_boundary(p, id, false).is_some()
            || host == UIKit
                && (!leaf(id) || node_bindings(p, &node).any(|b| b.is_style(StyleId::TextBoxTrim)))
        {
            return false;
        }
        let mut cache = Default::default();
        let mounts = Mounts::<SELECT>::new(p, &mut cache);
        // Article navigation crosses independent scrollers. A drag selection stops there.
        let inherits = |article: bool| {
            let boundary = |at, _, _| {
                let parent = p.node(at);
                !(parent.node_type == NodeType::View as u8
                    || article && parent.node_type == NodeType::ScrollView as u8)
                    || crate::sites::press_handler(p, &parent)
                    || selection_boundary(p, at, false).is_some()
            };
            mounts
                .ancestors_until(node.parent, node.arm, None, boundary)
                .into_iter()
                .any(|at| {
                    let parent = p.node(at);
                    parent.node_type == NodeType::View as u8
                        && requests_text_selection(p, &parent)
                        && (crate::literal_text(p, &parent, PropId::SemanticTag) == Some("article"))
                            == article
                        && (article || passive(p, &parent))
                })
        };
        let grouped = || inherits(false) || selecting_lists(&mounts, &node).next().is_some();
        (host == AppKit && grouped() || !groups_only && inherits(true))
            && (leaf(id)
                || !split
                    .get_or_insert_with(|| crate::runs::split_paragraphs(&mounts))
                    .contains(&id))
            && crate::runs::native_paragraph(&mounts, id, host, &mut glyphs)
    }
}

pub fn paragraph_context_menu(p: &Plan, node: &NodesRow) -> bool {
    text_context_menu(p, node) && requests_text_selection(p, node)
}

pub fn text_context_menu(p: &Plan, node: &NodesRow) -> bool {
    node.node_type == NodeType::Text as u8
        && (crate::handles(p, node, exact_plan::EventKind::Contextmenu)
            || node_bindings(p, node).any(|b| b.is_prop(PropId::ContextPopover)))
}

pub const PARAGRAPH_MENUS: bool = cfg!(any(not(exact_core_product), exact_mac_paragraph_menus));

/// A named popover can be unmounted. The text menu still needs a static decision.
pub fn paragraph_menu_veto(p: &Plan, node: &NodesRow) -> Option<bool> {
    let Some(handler) = node
        .handlers
        .iter()
        .map(|id| p.handler(id))
        .find(|h| h.event == exact_plan::EventKind::Contextmenu)
    else {
        return Some(false);
    };
    crate::wheel_consumption(p, handler.action)
}

/// Whether the text of this paragraph comes from its runs alone.
pub fn reads_runs(p: &Plan, id: NodesId) -> bool {
    !node_bindings(p, &p.node(id)).any(|b| b.is_prop(PropId::Text) || b.is_prop(PropId::Datetime))
}

fn literal_none(p: &Plan, b: &BindingsRow) -> bool {
    b.direct_text(p) == Some("none")
}

pub(super) fn outline_binding(b: &BindingsRow) -> bool {
    b.is_style(StyleId::OutlineStyle)
}

fn unthemed_none(p: &Plan) -> bool {
    crate::theme::any_token(p, "none").is_none()
}

/// Whether AppKit needs the focus ring override. Source selection runs
/// before admission, so it must also rule out a theme token named `none`.
pub fn uses_focus_ring_override(p: &Plan) -> bool {
    p.nodes
        .iter()
        .any(|n| suppress_focus_ring::<{ u32::MAX }>(p, &n))
        && unthemed_none(p)
}

/// Whether this mounted site suppresses its AppKit focus ring. Admission
/// has already checked the theme.
pub fn suppress_focus_ring<const SELECT: u32>(p: &Plan, node: &NodesRow) -> bool {
    support::unread_style::<SELECT>(StyleId::OutlineStyle as u16)
        && node_bindings(p, node).any(|b| outline_binding(&b) && literal_none(p, &b))
        && !(node.node_type == NodeType::Text as u8 && passive(p, node))
}

pub fn grid_binding(b: &BindingsRow) -> bool {
    b.is_style(StyleId::GridTemplateColumns)
        || (cfg!(exact_grid_rows) && b.is_style(StyleId::GridTemplateRows))
}

/// Whether a grid or list binding can read the frame that owns its guard.
pub fn grid_guard_in_scope<const COMPONENTS: bool>(
    p: &Plan,
    arm: Option<ArmsId>,
    owner: ArmsId,
) -> bool {
    if COMPONENTS {
        crate::display_scope::guard_in_scope(p, arm, owner)
    } else {
        p.component_defs.is_empty()
            && p.frame_cut(arm, Some(owner))
                .is_some_and(|depth| depth as usize <= exact_plan::MAX_SITE_DEPTH)
    }
}

/// Whether the plan has a bound grid choice and whether it needs a mounted
/// table. Literal templates and the keyed forest use the mounted table.
pub fn grid_style_links(p: &Plan) -> (bool, bool) {
    let (mut choices, mut mounted) = (false, false);
    for b in p.bindings.unique_iter().filter(grid_binding) {
        let literal = crate::direct(&p.code_at(b.expr), exact_plan::Opcode::Str).is_some();
        choices |= !literal;
        mounted |= literal;
    }
    if choices && !mounted {
        let span = exact_core_regions::template::interval(p);
        mounted = p.nodes.iter().any(|n| {
            node_bindings(p, &n).any(|b| grid_binding(&b)) && crate::regions::in_forest(p, span, n)
        });
    }
    (choices, mounted)
}

/// Resolve IDs against the loaded plan. A product can receive the same words
/// at different offsets from the ones seen by the generator.
pub fn grid_templates<'a, const CHOICES: bool>(
    p: &'a Plan,
    b: &BindingsRow,
) -> impl Iterator<Item = (u32, &'a str)> + use<'a, CHOICES> {
    if !grid_binding(b) {
        return [None, None].into_iter().flatten();
    }
    let templates = if let Some(word) = b.direct_text(p) {
        [b.expr.offset.checked_add(1).map(|o| (o, word)), None]
    } else if CHOICES {
        let fixed = |&(_, word): &(u32, &str)| crate::theme::any_token(p, word).is_none();
        crate::code::string_choice(p, b)
            .filter(|(_, arms)| arms.iter().all(fixed))
            .map_or([None, None], |(_, arms)| arms.map(Some))
    } else {
        [None, None]
    };
    templates.into_iter().flatten()
}

pub fn grid_template_id<const CHOICES: bool>(p: &Plan, b: &BindingsRow, word: &str) -> Option<u32> {
    grid_templates::<CHOICES>(p, b).find_map(|(id, s)| (s == word).then_some(id))
}

/// The fewest tracks a binding can choose. Every alternative must be linked.
pub fn grid_track_count<const CHOICES: bool>(
    p: &Plan,
    b: &BindingsRow,
    tracks: fn(&str) -> Option<usize>,
) -> Option<usize> {
    let mut templates = grid_templates::<CHOICES>(p, b);
    let first = tracks(templates.next()?.1)?;
    templates.try_fold(first, |count, (_, word)| Some(count.min(tracks(word)?)))
}

pub fn position_choices(p: &Plan) -> u32 {
    let bound = p
        .bindings
        .unique_iter()
        .any(|b| b.is_style(StyleId::PositionType) && crate::literal_value(p, &b).is_none());
    u32::from(bound) * (crate::POSITION_CHOICES | crate::STATEFUL)
}

// Each keyword occupies bit 1 << keyword. A direct boolean test also
// records which keyword each arm supplies, in true, false order.
#[derive(Clone, Copy)]
pub(super) struct Positions {
    pub(super) mask: u8,
    guard: Option<(SlotsId, [u8; 2])>,
}

impl Positions {
    pub(super) fn of<const SELECT: u32>(
        p: &Plan,
        b: &BindingsRow,
        styles: Option<&StyleUnit>,
    ) -> Option<Self> {
        use crate::{Declaration, StyleValue};
        let parse = styles?.parse;
        let keyword = |value: &Value| match parse(p, b, value)? {
            Declaration::Set(StyleValue::Keyword(k @ 0..=4)) => Some(1u8 << k),
            Declaration::Clear => Some(1),
            _ => None,
        };
        if let Some((Some(slot), [(_, yes), (_, no)])) = crate::code::string_choice(p, b) {
            let a = keyword(&Value::str(yes))?;
            let b = keyword(&Value::str(no))?;
            return Some(Self {
                mask: a | b,
                guard: Some((slot, [a, b])),
            });
        }
        let mut mask = 0;
        crate::code::guarded_values::<SELECT>(p, b, |v| {
            mask |= keyword(&v)?;
            Some(())
        })?;
        Some(Self { mask, guard: None })
    }

    fn possible(self, guard: Option<(SlotsId, usize)>) -> u8 {
        match (self.guard, guard) {
            (Some((a, arms)), Some((b, i))) if a == b => arms[i],
            _ => self.mask,
        }
    }
}

pub(super) fn solver_gaps(
    positions: impl Fn(usize) -> Option<u8>,
    plan: &Plan,
    styles: Option<&StyleUnit>,
    boxes: &[BoxSummary],
    parent: impl Fn(usize) -> Option<usize>,
    gap: impl FnMut(&'static str),
) {
    exact_core::layout_seam::eligibility::solver_gaps(
        boxes,
        parent,
        |node| {
            let grid = styles?.grid?;
            let n = plan.node(NodesId(node as u32));
            let columns = |b: &BindingsRow| b.is_style(StyleId::GridTemplateColumns);
            let binding = node_bindings(plan, &n).filter(columns).last()?;
            (grid.tracks)(plan, &binding)
        },
        positions,
        gap,
    );
}

/// Whether the plan declares a property consumed by extended text measurement.
pub fn measures_typography(plan: &Plan) -> bool {
    plan.bindings
        .unique_iter()
        .any(|binding| typography_style(&binding))
}

pub fn typography_style(b: &BindingsRow) -> bool {
    use StyleId::*;
    b.is_prop(PropId::Lang)
        || matches!(
            b.style_id(),
            Some(
                LetterSpacing
                    | LineClamp
                    | WhiteSpace
                    | TextOverflow
                    | OverflowWrap
                    | Hyphens
                    | TextWrapStyle
                    | WritingMode
                    | ContentTransition
                    | TextBoxTrim
                    | TextBoxEdge
                    | Fit
            )
        )
}

pub(super) fn stacking_style(b: &BindingsRow) -> bool {
    use StyleId::*;
    b.is_prop(PropId::BackgroundMaterial)
        || b.is_prop(PropId::ButtonStyle)
        || matches!(
            b.style_id(),
            Some(ZIndex | Order | Opacity | Translate | Scale | Rotate)
        )
}

pub(super) fn percent_block_offset<const SELECT: u32>(
    p: &Plan,
    b: &BindingsRow,
    style: Option<&StyleUnit>,
) -> bool {
    use exact_core::style_ir::StyleValue;
    if !(b.is_style(StyleId::Top) || b.is_style(StyleId::Bottom)) {
        return false;
    }
    let mut percent = false;
    let proven = crate::code::guarded_values::<SELECT>(p, b, |v| {
        if let Declaration::Set(value) = (style?.parse)(p, b, &v)? {
            percent |= matches!(value, StyleValue::Percent(_))
                || matches!(value, StyleValue::Calc(v) if v.basis_points != 0);
        }
        Some(())
    });
    proven.is_some() && percent
}

const OFFSET_BASIS_KEY: &str = "layout.computed-offset-basis";

pub fn needs_offset_bases(used: &Counts) -> bool {
    used.contains_key(OFFSET_BASIS_KEY)
}

/// A product without percentage offsets omits the checks and their root count.
pub struct OffsetLink {
    pub(crate) covers: fn(&mut OffsetBases, &Plan, &NodesRow, StyleLink, bool) -> bool,
    pub(crate) record: fn(OffsetBases, &mut Admission),
}

pub const OFFSET_BASES: OffsetLink = OffsetLink {
    covers: OffsetBases::covers,
    record: OffsetBases::record,
};

fn offset_input(p: &Plan, b: &BindingsRow, parse: StyleLink, terminal: bool) -> bool {
    use exact_core::style_ir::{StylePropId as P, StyleValue};
    let property = match StyleId::from_bit(b.id.into()) {
        Some(StyleId::Top) => P::TOP,
        Some(StyleId::Bottom) => P::BOTTOM,
        Some(StyleId::Height) => P::HEIGHT,
        _ => return false,
    };
    crate::code::offset_values(p, b, terminal, |v| {
        // A design refresh reads the original scalar. The column parser can
        // accept other spellings or round a length through f32.
        let exact = crate::baked::scalar(property, v, None)?;
        let ok = (property != P::HEIGHT || matches!(exact, StyleValue::Length(_)))
            && parse(p, b, v)? == Declaration::Set(exact);
        ok.then_some(())
    })
}

/// Siblings share one proof, including the scan of all writes to a bound height.
#[derive(Default)]
pub(super) struct OffsetBases(alloc::collections::BTreeMap<NodesId, bool>);

impl OffsetBases {
    fn covers(&mut self, p: &Plan, node: &NodesRow, parse: StyleLink, terminal: bool) -> bool {
        let Some(parent) = node
            .parent
            .filter(|_| node.surface.is_none() && node.arm.is_none())
        else {
            return false;
        };
        let (mut position, mut top, mut bottom) = (None, None, None);
        for b in node_bindings(p, node) {
            if changes_layout_kind(&b) {
                return false;
            }
            if b.kind != BindingKind::Style {
                continue;
            }
            // Two subscriptions can publish in a different order after a state change.
            match StyleId::from_bit(b.id.into()) {
                Some(StyleId::Top) if top.is_none() => top = Some(b),
                Some(StyleId::Bottom) if bottom.is_none() => bottom = Some(b),
                Some(StyleId::PositionType) if position.is_none() && b.written => {
                    position = Some(b)
                }
                Some(StyleId::Top | StyleId::Bottom | StyleId::PositionType) => return false,
                _ => {}
            }
        }
        // The host can trim a literal or expand a token inside a function.
        let stable_inset = |b| match unthemed_literal(p, &b) {
            Some(v) => v.as_str().is_none_or(|s| s == s.trim() && !s.contains('(')),
            None => offset_input(p, &b, parse, terminal),
        };
        position
            .and_then(|b| unthemed_literal(p, &b))
            .is_some_and(|v| v.as_str() == Some("relative"))
            // Refresh and reload publish both insets even when only one sets the position.
            && [top, bottom].into_iter().flatten().all(stable_inset)
            && *self
                .0
                .entry(parent)
                .or_insert_with(|| definite_root_height(p, parent, parse, terminal))
    }

    fn record(self, admission: &mut Admission) {
        let roots = self.0.values().filter(|&&fixed| fixed).count();
        if roots != 0 {
            admission.count(OFFSET_BASIS_KEY.into(), roots, true);
        }
    }
}

fn changes_layout_kind(b: &BindingsRow) -> bool {
    match b.kind {
        BindingKind::Style => b.id == StyleId::SafeArea as u16,
        BindingKind::Prop => layout_prop(b.id),
    }
}

fn root_view(root: &NodesRow) -> bool {
    root.parent.is_none()
        && root.arm.is_none()
        && root.surface.is_none()
        && root.node_type == NodeType::View as u8
}

/// A component body can have callers with different heights. Only a document
/// root can resolve a percentage against the viewport at build time.
pub(super) fn definite_image_height(p: &Plan, mut node: NodesRow) -> bool {
    use exact_core::style_ir::StylePropId;
    loop {
        let mut height = None;
        let mut in_flow = true;
        for b in node_bindings(p, &node) {
            if b.is_prop(PropId::Popover)
                || b.is_prop(PropId::SemanticTag) && b.direct_text(p) == Some("dialog")
            {
                return false;
            }
            match b.style_id() {
                Some(StyleId::Height) if height.is_none() => height = Some(b),
                Some(StyleId::Height) => return false,
                Some(StyleId::PositionType) => {
                    in_flow &= unthemed_literal(p, &b).is_some_and(|v| {
                        matches!(v.as_str(), Some("static" | "relative" | "sticky"))
                    });
                }
                _ => {}
            }
        }
        let Some(height) = height
            .and_then(|b| unthemed_literal(p, &b))
            .and_then(|v| crate::baked::scalar(StylePropId::HEIGHT, &v, None))
        else {
            return false;
        };
        if let Some(definite) = height.definite_image_height(in_flow) {
            return definite;
        }
        let Some(parent) = crate::sites::enclosing_row(p, &node) else {
            return node.arm.is_none() && node.surface.is_none();
        };
        node = p.node(parent);
    }
}

/// Only block flow is proven here. A grid item resolves against its grid area.
fn definite_root_height(p: &Plan, parent: NodesId, parse: StyleLink, terminal: bool) -> bool {
    let root = p.node(parent);
    if !root_view(&root) {
        return false;
    }
    let mut height = None;
    for b in node_bindings(p, &root) {
        if changes_layout_kind(&b) {
            return false;
        }
        match b.style_id() {
            Some(StyleId::Display)
                if unthemed_literal(p, &b).is_some_and(|v| v.as_str() == Some("block")) => {}
            Some(StyleId::Height) if b.written && height.is_none() => height = Some(b),
            Some(StyleId::Height | StyleId::Display | StyleId::PositionType) => return false,
            _ => {}
        }
    }
    height.is_some_and(|b| offset_input(p, &b, parse, terminal))
}

pub(super) fn paint_order_key<const SELECT: u32>(links: Links) -> &'static str {
    if SELECT & links.property_mask & crate::PAINT_ORDER != 0 {
        "layout.positioned-paint-order"
    } else {
        "layout.positioned-paint-order-unlinked"
    }
}

pub fn needs_paint_order(counts: &Counts) -> bool {
    [
        "layout.positioned-paint-order",
        "layout.image-paint-order",
        "node.Canvas",
        "style.z_index",
        "style.order",
        "style.opacity",
        "style.translate",
        "style.scale",
        "style.rotate",
        "prop.backgroundMaterial",
        "prop.buttonStyle",
    ]
    .into_iter()
    .any(|key| counts.contains_key(key))
}

pub(super) fn binding_name(b: &BindingsRow) -> String {
    match b.kind {
        BindingKind::Prop => ordinal("prop", crate::catalog::PROPS, b.id),
        BindingKind::Style => match support::style_name(b.id) {
            Some(name) => crate::catalog::qualified("style.", name),
            None => format!("style.unknown-{}", b.id),
        },
    }
}

pub(super) fn ordinal(kind: &str, rows: &[(u16, &'static str)], id: u16) -> String {
    match crate::catalog::name(rows, id) {
        Some(name) => format!("{kind}.{name}"),
        None => format!("{kind}.unknown-{id}"),
    }
}

fn is_terminal_dialog(p: &Plan, links: Links, declaration: NodesId) -> bool {
    links.style_column == Some(StyleColumn::Terminal)
        && node_bindings(p, &p.node(declaration)).any(|b| {
            b.is_prop(PropId::SemanticTag)
                && matches!(
                    crate::code::Scan::default().literal(&p.code_at(b.expr)).ok(),
                    Some(crate::code::Value::Str(s)) if p.str(s) == "dialog"
                )
        })
}

pub const POSITIONED_VIEWPORT_GEOMETRY: &str = "layout.positioned-viewport-geometry";

pub(super) fn unthemed_literal(p: &Plan, b: &BindingsRow) -> Option<Value> {
    crate::literal_value(p, b).filter(|v| {
        v.as_str()
            .is_none_or(|s| crate::theme::any_token(p, s).is_none())
    })
}

fn plain_viewport_root(p: &Plan, id: NodesId) -> bool {
    use exact_core::layout_seam::eligibility::viewport_edge;
    use exact_core::style_ir::{literal, StylePropId as P};
    let root = p.node(id);
    root_view(&root)
        && node_bindings(p, &root).all(|b| {
            // Tags can add margins or cell padding. A popover enters the top layer.
            if b.kind == BindingKind::Prop {
                return !matches!(
                    PropId::from_wire(b.id),
                    Some(PropId::SemanticTag | PropId::Popover)
                );
            }
            let Some(prop) = StyleId::from_bit(u32::from(b.id)).and_then(style_operand) else {
                return true;
            };
            if !viewport_edge(prop)
                && prop.limit().is_none()
                && !matches!(prop, P::DISPLAY | P::POSITION)
            {
                return true;
            }
            // The resolved box loses theme names and skips clears that remove earlier rules at mount.
            let Some(value) = unthemed_literal(p, &b) else {
                return false;
            };
            let word = value.as_str();
            match prop {
                P::DISPLAY => word == Some("block"),
                P::POSITION => word == Some("static"),
                P::WIDTH | P::HEIGHT => {
                    word.and_then(|s| s.strip_suffix('%'))
                        .and_then(literal::basis_points)
                        == Some(10_000)
                }
                P::MAX_WIDTH | P::MAX_HEIGHT => false,
                _ if prop.border_style_side().is_some() => word.is_some_and(|s| {
                    literal::value_in(prop, literal::Literal::Str(s), None).is_some()
                }),
                _ => value.as_number() == Some(0.) || word == Some("0px"),
            }
        })
}

fn viewport_roots(p: &Plan, boxes: &[BoxSummary]) -> Vec<bool> {
    use exact_core::style_ir::{literal, StylePropId as P};
    // A descendant's block margin can collapse through its ancestors and move the
    // root. A region or component can supply different descendants on each mount.
    let mut fixed = vec![true; boxes.len()];
    let unproved = p.nodes.iter().filter_map(|n| {
        let parent = n.parent?;
        let bad = node_bindings(p, &n).any(|b| match b.kind {
            BindingKind::Prop => b.id == PropId::SemanticTag as u16,
            BindingKind::Style => match StyleId::from_bit(u32::from(b.id)) {
                Some(StyleId::MarginTop | StyleId::MarginBottom) => true,
                // A clear can remove a positioned ancestor that paint_gaps still sees.
                Some(StyleId::PositionType) => unthemed_literal(p, &b)
                    .and_then(|v| {
                        literal::value_in(P::POSITION, literal::Literal::Str(v.as_str()?), None)
                    })
                    .is_none(),
                _ => false,
            },
        });
        bad.then_some(parent)
    });
    for parent in unproved
        .chain(p.regions.iter().filter_map(|r| r.parent))
        .chain(p.component_uses.iter().filter_map(|u| u.parent))
    {
        for id in core::iter::successors(Some(parent), |&id| p.node(id).parent) {
            if !core::mem::replace(&mut fixed[id.0 as usize], false) {
                break;
            }
        }
    }
    for (i, c) in fixed.iter_mut().enumerate() {
        *c =
            *c && boxes[i].viewport_with_zero_minima() && plain_viewport_root(p, NodesId(i as u32));
    }
    fixed
}

pub(super) fn positioned_gaps<const SELECT: u32>(
    choices: &[Option<Positions>],
    p: &Plan,
    links: Links,
    boxes: &[BoxSummary],
    children: &[usize],
    layout_parent: impl Fn(usize) -> Option<usize>,
    mut gap: impl FnMut(&'static str),
) -> usize {
    use exact_core::layout_seam::eligibility::{paint_gaps, PositionedGap};
    let mut zero_minima = 0;
    let mut roots = None;
    let mut report = |node: usize, reason| {
        let declaration = NodesId(node as u32);
        // Dialogs and share templates have a containing block of their own.
        if matches!(reason, PositionedGap::ViewportGeometry { .. })
            && (is_terminal_dialog(p, links, declaration)
                || crate::sites::dialog_block(p, &p.node(declaration))
                || cfg!(exact_out_of_flow)
                    && crate::literal_text(p, &p.node(declaration), PropId::SemanticTag)
                        .and_then(crate::sites::report_scale)
                        .is_some())
        {
            return;
        }
        if matches!(
            reason,
            PositionedGap::ViewportGeometry { constrained: true }
        ) {
            if SELECT & links.property_mask & crate::VIEWPORT_MINIMA != 0
                && p.node(declaration).parent.is_some_and(|id| {
                    roots.get_or_insert_with(|| viewport_roots(p, boxes))[id.0 as usize]
                })
            {
                zero_minima += 1;
            } else {
                gap(POSITIONED_VIEWPORT_GEOMETRY);
            }
            return;
        }
        // Along a chain of only children a positioned box has no box outside its
        // parent to lie under.
        let window_children = SELECT & links.property_mask & crate::LISTS != 0
            && crate::lists::enabled(p, declaration)
            && p.regions
                .iter()
                .all(|region| region.parent == Some(declaration));
        // A region inside the window cannot create a sibling of its ancestors.
        if p.regions.is_empty() || window_children {
            let mut at = p.node(declaration).parent;
            for _ in 0..MAX_LAYOUT_DEPTH {
                let Some(parent) = at else { break };
                at = p.node(parent).parent;
                if at.is_none() {
                    return;
                }
                if at.is_some_and(|id| children[id.0 as usize] != 1) {
                    break;
                }
            }
        }
        gap(match reason {
            PositionedGap::ViewportGeometry { .. } => POSITIONED_VIEWPORT_GEOMETRY,
            PositionedGap::PaintOrder => paint_order_key::<SELECT>(links),
        })
    };
    if !const { crate::links::positions(SELECT) } || choices.is_empty() {
        paint_gaps(boxes.iter().enumerate(), boxes, layout_parent, report);
    } else {
        // Inspect the child once per guard value. On its ancestor path a
        // different guard may be static, but the same slot has the same value.
        let mut projected = boxes.to_vec();
        let choice = |i: usize| choices.get(i).copied().flatten();
        for node in 0..boxes.len() {
            let child = choice(node);
            let guard = child.and_then(|c| c.guard);
            // A finding counts a box once, even when both arms expose it.
            let mut previous = None;
            for arm in 0..if guard.is_some() { 2 } else { 1 } {
                let key = guard.map(|(slot, _)| (slot, arm));
                if let Some(c) = child {
                    let mask = c.possible(key);
                    if mask == 1 {
                        continue;
                    }
                    projected[node].set_position(if mask & 4 != 0 { 2 } else { 1 });
                }
                let mut at = layout_parent(node);
                for _ in 0..boxes.len() {
                    let Some(id) = at else { break };
                    if let Some(c) = choice(id) {
                        projected[id].set_position(u8::from(c.possible(key) & 1 == 0));
                    }
                    at = layout_parent(id);
                }
                paint_gaps(
                    core::iter::once((node, &projected[node])),
                    &projected,
                    &layout_parent,
                    |node, reason| {
                        let kind = core::mem::discriminant(&reason);
                        if previous.replace(kind) != Some(kind) {
                            report(node, reason);
                        }
                    },
                );
            }
        }
    }
    zero_minima
}
