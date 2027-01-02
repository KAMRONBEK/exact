//! The refusal of a component whose task has no frame to own it.

use crate::{components_frames, LowerError};
use contract_syntax::{Component, File, Node, Span};
use std::collections::BTreeMap;

pub(crate) fn refused(file: &File, uses: &BTreeMap<String, Span>) -> Vec<LowerError> {
    let refusal = |c: &Component| {
        let &span = uses.get(&c.name)?;
        let steps = c.frame_task_steps();
        let name = c.declared_name();
        let timer = c
            .tasks
            .iter()
            .find(|t| !t.options.is_empty())
            .unwrap_or(&c.tasks[0]);
        let task = &timer.name;
        if !steps.is_empty() {
            let rule = format!("`{name}` owns task `{task}`. To run tasks in this call, {steps}.");
            return Some(LowerError {
                id: "syntax-child-request-place",
                message: file.misplaced(
                    c,
                    task,
                    rule,
                    " Otherwise move the task to the parent and pass the value as a prop.",
                ),
                span,
            });
        }
        let remedy = if components_frames::placed_role(c) {
            "Move `role` from the component to an element around this use, or move"
        } else if alone(file, span) {
            "Put the call inside an element such as `column:`, or move"
        } else {
            "Move"
        };
        let rule = format!("`{name}` owns task `{task}`. This use cannot keep a component frame. {remedy} the task to the parent and pass the value as a prop.");
        Some(LowerError {
            id: "syntax-child-request-place",
            message: file.misplaced(c, task, rule, ""),
            span,
        })
    };
    file.components.iter().filter_map(refusal).collect()
}

/// Whether the call at `span` is all that its component draws, so no element there can hold
/// a frame.
fn alone(file: &File, span: Span) -> bool {
    let only = |c: &Component| matches!(c.view.as_slice(), [Node::Use { span: call, .. }] if *call == span);
    file.components.iter().any(only)
}
