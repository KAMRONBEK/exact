use super::{
    handles, is_header, literal_string, names_role, native, node_props, projects_bar,
    ComponentCache, Mounts, NodesId,
};
use exact_core_plan::{node_bindings, BindingKey};
use exact_kernel_style::style::sides::is_padding;
use exact_plan::{BindingsRow, EventKind, NodesRow, Plan};
use exact_schema::{NodeType, PropId, StyleId};

/// Whether this Apple product needs date or time input.
pub fn date_picker(plan: &Plan, canvas: bool, all_controls: bool) -> bool {
    DatePickers::select(plan, canvas, all_controls).any()
}

#[derive(Clone, Copy, Default)]
pub(crate) struct DatePickers {
    pub day: bool,
    pub time: bool,
}

impl DatePickers {
    pub fn select(plan: &Plan, canvas: bool, all: bool) -> Self {
        Self {
            day: !canvas && (all || native(plan, "Date")),
            time: !canvas && (all || native(plan, "Time")),
        }
    }
    pub fn any(self) -> bool {
        self.day || self.time
    }
}

pub(crate) fn field_insets(plan: &Plan) -> bool {
    content_insets(plan, NodeType::TextInput)
}

pub(super) fn content_insets(plan: &Plan, kind: NodeType) -> bool {
    bindings_for(plan, kind)
        .any(|b| super::border_width(&b) || b.style_id().is_some_and(is_padding))
}

fn bindings_for(plan: &Plan, kind: NodeType) -> impl Iterator<Item = BindingsRow> + '_ {
    plan.nodes
        .iter()
        .filter(move |node| node.node_type == kind as u8)
        .flat_map(|node| node_bindings(plan, &node))
}

fn field_property(plan: &Plan, prop: PropId, matches: impl Fn(&BindingsRow) -> bool) -> bool {
    bindings_for(plan, NodeType::TextInput).any(|b| b.is_prop(prop) && matches(&b))
}

pub(super) fn textareas(plan: &Plan) -> impl Iterator<Item = NodesRow> + '_ {
    inputs(plan).filter(|node| {
        node_bindings(plan, node).any(|b| {
            b.is_prop(PropId::SemanticTag)
                && literal_string(plan, b.expr)
                    .is_none_or(|tag| tag.eq_ignore_ascii_case("textarea"))
        })
    })
}

pub fn textarea(plan: &Plan) -> bool {
    textareas(plan).next().is_some()
}

pub fn textarea_input(plan: &Plan) -> bool {
    textareas(plan).any(|node| {
        node.handlers.iter().any(|id| {
            let handler = plan.handler(id);
            handler.event == EventKind::Input
                && (handles(plan, &node, EventKind::Selectionchange)
                    || plan.takes_record(std::iter::once(handler), 1, |_| true))
        })
    })
}

pub fn search_field(plan: &Plan) -> bool {
    field_property(plan, PropId::Type, |b| can_have_type(plan, b, "search"))
}

fn can_have_type(plan: &Plan, b: &BindingsRow, wanted: &str) -> bool {
    let mut found = false;
    let closed = exact_core_plan::closed_words(plan, b, |ty| {
        found |= ty.eq_ignore_ascii_case(wanted);
    });
    found || !closed
}

fn markdown_fields(plan: &Plan) -> impl Iterator<Item = exact_plan::NodesRow> + '_ {
    inputs(plan).filter(|node| {
        crate::admit::last_prop(plan, node, PropId::Markup)
            .is_some_and(|b| literal_string(plan, b.expr) != Some("none"))
    })
}

/// AppKit also styles read-only previews. The editor's reader finds the atoms of a plain field.
pub fn markdown_editor(plan: &Plan) -> bool {
    markdown_fields(plan).next().is_some() || exact_core_plan::field_atoms(plan)
}

/// The field offers block moves with `-exact-block-handles`, which lowers to a reserved key.
pub fn block_handles(plan: &Plan) -> bool {
    plan.strings.iter().any(|s| s == "exact-block-handles")
}

/// A field offers block moves, or an action names one with a literal, as for the web.
pub fn block_moves(plan: &Plan) -> bool {
    block_handles(plan)
        || (plan.strings.iter()).any(|s| matches!(s, "moveBlockUp" | "moveBlockDown"))
            && exact_core_plan::any_command(plan, |name, _| name == "format")
}

pub(crate) fn markdown_menu(plan: &Plan) -> bool {
    use exact_plan::{EventKind, Opcode as Op, Value};
    // Pills are a part of the editor, also in a field that is read only.
    return_if!(exact_core_plan::field_atoms(plan) => true);
    markdown_fields(plan).any(|node| {
        let prop = |id| crate::admit::last_prop(plan, &node, id);
        let literal = |b| exact_core_plan::literal_value(plan, &b);
        let blocked = |id| prop(id).and_then(literal) == Some(Value::Bool(true));
        return_if!(blocked(PropId::Disabled) || blocked(PropId::Inert) => false);
        if let Some(b) = prop(PropId::Editable) {
            // Contract lowers readonly to editable = !readonly.
            let readonly = [Op::Bool as u8, 1, Op::Not as u8, Op::Return as u8];
            return literal(b) != Some(Value::Bool(false)) && plan.code_at(b.expr) != readonly;
        }
        handles(plan, &node, EventKind::Input)
            || handles(plan, &node, EventKind::Change)
            || handles(plan, &node, EventKind::Compositionend)
            || prop(PropId::Value)
                .is_none_or(|b| exact_plan::is_literal(plan, &plan.code_at(b.expr)))
    })
}

