//! A repeated row in a page with no scroller. A browser scrolls such a page. A native window
//! shows the part that fits, and nothing brings the rest into view.
use exact_core_plan::{binding_literal_value, AdmissionSite, BindingKey, ComponentCache, Mounts};
use exact_kernel_style::{NodeType, PropId, StyleId};
use exact_plan::bytecode::{instructions_of, Instruction};
use exact_plan::{Code, NodesRow, Opcode, Plan, RegionKind, Stdlib};

/// Rows that fit any window.
const FEW: f64 = 5.0;

const MESSAGE: &str = "This box repeats rows and nothing around it scrolls. A browser scrolls a page that is taller than its window, but this host does not, so the last rows can be out of reach. Put the page in `scroll width=\"100%\" height=\"100%\":`. Ignore this if the rows always fit the smallest window. A list that ends in `.slice(0, 5)`, or fewer, is not reported.";

/// The box of the first `for` that can grow past the window. Later ones share its repair.
pub(crate) fn unscrolled_rows(plan: &Plan) -> Option<(AdmissionSite, String)> {
    let mut index = ComponentCache::default();
    let mounts: Mounts = Mounts::new(plan, &mut index);
    plan.regions.iter().enumerate().find_map(|(index, each)| {
        if each.kind != RegionKind::Each || !varies(plan, each.subject) || layers(plan, index) {
            return None;
        }
        let around = mounts.ancestors_until(each.parent, each.arm, None, |_, _, _| false);
        let (&parent, _) = around.split_first()?;
        let grows = |id: &_| grows_with_content(plan, &plan.node(*id));
        (stacks(plan, &plan.node(parent)) && around.iter().all(grows))
            .then(|| (AdmissionSite::Node(parent), MESSAGE.to_owned()))
    })
}

/// Tab panels and other absolute rows cover each other, so another one adds no height.
fn layers(plan: &Plan, region: usize) -> bool {
    plan.nodes.iter().any(|node| {
        node.parent.is_none()
            && (node.arm).is_some_and(|arm| plan.arm(arm).region.0 as usize == region)
            && (node.bindings.iter().map(|id| plan.binding(id))).any(|b| {
                b.is_style(StyleId::PositionType) && b.direct_text(plan) == Some("absolute")
            })
    })
}

/// A loop over constants, a written list or a slice of at most `FEW` rows has the height its author saw. One
/// over a navigation stack shows a screen for each entry, not rows.
fn varies(plan: &Plan, code: Code) -> bool {
    use Opcode::{Call, LoadDerive, LoadParam, LoadResource, LoadSlot, Number};
    let steps: Vec<_> = instructions_of(plan.code_at(code)).flatten().collect();
    let written = steps
        .iter()
        .rev()
        .nth(1)
        .is_some_and(|step| step.op == Opcode::List);
    let few = match &steps[..] {
        [.., start, end, call, _] if [start.op, end.op, call.op] == [Number, Number, Call] => {
            call.args[0] == Stdlib::Slice as u64 && end.number - start.number <= FEW
        }
        _ => false,
    };
    let screens = |step: &Instruction| step.op == Call && step.args[0] == Stdlib::Stack as u64;
    !written
        && !few
        && !steps.iter().any(screens)
        && steps.iter().any(|step| match step.op {
            LoadParam | LoadResource | LoadSlot => true,
            LoadDerive => varies(plan, plan.derives[step.args[0] as usize].body),
            _ => false,
        })
}

/// Whether more rows make the box taller. A row without wrapping puts them side by side.
fn stacks(plan: &Plan, node: &NodesRow) -> bool {
    let mut row = false;
    for binding in node.bindings.iter().map(|id| plan.binding(id)) {
        let word = binding.direct_text(plan);
        if binding.is_style(StyleId::FlexWrap) && word != Some("nowrap") {
            return true;
        }
        row |=
            binding.is_style(StyleId::FlexDirection) && word.is_none_or(|v| v.starts_with("row"));
    }
    !row
}

/// Whether taller content makes the page taller through this box. A box that scrolls, clips or
/// has a height of its own ends the search, as does one that opens over the page.
fn grows_with_content(plan: &Plan, node: &NodesRow) -> bool {
    let fills = |height: &str| matches!(height, "auto" | "100%" | "100vh" | "100dvh" | "100svh");
    NodeType::from_wire(node.node_type) == Some(NodeType::View)
        && node.bindings.iter().map(|id| plan.binding(id)).all(|b| {
            use StyleId::{Height, MaxHeight, OverflowX, OverflowY};
            if b.is_style(Height) {
                return binding_literal_value(plan, &b)
                    .is_some_and(|v| v.as_str().is_some_and(fills));
            }
            !([MaxHeight, OverflowX, OverflowY].iter()).any(|&style| b.is_style(style))
                && !b.is_prop(PropId::Popover)
                && !(b.is_prop(PropId::SemanticTag) && b.direct_text(plan) == Some("dialog"))
        })
}
