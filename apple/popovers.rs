//! UIKit popover admission for source checks, per-app builds and prebuilt hosts.
//! Only the per-app compiler can exclude sites using fixed data answers.

#[macro_use]
#[path = "src/guards.rs"]
mod guards;

use crate::classify::{node_props, node_styles, uses_any_prop};
use exact_core_plan::native_tables::{
    is_alertdialog_role, is_popover_command, is_popover_hide_action, is_popover_show_action,
    is_show_modal_command, panel_commands, uikit_admits_popover_close, uikit_refuses_popover_root,
};
use exact_core_plan::{closed_string_words, BindingKey, Mounts};
use exact_plan::{
    ArmsId, BindingsId, BindingsRow, ComponentDefsId, NodesId, NodesRow, Opcode, Plan, RegionKind,
    Stdlib, StrId,
};
use exact_schema::{NodeType, PropId};
use std::collections::{BTreeMap, BTreeSet};

pub const MESSAGE: &str = "UIKit needs an unambiguous popover target and a supported opener";
pub const GUIDANCE: &str = "Open a panel with a button or showPopover. For selectionStart and selectionEnd, name a plain text input or textarea as source. Omit both offsets for a password or other control. Give the panel and any named source unique constant ids outside loops and conditions. For a header menu, place the menu beside the header in the same navigation entry. Use show on the opener and hide on each action targeting that menu. Open a menu from a button, or give a row or a routed link both contextmenu and contextPopover. Give it an id that nothing else on the page has, and mount it once, wherever they are mounted. A menu row can start with one symbol or a picture under assets/. Use a fixed path or choose between fixed paths. A menu holds buttons, separators and role=\"group\" sections of them. Give a button a press action and hide the menu, or open a dialog with commandfor and command=\"show-modal\". At the top level of a menu opened by tapping a page button, use press without popovertarget or popovertargetaction to keep it open. Use menuitem for an ordinary action or menuitemcheckbox or menuitemradio with aria-checked for a choice. Elsewhere use an explicit hide or an ordinary popover with checkbox controls. In a loop, put the button and its menu in one box per row and build the menu id from fixed text and the row, such as `menu-${id}`. In nested loops, add the item or index of every loop to the id, such as `menu-${group}-${id}`.";

pub fn last_prop(plan: &Plan, node: &NodesRow, prop: PropId) -> Option<BindingsRow> {
    node_props(plan, node)
        .filter(|b| b.id == prop as u16)
        .last()
}

pub fn all_closed_words(
    plan: &Plan,
    binding: &BindingsRow,
    mut pred: impl FnMut(&str) -> bool,
) -> bool {
    let mut saw = false;
    let mut ok = true;
    let closed = closed_string_words(plan, binding, |word| {
        saw = true;
        ok &= pred(word);
    });
    closed && saw && ok
}

pub fn single_constant_word(plan: &Plan, binding: &BindingsRow) -> Option<String> {
    let mut first = None;
    let same = all_closed_words(plan, binding, |word| {
        !word.is_empty() && first.get_or_insert_with(|| word.to_owned()).as_str() == word
    });
    first.filter(|_| same)
}

pub fn node_scope(plan: &Plan, node: NodesId) -> Option<TargetScope> {
    let mut arms = Vec::new();
    let mut top = node;
    let (mut parent, mut arm) = (Some(node), None);
    // Each step discards one node or arm. A valid chain cannot be longer than the plan.
    for _ in 0..=plan.nodes.len() + plan.arms.len() {
        if let Some(n) = parent.take() {
            top = n;
            let row = plan.node(n);
            (parent, arm) = (row.parent, row.arm);
            continue;
        }
        let_or_return!(Some(a) = arm.take() => Some((top, arms)));
        arms.push(a);
        let region = plan.region(plan.arm(a).region);
        (parent, arm) = (region.parent, region.arm);
    }
    None
}

type TargetScope = (NodesId, Vec<ArmsId>);

#[derive(Clone, Debug, PartialEq, Eq)]
enum IdPiece {
    Lit(String),
    Any,
}

const MAX_ID_PATTERN_BYTES: usize = 4096;
const MAX_ID_PATTERN_PIECES: usize = 64;

fn concat_id_pieces(mut left: Vec<IdPiece>, right: Vec<IdPiece>) -> Vec<IdPiece> {
    for piece in right {
        match (left.last_mut(), piece) {
            (_, IdPiece::Lit(s)) if s.is_empty() => {}
            (Some(IdPiece::Lit(a)), IdPiece::Lit(b)) => a.push_str(&b),
            (Some(IdPiece::Any), IdPiece::Any) => {}
            (_, piece) => left.push(piece),
        }
    }
    left
}

/// Extract the alternating literal/wildcard pattern of a straight-line template `id`
/// binding, returning `None` (unconstrained wildcard) for branches, unsupported flow,
/// or expressions exceeding the allocation budget
fn id_pattern_with_budget(
    plan: &Plan,
    binding: &BindingsRow,
    mut rem_bytes: usize,
    mut rem_pieces: usize,
) -> Option<Vec<IdPiece>> {
    use exact_plan::bytecode::instructions_of;
    use Opcode as Op;
    let (mut stack, mut locals): (Vec<Vec<IdPiece>>, Vec<Vec<IdPiece>>) = (Vec::new(), Vec::new());
    let (body, _) = plan.read_code_at(binding.expr);
    let mut code = instructions_of(body);
    let charge = |rem_bytes: &mut usize, rem_pieces: &mut usize, bytes: usize, pieces: usize| {
        *rem_bytes = rem_bytes.checked_sub(bytes)?;
        *rem_pieces = rem_pieces.checked_sub(pieces)?;
        Some(())
    };
    while let Some(ins) = code.next() {
        let ins = ins.ok()?;
        match ins.op {
            Op::Str => {
                let text = plan.str(StrId(u32::try_from(ins.args[0]).ok()?));
                if text.is_empty() {
                    stack.push(Vec::new());
                } else {
                    charge(&mut rem_bytes, &mut rem_pieces, text.len(), 1)?;
                    stack.push(vec![IdPiece::Lit(text.to_owned())]);
                }
            }
            Op::Concat => {
                let (right, left) = (stack.pop()?, stack.pop()?);
                let merge_bytes = match (left.last(), right.first()) {
                    (Some(IdPiece::Lit(a)), Some(IdPiece::Lit(b))) => {
                        a.len().saturating_add(b.len())
                    }
                    _ => 0,
                };
                charge(&mut rem_bytes, &mut rem_pieces, merge_bytes, right.len())?;
                stack.push(concat_id_pieces(left, right));
            }
            Op::BindLocal => locals.push(stack.pop()?),
            Op::LoadLocal => {
                let local = locals.get(usize::try_from(ins.args[0]).ok()?)?;
                let bytes = local
                    .iter()
                    .map(|p| if let IdPiece::Lit(s) = p { s.len() } else { 0 })
                    .sum();
                charge(&mut rem_bytes, &mut rem_pieces, bytes, local.len())?;
                stack.push(local.clone());
            }
            Op::DropLocal => _ = locals.pop()?,
            Op::Pop => _ = stack.pop()?,
            Op::Return if stack.len() == 1 && code.next().is_none() => return stack.pop(),
            op => {
                let arity = match op {
                    Op::Number
                    | Op::Bool
                    | Op::Unit
                    | Op::None
                    | Op::LoadSlot
                    | Op::LoadDerive
                    | Op::LoadResource
                    | Op::LoadParam
                    | Op::LoadItem
                    | Op::LoadIndex
                    | Op::LoadBound => 0,
                    Op::Field | Op::Neg | Op::Not | Op::Some => 1,
                    Op::Add
                    | Op::Sub
                    | Op::Mul
                    | Op::Div
                    | Op::Rem
                    | Op::Eq
                    | Op::Ne
                    | Op::Lt
                    | Op::Le
                    | Op::Gt
                    | Op::Ge => 2,
                    Op::Call => u8::try_from(ins.args[0])
                        .ok()
                        .and_then(Stdlib::from_wire)?
                        .arity(),
                    _ => return None,
                };
                stack.truncate(stack.len().checked_sub(arity)?);
                charge(&mut rem_bytes, &mut rem_pieces, 0, 1)?;
                stack.push(vec![IdPiece::Any]);
            }
        }
    }
    None
}

