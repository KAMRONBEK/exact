//! The extent of a row and of the boxes around it, as far as the plan fixes them.
use super::*;
use alloc::collections::{BTreeMap, BTreeSet};
use exact_core::SmallSort;
use exact_plan::{ComponentSlotsRow, ComponentUsesId};

fn outermost(p: &Plan, arm: Option<ArmsId>) -> Option<ArmsId> {
    core::iter::successors(arm, |&a| p.region(p.arm(a).region).arm).last()
}

/// The elements around the nodes that a list holds. The `children` of a call have none of their
/// own: the element around the slot that the list holds is around them.
struct Around<'p> {
    plan: &'p Plan,
    port: NodesId,
    fills: BTreeMap<ArmsId, NodesId>,
}

impl<'p> Around<'p> {
    fn new<const COMPONENTS: bool>(plan: &'p Plan, port: NodesId) -> Self {
        let mut around = Self {
            plan,
            port,
            fills: BTreeMap::new(),
        };
        if !COMPONENTS {
            return around;
        }
        // The `children` that one component hands to another are found by its own. Admission
        // shares a body only when the slots that one list holds are in the same element.
        let mut placed = BTreeSet::new();
        loop {
            let before = placed.len();
            for slot in &plan.component_slots {
                if placed.contains(&slot.def) {
                    continue;
                }
                let Some(parent) = around.site(slot.parent, slot.arm) else {
                    continue;
                };
                if !around.holds(parent) {
                    continue;
                }
                placed.insert(slot.def);
                for frame in &plan.component_use_frames {
                    if let Some(fill) = frame.slot_arm {
                        if plan.component_use(frame.use_id).def == slot.def {
                            around.fills.insert(fill, parent);
                        }
                    }
                }
            }
            if placed.len() == before {
                return around;
            }
        }
    }

    fn site(&self, parent: Option<NodesId>, arm: Option<ArmsId>) -> Option<NodesId> {
        crate::sites::enclosing_site(self.plan, parent, arm).or_else(|| {
            if self.fills.is_empty() {
                return None;
            }
            self.fills.get(&outermost(self.plan, arm)?).copied()
        })
    }

    fn above(&self, id: NodesId) -> Option<NodesId> {
        let node = self.plan.node(id);
        self.site(node.parent, node.arm)
    }

    /// Whether `id` is the list or inside it.
    fn holds(&self, id: NodesId) -> bool {
        core::iter::successors(Some(id), |&n| self.above(n)).any(|n| n == self.port)
    }
}

fn fixed_height(p: &Plan, id: NodesId) -> bool {
    style(p, id, StyleId::Height).is_some_and(|b| {
        every_value(p, &b, |v| fixed(v).is_some()) || !crate::may_return_unit(p, &b, "")
    })
}

fn matching_height_limit(p: &Plan, id: NodesId, limit: StyleId) -> bool {
    let units = |key| {
        let b = unique_style_binding(p, id, key).filter(|b| b.written)?;
        layout_units(&unthemed_literal(p, &b)?)
    };
    units(limit).is_some_and(|n| units(StyleId::Height) == Some(n))
}

fn placed_by_parent(b: &BindingsRow) -> bool {
    !(b.kind == BindingKind::Prop
        && matches!(
            PropId::from_wire(b.id),
            Some(
                PropId::SemanticTag
                    | PropId::Popover
                    | PropId::NavigationKey
                    | PropId::NavigationSplit
            )
        ))
}

fn block_binding<const COMPONENTS: bool>(p: &Plan, id: NodesId, b: &BindingsRow) -> bool {
    if b.kind == BindingKind::Prop {
        return placed_by_parent(b);
    }
    b.id != StyleId::Display as u16
        || local_values::<COMPONENTS>(p, id, b, |v| v.as_str() == Some("block"))
}

fn flow_block<const COMPONENTS: bool>(p: &Plan, id: NodesId) -> bool {
    matches!(
        NodeType::from_wire(p.node(id).node_type),
        Some(NodeType::View | NodeType::List)
    ) && !enabled(p, id)
        && bindings(p, id).all(|b| match b.style_id() {
            Some(StyleId::SafeArea) => false,
            Some(StyleId::PositionType) => local_values::<COMPONENTS>(p, id, &b, |v| {
                matches!(v.as_str(), Some("static" | "relative"))
            }),
            _ => block_binding::<COMPONENTS>(p, id, &b),
        })
}

// A border style alone can consume the default width inside the declared height.
fn exact_block_heights<const COMPONENTS: bool>(
    around: &Around<'_>,
    id: NodesId,
) -> Option<Vec<i32>> {
    use StyleId::*;
    let p = around.plan;
    let in_flow = match around.above(id) {
        Some(outer) => flow_block::<COMPONENTS>(p, outer),
        // A component body or slot fill can mount in a flex container without a declared parent.
        None => p.node(id).arm.is_none(),
    };
    if !in_flow || !flow_block::<COMPONENTS>(p, id) {
        return None;
    }
    let mut heights = Vec::new();
    for (key, b) in style_bindings(p, id) {
        match key {
            Height
                if local_values::<COMPONENTS>(p, id, &b, |v| {
                    layout_units(v).is_some_and(|u| {
                        heights.push(u);
                        true
                    })
                }) => {}
            MinHeight | MaxHeight if matching_height_limit(p, id, key) => {}
            Height | MinHeight | MaxHeight | PaddingTop | PaddingBottom | BorderWidthTop
            | BorderWidthBottom | BorderStyleTop | BorderStyleBottom => return None,
            _ => {}
        }
    }
    heights.small_sort();
    heights.dedup();
    (!heights.is_empty()).then_some(heights)
}

