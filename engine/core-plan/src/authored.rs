//! What an authored test admits when no host is there to show or perform it.
//! The plan starts, the construct has no effect, and a step that would observe it says so.
use alloc::boxed::Box;

pub use crate::visibility::VISIBILITY_COLUMN;
use crate::vocab::StyleId;
use crate::{Admission, BoundStyle, ColumnLink, Links, StyleWrite};
use exact_core::scene_delta::{columns::Kind, Field, TextNode};
use exact_core::{CoreFault, SlotId, Turn};
use exact_plan::{Plan, Value};

/// The columns that mark each style of a node whose present value the core cannot read.
const UNREAD: u16 = 0x4000;

/// Styles of a list or its rows that the core mounts and may place wrongly.
const LIST_BOXES: [&str; 14] = [
    "list.collapsing-margin",
    "list.content-alignment",
    "list.eager-cross-size",
    "list.percentage-box",
    "list.root-direction",
    "list.root-inset",
    "list.row-flex-basis",
    "list.row-image",
    "list.row-margin",
    "list.row-percentage-height",
    "list.row-percentage-inset",
    "list.row-position",
    "list.scroll-overflow",
    "list.window-flex-percentage-height",
];

/// A construct that asks a host to paint, measure, play or show something. A malformed
/// plan, a provider that these links lack and a list the core cannot mount are refused.
fn inert(key: &str) -> bool {
    const FAMILIES: [&str; 11] = [
        "style.",
        "value.style.",
        "value.prop.",
        "style-binding.",
        "command.",
        "handlers.",
        "node.",
        "prop.",
        "layout.",
        "animation.",
        "background-image.",
    ];
    const KEYS: [&str; 9] = [
        "stdlib.elementFromPoint",
        "stdlib.elementsFromPoint",
        "stdlib.rangeFrame",
        "stdlib.scrollMetrics",
        "nodes.boot-budget",
        "table.sounds",
        "table.tools",
        "regions.style-binding.computed",
        "navigation.tab-panel-role",
    ];
    !key.ends_with("-unlinked")
        && (KEYS.contains(&key)
            || LIST_BOXES.contains(&key)
            || FAMILIES.iter().any(|family| key.starts_with(family)))
}

/// Whether the core can place a box wrongly once a test ignores this construct.
pub fn places_boxes(key: &str) -> bool {
    let style = key
        .strip_prefix("value.")
        .unwrap_or(key)
        .strip_prefix("style.")
        .and_then(StyleId::from_name);
    style.is_some_and(|style| style.affects_layout())
        || key.starts_with("layout.")
        || LIST_BOXES.contains(&key)
        || key.ends_with("style-binding.computed")
        || key == "style-binding.duplicate-computed"
}

/// The styles that this node leaves at their initial values, because the core cannot read
/// the values that the app gives them now.
pub fn unread(row: &TextNode) -> impl Iterator<Item = StyleId> {
    let set = row.properties.carried();
    StyleId::ALL.into_iter().filter(move |&style| {
        set.as_ref()
            .is_some_and(|set| set.get(UNREAD | style as u16).is_some())
    })
}

/// Finish the write of a style. A value that the core cannot read clears and marks it.
pub(crate) fn settle(
    columns: &ColumnLink,
    turn: &mut Turn<'_>,
    (site, field, style): (SlotId, Field, u16),
    written: Result<(), CoreFault>,
    clear: impl FnOnce(&mut Turn<'_>) -> Result<(), CoreFault>,
) -> Result<(), CoreFault> {
    let column = UNREAD | style;
    let unread = crate::field::unread(field, written);
    if unread {
        clear(turn)?;
    } else {
        written?;
        let set = turn.read(site).and_then(|row| row.properties.carried());
        if set.is_none_or(|set| set.get(column).is_none()) {
            return Ok(());
        }
    }
    let mark = unread.then_some(&Value::Bool(true));
    (columns.publish)(columns.store, turn, site, column, Kind::Bool, mark).map(drop)
}

/// Write a field of a repeated row or an arm. `write` clears it when its last argument is set.
pub(crate) fn write_row(
    plan: &Plan,
    columns: &ColumnLink,
    turn: &mut Turn<'_>,
    (node, field): (SlotId, Field),
    write: impl Fn(&mut Turn<'_>, bool) -> Result<(), CoreFault>,
) -> Result<(), CoreFault> {
    let written = write(turn, false);
    let style = match field {
        Field::HostStyle(style) | Field::Border { ordinal: style, .. } => Some(style),
        Field::Style(prop, written) => turn.declaration(node).and_then(|declaration| {
            // The view of a list has no declaration in the plan.
            let bindings = plan.nodes.get(declaration as usize)?.bindings;
            Some(
                crate::baked::style_binding(plan, bindings, prop, written)?
                    .1
                    .id,
            )
        }),
        _ => None,
    };
    let Some(style) = style else { return written };
    settle(
        columns,
        turn,
        (node, field, style),
        written,
        |turn| match (write(turn, true), field) {
            (Err(_), Field::HostStyle(style)) => turn.clear_style_choice(node, style),
            (cleared, _) => cleared,
        },
    )
}

/// A bound style whose value can be one that the core cannot read. `None` reads no value.
pub(crate) struct Lenient {
    pub columns: &'static ColumnLink,
    pub style: u16,
    pub bound: Option<Box<dyn BoundStyle>>,
}

impl BoundStyle for Lenient {
    fn publish(&self, value: &Value, write: StyleWrite<'_, '_>) -> Result<(), CoreFault> {
        let StyleWrite {
            plan,
            paint,
            turn,
            site,
            field,
            journal,
            view,
        } = write;
        let mut publish = |value: &Value, turn: &mut Turn<'_>| match &self.bound {
            Some(bound) => bound.publish(
                value,
                StyleWrite {
                    plan,
                    paint,
                    turn,
                    site,
                    field,
                    journal,
                    view,
                },
            ),
            None => Err(CoreFault::MalformedStyle),
        };
        let written = publish(value, turn);
        settle(
            self.columns,
            turn,
            (site, field, self.style),
            written,
            |turn| match (publish(&Value::NONE, turn), field) {
                (Err(_), Field::HostStyle(style)) => turn.clear_style_choice(site, style),
                // Nothing was ever written.
                (Err(_), _) if self.bound.is_none() => Ok(()),
                (cleared, _) => cleared,
            },
        )
    }
}

impl Links {
    /// Whether these links run an authored test that ignores what only a host does.
    pub fn authored(&self) -> bool {
        self.columns.is_some_and(ColumnLink::authored)
    }

    pub(crate) fn drop_inert(&self, admission: &mut Admission) {
        if self.authored() {
            admission.missing.retain(|key, _| !inert(key));
        }
    }
}