fn open_id_pattern(plan: &Plan, binding: &BindingsRow) -> Vec<IdPiece> {
    id_pattern_with_budget(plan, binding, MAX_ID_PATTERN_BYTES, MAX_ID_PATTERN_PIECES)
        .unwrap_or_else(|| vec![IdPiece::Any])
}

/// Sound match check for strictly alternating non-empty `Lit` and `Any` segments
fn pattern_may_match(pieces: &[IdPiece], mut word: &str) -> bool {
    let mut slice = pieces;
    if let Some((IdPiece::Lit(first), rest)) = slice.split_first() {
        let_or_return!(Some(tail) = word.strip_prefix(first.as_str()) => false);
        (word, slice) = (tail, rest);
    }
    if let Some((IdPiece::Lit(last), rest)) = slice.split_last() {
        let_or_return!(Some(head) = word.strip_suffix(last.as_str()) => false);
        (word, slice) = (head, rest);
    }
    return_if!(slice.is_empty() => word.is_empty());
    slice.iter().all(|piece| match piece {
        IdPiece::Any => true,
        IdPiece::Lit(lit) => word.find(lit.as_str()).is_some_and(|pos| {
            word = &word[pos + lit.len()..];
            true
        }),
    })
}

/// Can the target and id have a common value, including in repeated content?
pub fn may_target(plan: &Plan, target: &BindingsRow, id: &BindingsRow) -> bool {
    let a = open_id_pattern(plan, target);
    let b = open_id_pattern(plan, id);
    !patterns_apart(&a, &b)
        && !all_closed_words(plan, id, |s| !pattern_may_match(&a, s))
        && !all_closed_words(plan, target, |s| !pattern_may_match(&b, s))
}

/// Whether the fixed text at either end keeps two patterns from naming the same id.
fn patterns_apart(a: &[IdPiece], b: &[IdPiece]) -> bool {
    use IdPiece::Lit;
    matches!((a.first(), b.first()), (Some(Lit(a)), Some(Lit(b)))
        if !a.starts_with(b.as_str()) && !b.starts_with(a.as_str()))
        || matches!((a.last(), b.last()), (Some(Lit(a)), Some(Lit(b)))
            if !a.ends_with(b.as_str()) && !b.ends_with(a.as_str()))
}

/// The loops around `start`, each with the number of frames from which code reads its row.
/// Slot content reads the loops around its call. It cannot read those around the outlet.
fn rows_around(plan: &Plan, start: Option<ArmsId>) -> Vec<(ArmsId, Option<u64>)> {
    let (mut rows, mut seen, mut next) = (Vec::new(), BTreeSet::new(), vec![(start, Some(0))]);
    while let Some((arm, depth)) = next.pop() {
        let Some(arm) = arm.filter(|&arm| seen.insert(arm)) else {
            continue;
        };
        let region = plan.region(plan.arm(arm).region);
        if region.kind == RegionKind::Each {
            rows.push((arm, depth));
        }
        let mut fills = plan.component_use_frames.iter();
        if let Some(fill) = fills.find(|f| f.slot_arm == Some(arm)) {
            let call = &plan.component_uses[fill.use_id.0 as usize];
            next.push((call.arm, depth));
            let outlets = plan.component_slots.iter().filter(|s| s.def == call.def);
            next.extend(outlets.map(|s| (s.arm, None)));
        } else {
            next.push((region.arm, depth.map(|d| d + 1)));
        }
    }
    rows
}

/// Whether code in the scope of `reader` depends on the item or index of the repeat arm `row`.
fn reads_row(plan: &Plan, code: exact_plan::Code, reader: Option<ArmsId>, row: ArmsId) -> bool {
    let (mut seen, mut bodies) = (BTreeSet::new(), vec![(code, reader)]);
    while let Some((code, reader)) = bodies.pop() {
        let rows = rows_around(plan, reader);
        let depth = rows.iter().find(|r| r.0 == row).and_then(|r| r.1);
        for ins in exact_plan::bytecode::instructions_of(plan.code_at(code)).flatten() {
            match ins.op {
                Opcode::LoadItem | Opcode::LoadIndex if Some(ins.args[0]) == depth => return true,
                Opcode::LoadDerive if seen.insert(ins.args[0]) => {
                    let derive = plan.unsettled_body(ins.args[0] as u32);
                    bodies.extend(derive.map(|d| (d.body, d.owner)));
                }
                _ => {}
            }
        }
    }
    false
}

type ScopedCode<'p> = (exact_plan::CodeSlice<'p>, Option<ArmsId>);

/// Compare two expressions of nested scopes. The outer one counts its frames from fewer repeats.
fn same_value(plan: &Plan, (a, a_arm): ScopedCode, (b, b_arm): ScopedCode) -> Option<bool> {
    use exact_plan::bytecode::instructions_of;
    let (inner, outer, distance) = match plan.frame_cut(a_arm, b_arm) {
        Some(distance) => (a, b, distance),
        None => (b, a, plan.frame_cut(b_arm, a_arm)?),
    };
    return_if!(inner.len() != outer.len() => Some(false));
    for (inner, outer) in instructions_of(inner).zip(instructions_of(outer)) {
        let mut inner = inner.ok()?;
        if matches!(
            inner.op,
            Opcode::LoadItem | Opcode::LoadIndex | Opcode::LoadBound
        ) {
            inner.args[0] = inner.args[0].checked_sub(distance.into())?;
        }
        return_if!(inner != outer.ok()? => Some(false));
    }
    Some(true)
}

fn exactly_one<T>(mut iter: impl Iterator<Item = T>) -> Option<T> {
    iter.next().filter(|_| iter.next().is_none())
}

enum ArmOwner<'a> {
    Slot(&'a exact_plan::ComponentUseFramesRow),
    Def(ComponentDefsId),
}

fn unique_arm_owner(plan: &Plan, arm: ArmsId) -> Option<ArmOwner<'_>> {
    let mut frames = plan
        .component_use_frames
        .iter()
        .filter(|f| f.slot_arm == Some(arm));
    let mut defs = plan
        .component_defs
        .iter()
        .enumerate()
        .filter(|(_, d)| d.arm == arm);
    match (frames.next(), frames.next(), defs.next(), defs.next()) {
        (Some(f), None, None, _) => Some(ArmOwner::Slot(f)),
        (None, _, Some((i, _)), None) => Some(ArmOwner::Def(ComponentDefsId(i as u32))),
        _ => None,
    }
}

fn single_outlet(plan: &Plan, comp_regions: &[bool], def: ComponentDefsId) -> bool {
    let def_arm = plan.component_def(def).arm;
    return_if!(!matches!(unique_arm_owner(plan, def_arm), Some(ArmOwner::Def(d)) if d == def) =>
        false);
    let_or_return!(Some(s) = exactly_one(plan.component_slots.iter().filter(|s| s.def == def)) =>
        false);
    let (mut parent, mut arm) = (s.parent, s.arm);
    for _ in 0..=plan.nodes.len() + plan.arms.len() {
        if let Some(n) = parent.take() {
            let row = plan.node(n);
            (parent, arm) = (row.parent, row.arm);
        } else if let Some(a) = arm.take() {
            return_if!(a == def_arm => true);
            let r_id = plan.arm(a).region;
            let r = plan.region(r_id);
            return_if!(r.kind == RegionKind::Each || comp_regions[r_id.0 as usize] => false);
            (parent, arm) = (r.parent, r.arm);
        } else {
            return false;
        }
    }
    false
}