fn absolute(v: &Value) -> bool {
    v.as_str().is_none_or(|s| !s.contains('%'))
}

/// Whether a value can be a percentage. A computed number cannot.
fn may_share(p: &Plan, b: &BindingsRow) -> bool {
    !every_value(p, b, absolute) && crate::may_return_unit(p, b, "")
}

fn eager_height_value(v: &Value, bases: &[i32]) -> bool {
    if layout_units(v).is_some() {
        return true;
    }
    let Some(text) = v.as_str().and_then(|s| s.strip_suffix('%')) else {
        return false;
    };
    let (Some(percent), Some(bp)) = (
        crate::computed::parse_css_number_open(text),
        exact_core::style_ir::literal::basis_points(text),
    ) else {
        return false;
    };
    // The baker stores the percentage in f32. Large adjacent hundredths can alias.
    exact_num::roundtrip_basis_points(percent as f32) == Some(bp)
        && bases.iter().all(|&basis| {
            let product = i64::from(basis) * i64::from(bp);
            let units = product / 10_000;
            product % 10_000 == 0
                && units <= i64::from(i32::MAX)
                && f64::from(units as f32) == units as f64
        })
}

// With no other flex items or insets, the whole track is available to the fill.
fn full_column_height<const COMPONENTS: bool>(
    around: &Around<'_>,
    id: NodesId,
    fixed_children: &impl Fn(usize, usize) -> bool,
) -> bool {
    use StyleId::*;
    let p = around.plan;
    let Some(track) = p.node(id).parent else {
        return false;
    };
    let required = [Display, FlexDirection, Height]
        .into_iter()
        .all(|k| style(p, track, k).is_some());
    fixed_children(track.0 as usize, 1)
        && fixed_children(id.0 as usize, 0)
        && around
            .above(track)
            .is_some_and(|n| flow_block::<COMPONENTS>(p, n))
        && required
        && [track, id].into_iter().all(|node| {
            p.node(node).node_type == NodeType::View as u8
                && bindings(p, node).all(|b| {
                    if b.kind == BindingKind::Prop {
                        return block_binding::<COMPONENTS>(p, node, &b);
                    }
                    let kw = |w| local_values::<COMPONENTS>(p, node, &b, |v| v.as_str() == Some(w));
                    match StyleId::from_bit(b.id.into()) {
                        Some(Display) => kw("flex"),
                        Some(FlexDirection) => kw("column"),
                        Some(Height) if node == id => kw("100%"),
                        Some(Height) => {
                            local_values::<COMPONENTS>(p, node, &b, |v| layout_units(v).is_some())
                        }
                        Some(PositionType) => kw("static") || kw("relative"),
                        Some(key @ (MinHeight | MaxHeight)) => {
                            node == track && matching_height_limit(p, track, key)
                        }
                        Some(
                            SafeArea | FlexBasis | MarginTop | MarginBottom | PaddingTop
                            | PaddingBottom | PaddingLeft | PaddingRight | PaddingInlineStart
                            | PaddingInlineEnd | BorderWidthTop | BorderWidthBottom
                            | BorderWidthLeft | BorderWidthRight | BorderStyleTop
                            | BorderStyleBottom | BorderStyleLeft | BorderStyleRight,
                        ) => false,
                        _ => true,
                    }
                })
        })
}

// Eager rows are normal children of the scrollport. Block layout supplies its
// content height, or treats the percentage as auto when the height is indefinite.
fn direct_row_height<const COMPONENTS: bool>(p: &Plan, port: NodesId, id: NodesId) -> bool {
    use StyleId::*;
    matches!(
        NodeType::from_wire(p.node(id).node_type),
        Some(NodeType::View | NodeType::Text)
    ) && flow_block::<COMPONENTS>(p, port)
        && (p.node(port).arm.is_none() || p.layout_parent(&p.node(port)).is_some())
        && bindings(p, id).all(|b| match b.style_id() {
            Some(Height) => local_values::<COMPONENTS>(p, id, &b, |v| eager_height_value(v, &[])),
            Some(PositionType) => local_values::<COMPONENTS>(p, id, &b, |v| {
                matches!(v.as_str(), Some("static" | "relative"))
            }),
            Some(SafeArea) => false,
            _ => b.is_prop(PropId::SemanticTag) || placed_by_parent(&b),
        })
}

fn exact_eager_height<const COMPONENTS: bool>(around: &Around<'_>, id: NodesId) -> bool {
    use StyleId::*;
    let p = around.plan;
    if p.node(id).node_type != NodeType::View as u8 || !flow_block::<COMPONENTS>(p, id) {
        return false;
    }
    let Some(bases) = around
        .above(id)
        .and_then(|parent| exact_block_heights::<COMPONENTS>(around, parent))
    else {
        return false;
    };
    // An implied limit can clamp the height between grid points.
    style_bindings(p, id).all(|(key, b)| match key {
        Height => local_values::<COMPONENTS>(p, id, &b, |v| eager_height_value(v, &bases)),
        MinHeight | MaxHeight => {
            local_values::<COMPONENTS>(p, id, &b, |v| layout_units(v).is_some())
        }
        _ => true,
    })
}

fn indefinite_flex_row(p: &Plan, id: NodesId) -> bool {
    style(p, id, StyleId::Display)
        .is_some_and(|b| !every_value(p, &b, |v| v.as_str() != Some("flex")))
        && horizontal_direction(p, id)
        && !fixed_height(p, id)
}

