//! The properties of form controls, sliders and pickers that a host links separately.
use super::*;
use alloc::collections::BTreeSet;
use exact_plan::NodesId;

/// Whether a select presents its options on an inline wheel.
pub fn select_wheel(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::SelectWheel)
}

/// Whether a range can show its track without a thumb.
pub fn slider_thumbless(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::SliderThumbless)
}

/// Whether an element limits the text size of what it holds.
pub fn text_size_limit(plan: &Plan) -> bool {
    plan.bindings
        .unique_iter()
        .any(|b| b.is_style(vocab::StyleId::MaxTextSize))
}

/// A line that a parent draws can differ from its children's even without an explicit
/// colour or offset. A leaf's plain line stays with the font.
pub fn decorates_children(plan: &Plan) -> bool {
    plan.nodes
        .iter()
        .filter_map(|node| node.parent)
        .chain(sites::mount_parents(plan))
        .any(|id| {
            node_bindings(plan, &plan.node(id)).any(|b| {
                b.is_style(vocab::StyleId::TextDecorationLine)
                    && any_word(plan, &b, |word| {
                        word.split_ascii_whitespace()
                            .any(|s| matches!(s, "underline" | "line-through"))
                    })
            })
        })
}

/// Whether the label needs its own outline or decoration ink.
pub fn decoration_ink(plan: &Plan) -> bool {
    use vocab::StyleId::{
        TextDecorationColor, TextStrokeColor, TextStrokeWidth, TextUnderlineOffset,
    };
    plan.bindings.unique_iter().any(|b| {
        matches!(
            b.style_id(),
            Some(TextDecorationColor | TextUnderlineOffset | TextStrokeWidth | TextStrokeColor)
        )
    }) || decorates_children(plan)
}

/// Whether a slider limits selection independently of its track.
pub fn slider_limits(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::EnabledMin)
        || binds_property(plan, crate::vocab::PropId::EnabledMax)
}

/// Whether a slider's fill starts at a neutral value.
pub fn slider_neutral(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::NeutralValue)
}

/// Whether the app presents several days in an inline calendar.
pub fn multiple_dates(plan: &Plan) -> bool {
    multiple_control(plan, exact_core::layout_seam::LayoutKind::Date)
}

/// Whether a search field has removable options.
pub fn search_tokens(plan: &Plan) -> bool {
    multiple_control(plan, exact_core::layout_seam::LayoutKind::Select)
}

fn multiple_control(plan: &Plan, kind: exact_core::layout_seam::LayoutKind) -> bool {
    plan.nodes.iter().any(|n| {
        n.bindings
            .iter()
            .any(|id| plan.binding(id).is_prop(crate::vocab::PropId::Multiple))
            && sites::form_control(plan, &n) == Some(kind)
    })
}

/// Whether a file input can take a whole folder.
pub fn folder_input(plan: &Plan) -> bool {
    plan.nodes.iter().any(|node| takes_folder(plan, &node))
}

/// Whether `node` is a file input that can take a whole folder.
pub fn takes_folder(plan: &Plan, node: &exact_plan::NodesRow) -> bool {
    file_input(plan, node)
        && node_bindings(plan, node).any(|b| {
            b.is_prop(crate::vocab::PropId::Webkitdirectory)
                && exact_plan::bytecode::can_be_true(&plan.code_at(b.expr))
        })
}

/// Whether a file input has an `accept` that the app computes.
pub fn computed_accept(plan: &Plan) -> bool {
    plan.bindings.unique_iter().any(|b| {
        b.is_prop(crate::vocab::PropId::Accept)
            && exact_plan::bytecode::computes_string(&plan.code_at(b.expr))
    })
}