/// Resolve the outer mount scope of a node, returning `None` if it crosses an `Each` loop,
/// a multi-use or shared component body, a multi-outlet slot, or a forwarded component slot.
/// The scope ends at `entry`, which may itself mount many times.
fn single_mount_scope(
    plan: &Plan,
    comp_regions: &[bool],
    node: NodesId,
    entry: Option<NodesId>,
) -> Option<TargetScope> {
    let (mut visited, mut out_arms, mut top) = (BTreeSet::new(), Vec::new(), node);
    let (mut parent, mut arm) = (Some(node), None);
    for _ in 0..=plan.nodes.len() + plan.arms.len() + plan.component_uses.len() + 1 {
        if let Some(n) = parent.take() {
            top = n;
            return_if!(entry == Some(n) => Some((top, out_arms)));
            let row = plan.node(n);
            (parent, arm) = (row.parent, row.arm);
            continue;
        }
        let_or_return!(Some(a) = arm.take() => Some((top, out_arms)));
        let r_id = plan.arm(a).region;
        let r = plan.region(r_id);
        return_if!(!visited.insert(a) || r.kind == RegionKind::Each => None);
        if !comp_regions[r_id.0 as usize] {
            out_arms.push(a);
            (parent, arm) = (r.parent, r.arm);
            continue;
        }
        let u = match unique_arm_owner(plan, a)? {
            ArmOwner::Slot(f) => {
                let u = plan.component_use(f.use_id);
                single_outlet(plan, comp_regions, u.def).then_some(u)?
            }
            ArmOwner::Def(def) => exactly_one(plan.component_uses.iter().filter(|u| u.def == def))?,
        };
        (parent, arm) = (u.parent, u.arm);
    }
    None
}

fn scopes_mutually_exclusive(plan: &Plan, a: &TargetScope, b: &TargetScope) -> bool {
    a.0 == b.0
        && a.1.iter().any(|&arm_a| {
            let region = plan.arm(arm_a).region;
            matches!(
                plan.region(region).kind,
                RegionKind::When | RegionKind::Match
            ) && b
                .1
                .iter()
                .any(|&arm_b| arm_b != arm_a && plan.arm(arm_b).region == region)
        })
}

fn collect_alertdialog_popover_targets(plan: &Plan) -> Vec<(String, TargetScope)> {
    let comp_regions = plan.component_regions();
    let (mut candidates, mut shadowed, mut open_ids) = (Vec::new(), BTreeSet::new(), Vec::new());
    for (idx, node) in plan.nodes.iter().enumerate() {
        let node_id = NodesId(idx as u32);
        let prop = |key| last_prop(plan, &node, key);
        let Some(id) = prop(PropId::Id) else { continue };
        let alert_popover = prop(PropId::Popover)
            .is_some_and(|b| all_closed_words(plan, &b, |_| true))
            && prop(PropId::AccessibilityRole)
                .is_some_and(|b| all_closed_words(plan, &b, is_alertdialog_role));
        if alert_popover {
            if let Some((name, raw)) =
                single_constant_word(plan, &id).zip(node_scope(plan, node_id))
            {
                match single_mount_scope(plan, &comp_regions, node_id, None) {
                    Some(mount) => candidates.push((node_id, name, raw, mount)),
                    None => _ = shadowed.insert(name),
                }
                continue;
            }
        }
        if !closed_string_words(plan, &id, |name| _ = shadowed.insert(name.to_owned())) {
            open_ids.push(open_id_pattern(plan, &id));
        }
    }
    candidates
        .iter()
        .filter(|(id, name, _, mount)| {
            !shadowed.contains(name)
                && !open_ids.iter().any(|p| pattern_may_match(p, name))
                && !candidates
                    .iter()
                    .any(|(other, other_name, _, other_mount)| {
                        other != id
                            && other_name == name
                            && !scopes_mutually_exclusive(plan, mount, other_mount)
                    })
        })
        .map(|(_, name, raw, _)| (name.clone(), raw.clone()))
        .collect()
}

// A declaration can mount more than once. The earliest possible attachment
// decides whether it can precede the header. At equal orders the renderer
// visits regions, calls and outlets before direct nodes.
fn menu_children(mounts: &Mounts<'_>) -> (Vec<Vec<NodesId>>, BTreeSet<NodesId>) {
    let plan = mounts.plan();
    let mut children = vec![Vec::<(u32, bool, NodesId)>::new(); plan.nodes.len()];
    let mut shared = BTreeSet::new();
    let mut previous = None;
    mounts.visit_child_sites(|child, parent, order| {
        if previous.is_some_and(|(id, site)| id == child && site != parent) {
            shared.insert(child);
        }
        previous = Some((child, parent));
        let siblings = &mut children[parent.0 as usize];
        if let Some(last) = siblings.last_mut().filter(|last| last.2 == child) {
            last.0 = last.0.min(order);
        } else {
            siblings.push((order, plan.node(child).parent.is_some(), child));
        }
    });
    let children = children
        .into_iter()
        .map(|mut siblings| {
            siblings.sort_unstable();
            siblings.into_iter().map(|(_, _, child)| child).collect()
        })
        .collect();
    (children, shared)
}

fn standalone(plan: &Plan, node: &NodesRow) -> bool {
    use PropId::*;
    let actions = [Commandfor, Command, ContextPopover, Popover, Href];
    node_props(plan, node).all(|b| actions.iter().all(|&key| key as u16 != b.id))
}

fn is_button(plan: &Plan, node: &NodesRow) -> bool {
    node.node_type == NodeType::Control as u8
        && last_prop(plan, node, PropId::Type)
            .is_some_and(|b| all_closed_words(plan, &b, |s| s == "button"))
}