/// Check the rows of a windowed list and call `row` with the root element of its loop. The list
/// of a shared body has the loop of each call instead.
pub(super) fn each_row<const COMPONENTS: bool>(
    p: &Plan,
    port: NodesId,
    mut row: impl FnMut(NodesId),
) -> Result<(), &'static str> {
    let own = filled_row_template(p, port, &[]);
    let slot = || p.component_slots.iter().find(|s| s.parent == Some(port));
    let Some(slot) = (COMPONENTS && own.is_err()).then(slot).flatten() else {
        return own.map(|(_, root)| row(root));
    };
    for call in calls_of(p, p.component_def(slot.def).arm, &[]) {
        let fill = p.use_frame(call).and_then(|frame| frame.slot_arm);
        row(filled_row_template(p, port, &[fill])?.1);
    }
    Ok(())
}

/// The arm and the root element of the rows of a windowed list, which can also hold the
/// `children` of calls ([`directly`]).
fn filled_row_template(
    p: &Plan,
    port: NodesId,
    fills: &[Option<ArmsId>],
) -> Result<(ArmsId, NodesId), &'static str> {
    let direct = |parent, arm| directly(port, fills, parent, arm);
    let mut content = p.regions.iter().filter(|r| direct(r.parent, r.arm));
    let region = content
        .next()
        .filter(|r| r.kind == RegionKind::Each && r.arms.len == 1)
        .ok_or("list.window-content")?;
    let arm = region.arms.iter().next().ok_or("list.window-content")?;
    if content.next().is_some() {
        return Err("list.window-content");
    }
    // A sibling of the loop takes precedence over a second root, in either order.
    let mut root = None;
    let mut multiple = false;
    let mut marks = [false; 2];
    for (i, node) in p.nodes.iter().enumerate() {
        if direct(node.parent, node.arm) {
            let id = NodesId(i as u32);
            if !exact_core_regions::template::LIST_MARKS {
                return Err("list.window-content");
            }
            let order = if region.parent == Some(port) {
                region.order
            } else {
                p.component_slots
                    .iter()
                    .find(|s| s.parent == Some(port))
                    .ok_or("list.window-content")?
                    .order
            };
            let side = usize::from(node.order > order);
            if node.order == order
                || marks[side]
                || node.parent != Some(port)
                || node.node_type != NodeType::View as u8
                || p.nodes.iter().any(|n| n.parent == Some(id))
                || p.regions.iter().any(|r| r.parent == Some(id))
                || p.component_uses.iter().any(|u| u.parent == Some(id))
                || p.component_slots.iter().any(|s| s.parent == Some(id))
                || bindings(p, id).any(|b| {
                    b.written
                        && !b.is_style(StyleId::Height)
                        && !((b.is_style(StyleId::BackgroundColor) || b.is_prop(PropId::TestId))
                            && crate::literal_value(p, &b).is_some())
                })
                || has_style(p, port)
                || bindings(p, port).any(|b| {
                    b.written
                        && (b.is_style(StyleId::Direction)
                            || b.is_style(StyleId::Display)
                            || b.is_prop(PropId::KeepMounted))
                })
                || runs_across(p, port)
                || !style(p, port, StyleId::Appearance)
                    .and_then(|b| unthemed_literal(p, &b))
                    .is_some_and(|v| v.as_str() == Some("none"))
                || !unique_style_binding(p, id, StyleId::Height)
                    .and_then(|b| unthemed_literal(p, &b))
                    .and_then(|v| layout_units(&v))
                    .is_some_and(|h| h > 0)
            {
                return Err("list.window-content");
            }
            marks[side] = true;
        }
        if node.arm == Some(arm) && node.parent.is_none() {
            multiple |= root.replace(NodesId(i as u32)).is_some();
        }
    }
    let root = root.ok_or("list.row-root")?;
    if multiple
        || p.regions
            .iter()
            .any(|r| r.arm == Some(arm) && r.parent.is_none())
    {
        return Err("list.row-root");
    }
    Ok((arm, root))
}

fn layout_units(v: &Value) -> Option<i32> {
    let n = v
        .as_number()
        .or_else(|| crate::computed::parse_css_number_open(v.as_str()?.strip_suffix("px")?))?;
    let units = n * 64.;
    (n >= 0. && units == f64::from(units as i32) && n == f64::from(n as f32))
        .then_some(units as i32)
}

fn local_values<const COMPONENTS: bool>(
    p: &Plan,
    site: NodesId,
    b: &BindingsRow,
    mut allows: impl FnMut(&Value) -> bool,
) -> bool {
    use crate::display_scope::{guard_payload, guard_slot};
    use exact_plan::{Opcode as Op, SlotsId};
    let mut accepted = |v: &Value| {
        v.as_str()
            .is_none_or(|s| crate::theme::any_token(p, s).is_none())
            && allows(v)
    };
    if let Some(value) = crate::literal_value(p, b) {
        return accepted(&value);
    }
    let code = p.code_at(b.expr);
    let direct = crate::direct(&code, Op::LoadSlot).is_some();
    let arm = p.node(site).arm;
    let scoped = Scan::instructions(&code).all(|i| match i.op {
        // A derive can hide a caller's argument or alias a slot supplied by the host.
        Op::LoadDerive | Op::LoadParam | Op::LoadLocal | Op::BindLocal | Op::DropLocal => false,
        // List geometry requires an item in the row's own arm chain.
        Op::LoadBound | Op::LoadItem | Op::LoadIndex => {
            guard_payload::<COMPONENTS, true>(p, None, arm, i.args[0] as usize, i.op).is_some()
        }
        Op::LoadSlot => {
            let slot = SlotsId(i.args[0] as u32);
            guard_slot::<COMPONENTS>(p, arm, slot, false).is_some()
                && (!direct || !crate::code::external_slot(p, slot))
        }
        _ => true,
    });
    let minimum = b.id == StyleId::MinWidth as u16;
    scoped
        && crate::code::binding_values::<0>(p, b, None, minimum, false, |v| {
            accepted(&v).then_some(())
        })
        .is_some()
}

