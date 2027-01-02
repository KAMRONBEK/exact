//! Read the paint facts that determine a mounted row's stacking context.
use exact_core::scene_delta::{StringProperty, TextNode};
use exact_core::style_ir::Display;
use exact_core_plan::{
    paint::{Reader, Rotation},
    Site,
};
use exact_schema::{
    paint_order::{Own, Z_MAX},
    NodeType,
};

pub(super) use exact_scene::stacking::{Fixed, Inputs, Stacking, Written};
/// Whether the product draws `position="fixed"` itself.
pub(super) const FIXED: bool = cfg!(exact_fixed_boxes);
pub(super) type Retained = exact_scene::stacking::Retained<exact_core::SlotId>;

/// True if a direct child's stacking depends on whether its parent is a flex/grid container.
pub(super) fn child_reads_item(core: &Reader<'_>, row: &TextNode, site: Site) -> bool {
    reads_item(row, || {
        core.paint(site.declaration, row, [0.; 2])
            .is_some_and(|p| p.z_index.is_some())
    })
}

fn reads_item(row: &TextNode, has_z: impl FnOnce() -> bool) -> bool {
    order(row) != 0 || !row.layout.is_some_and(|l| l.relative()) && has_z()
}

fn order(row: &TextNode) -> i32 {
    row.layout.map_or(0, |l| l.order())
}

#[cfg(exact_fixed_boxes)]
pub(super) fn fixed(plan: &exact_plan::Plan, row: &TextNode, site: Site) -> Fixed {
    // A generated list row has no declaration in the authored plan.
    let authored = plan.nodes.get(site.declaration as usize);
    Fixed {
        is: row.layout.is_some_and(|l| l.fixed),
        holds: authored.is_some_and(|n| exact_core_plan::contains_fixed(plan, &n)),
    }
}

pub(super) fn read(
    core: &Reader<'_>,
    row: &TextNode,
    site: Site,
    button: bool,
    fixed: Fixed,
) -> Inputs {
    let layout = row.layout;
    let positioned = layout.is_some_and(|l| l.relative());
    let paint = core.paint(site.declaration, row, [0.; 2]);
    let z = paint.as_ref().and_then(|p| p.z_index);
    let item = reads_item(row, || z.is_some())
        && layout
            .and_then(|l| l.parent)
            .and_then(|p| core.with_row(p, |row| row.layout))
            .flatten()
            .is_some_and(|p| matches!(p.display.blockified(), Display::Flex | Display::Grid));
    let kind = NodeType::from_wire(site.node_type);
    let tint = paint.as_ref().is_some_and(|p| p.tint.is_some());
    let symbol = row
        .properties
        .string(StringProperty::ImageSource)
        .is_some_and(|s| s.starts_with("symbol:"));
    let z = z
        .filter(|_| positioned || item)
        .map(|z| z.clamp(-Z_MAX, Z_MAX));
    let authored = z.is_some()
        || layout.is_some_and(|l| l.sticky())
        || fixed.is
        || paint.as_ref().is_some_and(|p| {
            p.opacity.is_some_and(|v| v < 1.)
                || p.translate.is_some()
                || p.scale.is_some()
                || matches!(p.rotation, Some(Rotation::Axis(..)))
        });
    let carried = row.properties.carried();
    let has_material = carried.as_deref().is_some_and(|c| {
        matches!(
            c.get(exact_schema::PropId::BackgroundMaterial as u16),
            Some(exact_core::scene_delta::columns::Value::Str(s))
                if s.with_str(|w| exact_schema::MATERIALS.contains(&w))
        )
    });
    let host_policy = button
        || has_material
        || kind == Some(NodeType::Canvas)
        || kind == Some(NodeType::Image) && (tint || symbol);
    // Closing a popover leaves it outside sibling order until its binding becomes none.
    let outside = exact_schema::outside_paint_order!(
        kind,
        row.properties.string(StringProperty::SemanticTag),
        carried.is_some_and(|c| c.get(exact_schema::PropId::Popover as u16).is_some()),
    );
    let own = if outside {
        Own {
            outside: true,
            ..Own::default()
        }
    } else {
        Own {
            positioned,
            z,
            stacks: authored || host_policy,
            policy: host_policy && !authored,
            outside,
            order: if item { order(row) } else { 0 },
        }
    };
    Inputs(
        own,
        layout.is_some_and(|l| matches!(l.display.blockified(), Display::Flex | Display::Grid)),
        fixed,
    )
}