/// Buttons and links open menus of actions and submenus, and several can share a menu.
/// A repeated route can have several live instances, each with the same local menu id.
fn menu_nodes(
    mounts: &Mounts<'_>,
    inactive_site: fn(&Plan, NodesId) -> bool,
    page_anchors: &mut BTreeSet<NodesId>,
) -> BTreeSet<NodesId> {
    use exact_plan::{EventKind, Opcode};
    use exact_schema::StyleId;
    use PropId::*;
    let plan = mounts.plan();
    let mut accepted = BTreeSet::new();
    return_if!(!uses_any_prop(plan, &[Popover]) => accepted);
    let prop = |n, key| last_prop(plan, &plan.node(n), key);
    let word = |n, key| prop(n, key).and_then(|b| single_constant_word(plan, &b));
    let has = |n, key| prop(n, key).is_some();
    let button = |id| is_button(plan, &plan.node(id)) && standalone(plan, &plan.node(id));
    let ids = || (0..plan.nodes.len()).map(|i| NodesId(i as u32));
    let (by_parent, shared) = menu_children(mounts);
    let child_ids = |id: NodesId| by_parent[id.0 as usize].as_slice();
    let children = |id| child_ids(id).iter().copied();
    let visible = |id, check_appearance: bool| {
        let n = plan.node(id);
        node_styles(plan, &n).all(|b| {
            let hides = b.id == StyleId::Display as u16
                || (check_appearance && b.id == StyleId::Appearance as u16);
            !hides || all_closed_words(plan, &b, |s| s != "none")
        })
    };
    let handles = |n: &NodesRow, event| n.handlers.iter().any(|h| plan.handler(h).event == event);
    let text_label = |id, label| {
        let child = plan.node(label);
        child.node_type == NodeType::Text as u8 && child.parent == Some(id)
    };
    // Each link uses the menu in its nearest navigation entry. A loop can
    // have no links, or several links sharing one data-dependent menu.
    let entry_of = |id| {
        let mut around = mounts.ancestors(&plan.node(id)).into_iter();
        around.find(|&id| has(id, NavigationKey))
    };
    let route_of = |id| plan.router.as_ref().and_then(|_| entry_of(id));
    let contextual = |id: NodesId| {
        let n = plan.node(id);
        let link = n.node_type == NodeType::Pressable as u8
            && has(id, Href)
            && word(id, AccessibilityRole).as_deref() == Some("link");
        let row = n.node_type == NodeType::View as u8
            && !has(id, Href)
            && !has(id, Commandfor)
            && !has(id, Command);
        (link || row || crate::classify::list_menu(plan, &n))
            && !has(id, Popovertarget)
            && !has(id, Popover)
            && handles(&n, EventKind::Contextmenu)
    };
    // A button's tap runs its action, and a hold opens its menu. A tab can also run a `contextmenu`
    // action first.
    let tab = |id| word(id, AccessibilityRole).as_deref() == Some("tab");
    let holds = |id: NodesId| {
        let n = plan.node(id);
        let face = n.node_type == NodeType::Pressable as u8
            && matches!(
                word(id, AccessibilityRole).as_deref(),
                Some("button" | "tab")
            );
        (is_button(plan, &n) || face)
            && has(id, ContextPopover)
            && [Commandfor, Command, Popover, Popovertarget, Href]
                .iter()
                .all(|&key| !has(id, key))
            && handles(&n, EventKind::Press)
            && (tab(id) || !handles(&n, EventKind::Contextmenu))
    };
    let contexts: Vec<_> = ids()
        .filter(|&id| {
            !holds(id)
                && prop(id, ContextPopover)
                    .is_some_and(|b| !all_closed_words(plan, &b, str::is_empty))
                && !inactive_site(plan, id)
        })
        .map(|id| (id, route_of(id)))
        .collect();
    let menu = |id| {
        plan.node(id).node_type == NodeType::View as u8
            && has(id, Id)
            && word(id, Popover).as_deref() == Some("auto")
            && word(id, AccessibilityRole).as_deref() == Some("menu")
    };
    let expr = |id, key| prop(id, key).map(|p| plan.read_code_at(p.expr).0);
    // A forwarded prop counts frames from its owner. Publication checks the evaluated target again.
    let scoped = |id, key, arm| {
        let (code, owner) = plan.read_code_at(prop(id, key)?.expr);
        Some((code, owner.unwrap_or(arm)))
    };
    let points_to = |id, key, root| -> Option<bool> {
        let (_, invoker) = node_scope(plan, id)?;
        let (_, owner) = node_scope(plan, root)?;
        return_if!(!invoker.ends_with(&owner) => Some(false));
        let from = scoped(id, key, plan.node(id).arm)?;
        same_value(plan, from, scoped(root, Id, plan.node(root).arm)?)
    };
    // A menu and its header buttons may have separate "if" sites reading
    // the same guard. They must mount on the same branch of the same visit.
    let same_guard = |id: NodesId, root: NodesId| {
        let a = plan.node(id).arm;
        let b = plan.node(root).arm;
        return_if!(a == b => true);
        let_or_return!((Some(a), Some(b)) = (a, b) => false);
        let left = plan.region(plan.arm(a).region);
        let right = plan.region(plan.arm(b).region);
        left.kind == exact_plan::RegionKind::When
            && right.kind == left.kind
            && left.arm == right.arm
            && a.0 - left.arms.start == b.0 - right.arms.start
            && plan.code_at(left.subject) == plan.code_at(right.subject)
    };
    let key = |id| {
        if holds(id) {
            ContextPopover
        } else {
            Popovertarget
        }
    };
    let names = |id, root| {
        let (from_arm, arm) = (plan.node(id).arm, plan.node(root).arm);
        // Equal guards have the same frames, so an owner in one stands for the other.
        let from = scoped(id, key(id), arm)
            .map(|(code, owner)| (code, if owner == from_arm { arm } else { owner }));
        same_guard(id, root)
            && from
                .zip(scoped(root, Id, arm))
                .is_some_and(|(from, to)| same_value(plan, from, to) == Some(true))
    };
    let separator = |id| {
        let node = plan.node(id);
        node.node_type == NodeType::View as u8
            && node.handlers.len == 0
            && standalone(plan, &node)
            && !has(id, Popovertarget)
            && child_ids(id).is_empty()
            && (word(id, AccessibilityRole).as_deref() == Some("separator")
                || (!has(id, AccessibilityRole) && word(id, SemanticTag).as_deref() == Some("hr")))
    };
    let section = |id| {
        let node = plan.node(id);
        node.node_type == NodeType::View as u8
            && node.handlers.len == 0
            && standalone(plan, &node)
            && !has(id, Popovertarget)
            && word(id, AccessibilityRole).as_deref() == Some("group")
    };
    // The text that names a section is its title and no row.
    let section_title = |id| {
        plan.node(id).parent.is_some_and(|parent| {
            section(parent)
                && text_label(parent, id)
                && word(id, Id).is_some_and(|s| word(parent, AccessibilityLabelledBy) == Some(s))
        })
    };
    let contents = |menu| {
        children(menu).flat_map(|id| {
            let inside = if section(id) { child_ids(id) } else { &[] };
            core::iter::once(id).chain(inside.iter().copied())
        })
    };
    let rows = |root| contents(root).filter(|&id| !menu(id));
    let heads = |id| section(id) || section_title(id);
    // UIKit closes the menu itself before the dialog opens.
    let opens_dialog = |id| {
        let_or_return!(Some(command) = word(id, Command) => false);
        is_show_modal_command(&command)
            && has(id, Commandfor)
            && [
                ContextPopover,
                Popover,
                Popovertarget,
                Popovertargetaction,
                Href,
            ]
            .iter()
            .all(|&key| !has(id, key))
    };
    // Check the definition. A conditional list can have no mounted actions later.
    let has_items = |menu| rows(menu).any(|id| !separator(id) && !heads(id));
    let labels_of = |id| match child_ids(id) {
        [image, rest @ ..] if plan.node(*image).node_type == NodeType::Image as u8 => {
            let supported = |s: &str| {
                exact_core_plan::button_symbol(s).is_some()
                    || s.starts_with("assets/") && exact_plan::is_portable_asset_path(s)
            };
            let source = prop(*image, ImageSource).filter(|b| all_closed_words(plan, b, supported));
            (plan.node(*image).parent == Some(id) && source.is_some()).then_some(rest)
        }
        labels => Some(labels),
    };
    let persistent = |id| {
        let role = word(id, AccessibilityRole);
        matches!(
            (role.as_deref(), has(id, AccessibilityChecked)),
            (Some("menuitem"), false) | (Some("menuitemcheckbox" | "menuitemradio"), true)
        ) && !has(id, Popovertarget)
            && !has(id, Popovertargetaction)
            && standalone(plan, &plan.node(id))
            && handles(&plan.node(id), EventKind::Press)
    };
    let choice = |id: NodesId, root| {
        return_if!(separator(id) => true);
        let_or_return!(Some(labels) = labels_of(id) => false);
        return_if!(!(1..=2).contains(&labels.len()) => false);
        let n = plan.node(id);
        let hides = || {
            standalone(plan, &n)
                && (points_to(id, Popovertarget, root) == Some(true)
                    || word(root, Id).is_some_and(|s| word(id, Popovertarget) == Some(s)))
                && word(id, Popovertargetaction).is_some_and(|s| is_popover_hide_action(&s))
                && handles(&n, EventKind::Press)
        };
        (is_button(plan, &n) || n.node_type == NodeType::Pressable as u8)
            && (hides() || persistent(id) || opens_dialog(id))
            && match word(id, AccessibilityRole).as_deref() {
                Some("menuitemradio") => has(id, AccessibilityChecked),
                Some("button" | "menuitem" | "menuitemcheckbox") => true,
                _ => false,
            }
            && labels.iter().all(|&label| text_label(id, label))
    };
    // A button with its own face, such as a background or glass, lowers to a pressable.
    let bare_button = |id| {
        let n = plan.node(id);
        n.node_type == NodeType::Pressable as u8
            && standalone(plan, &n)
            && word(id, AccessibilityRole).as_deref() == Some("button")
    };
    // The engine moves the buttons of a page's own header and bottom toolbar into native bars,
    // which have native items only.
    let in_bar = |id| {
        let none = |b: BindingsRow| all_closed_words(plan, &b, |s| s == "none");
        let drawn = |p| {
            node_styles(plan, &plan.node(p)).any(|b| b.id == StyleId::Appearance as u16 && none(b))
        };
        entry_of(id).is_some_and(|route| {
            let bar = !prop(route, NavigationBar).is_some_and(none);
            mounts.ancestors(&plan.node(id)).iter().any(|&p| {
                child_ids(route).contains(&p)
                    && !drawn(p)
                    && (has(p, ToolbarPlacement)
                        // A tablist asks for a sidebar with this word, and not for a toolbar.
                        && word(p, AccessibilityRole).as_deref() != Some("tablist")
                        || bar
                            && prop(p, SemanticTag)
                                .is_some_and(|b| !all_closed_words(plan, &b, |s| s != "header")))
            })
        })
    };
    let opens = |id| {
        let native = is_button(plan, &plan.node(id));
        prop(id, Popovertargetaction)
            .is_none_or(|a| all_closed_words(plan, &a, is_popover_show_action))
            && (native || !in_bar(id))
            && (holds(id) || plan.node(id).handlers.len == 0 && (button(id) || bare_button(id)))
    };
    let opener = |id, root| names(id, root) && opens(id);
    let may_have_id = |id, name: &[IdPiece]| {
        prop(id, Id).is_some_and(|b| {
            !all_closed_words(plan, &b, |s| !pattern_may_match(name, s))
                && !patterns_apart(name, &open_id_pattern(plan, &b))
        })
    };
    let parent_of = |id| {
        let node = plan.node(id);
        node.parent
            .or_else(|| mounts.ancestors(&node).first().copied())
    };
    // Each mount of the menu has an id that nothing else under its parent has.
    let own_id = |root| -> Option<bool> {
        let node = plan.node(root);
        let parent = parent_of(root)?;
        let id = prop(root, Id)?;
        let name = open_id_pattern(plan, &id);
        // An empty id names nothing, so a computed one needs fixed text.
        return_if!(!name.iter().any(|piece| matches!(piece, IdPiece::Lit(_))) => None);
        // A repeat may mount several actions, but only one menu per visit or row.
        let visit = route_of(root).and_then(|id| plan.node(id).arm);
        let arms = node_scope(plan, root)?.1;
        let region = |&a: &ArmsId| plan.region(plan.arm(a).region);
        let row = arms
            .iter()
            .take_while(|&&a| Some(a) != visit)
            .position(|a| region(a).kind == RegionKind::Each);
        let outside = rows_around(plan, visit);
        // The engine pairs a button and a menu under one parent, so each mount needs its own.
        let boxed = node.parent.is_some()
            || arms[..row.unwrap_or(arms.len())]
                .iter()
                .any(|a| region(a).parent.is_some());
        Some(
            (boxed || matches!(name[..], [IdPiece::Lit(_)]))
                && rows_around(plan, node.arm).iter().all(|&(row, _)| {
                    outside.iter().any(|r| r.0 == row) || reads_row(plan, id.expr, node.arm, row)
                })
                && children(parent).all(|id| id == root || !may_have_id(id, &name)),
        )
    };
    let submenu_opener = |id| {
        let n = plan.node(id);
        (is_button(plan, &n) || n.node_type == NodeType::Pressable as u8)
            && standalone(plan, &n)
            && visible(id, false)
            && matches!(
                word(id, AccessibilityRole).as_deref(),
                Some("button" | "menuitem")
            )
            && n.handlers.len == 0
            && !has(id, Popovertargetaction)
            && labels_of(id).is_some_and(|labels| {
                let hidden = [Opcode::Bool as u8, 1, Opcode::Return as u8];
                let extra = |&label: &NodesId| {
                    plan.node(label).node_type == NodeType::Text as u8
                        && expr(label, AccessibilityElementsHidden).as_deref()
                            == Some(hidden.as_slice())
                };
                labels
                    .split_first()
                    .is_some_and(|(&label, rest)| text_label(id, label) && rest.iter().all(extra))
            })
    };
    // Walk mounted children so a component or an outlet cannot hide an action.
    let preview_content = |button| {
        let mut pending = child_ids(button).to_vec();
        let mut visited = BTreeSet::new();
        let mut text = false;
        while let Some(id) = pending.pop() {
            if !visited.insert(id) {
                continue;
            }
            let node = plan.node(id);
            let label = node.node_type == NodeType::Text as u8;
            if (!label && node.node_type != NodeType::View as u8)
                || node.handlers.len != 0
                || !standalone(plan, &node)
                || has(id, Popovertarget)
                || has(id, ContextPreview)
                || exact_core_plan::binds_focus_or_link(plan, &node)
            {
                return false;
            }
            text |= label;
            pending.extend_from_slice(child_ids(id));
        }
        text
    };
    // The rows of a menu and of the submenus that they open. A submenu is inside the menu or
    // beside it, and opens no other.
    let items = |root| -> Option<Vec<NodesId>> {
        return_if!(!has_items(root) => None);
        let mut preview = false;
        let mut items = vec![root];
        for id in rows(root) {
            items.push(id);
            if has(id, ContextPreview) {
                let n = plan.node(id);
                let marked = [Opcode::Bool as u8, 1, Opcode::Return as u8];
                return_if!(preview || n.parent != Some(root) || n.arm != plan.node(root).arm
                    || expr(id, ContextPreview).as_deref() != Some(marked.as_slice())
                    || !bare_button(id) || !handles(&n, EventKind::Press)
                    || has(id, Popovertarget) || has(id, Popovertargetaction)
                    || !preview_content(id) => None);
                preview = true;
                continue;
            }
            if heads(id) || choice(id, root) {
                continue;
            }
            return_if!(!submenu_opener(id) => None);
            // The opener is mounted only while the submenu is.
            let opened = |at| names(id, at) || points_to(id, Popovertarget, at) == Some(true);
            let inner = exactly_one(
                contents(root)
                    .chain(children(parent_of(root)?))
                    .filter(|&at| at != root && menu(at) && opened(at)),
            )?;
            let name = open_id_pattern(plan, &prop(inner, Id)?);
            // The engine looks for the name in both places.
            let mut places = contents(root).chain(children(parent_of(root)?));
            return_if!(places.any(|at| at != inner && may_have_id(at, &name)) => None);
            return_if!(!own_id(inner)? || !has_items(inner) => None);
            items.push(inner);
            for id in rows(inner) {
                return_if!(persistent(id) => None);
                return_if!(has(id, ContextPreview) => None);
                return_if!(!heads(id) && !choice(id, inner) && !choice(id, root) => None);
                items.push(id);
            }
        }
        Some(items)
    };
    let page_opener = |root| {
        let parent = parent_of(root)?;
        return_if!(menu(parent) => None);
        let opener = exactly_one(children(parent).filter(|&id| opener(id, root)))?;
        own_id(root)?.then_some(opener)
    };
    let comp_regions = plan.component_regions();
    // Links and buttons outside the bars can share one menu of their entry or around the entries.
    // The engine looks for the name in the entry first, so it has to be certain there.
    let shared_openers = |root| -> Option<Vec<NodesId>> {
        let above = mounts.ancestors(&plan.node(root));
        return_if!(above.into_iter().any(menu) || has(root, NavigationKey) => None);
        // The engine looks up entries by their key, also in an app without routes.
        let entry = entry_of(root);
        let single = single_mount_scope(plan, &comp_regions, root, entry).is_some();
        let name = open_id_pattern(plan, &prop(root, Id)?);
        return_if!(!name.iter().any(|piece| matches!(piece, IdPiece::Lit(_))) => None);
        let scope = node_scope(plan, root)?;
        // Two entries, neither inside the other, keep their menus apart.
        let elsewhere = |other| {
            let_or_return!(Some(entry) = entry => false);
            let around = mounts.ancestors(&plan.node(entry));
            let apart = |at| has(at, NavigationKey) && at != entry && !around.contains(&at);
            !mounts.ancestors(&plan.node(other)).contains(&entry)
                && !mounts.can_mount_through(other, |at| !apart(at))
        };
        return_if!(ids().any(|other| {
            other != root
                && (has(other, Popover)
                    || prop(other, Id).is_some_and(|b| all_closed_words(plan, &b, |_| true)))
                && !inactive_site(plan, other)
                && may_have_id(other, &name)
                && !elsewhere(other)
                && !node_scope(plan, other)
                    .is_some_and(|other| scopes_mutually_exclusive(plan, &scope, &other))
        }) => None);
        let names = |id, key| {
            word(id, key).is_some_and(|s| word(root, Id) == Some(s))
                || points_to(id, key, root) == Some(true)
        };
        // Each mount of an opener is in the menu's entry, under the conditions that mount the menu.
        let mounted_with = |id| {
            let under =
                |goal: &dyn Fn(NodesId) -> bool| !mounts.can_mount_through(id, |at| !goal(at));
            entry.is_none_or(|entry| under(&|at| at == entry))
                && under(&|at| node_scope(plan, at).is_some_and(|at| at.1.ends_with(&scope.1)))
        };
        let openers = ids()
            .filter(|&id| {
                let link = || contextual(id) && names(id, ContextPopover);
                let button = || {
                    names(id, key(id))
                        && opens(id)
                        && (tab(id) && holds(id)
                            || word(id, AccessibilityRole).as_deref() == Some("button"))
                        && !mounts.ancestors(&plan.node(id)).into_iter().any(menu)
                };
                let list = || {
                    let node = plan.node(id);
                    crate::classify::list_menu(plan, &node)
                        && node.arm == plan.node(root).arm
                        && !rows_around(plan, node.arm).is_empty()
                };
                !in_bar(id) && (link() || button()) && mounted_with(id) && (single || list())
            })
            .collect::<Vec<_>>();
        (!openers.is_empty()).then_some(openers)
    };
    // Run the same placement rule as the mounted navigation bar. A button
    // inside a header that cannot be projected has no native anchor.
    struct Header<'a> {
        route: NodesId,
        tree: &'a [Vec<NodesId>],
        shared: &'a BTreeSet<NodesId>,
        read: &'a dyn Fn(NodesId) -> u32,
    }
    impl exact_schema::bars::Tree for Header<'_> {
        // None starts the walk at the route, even when several parents
        // mount it. A nested call can revisit the same declaration.
        type Node = Option<NodesId>;
        fn children(&self, node: Self::Node) -> Vec<Self::Node> {
            return_if!(node.is_some_and(|id| id == self.route || self.shared.contains(&id)) =>
                Vec::new());
            self.tree[node.unwrap_or(self.route).0 as usize]
                .iter()
                .copied()
                .map(Some)
                .collect()
        }
        fn facts(&self, node: Self::Node) -> u32 {
            (self.read)(node.unwrap_or(self.route))
        }
    }
    use exact_schema::bars::fact::{self, BarAttrs};
    let leaf = exact_core_plan::leaf_test(plan);
    let hidden = mounts.hidden_content(&leaf);
    let read = |n| {
        let node = plan.node(n);
        return_if!(hidden(n) => fact::HIDDEN);
        fact::from_attrs(BarAttrs {
            node_type: NodeType::from_wire(node.node_type),
            role: word(n, AccessibilityRole).as_deref(),
            semantic_tag: word(n, SemanticTag).as_deref(),
            control_type: word(n, Type).as_deref(),
            has_href: last_prop(plan, &node, Href)
                .is_some_and(|b| all_closed_words(plan, &b, |s| !s.is_empty())),
            has_popover: has(n, Popover),
            press: handles(&node, EventKind::Press),
            opens: has(n, Popovertarget) || has(n, Commandfor),
            context_menu: has(n, ContextPopover),
            ..Default::default()
        })
    };
    'menus: for (at, node) in plan.nodes.iter().enumerate() {
        let root = NodesId(at as u32);
        if !menu(root) || inactive_site(plan, root) {
            continue;
        }
        let Some(items) = items(root) else {
            continue;
        };
        let mut openers = shared_openers(root).unwrap_or_default();
        openers.extend(page_opener(root));
        if items.iter().copied().any(persistent)
            && (openers.is_empty()
                || openers
                    .iter()
                    .any(|&id| in_bar(id) || !has(id, Popovertarget) || tab(id)))
        {
            continue;
        }
        if items.iter().any(|&id| has(id, ContextPreview))
            && (openers.is_empty()
                || openers
                    .iter()
                    .any(|&id| !contextual(id) || !has(id, Href) || route_of(id).is_none())
                || !rows(root).any(|id| !heads(id) && !separator(id) && !has(id, ContextPreview)))
        {
            continue;
        }
        if !openers.is_empty() {
            if has(root, PositionAnchor)
                && openers
                    .iter()
                    .all(|&id| has(id, Popovertarget) && !in_bar(id))
            {
                page_anchors.insert(root);
            }
            accepted.extend(openers);
            accepted.extend(items);
            continue;
        }
        let (Some(route), Some(id_code)) = (route_of(root), expr(root, Id)) else {
            continue;
        };
        if !child_ids(route).contains(&root)
            || last_prop(plan, &node, Id).is_some_and(|b| all_closed_words(plan, &b, str::is_empty))
            || prop(route, NavigationBar)
                .is_some_and(|b| !all_closed_words(plan, &b, |s| s != "none"))
            || children(route)
                .filter(|&child| expr(child, Id).as_ref() == Some(&id_code))
                .count()
                != 1
        {
            continue;
        }
        let tree = Header {
            route,
            tree: &by_parent,
            shared: &shared,
            read: &read,
        };
        let Some(shape) = exact_schema::bars::header_bar(&tree, None, true) else {
            continue;
        };
        let Some(header) = shape.header else {
            continue;
        };
        // The header shape above must hold for every mount. A conditional
        // or repeated heading can change which controls have a native slot.
        enum Visit {
            Check(NodesId, Option<NodesId>),
            Finish(NodesId),
        }
        let mut header_nodes = vec![Visit::Check(header, None)];
        let mut link_groups = BTreeSet::new();
        let mut visiting = BTreeSet::new();
        let mut checked = BTreeSet::new();
        while let Some(visit) = header_nodes.pop() {
            let (id, spacer_parent) = match visit {
                Visit::Check(id, parent) => (id, parent),
                Visit::Finish(id) => {
                    visiting.remove(&id);
                    checked.insert(id);
                    continue;
                }
            };
            let facts = read(id);
            if facts & (fact::METADATA | fact::HIDDEN) != 0 {
                continue;
            }
            // A page can nest the same component in its own slot. Check the
            // attachment to this parent before treating it as a header cycle.
            let node = plan.node(id);
            if node.parent.is_none()
                && spacer_parent.is_some_and(|parent| !mounts.mounts_under(&node, parent, header))
            {
                continue;
            }
            if id == route {
                continue 'menus;
            }
            // The shape assumes an uncertain destination is empty. A nonempty
            // one can absorb its own children unless the group wraps a heading.
            if id != header
                && facts & fact::LINK == 0
                && last_prop(plan, &node, Href)
                    .is_some_and(|b| !all_closed_words(plan, &b, str::is_empty))
                && !exact_schema::bars::holds_heading(&tree, Some(id))
            {
                link_groups.insert(id);
            }
            // A single optional search field has its own native slot. Showing it
            // does not move the menu button or change the heading.
            let optional_search = shape.search.flatten() == Some(id)
                && node.arm.is_some_and(|arm| {
                    let region = plan.region(plan.arm(arm).region);
                    region.kind == exact_plan::RegionKind::When
                        && region.parent == Some(header)
                        && region.arm == plan.node(route).arm
                });
            let variable = node.arm != plan.node(route).arm;
            let guarded_button = variable
                && same_guard(id, root)
                && [Some(id), node.parent]
                    .into_iter()
                    .flatten()
                    .any(|n| has(n, Popovertarget) || holds(n));
            // A retained box can appear or disappear without moving an item
            // only if the whole subtree contributes no bar content.
            let common = shared.contains(&id);
            if common {
                if checked.contains(&id) {
                    continue;
                }
                if !visiting.insert(id) {
                    continue 'menus;
                }
                header_nodes.push(Visit::Finish(id));
            }
            let spacer = spacer_parent.is_some()
                || common
                || (variable && !optional_search && !guarded_button);
            if (spacer
                && (facts != fact::BOX
                    || !standalone(plan, &node)
                    || node.handlers.len != 0
                    || exact_core_plan::binds_focus_or_link(plan, &node)))
                || !visible(id, true)
                || [Type, SemanticTag, AccessibilityRole, Commandfor]
                    .into_iter()
                    .any(|prop| has(id, prop) && word(id, prop).is_none())
            {
                continue 'menus;
            }
            header_nodes
                .extend(children(id).map(|child| Visit::Check(child, spacer.then_some(id))));
        }
        if contexts.iter().any(|&(id, owner)| {
            (owner == Some(route) || owner.is_none() || !contextual(id))
                && word(id, ContextPopover)
                    .is_none_or(|target| word(root, Id).is_none_or(|s| s == target))
        }) {
            continue;
        }
        let is_back = |id| {
            has(id, Id)
                && plan.bindings.iter().any(|b| {
                    b.is_prop(NavigationBack)
                        && !all_closed_words(plan, &b, |name| {
                            word(id, Id).is_some_and(|s| s != name)
                        })
                })
        };
        let openers = shape
            .leading
            .into_iter()
            .chain(shape.trailing)
            .flatten()
            .filter(|&id| {
                opener(id, root)
                    && word(id, AccessibilityRole).as_deref() == Some("button")
                    && (link_groups.is_empty()
                        || !mounts
                            .ancestors(&plan.node(id))
                            .iter()
                            .any(|p| link_groups.contains(p)))
                    && !is_back(id)
            })
            .collect::<Vec<_>>();
        if !openers.is_empty() {
            accepted.extend(openers);
            accepted.extend(items);
        }
    }
    accepted
}