/// Whether a site is a child of the list, which also holds the `children` of one call for each
/// slot that it passes. `fills` has them in that order, with `None` for a call without any.
fn directly(
    port: NodesId,
    fills: &[Option<ArmsId>],
    parent: Option<NodesId>,
    arm: Option<ArmsId>,
) -> bool {
    parent == Some(port) || parent.is_none() && arm.is_some() && fills.contains(&arm)
}

/// Whether a row takes only such values. A prop takes the arguments of the calls in `path`, or of
/// every call where the path has none of its component.
fn given<const COMPONENTS: bool>(
    p: &Plan,
    b: &BindingsRow,
    path: &[ComponentUsesId],
    allows: &dyn Fn(&Value) -> bool,
) -> bool {
    if every_value(p, b, allows) {
        return true;
    }
    if !COMPONENTS {
        return false;
    }
    let prop = crate::direct(&p.code_at(b.expr), exact_plan::Opcode::LoadDerive);
    prop.and_then(|derive| p.component_prop(derive))
        .is_some_and(|(def, index)| {
            calls_of(p, p.component_def(def).arm, path).all(|id| {
                let arg = p.component_use(id).args.iter().nth(index as usize);
                arg.is_some_and(|arg| {
                    let b = BindingsRow {
                        expr: p.arg(arg).expr,
                        ..*b
                    };
                    given::<COMPONENTS>(p, &b, path, allows)
                })
            })
        })
}

fn body_of(p: &Plan, call: ComponentUsesId) -> ArmsId {
    p.component_def(p.component_use(call).def).arm
}

/// The call of `body` in `path`, or every call of it.
fn calls_of<'a>(
    p: &'a Plan,
    body: ArmsId,
    path: &'a [ComponentUsesId],
) -> impl Iterator<Item = ComponentUsesId> + 'a {
    let known = path.iter().copied().find(|&id| body_of(p, id) == body);
    (0..p.component_uses.len() as u32)
        .map(ComponentUsesId)
        .filter(move |&id| known.map_or_else(|| body_of(p, id) == body, |call| call == id))
}

/// Whether `holds` for a mount of the site: for the call of the body that has it, the call of the
/// body that has that call, and so on. A shorter path stands for all its mounts, so the calls
/// around it matter only where it holds.
fn in_some_mount<const COMPONENTS: bool>(
    p: &Plan,
    (parent, arm): (Option<NodesId>, Option<ArmsId>),
    path: &mut Vec<ComponentUsesId>,
    holds: &dyn Fn(&[ComponentUsesId]) -> bool,
) -> bool {
    if !holds(path) {
        return false;
    }
    if !COMPONENTS {
        return true;
    }
    let mut owner = outermost(p, arm.or_else(|| p.node(parent?).arm));
    // The `children` of a call belong to the body that has the call.
    while let Some(frame) =
        (p.component_use_frames.iter()).find(|f| owner.is_some() && f.slot_arm == owner)
    {
        let call = p.component_use(frame.use_id);
        owner = outermost(p, call.arm.or_else(|| p.node(call.parent?).arm));
    }
    // No call is around a site of the page, which can also be in an arm.
    let calls = owner.into_iter().flat_map(|body| calls_of(p, body, &[]));
    let mut calls = calls.peekable();
    calls.peek().is_none()
        || calls.any(|id| {
            let call = p.component_use(id);
            path.push(id);
            let found = in_some_mount::<COMPONENTS>(p, (call.parent, call.arm), path, holds);
            path.pop();
            found
        })
}

fn positive_width<const COMPONENTS: bool>(p: &Plan, id: NodesId, path: &[ComponentUsesId]) -> bool {
    [StyleId::Width, StyleId::MinWidth].into_iter().any(|k| {
        style(p, id, k).is_some_and(|b| {
            given::<COMPONENTS>(p, &b, path, &|v| fixed(v).is_some_and(|n| n > 0.))
        })
    })
}

/// Whether the rows give the list a width in every mount that has `path`.
fn rows_have_width<const COMPONENTS: bool>(
    p: &Plan,
    port: NodesId,
    path: &[ComponentUsesId],
    fills: &mut Vec<Option<ArmsId>>,
) -> bool {
    // A slot in the last `children` belongs to the component that wrote them.
    let next = |s: &&ComponentSlotsRow| match fills.last() {
        None => s.parent == Some(port),
        Some(fill) => s.parent.is_none() && fill.is_some() && s.arm == *fill,
    };
    if let Some(slot) = p.component_slots.iter().filter(|_| COMPONENTS).find(next) {
        return calls_of(p, p.component_def(slot.def).arm, path).all(|id| {
            fills.push(p.use_frame(id).and_then(|f| f.slot_arm));
            let wide = rows_have_width::<COMPONENTS>(p, port, path, fills);
            fills.pop();
            wide
        });
    }
    // A view beside the loop needs a width of its own, as one in a list without a loop does.
    let views = p.nodes.iter().enumerate().all(|(i, n)| {
        !directly(port, fills, n.parent, n.arm)
            || positive_width::<COMPONENTS>(p, NodesId(i as u32), path)
    });
    let loops = (p.regions.iter()).any(|r| directly(port, fills, r.parent, r.arm));
    views && (!loops || keyed_min_width::<COMPONENTS>(p, port, fills))
}

