//! `requires="value-row"` keeps a row at the platform's title and value layout. A `header`
//! can require `navigation-bar` instead, which `warnings/required_header.rs` checks.
//! The compiler checks it and the plan carries nothing.

use super::cell::value_row;
use crate::{err, LowerError, Lowerer};
use contract_syntax::{Attr, Expr, Node};

pub(crate) const REQUIRES: &str = "requires";

impl Lowerer<'_> {
    /// `placed` says whether a grouped list lays this row out, and `native` whether the
    /// platform draws it as a button instead.
    pub(crate) fn check_required_row(
        &self,
        row: &Node,
        attrs: &[Attr],
        expanded: &[Attr],
        placed: bool,
        native: bool,
    ) -> Result<(), LowerError> {
        let Some(required) = attrs.iter().find(|a| a.name == REQUIRES) else {
            return Ok(());
        };
        let layout = match &required.value {
            Expr::Str(layout, _) => layout.as_str(),
            _ => "",
        };
        if matches!(row, Node::Element { tag, .. } if tag == "header") {
            if layout == "navigation-bar" {
                return Ok(());
            }
            return err(
                "lower-route-bar",
                "On a `header`, `requires` takes `\"navigation-bar\"`.",
                required.span,
            );
        }
        if layout != "value-row" {
            return err(
                "lower-grouped-list",
                "`requires` takes `\"value-row\"`, a title and a value as direct `text` children.",
                required.span,
            );
        }
        if !placed {
            return err(
                "lower-grouped-list",
                "Put `requires=\"value-row\"` on a row of a `list` with a grouped `listStyle`.",
                required.span,
            );
        }
        let refused = if native {
            Err((required.span, "the platform draws this button"))
        } else {
            value_row(&self.cx, row, expanded)
        };
        match refused {
            Ok(_) => Ok(()),
            Err((at, why)) => err(
                "lower-grouped-list",
                format!(
                    "This row requires `value-row`, but {why}. Change that or remove `requires`."
                ),
                at,
            ),
        }
    }
}