/// Resolve targets only for views that declare a placement. The sets also include invokers.
pub fn anchored<'p>(
    mounts: &'p Mounts<'p>,
    inactive_site: fn(&Plan, NodesId) -> bool,
) -> impl Fn(NodesId) -> bool + 'p {
    let plan = mounts.plan();
    let menus =
        std::cell::LazyCell::new(move || menu_nodes(mounts, inactive_site, &mut BTreeSet::new()));
    let panels = std::cell::LazyCell::new(move || panel_nodes(plan));
    move |site| {
        exact_core_plan::native_tables::uikit_panel_box(&plan.node(site))
            && (menus.contains(&site) || panels.as_ref().is_some_and(|ids| ids.contains(&site)))
    }
}

pub fn has_panel(plan: &Plan) -> bool {
    panel_nodes(plan).is_some_and(|nodes| !nodes.is_empty())
}

pub fn unique_range_source(plan: &Plan, source: &str) -> bool {
    let mut found = None;
    for (index, node) in plan.nodes.iter().enumerate() {
        let Some(id) = last_prop(plan, &node, PropId::Id) else {
            continue;
        };
        if single_constant_word(plan, &id).as_deref() == Some(source) {
            if found.is_some() || !plain_editor(plan, &node) {
                return false;
            }
            found = Some(NodesId(index as u32));
        } else if !all_closed_words(plan, &id, |word| word != source)
            && pattern_may_match(&open_id_pattern(plan, &id), source)
        {
            return false;
        }
    }
    found.is_some_and(|id| single_mount_scope(plan, &plan.component_regions(), id, None).is_some())
}