fn keyed_min_width<const COMPONENTS: bool>(
    p: &Plan,
    port: NodesId,
    fills: &[Option<ArmsId>],
) -> bool {
    use StyleId::*;
    let Ok((arm, row)) = filled_row_template(p, port, fills) else {
        return false;
    };
    // Uses and slot outlets contribute children outside the node table.
    let sibling = |parent: Option<NodesId>, owner| {
        directly(port, fills, parent, owner) || parent.is_none() && owner == Some(arm)
    };
    // The slots on the way to the `children` are no siblings of the loop.
    let slots = p.component_slots.iter();
    let slots = slots.filter(|s| sibling(s.parent, s.arm)).count();
    if p.node(row).node_type != NodeType::View as u8
        || p.component_uses.iter().any(|u| sibling(u.parent, u.arm))
        || slots > fills.len()
    {
        return false;
    }
    let block = |id| bindings(p, id).all(|b| block_binding::<COMPONENTS>(p, id, &b));
    if !block(port) || !block(row) {
        return false;
    }
    let mut positive = false;
    for (key, b) in style_bindings(p, row) {
        match key {
            MinWidth
                if b.written
                    && local_values::<COMPONENTS>(p, row, &b, |v| {
                        layout_units(v).is_some_and(|n| n > 0)
                    }) =>
            {
                positive = true
            }
            PositionType
                if local_values::<COMPONENTS>(p, row, &b, |v| v.as_str() == Some("static")) => {}
            MinWidth | PositionType | MarginLeft | MarginRight | MarginInlineStart
            | MarginInlineEnd | Translate | TranslatePercent | TranslateZ | Scale => return false,
            _ => {}
        }
    }
    positive
}

#[derive(PartialEq)]
enum FlexRole {
    Row,
    // Holds the least width of the row, which a full-width port takes whole.
    Port(i32),
    Sibling,
}

// The row supplies a lower bound in layout units. Reserve a fixed sibling's
// whole width and one unit per equal share, including the scroll port.
fn flex_units(p: &Plan, id: NodesId, role: FlexRole) -> Option<i32> {
    use StyleId::*;
    let row = role == FlexRole::Row;
    let mut seen = exact_schema::StyleMask::EMPTY;
    let (mut width, mut minimum) = (None, None);
    for b in bindings(p, id) {
        if b.kind == BindingKind::Prop {
            if !placed_by_parent(&b) {
                return None;
            }
            continue;
        }
        let key = StyleId::from_bit(b.id.into())?;
        if !key.affects_layout()
            || matches!(
                key,
                Height
                    | MinHeight
                    | MaxHeight
                    | PaddingTop
                    | PaddingBottom
                    | FlexShrink
                    | BoxSizing
                    | OverflowY
            )
        {
            continue;
        }
        if seen.has(key) {
            return None;
        }
        seen.set(key);
        let v = unthemed_literal(p, &b)?;
        match key {
            PositionType if matches!(v.as_str(), Some("static" | "relative")) => {}
            Appearance if v.as_str() == Some("none") => {}
            Display if row && v.as_str() == Some("flex") => {}
            FlexDirection if row && matches!(v.as_str(), Some("row" | "row-reverse")) => {}
            Width if v.as_str() == Some("100%") => match role {
                FlexRole::Row => {}
                FlexRole::Port(row) => width = Some(row),
                FlexRole::Sibling => return None,
            },
            Width => width = Some(layout_units(&v)?),
            MinWidth => minimum = Some(layout_units(&v)?),
            FlexGrow if row || v.as_number() == Some(1.) => {}
            FlexBasis if row || layout_units(&v) == Some(0) || v.as_str() == Some("0%") => {}
            _ => return None,
        }
    }
    if row {
        // A host viewport always has at least one unit of usable width.
        return Some(width.unwrap_or(1).max(minimum.unwrap_or(0)));
    }
    match (seen.has(FlexGrow), seen.has(FlexBasis), width, minimum) {
        // The port's automatic minimum can only enlarge it. A sibling's
        // automatic minimum could consume the port's share.
        (true, true, None, Some(0)) => Some(1),
        (true, true, None, None) if role != FlexRole::Sibling => Some(1),
        (false, false, Some(n), None | Some(0)) if n > 0 || role == FlexRole::Sibling => Some(n),
        _ => None,
    }
}

/// Whether the port gets a width from a row at the root of the page. The port can be the root of
/// the body that the first call in `path` mounts, and that call the root of the next.
fn positive_flex_width<const COMPONENTS: bool>(
    p: &Plan,
    port: NodesId,
    path: &[ComponentUsesId],
) -> bool {
    let (mut row, mut arm, mut item) = (p.node(port).parent, p.node(port).arm, None);
    for &id in path {
        if row.is_some() || arm != Some(body_of(p, id)) {
            break;
        }
        let call = p.component_use(id);
        (row, arm, item) = (call.parent, call.arm, Some(id));
    }
    let Some(row) = row else {
        return false;
    };
    let root = p.node(row);
    if root.parent.is_some() || root.arm.is_some() || root.node_type != NodeType::View as u8 {
        return false;
    }
    let Some(row_width) = flex_units(p, row, FlexRole::Row) else {
        return false;
    };
    let mut available = row_width;
    // The items of the row, and for each call there the root of its body.
    let mut sites = vec![(None, Some(row), None)];
    while let Some((held, parent, arm)) = sites.pop() {
        let here = |p: Option<NodesId>, a: Option<ArmsId>| p == parent && a == arm;
        // A region or a slot can add items that this does not count.
        if p.regions.iter().any(|r| here(r.parent, r.arm))
            || p.component_slots.iter().any(|s| here(s.parent, s.arm))
        {
            return false;
        }
        for (i, node) in p
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| here(n.parent, n.arm))
        {
            let id = NodesId(i as u32);
            let role = if id == port && held == item {
                FlexRole::Port(row_width)
            } else {
                FlexRole::Sibling
            };
            let ty = NodeType::from_wire(node.node_type);
            if !matches!(ty, Some(NodeType::View | NodeType::List)) {
                return false;
            }
            let Some(required) = flex_units(p, id, role) else {
                return false;
            };
            available -= required;
            if available < 0 {
                return false;
            }
        }
        for (i, call) in p
            .component_uses
            .iter()
            .enumerate()
            .filter(|(_, u)| here(u.parent, u.arm))
        {
            if !COMPONENTS {
                return false;
            }
            let id = ComponentUsesId(i as u32);
            sites.push((held.or(Some(id)), None, Some(p.component_def(call.def).arm)));
        }
    }
    true
}