/// Whether `accept` can be `image/*` or `video/*` alone, which selects the system photo picker.
/// AppKit opens files for a `literal`, because a Mac keeps pictures in folders.
/// A string used to test a condition says nothing about the files offered.
pub fn photo_input(plan: &Plan, node: &exact_plan::NodesRow, literal: bool) -> bool {
    use crate::vocab::PropId;
    use exact_plan::{bytecode, Opcode, StrId};
    let media = |token: &str| {
        let token = token.trim();
        token.eq_ignore_ascii_case("image/*") || token.eq_ignore_ascii_case("video/*")
    };
    let mut photo = false;
    for binding in node_bindings(plan, node) {
        if binding.is_prop(PropId::Webkitdirectory)
            && plan.code_at(binding.expr) == [Opcode::Bool as u8, 1, Opcode::Return as u8]
        {
            return false;
        }
        if !binding.is_prop(PropId::Accept) {
            continue;
        }
        if let Some(text) = binding.direct_text(plan) {
            photo |= literal && media(text);
        } else {
            let code = plan.code_at(binding.expr);
            let mut ops = bytecode::instructions(&code).flatten().peekable();
            while let Some(op) = ops.next() {
                if op.op == Opcode::Str {
                    photo |= media(plan.str(StrId(op.args[0] as u32)))
                        && ops.peek().is_some_and(|next| {
                            bytecode::returns_value(&code, next.pc) == Some(true)
                        });
                }
            }
        }
    }
    photo
}

pub fn photo_inputs(plan: &Plan, literal: bool) -> bool {
    file_inputs(plan).any(|id| photo_input(plan, &plan.node(id), literal))
}

/// Whether a date picker limits selection to the listed days.
pub fn list_only(plan: &Plan) -> bool {
    binds_property(plan, crate::vocab::PropId::ListOnly)
}

/// The control that presents a datalist.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SuggestionKind {
    Range,
    Text,
    Date,
    Picker,
}

pub fn suggests(plan: &Plan, kind: SuggestionKind) -> bool {
    use crate::vocab::PropId;
    use exact_core::layout_seam::LayoutKind;
    plan.nodes.iter().any(|n| {
        if !n
            .bindings
            .iter()
            .any(|id| plan.binding(id).is_prop(PropId::List))
        {
            return false;
        }
        let presenter = match sites::form_control(plan, &n) {
            Some(LayoutKind::Range) => SuggestionKind::Range,
            Some(LayoutKind::Date) => SuggestionKind::Date,
            _ if n.node_type == exact_schema::NodeType::Control as u8
                || literal_text(plan, &n, PropId::Type)
                    .is_some_and(|v| v.eq_ignore_ascii_case("color")) =>
            {
                SuggestionKind::Picker
            }
            _ => SuggestionKind::Text,
        };
        presenter == kind
    })
}

/// A limit can reach a control on the control itself or through any of its mounts.
pub fn control_limits(
    plan: &Plan,
    mounts: &Mounts<'_>,
    measured: impl Fn(usize, &exact_plan::NodesRow) -> bool,
) -> BTreeSet<u8> {
    use exact_schema::MaxTextSize;
    let mut limits = BTreeSet::new();
    let limit = exact_schema::StyleId::MaxTextSize;
    if !plan.bindings.unique_iter().any(|b| b.is_style(limit)) {
        return limits;
    }
    let mut owners = BTreeSet::new();
    for (i, node) in plan.nodes.iter().enumerate() {
        if measured(i, &node) {
            owners.insert(NodesId(i as u32));
            owners.extend(mounts.ancestors(&node));
        }
    }
    let bindings = owners
        .into_iter()
        .flat_map(|id| node_bindings(plan, &plan.node(id)));
    for binding in bindings.filter(|b| b.is_style(limit)) {
        let closed = closed_string_words(plan, &binding, |word| {
            let mut include = |name: &str| {
                limits.extend(MaxTextSize::from_name(name).map(|size| size as u8));
            };
            if let Some(token) = theme::entry(plan, word) {
                include(plan.str(token.value));
                for index in 0..token.slices.len {
                    include(
                        plan.str(plan.theme_slices[(token.slices.start + index) as usize].value),
                    );
                }
            } else {
                include(word);
            }
        });
        if !closed {
            limits.extend(MaxTextSize::ALL.map(|size| size as u8));
        }
    }
    limits.remove(&0);
    limits
}

#[cfg(all(exact_date_metrics, not(exact_core_no_std)))]
pub(crate) fn check_date_limits(before: &Plan, after: &Plan) -> Result<(), String> {
    let limits = |plan: &Plan| {
        let mut cache = Default::default();
        let mounts = Mounts::new(plan, &mut cache);
        control_limits(plan, &mounts, |_, node| {
            sites::control_box(plan, node) == Some(exact_core::layout_seam::LayoutKind::Date)
        })
    };
    if text_size_limit(before) && limits(before) != limits(after) {
        return Err("Reopen the session to measure dates at the new text size limit.".into());
    }
    Ok(())
}