pub fn plain_editor(plan: &Plan, node: &NodesRow) -> bool {
    exact_core_plan::hears_paste(plan, node)
        && last_prop(plan, node, PropId::Atoms).is_none()
        && last_prop(plan, node, PropId::Markup)
            .is_none_or(|b| all_closed_words(plan, &b, |s| s == "none"))
}

/// The engine resolves ordinary invocations by id. A repeated route or a
/// second matching name needs the visit-aware menu resolver instead.
fn panel_nodes(plan: &Plan) -> Option<BTreeSet<NodesId>> {
    use exact_core_plan::native_tables::{uikit_panel_mode, uikit_panel_role};
    use PropId::*;
    let commands = panel_commands(plan, false)?;
    let mut names = BTreeMap::new();
    let mut open_ids = Vec::new();
    let mut panels = BTreeMap::new();
    let mut buttons = Vec::new();
    for (index, node) in plan.nodes.iter().enumerate() {
        let id = NodesId(index as u32);
        let prop = |key| last_prop(plan, &node, key);
        if let Some(binding) = prop(Id) {
            if !closed_string_words(plan, &binding, |word| {
                names
                    .entry(word.to_owned())
                    .or_insert_with(BTreeSet::new)
                    .insert(id);
            }) {
                open_ids.push(open_id_pattern(plan, &binding));
            } else if prop(Popover)
                .is_some_and(|mode| all_closed_words(plan, &mode, uikit_panel_mode))
                && prop(AccessibilityRole)
                    .is_none_or(|role| all_closed_words(plan, &role, uikit_panel_role))
                && prop(Popovertarget).is_none()
            {
                if let Some((name, (root, _))) = single_constant_word(plan, &binding)
                    .zip(node_scope(plan, id))
                    .filter(|(_, (_, arms))| arms.is_empty())
                {
                    panels.insert(name, (id, root));
                }
            }
        }
        // A custom button lowers to a pressable.
        let button = is_button(plan, &node) || node.node_type == NodeType::Pressable as u8;
        if prop(ContextPopover).is_some() || prop(Popover).is_some() || prop(Href).is_some() {
            continue;
        }
        let action = prop(Popovertargetaction);
        let add = |buttons: &mut Vec<_>, key, opens| {
            if let Some(target) = prop(key).and_then(|b| single_constant_word(plan, &b)) {
                buttons.push((id, target, opens));
            }
        };
        if let Some(command) = prop(Command) {
            if button
                && prop(Popovertarget).is_none()
                && action.is_none()
                && all_closed_words(plan, &command, is_popover_command)
            {
                let opens =
                    all_closed_words(plan, &command, |s| !s.eq_ignore_ascii_case("hide-popover"));
                add(&mut buttons, Commandfor, opens);
            }
        } else if button
            && prop(Commandfor).is_none()
            && action.is_none_or(|a| {
                all_closed_words(plan, &a, |v| matches!(v, "hide" | "show" | "toggle"))
            })
        {
            let opens = action.is_none_or(|a| all_closed_words(plan, &a, |v| v != "hide"));
            add(&mut buttons, Popovertarget, opens);
        }
    }
    let mut accepted = BTreeSet::new();
    let open_shadows = |name: &str| open_ids.iter().any(|pat| pattern_may_match(pat, name));
    let unique_panel = |name: &str| {
        panels
            .get(name)
            .filter(|_| names[name].len() == 1 && !open_shadows(name))
    };
    for command in commands {
        let &(panel, owner) = unique_panel(command.target)?;
        if let Some(source) = command.source {
            let sites = names.get(source)?;
            let id = *sites.first()?;
            let binding = last_prop(plan, &plan.node(id), Id)?;
            let (root, arms) = node_scope(plan, id)?;
            if command.range && !plain_editor(plan, &plan.node(id))
                || sites.len() != 1
                || open_shadows(source)
                || panel == id
                || root != owner
                || !arms.is_empty()
                || single_constant_word(plan, &binding).as_deref() != Some(source)
            {
                return None;
            }
        }
        if command.opens {
            accepted.insert(panel);
        }
    }
    let mut controls = Vec::new();
    for (id, target, opens) in buttons {
        let Some(&(panel, owner)) = unique_panel(&target) else {
            continue;
        };
        if node_scope(plan, id).is_some_and(|(root, _)| root == owner) {
            if opens {
                accepted.insert(panel);
            }
            controls.push((id, panel));
        }
    }
    for (button, panel) in controls {
        if accepted.contains(&panel) {
            accepted.insert(button);
        }
    }
    Some(accepted)
}