pub(super) fn box_shape<const COMPONENTS: bool, const SELECT: u32>(
    mounts: &crate::Mounts<'_, SELECT>,
    id: NodesId,
    window: bool,
    count: &mut impl FnMut(String, AdmissionSite),
) {
    let p = mounts.plan;
    let node = p.node(id);
    let lays_out = |parent: NodesId| {
        let display = style(p, parent, StyleId::Display);
        let flex = display.is_some_and(|b| !every_value(p, &b, |v| v.as_str() != Some("flex")));
        let block = !flex
            && !display.is_some_and(|b| every_value(p, &b, |v| v.as_str() == Some("grid")))
            && !matches!(
                NodeType::from_wire(p.node(parent).node_type),
                Some(NodeType::ScrollView | NodeType::List)
            );
        (flex, flex && horizontal_direction(p, parent), block)
    };
    // Each call of a component can put its list into another element.
    let parents = |parent, arm| mounts.ancestors_until(parent, arm, None, |_, _, _| true);
    let places = parents(node.parent, node.arm);
    let root_list = places.is_empty();
    let (mut flex, mut horizontal, mut block) = (false, false, root_list);
    for (f, h, b) in places.into_iter().map(lays_out) {
        (flex, horizontal, block) = (flex | f, horizontal | h, block | b);
    }
    if !window {
        // A zero-area child cannot supply a scrollable overflow rectangle. Its
        // height still contributes to the current engine's eager content size.
        let narrow = |path: &[ComponentUsesId]| {
            // Where the list is the root of a body, the element around the call is its parent.
            let (mut parent, mut arm) = (node.parent, node.arm);
            for &id in path {
                if crate::sites::enclosing_site(p, parent, arm).is_some()
                    || outermost(p, arm) != Some(body_of(p, id))
                {
                    break;
                }
                let call = p.component_use(id);
                (parent, arm) = (call.parent, call.arm);
            }
            let row = parents(parent, arm).into_iter().any(|id| lays_out(id).1);
            let possibly_zero = || {
                style(p, id, StyleId::Width)
                    .is_some_and(|b| !given::<COMPONENTS>(p, &b, path, &|v| fixed(v) != Some(0.)))
            };
            (row || possibly_zero())
                && !positive_width::<COMPONENTS>(p, id, path)
                && !rows_have_width::<COMPONENTS>(p, id, path, &mut Vec::new())
                && !(row && positive_flex_width::<COMPONENTS>(p, id, path))
        };
        let site = (node.parent, node.arm);
        if in_some_mount::<COMPONENTS>(p, site, &mut Vec::new(), &narrow) {
            count("list.eager-cross-size".into(), AdmissionSite::Node(id));
        }
    }
    let zero = |v: &Value| fixed(v) == Some(0.) || matches!(v.as_str(), Some("auto" | "0" | "0%"));
    let corner = |v: &Value| fixed(v).is_some() || v.as_str() == Some("0%");
    for (site, key, b) in written_styles(p, id) {
        use StyleId::*;
        let refusal = match key {
            Top | Right | Bottom | Left | InsetInlineStart | InsetInlineEnd
                if root_list && !every_value(p, &b, zero) =>
            {
                "list.root-inset"
            }
            Direction if root_list && !every_value(p, &b, |v| v.as_str() != Some("rtl")) => {
                "list.root-direction"
            }
            OverflowY
                if !window
                    && !every_value(p, &b, |v| {
                        matches!(v.as_str(), Some("auto" | "scroll" | "hidden"))
                    }) =>
            {
                "list.scroll-overflow"
            }
            AlignContent
                if !every_value(p, &b, |v| {
                    let position = v.as_str().and_then(|v| v.rsplit(' ').next());
                    !matches!(position, Some("center" | "end" | "flex-end"))
                }) =>
            {
                "list.content-alignment"
            }
            MarginTop | MarginBottom if block && !every_value(p, &b, zero) => {
                "list.collapsing-margin"
            }
            FlexBasis if flex && !every_value(p, &b, |v| absolute(v) || zero(v)) => {
                "list.percentage-box"
            }
            PaddingLeft | PaddingRight | PaddingInlineStart | PaddingInlineEnd
                if horizontal && !every_value(p, &b, |v| absolute(v) || !window && zero(v)) =>
            {
                "list.percentage-box"
            }
            BorderRadiusTopLeft
            | BorderRadiusTopRight
            | BorderRadiusBottomRight
            | BorderRadiusBottomLeft
                if !every_value(p, &b, absolute) && (window || !every_value(p, &b, corner)) =>
            {
                "list.percentage-box"
            }
            _ => continue,
        };
        count(refusal.into(), site);
    }
}

