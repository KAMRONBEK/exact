//! Admission for the stateless kept-secret import (LLP 1172.009.000 D2).
use crate::locals::binding;
use oxc_ast::{ast::*, AstKind};
use oxc_semantic::SemanticBuilder;
use oxc_span::{GetSpan, Span};
use std::collections::BTreeSet;

pub const IMPORT: &str = "exact:secrets";

/// A reserved name remains available to the account door under its own grant.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reservations {
    pub auth: Option<String>,
    pub headers: BTreeSet<String>,
}

impl Reservations {
    fn refusal(&self, name: &str, lines: &[String]) -> Option<(&'static str, &'static str)> {
        if self.headers.contains(name) {
            return Some(("secret-name-header", "reserved by a request header"));
        }
        if self.auth.as_deref() == Some(name) {
            return Some(("secret-name-auth", "reserved by app.json auth.secret"));
        }
        for line in lines {
            let mut words = line.split_whitespace();
            let kind = words.next();
            if words.next() == Some(name) {
                return (kind != Some("secret.keep"))
                    .then_some(("secret-name-held", "held for one launch by secret.hold"));
            }
        }
        Some(("secret-name-missing", "missing a secret.keep grant"))
    }

    /// Only eligible lines may cross into the signed artifact.
    pub fn admit(
        &self,
        lines: &[String],
        program: &Program<'_>,
        site: Span,
    ) -> Result<Vec<String>, (&'static str, String, Span)> {
        let kept = self
            .eligible(lines)
            .map_err(|why| ("contract-ts-grants", why, site))?;
        for (name, at) in literal_calls(program) {
            if let Some((id, reason)) = self.refusal(&name, lines) {
                let message = format!(
                    "`{name}` is {reason}. Use a separate name with its own `secret.keep` grant."
                );
                return Err((id, message, at));
            }
        }
        if kept.is_empty() {
            return Err((
                "contract-ts-grants",
                "Declare a separate `secret.keep` name for `exact:secrets` in app.ts.".into(),
                site,
            ));
        }
        Ok(kept)
    }

    fn eligible(&self, lines: &[String]) -> Result<Vec<String>, String> {
        let mut names = BTreeSet::new();
        let mut kept = Vec::new();
        for line in lines {
            let mut words = line.split_whitespace();
            let kind = words.next();
            if kind == Some("secret.hold") {
                exact_grants::process::validate(line)?;
            } else {
                exact_grants::GrantSet::parse(line)?;
            }
            let name = words.next().ok_or("Give each secret grant a name.")?;
            if !names.insert(name) {
                return Err(format!("Declare only one secret grant for `{name}`."));
            }
            if kind == Some("secret.keep")
                && !self.headers.contains(name)
                && self.auth.as_deref() != Some(name)
            {
                kept.push(line.clone());
            }
        }
        Ok(kept)
    }
}

/// Follow the imported symbol so a shadowing parameter cannot trigger a refusal.
fn literal_calls<'a>(program: &'a Program<'a>) -> Vec<(String, Span)> {
    let built = SemanticBuilder::new().with_build_nodes(true).build(program);
    let sem = &built.semantic;
    let mut functions = Vec::new();
    let mut namespaces = Vec::new();
    for stmt in &program.body {
        let Statement::ImportDeclaration(import) = stmt else {
            continue;
        };
        if import.source.value.as_str() != Some(IMPORT) || import.import_kind.is_type() {
            continue;
        }
        for spec in import.specifiers.iter().flatten() {
            match spec {
                ImportDeclarationSpecifier::ImportSpecifier(row) if !row.import_kind.is_type() => {
                    functions.extend(row.local.symbol_id.get())
                }
                ImportDeclarationSpecifier::ImportNamespaceSpecifier(row) => {
                    namespaces.extend(row.local.symbol_id.get())
                }
                _ => {}
            }
        }
    }
    sem.nodes()
        .iter()
        .filter_map(|node| {
            let AstKind::CallExpression(call) = node.kind() else {
                return None;
            };
            let callee = call.callee.get_inner_expression();
            let imported = if let Some(member) = callee.as_member_expression() {
                namespaces.contains(&binding(sem, member.object())?)
            } else {
                functions.contains(&binding(sem, callee)?)
            };
            if !imported {
                return None;
            }
            let arg = call
                .arguments
                .first()?
                .as_expression()?
                .get_inner_expression();
            let name = match arg {
                Expression::StringLiteral(s) => s.value.as_str()?,
                Expression::TemplateLiteral(t) if t.expressions.is_empty() => {
                    t.quasis.first()?.value.cooked.as_ref()?.as_str()?
                }
                _ => return None,
            };
            Some((name.to_owned(), arg.span()))
        })
        .collect()
}