#[derive(Default)]
pub struct Admission {
    pub menus: BTreeSet<NodesId>,
    pub refused: Vec<NodesId>,
    pub invalid_command: bool,
    pub invalid_previews: Vec<NodesId>,
}

pub const PREVIEW_MESSAGE: &str = "Only routed links can open a menu with contextPreview=true.";
pub const PREVIEW_GUIDANCE: &str = "Mark one read-only button directly inside the menu. Give it a press action and no target. Move other actions into ordinary menu rows.";

impl Admission {
    pub fn message(&self) -> Option<String> {
        if !self.invalid_previews.is_empty() {
            return Some(format!("{PREVIEW_MESSAGE} {PREVIEW_GUIDANCE}"));
        }
        (!self.refused.is_empty() || self.invalid_command).then(|| format!("{MESSAGE}. {GUIDANCE}"))
    }
}

pub fn inspect(plan: &Plan, inactive_site: fn(&Plan, NodesId) -> bool) -> Admission {
    use PropId::*;
    if !uses_any_prop(
        plan,
        &[
            Popover,
            Popovertarget,
            ContextPopover,
            Command,
            ContextPreview,
        ],
    ) {
        return Admission {
            invalid_command: panel_commands(plan, false).is_none_or(|c| !c.is_empty()),
            ..Admission::default()
        };
    }
    let menus = menu_nodes(
        &Mounts::new(plan, &mut Default::default()),
        inactive_site,
        &mut BTreeSet::new(),
    );
    let panels = panel_nodes(plan);
    let invalid_command = panels.is_none();
    let panels = panels.unwrap_or_default();
    let mut refused = Vec::new();
    let mut invalid_previews = Vec::new();
    let mut alert_popover_targets = None;
    for (idx, node) in plan.nodes.iter().enumerate() {
        let id = NodesId(idx as u32);
        let prop = |p| last_prop(plan, &node, p);
        if prop(ContextPreview).is_some()
            && (!menus.contains(&id)
                || node.node_type != exact_schema::NodeType::Pressable as u8
                || prop(Popover).is_some()
                || prop(ContextPopover).is_some()
                || prop(Popovertarget).is_some())
            && !inactive_site(plan, id)
        {
            invalid_previews.push(id);
        }
        let unsupported_command = prop(Command).is_some_and(|b| {
            let mut popover = false;
            !closed_string_words(plan, &b, |cmd| popover |= is_popover_command(cmd)) || popover
        });
        let context =
            prop(ContextPopover).is_some_and(|b| !all_closed_words(plan, &b, str::is_empty));
        if !context && panels.contains(&id) && (!unsupported_command || prop(Popover).is_none()) {
            continue;
        }
        if !unsupported_command && menus.contains(&id) {
            continue;
        }
        let root = uikit_refuses_popover_root(
            prop(Popover).is_some(),
            prop(AccessibilityRole)
                .is_some_and(|b| all_closed_words(plan, &b, is_alertdialog_role)),
        );
        let target = prop(Popovertarget).is_some_and(|b| {
            let hide = prop(Popovertargetaction)
                .is_some_and(|a| all_closed_words(plan, &a, is_popover_hide_action));
            let targets = alert_popover_targets
                .get_or_insert_with(|| collect_alertdialog_popover_targets(plan));
            let in_scope = node_scope(plan, id).is_some_and(|(root, arms)| {
                all_closed_words(plan, &b, |target| {
                    targets.iter().any(|(name, (owner, scope))| {
                        name == target && *owner == root && arms.ends_with(scope)
                    })
                })
            });
            !uikit_admits_popover_close(prop(Commandfor).is_some(), hide, in_scope)
        });
        if (unsupported_command || root || target || context) && !inactive_site(plan, id) {
            refused.push(id);
        }
    }
    Admission {
        menus,
        refused,
        invalid_command,
        invalid_previews,
    }
}