// A full cross size copies the strip's resolved height without rounding
// another fraction per card. Every intervening box must supply a basis.
fn full_strip_height(around: &Around<'_>, id: NodesId, styles: Option<&crate::StyleUnit>) -> bool {
    use exact_core::style_ir::StyleValue;
    let (p, port) = (around.plan, around.port);
    let plain = |s: &str| crate::theme::any_token(p, s).is_none();
    let keyword = |key, word: &str| {
        unique_style_binding(p, port, key)
            .is_some_and(|b| every_value(p, &b, |v| v.as_str() == Some(word) && plain(word)))
    };
    if !keyword(StyleId::Display, "flex")
        || (style(p, port, StyleId::FlexDirection).is_some()
            && !keyword(StyleId::FlexDirection, "row"))
        || !plain("100%")
    {
        return false;
    }
    for box_id in core::iter::successors(around.above(id), |&n| around.above(n)) {
        let Some(b) = unique_style_binding(p, box_id, StyleId::Height) else {
            return false;
        };
        let ok = every_value(p, &b, |v| {
            if let Some(s) = v.as_str() {
                if !plain(s) || (s != "100%" && (s.contains('%') || s.contains("var("))) {
                    return false;
                }
                if s == "100%" {
                    return box_id != port;
                }
            }
            layout_units(v).is_some_and(|n| n > 0)
                || matches!(
                    styles.and_then(|s| (s.parse)(p, &b, v)),
                    Some(crate::Declaration::Set(
                        StyleValue::Math(_) | StyleValue::Inset(_) | StyleValue::Length(_)
                    ))
                )
        });
        if !ok {
            return false;
        }
        if box_id == port {
            return true;
        }
    }
    false
}

/// Whether an expression spells a percentage. A computed number does not.
pub fn names_share(p: &Plan, b: &BindingsRow) -> bool {
    spells(p, b, "%")
}

/// Whether a text in an expression contains `part`.
pub fn spells(p: &Plan, b: &BindingsRow, part: &str) -> bool {
    Scan::instructions(&p.code_at(b.expr)).any(|i| {
        i.op == exact_plan::Opcode::Str && p.str(exact_plan::StrId(i.args[0] as u32)).contains(part)
    })
}

/// Both the flow of eager siblings and the measured index add each row's extent.
/// Resolve authored nodes through region arms so conditional descendants count too.
pub(super) fn row_geometry<const COMPONENTS: bool>(
    p: &Plan,
    port: NodesId,
    window: bool,
    images: bool,
    styles: Option<&crate::StyleUnit>,
    fixed_children: &impl Fn(usize, usize) -> bool,
    count: &mut impl FnMut(String, AdmissionSite),
) {
    let across = window && runs_across(p, port);
    let around = Around::new::<COMPONENTS>(p, port);
    // A child belongs to this list if its parent is the list or belongs to it.
    // Reuse only the previous 256 answers. Distant or later parents still walk
    // the enclosing nodes, including parents reached through region arms.
    let mut below = [false; 256];
    for (i, node) in p.nodes.iter().enumerate() {
        let parent = around.site(node.parent, node.arm);
        let root = parent == Some(port);
        let inside = root
            || parent.is_some_and(|n| {
                let j = n.0 as usize;
                if j < i && i - j <= below.len() {
                    below[j % below.len()]
                } else {
                    around.holds(n)
                }
            });
        below[i % below.len()] = inside;
        if !inside {
            continue;
        }
        let id = NodesId(i as u32);
        if !images && node.node_type == NodeType::Image as u8 {
            count("list.row-image".into(), AdmissionSite::Node(id));
        }
        for (site, key, b) in written_styles(p, id) {
            // A shorthand can vary horizontally and leave both vertical arms equal.
            let inset = |text: &str| {
                if text != "0%" {
                    return !text.contains('%');
                }
                !window
                    || matches!(key, StyleId::PaddingTop | StyleId::PaddingBottom)
                        && crate::direct(&p.code_at(b.expr), exact_plan::Opcode::Str).is_some()
                        && crate::theme::any_token(p, "0%").is_none()
            };
            use StyleId::*;
            let reason = match key {
                PaddingTop | PaddingBottom | MarginTop | MarginBottom
                    if !crate::code::word_domain::<false>(p, &b, inset) =>
                {
                    "list.row-percentage-inset"
                }
                // The percentage resolves against the nearest fixed height; an
                // automatic flex row before it gives the engines two answers.
                Height | MinHeight | MaxHeight
                    if window
                        && may_share(p, &b)
                        && ancestors(p, id).take_while(|&n| n != port).find_map(|n| {
                            fixed_height(p, n)
                                .then_some(false)
                                .or_else(|| indefinite_flex_row(p, n).then_some(true))
                        }) == Some(true) =>
                {
                    "list.window-flex-percentage-height"
                }
                Height | MinHeight | MaxHeight
                    if !window
                        && may_share(p, &b)
                        && !every_value(p, &b, |v| {
                            absolute(v)
                                || key == Height
                                    && v.as_str() == Some("100%")
                                    && full_strip_height(&around, id, styles)
                        })
                        && (key != Height
                            || !(root && direct_row_height::<COMPONENTS>(p, port, id))
                                && !exact_eager_height::<COMPONENTS>(&around, id)
                                && !full_column_height::<COMPONENTS>(
                                    &around,
                                    id,
                                    fixed_children,
                                )) =>
                {
                    "list.row-percentage-height"
                }
                MarginTop | MarginBottom
                    if root
                        && window
                        && !every_value(p, &b, |v| fixed(v).is_some_and(|n| n >= 0.)) =>
                {
                    "list.row-margin"
                }
                MarginLeft | MarginRight | MarginInlineStart | MarginInlineEnd
                    if root
                        && across
                        && !every_value(p, &b, |v| fixed(v).is_some_and(|n| n >= 0.)) =>
                {
                    "list.row-margin"
                }
                // The wrapper of an item fits its content, so a share of it is a circle.
                Width | MinWidth | MaxWidth
                    if root
                        && across
                        && !(key == Width
                            && unthemed_literal(p, &b)
                                .is_some_and(|v| v.as_str() == Some("100%")))
                        && names_share(p, &b) =>
                {
                    "list.row-percentage-width"
                }
                FlexBasis
                    if root && window && !every_value(p, &b, |v| v.as_str() == Some("auto")) =>
                {
                    "list.row-flex-basis"
                }
                PositionType
                    if root && window && !every_value(p, &b, |v| v.as_str() == Some("static")) =>
                {
                    "list.row-position"
                }
                _ => continue,
            };
            count(reason.into(), site);
        }
    }
}

