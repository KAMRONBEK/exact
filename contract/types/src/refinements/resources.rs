//! What a resource asks with is held to each `where`, as a derive is.

use super::domain::{FactEnv, VarFact};
use super::eval::{scope_with, strip_typed};
use super::Checker;
use crate::{infer, Scope, Ty};
use contract_syntax::ast::BinOp;
use contract_syntax::{Component, Expr, ResourceDecl};

impl Checker<'_, '_> {
    /// Check each expression of `r`. A request is made only while its `when` holds.
    pub(super) fn check_resource(
        &mut self,
        r: &ResourceDecl,
        env: &FactEnv,
        scope: &Scope,
        c: &Component,
    ) {
        let mut env = env.clone();
        let mut scope = scope.clone();
        if let Some(gate) = &r.gate {
            self.check_expr(gate, &env, &scope, Some(c));
            self.narrow_gate(gate, &mut env, &scope, c);
        }
        for arg in r.placeholder.iter().flat_map(|p| &p.args) {
            self.check_expr(arg, &env, &scope, Some(c));
        }
        if let Some(each) = &r.each {
            self.check_expr(&each.list, &env, &scope, Some(c));
            let item = match infer(&each.list, &scope, &self.types.shapes) {
                Ok(Ty::List(item) | Ty::BoundedList(item, _)) => *item,
                _ => Ty::Unknown,
            };
            (env, scope) = with(&env, &scope, &each.item, item);
            if let Some(key) = &each.key {
                self.check_expr(key, &env, &scope, Some(c));
            }
        }
        if let Some(pages) = &r.pages {
            let token = self.types.shapes.page_cursor(pages).unwrap_or(Ty::Unknown);
            let cursor = Ty::Option(Box::new(token));
            let page = match scope.lookup(&r.name) {
                Some((_, Ty::BoundedList(page, _))) => (**page).clone(),
                _ => Ty::Unknown,
            };
            let (mut next_env, mut next_scope) = with(&env, &scope, &pages.page, page);
            if let Some(prev) = &pages.prev {
                (next_env, next_scope) = with(&next_env, &next_scope, prev, cursor.clone());
            }
            self.check_expr(&pages.next, &next_env, &next_scope, Some(c));
            (env, scope) = with(&env, &scope, &pages.cursor, cursor);
        }
        for arg in &r.args {
            self.check_expr(arg, &env, &scope, Some(c));
        }
    }

    /// What holds while `gate` does. A status call moves the condition into a derive.
    fn narrow_gate(&self, gate: &Expr, env: &mut FactEnv, scope: &Scope, c: &Component) {
        match strip_typed(gate) {
            Expr::Binary(BinOp::And, a, b, _) => {
                self.narrow_gate(a, env, scope, c);
                self.narrow_gate(b, env, scope, c);
            }
            Expr::Ident(name, _) if name.starts_with("__gate_") => {
                if let Some(moved) = c.derives.iter().find(|d| d.name == *name) {
                    *env = self.narrow_true(&moved.expr, env, scope);
                }
            }
            other => *env = self.narrow_true(other, env, scope),
        }
    }
}

fn with(env: &FactEnv, scope: &Scope, name: &str, ty: Ty) -> (FactEnv, Scope) {
    let mut env = env.clone();
    env.insert(name.to_owned(), VarFact::from_ty(&ty));
    (env, scope_with(scope, name, ty))
}