/// Only a page button can use a named menu anchor.
pub fn page_menu_anchor(plan: &Plan, inactive_site: fn(&Plan, NodesId) -> bool) -> bool {
    return_if!(!uses_any_prop(plan, &[PropId::PositionAnchor]) => false);
    let mut built = Default::default();
    let mounts = Mounts::new(plan, &mut built);
    let mut anchors = BTreeSet::new();
    menu_nodes(&mounts, inactive_site, &mut anchors);
    !anchors.is_empty()
}

/// UIKit chooses the side of a menu and only honors anchors on page buttons.
pub fn unread_menu_bindings(
    plan: &Plan,
    inactive_site: fn(&Plan, NodesId) -> bool,
) -> Vec<(NodesId, BindingsId)> {
    use PropId::*;
    return_if!(!uses_any_prop(plan, &[Popover]) => Vec::new());
    let mut built = Default::default();
    let mounts = Mounts::new(plan, &mut built);
    let mut page_anchors = BTreeSet::new();
    let menus = menu_nodes(&mounts, inactive_site, &mut page_anchors);
    let mut unread = Vec::new();
    for id in menus {
        let node = plan.node(id);
        if last_prop(plan, &node, Popover).is_some() {
            for binding in node.bindings.iter() {
                let b = plan.binding(binding);
                if b.is_style(exact_schema::StyleId::PositionArea)
                    || b.is_prop(PositionAnchor) && !page_anchors.contains(&id)
                {
                    unread.push((id, binding));
                }
            }
        }
    }
    unread
}

#[cfg(test)]
#[path = "popovers_tests.rs"]
mod tests;
