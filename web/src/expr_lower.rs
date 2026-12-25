//! The ways into the lowering: one value, every refusal of a value, or its finite leaves.
use super::*;

/// Code `code` as a script expression, or the statements of an action.
pub(crate) fn expr(plan: &Plan, code: Code) -> Checked<String> {
    lower(plan, code, &Scope::default())
}

/// Code `code` as script inside `scope`.
pub(crate) fn lower(plan: &Plan, code: Code, scope: &Scope) -> Checked<String> {
    lower_checked(plan, code, scope, None, &mut false, None).map(|v| v.js)
}

pub(crate) fn lower_with_literal_length_arms(
    plan: &Plan,
    code: Code,
    scope: &Scope,
) -> Checked<(String, bool)> {
    fn has_non_number(value: &Entry) -> Option<bool> {
        if let Some((_, yes, no)) = value.choice.as_deref() {
            return Some(has_non_number(yes)? | has_non_number(no)?);
        }
        let text = value.value.as_ref()?.as_str()?;
        let mut input = cssparser::ParserInput::new(text);
        let mut parser = cssparser::Parser::new(&mut input);
        Some(parser.expect_number().is_err() || !parser.is_exhausted())
    }

    let value = lower_checked(plan, code, scope, None, &mut false, None)?;
    // Bare numeric text already takes pixels through the numeric style writer.
    let literal_length_arms = value.choice.is_some() && has_non_number(&value) == Some(true);
    Ok((value.js, literal_length_arms))
}

/// Continue past refused values while retaining the compiled result shape.
#[derive(Debug)]
pub(crate) struct CollectedError {
    pub message: String,
    pub command_pc: Option<usize>,
}

pub(crate) fn collect(plan: &Plan, code: Code, scope: &Scope) -> (String, Vec<String>) {
    let (value, errors) = collect_with_sites(plan, code, scope);
    (
        value,
        errors.into_iter().map(|error| error.message).collect(),
    )
}

pub(crate) fn collect_with_sites(
    plan: &Plan,
    code: Code,
    scope: &Scope,
) -> (String, Vec<CollectedError>) {
    let mut errors = vec![];
    let value = match lower_checked(plan, code, scope, Some(&mut errors), &mut false, None) {
        Ok(value) => value.js,
        Err(why) => {
            errors.push(CollectedError {
                message: why,
                command_pc: None,
            });
            "undefined".into()
        }
    };
    (value, errors)
}

/// Map only the result's finite leaves, leaving its conditions in their original scopes.
/// The flag records whether lowering emitted a potentially throwing helper.
pub(crate) fn finite(
    plan: &Plan,
    code: Code,
    scope: &Scope,
    map: &mut impl FnMut(&Value) -> Checked<String>,
) -> Checked<(String, bool)> {
    finite_eval::finite_lower(plan, code, scope, map)
}
