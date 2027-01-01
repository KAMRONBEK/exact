//! Literal picker targets and incoming share routes.

use super::{CompileError, Manifest};
use contract_syntax::{Expr, File, Node, Span, Stmt};

/// Why the manifest's `share_target.action` cannot be delivered (LLP
/// 1133.024 D1): a share arrives as that location, so its path must be one
/// the app's routes match, as a route literal's must, by the router's own
/// rule. A browser navigates to the action as written (Web Share Target,
/// "Handling incoming shares"), and the router matches a path with a trailing
/// `/` to no pattern, so `/share/` is refused for a route `/share`, not
/// rewritten.
fn share_target_route(file: &File, manifest: &Manifest) -> Option<String> {
    let action = manifest.json.get("share_target")?.get("action")?.as_str()?;
    let table = file.routes.as_ref().map(contract_types::routes::table);
    let matches = |location: &str| {
        table
            .as_ref()
            .is_some_and(|t| t.matches_pattern(location).is_some())
    };
    if matches(action) {
        return None;
    }
    let patterns: Vec<&str> = file
        .routes
        .iter()
        .flat_map(|r| &r.rows)
        .filter(|r| !r.notfound)
        .map(|r| r.pattern.as_str())
        .collect();
    let routes = if patterns.is_empty() {
        "it declares none".to_owned()
    } else {
        patterns.join(", ")
    };
    let path = action.split(['?', '#']).next().unwrap_or("");
    let hint = match path.strip_suffix('/') {
        Some(bare) if !bare.is_empty() && matches(bare) => {
            format!("; a path ending in `/` matches no route, so write `{bare}`")
        }
        _ => String::new(),
    };
    Some(format!("share_target.action `{action}` matches none of the app's routes ({routes}): a share arrives as that location{hint}"))
}

pub(super) fn check_manifest(file: &File, manifest: &Manifest) -> Result<(), Vec<CompileError>> {
    let mut errors = missing_targets(file);
    if let Some(message) = share_target_route(file, manifest) {
        errors.push(CompileError {
            pass: "bake",
            id: "bake-share-target".into(),
            message,
            span: Span::default(),
            file: None,
            related: Box::new([]),
        });
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

// A literal target is provably absent only when no picker has a dynamic
// id. Conditional inputs can exist later; this checks declarations, not life.
fn missing_targets(file: &File) -> Vec<CompileError> {
    fn ids(nodes: &[Node], found: &mut Vec<String>, dynamic: &mut bool) {
        for node in nodes {
            match node {
                Node::Element {
                    tag,
                    attrs,
                    children,
                    ..
                } => {
                    let picker = matches!(
                        contract_syntax::input_control(tag, attrs),
                        Some("file" | "date" | "time" | "datetime-local" | "select")
                    ) || tag == "input" && attrs.iter().any(|a| {
                        a.name == "type" && matches!(&a.value, Expr::Str(s, _) if s.eq_ignore_ascii_case("color"))
                    });
                    if picker {
                        if let Some(id) = attrs.iter().find(|a| a.name == "id") {
                            match &id.value {
                                Expr::Str(id, _) => found.push(id.clone()),
                                _ => *dynamic = true,
                            }
                        }
                    }
                    ids(children, found, dynamic);
                }
                node => {
                    for list in node.child_lists() {
                        ids(list, found, dynamic);
                    }
                }
            }
        }
    }
    fn targets(body: &[Stmt], found: &[String], errors: &mut Vec<CompileError>) {
        for statement in body {
            match statement {
                Stmt::Command { name, args, span } if name == "showPicker" => {
                    if let Some(Expr::Str(id, _)) = args.first() {
                        if !found.contains(id) {
                            errors.push(CompileError { pass: "bake", id: "bake-picker-id".into(),
                                message: format!("showPicker(\"{id}\") names no picker. Give a file, date, time, datetime-local or color input or a select the id \"{id}\". Tests use testId separately."),
                                span: *span, file: None, related: Box::new([]) });
                        }
                    }
                }
                Stmt::If {
                    then, otherwise, ..
                } => {
                    targets(then, found, errors);
                    targets(otherwise, found, errors);
                }
                Stmt::Match { some, none, .. } => {
                    targets(&some.1, found, errors);
                    targets(none, found, errors);
                }
                Stmt::MatchArms { arms, .. } => {
                    for arm in arms {
                        targets(&arm.body, found, errors);
                    }
                }
                Stmt::Call { body, .. } => targets(body, found, errors),
                Stmt::Let { .. }
                | Stmt::Assign { .. }
                | Stmt::Command { .. }
                | Stmt::Send { .. }
                | Stmt::Refresh { .. }
                | Stmt::More { .. }
                | Stmt::Retry { .. } => {}
            }
        }
    }
    let (mut found, mut dynamic, mut errors) = (Vec::new(), false, Vec::new());
    for component in &file.components {
        ids(&component.view, &mut found, &mut dynamic);
    }
    if !dynamic {
        let stores = file.unowned_stores().map(|(_, store)| store);
        for component in file.components.iter().chain(stores) {
            for action in &component.actions {
                targets(&action.body, &found, &mut errors);
            }
        }
    }
    errors
}