/// A text area that grows with its content or has letter spacing of its own.
pub fn growing_textarea(plan: &Plan) -> bool {
    plan.bindings.iter().any(|b| {
        b.is_style(StyleId::FieldSizing) && literal_string(plan, b.expr) == Some("content")
    }) || textareas(plan).any(|node| letter_spacing(plan, &node))
}

/// A one-line field with letter spacing of its own.
pub fn spaced_field(plan: &Plan) -> bool {
    line_fields(plan).any(|node| letter_spacing(plan, &node))
}

fn letter_spacing(plan: &Plan, node: &NodesRow) -> bool {
    node_bindings(plan, node).any(|b| b.is_style(StyleId::LetterSpacing))
}

pub(super) fn inputs(plan: &Plan) -> impl Iterator<Item = NodesRow> + '_ {
    plan.nodes
        .iter()
        .filter(|node| node.node_type == NodeType::TextInput as u8)
}

/// Whether a field has no value of the page, so its text belongs to the editor.
pub fn field_without_value(plan: &Plan) -> bool {
    inputs(plan).any(|node| !super::has_prop(plan, &node, PropId::Value))
}

/// A field with a value and only an input handler already uses the ordinary editor.
pub(crate) fn field_policy(plan: &Plan) -> bool {
    let observes_focus =
        focus_listener(plan, EventKind::Focus) || focus_listener(plan, EventKind::Blur);
    inputs(plan).any(|node| {
        observes_focus
            || node.handlers.len != 1
            || !handles(plan, &node, EventKind::Input)
            || !super::has_prop(plan, &node, PropId::Value)
            || super::node_props(plan, &node).any(|b| {
                b.is_prop(PropId::Editable)
                    || b.is_prop(PropId::Type) && field_type_may_be_secure(plan, b.expr)
            })
    })
}

fn field_type_may_be_secure(plan: &Plan, expr: exact_plan::Code) -> bool {
    literal_string(plan, expr).is_none_or(|value| value.eq_ignore_ascii_case("password"))
}

fn line_fields(plan: &Plan) -> impl Iterator<Item = NodesRow> + '_ {
    inputs(plan).filter(|node| {
        !node_bindings(plan, node).any(|b| {
            b.is_prop(PropId::SemanticTag) && literal_string(plan, b.expr) == Some("textarea")
        })
    })
}

/// Whether a field of one line has neither a bezel nor a focus ring.
pub fn bare_field(plan: &Plan) -> bool {
    let bare = |b: BindingsRow| {
        b.is_style(exact_schema::StyleId::Appearance)
            && literal_string(plan, b.expr) == Some("none")
    };
    exact_core_plan::uses_focus_ring_override(plan)
        && line_fields(plan).any(|node| {
            exact_core_plan::suppress_focus_ring::<{ u32::MAX }>(plan, &node)
                && node_bindings(plan, &node).any(bare)
        })
}

/// Whether a field of one line can be a password field.
pub fn password_field(plan: &Plan) -> bool {
    line_fields(plan).any(|node| {
        node_bindings(plan, &node)
            .any(|b| b.is_prop(PropId::Type) && can_have_type(plan, &b, "password"))
    })
}

pub(crate) fn secure_field_text(plan: &Plan) -> bool {
    field_property(plan, PropId::Type, |b| {
        field_type_may_be_secure(plan, b.expr)
    })
}

fn focus_listener(plan: &Plan, event: EventKind) -> bool {
    use exact_plan::EventKind::{Blur, Focus, Focusin, Focusout};
    match event {
        Focus => super::listens(plan, Focusin),
        Blur => super::listens(plan, Focusout),
        _ => false,
    }
}

/// The scene selects individual fields once the containing groups are mounted.
pub(crate) fn field_handles(plan: &Plan, event: EventKind) -> bool {
    let observed = focus_listener(plan, event);
    inputs(plan).any(|node| observed || handles(plan, &node, event))
}

pub fn field_submit(plan: &Plan) -> bool {
    field_handles(plan, EventKind::Submit)
}

pub(crate) fn field_completion(plan: &Plan) -> bool {
    use EventKind::{Change, Input};
    inputs(plan).any(|node| handles(plan, &node, Input) && handles(plan, &node, Change))
}

fn in_alert(plan: &Plan, selected: impl Fn(&NodesRow) -> bool) -> bool {
    let mut cache = ComponentCache::default();
    let mounts = Mounts::new(plan, &mut cache);

    plan.nodes.iter().enumerate().any(|(index, field)| {
        selected(&field)
            && std::iter::once(NodesId(index as u32))
                .chain(mounts.ancestors(&field))
                .any(|id| {
                    node_props(plan, &plan.node(id)).any(|row| {
                        row.id == PropId::AccessibilityRole as u16
                            && names_role(plan, row.expr, &["alertdialog"])
                    })
                })
    })
}

pub fn prompt_fields(plan: &Plan) -> bool {
    in_alert(plan, |node| node.node_type == NodeType::TextInput as u8)
}

fn is_default(plan: &Plan, node: &NodesRow) -> bool {
    node_props(plan, node)
        .any(|b| b.is_prop(PropId::ReturnPresses) && b.direct_text(plan) == Some("default"))
}

pub fn alert_default(plan: &Plan) -> bool {
    in_alert(plan, |node| is_default(plan, node))
}

pub fn header_default(plan: &Plan) -> bool {
    if plan.router.is_none() {
        return false;
    }
    let mut cache = ComponentCache::default();
    let mut selected = false;
    Mounts::new(plan, &mut cache).visit_child_sites(|child, parent, _| {
        if !selected && is_default(plan, &plan.node(child)) {
            let header = plan.node(parent);
            selected = is_header(plan, &header) && projects_bar(plan, &header);
        }
    });
    selected
}