#[test]
fn rows_are_found_whatever_the_order_of_the_nodes() {
    use NodeType::{Image, List, View};
    let mut b = exact_plan::builder::PlanBuilder::new(1, 1);
    // Node 1 is listed before both its parent and the list. Node 5 is beside the list.
    for (order, (kind, parent)) in [
        (View, None),
        (Image, Some(3)),
        (List, Some(0)),
        (View, Some(2)),
        (Image, Some(3)),
        (Image, Some(0)),
    ]
    .into_iter()
    .enumerate()
    {
        let parent = parent.map(NodesId);
        b.node(kind as u8, parent, None, order as u32, &[], &[], None);
    }
    let p = b.finish().unwrap();
    let mut found = Vec::new();
    row_geometry::<false>(
        &p,
        NodesId(2),
        false,
        false,
        None,
        &|_, _| false,
        &mut |_, site| {
            found.push(site);
        },
    );
    assert_eq!(found, [1, 4].map(|i| AdmissionSite::Node(NodesId(i))));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Admission reads the rows of a list with its own loop without collecting them.
    #[test]
    fn the_rows_of_each_call_are_read_in_place() {
        let list = "listStyle=\"none\" height=90 virtualized=true estimated-item-height=30";
        let rows = "for item in range(9) key=item:";
        let own = format!(
            "component App:\n  view:\n    list {list}:\n      {rows}\n        text \"a\" height=30\n"
        );
        let call = format!("      Feed():\n        {rows}\n          text \"a\" height=30\n");
        let supplied = format!(
            "component App:\n  view:\n    column:\n{call}{call}component Feed:\n  slot\n  view:\n    column:\n      list {list}:\n        children\n"
        );
        for (source, calls) in [(own, 1), (supplied, 2)] {
            let p = contract::compile(&source).unwrap();
            let list = (0..p.nodes.len() as u32).map(NodesId);
            let list = list.filter(|&id| crate::lists::enabled(&p, id)).next();
            let mut seen = 0;
            let allocated = crate::state::work_tests::allocations(|| {
                each_row::<true>(&p, list.unwrap(), |_| seen += 1).unwrap();
            });
            assert_eq!((seen, allocated), (calls, 0));
        }
    }
}

#[test]
fn fixed_views_are_empty_and_unique_on_each_side() {
    let mut p = contract::compile(
        r#"component App:
  view:
    list listStyle="none" virtualized=true height=100 estimated-item-height=20:
      view height=17 testId="head" background-color="red"
      for i in range(100) key=i:
        view height=20
      view height=23
"#,
    )
    .unwrap();
    let port = NodesId(0);
    let check = |p: &Plan| each_row::<false>(p, port, |_| ());
    assert_eq!(check(&p), Ok(()));
    let head = p
        .nodes
        .iter()
        .position(|n| n.parent == Some(port) && n.order == 0)
        .unwrap();
    let foot = p
        .nodes
        .iter()
        .position(|n| n.parent == Some(port) && n.order == 2)
        .unwrap();
    p.nodes.to_mut()[foot].parent = Some(NodesId(head as u32));
    assert_eq!(check(&p), Err("list.window-content"));
    p.nodes.to_mut()[foot].parent = Some(port);
    p.regions[0].order = 3;
    assert_eq!(check(&p), Err("list.window-content"));
}

#[test]
fn fixed_views_refuse_explicit_direction_and_kept_rows() {
    for attr in ["", "keep-mounted=[some(1)]", "direction=\"ltr\""] {
        let mut p = contract::compile(&format!(
            r#"component App:
  view:
    column:
      list listStyle="none" virtualized=true height=100 estimated-item-height=20 {attr}:
        for i in range(100) key=i:
          view height=20
      view height=17
"#
        ))
        .unwrap();
        let port = NodesId(1);
        let foot = p.nodes.to_mut().last_mut().unwrap();
        foot.parent = Some(port);
        foot.order = 1;
        assert_eq!(
            each_row::<false>(&p, port, |_| ()),
            if attr.is_empty() {
                Ok(())
            } else {
                Err("list.window-content")
            },
            "{attr}"
        );
    }
}

#[test]
fn fixed_views_reject_bound_attributes() {
    for (list, mark) in [
        ("direction=value", ""),
        ("keep-mounted=[some(n)]", ""),
        ("", "testId=value"),
        ("", "background-color=value"),
    ] {
        let source = format!(
            r#"component App:
  state value = "ltr"
  state n = 1
  view:
    list listStyle="none" virtualized=true height=100 estimated-item-height=20 {list}:
      view height=17 {mark}
      for i in range(100) key=i:
        view height=20
"#
        );
        assert!(contract::compile(&source).is_err(), "{list} {mark}");
    }
}
