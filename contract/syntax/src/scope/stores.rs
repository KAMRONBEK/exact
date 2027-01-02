//! Names each read of a store's member by the alias it is read through (LLP 1035.005.004 D2).
use super::*;
use crate::stores::Reads;

/// Name the reads of every store that [`crate::stores::lift`] found.
pub(crate) fn read_stores(file: &mut File, reads: &mut Reads) -> R {
    let scope = Scope::default();
    let mut r = Rewriter::new(&scope, None);
    r.stores = Some(reads);
    walk(file, r)
}

/// Collect what the component at `index` reads of the stores that it injects, after its outcomes
/// are written out. Each status becomes the name of an inject.
pub(crate) fn collect_store_reads(file: &mut File, index: usize, reads: &mut Reads) -> R {
    let scope = Scope::default();
    let mut r = Rewriter::new(&scope, None);
    r.stores = Some(reads);
    let c = &mut file.components[index];
    let name = c.name.clone();
    r.enter_stores(Some(&name));
    r.component(c, true, file.names.vnext.as_deref_mut(), &name)
}

impl Rewriter<'_> {
    /// Read the stores of `component`, and return their aliases, to be bound outside a component.
    pub(super) fn enter_stores(&mut self, component: Option<&str>) -> Vec<String> {
        let reads = self.stores.as_deref_mut();
        reads.map_or_else(Vec::new, |reads| reads.enter(component))
    }

    /// An inject's type can be a store that this file names.
    pub(super) fn store_type(&self, p: &mut Param) -> R {
        if let Some(TypeExpr::Named(name, span)) = &mut p.ty {
            if self.scope.get(Kind::Call, name).is_none()
                && !self.scope.builtin_types.contains(name.as_str())
                && (self.scope.get(Kind::Component, name).is_some()
                    || self.scope.elsewhere(Kind::Call, name).is_none())
            {
                return self.scope.rename(Kind::Component, name, *span);
            }
        }
        Ok(())
    }

    /// The store that `name` is here.
    fn store(&self, name: &str) -> Option<&Reads> {
        let bound = self.bound.get(name).copied().unwrap_or(0);
        self.stores
            .as_deref()
            .filter(|reads| reads.is_store(name, bound))
    }

    /// Whether `e` read a store, and was named or recorded.
    pub(super) fn store_read(&mut self, e: &mut Expr) -> Result<bool, SyntaxError> {
        if self.stores.as_deref().is_some_and(Reads::collects) {
            return self.collect(e);
        }
        match e {
            Expr::Member(of, member, span) => {
                let Expr::Ident(alias, _) = &**of else {
                    return Ok(false);
                };
                let Some(reads) = self.store(alias) else {
                    return Ok(false);
                };
                *e = Expr::Ident(reads.member(alias, member, false, *span)?, *span);
                Ok(true)
            }
            Expr::Call(name, args, span) => {
                if self.called_store(name, *span)? {
                    self.exprs(args)?;
                    return Ok(true);
                }
                Ok(false)
            }
            Expr::Ident(alias, span) => match self.store(alias) {
                Some(reads) => reads.whole(alias, *span).map(|()| true),
                None => Ok(false),
            },
            _ => Ok(false),
        }
    }

    /// Whether `name(…)` calls an action of a store.
    fn called_store(&self, name: &str, span: Span) -> Result<bool, SyntaxError> {
        // A hyphen is in the tag of a module's view, whose commands are written alike.
        let Some((alias, member)) = name.split_once('.').filter(|(a, _)| !a.contains('-')) else {
            return Ok(false);
        };
        match self.store(alias) {
            Some(reads) => reads.member(alias, member, true, span).map(|_| true),
            None if (self.stores.as_deref()).is_some_and(|r| r.imported.contains(alias)) => {
                Ok(false)
            }
            None => Err(SyntaxError {
                id: "syntax-method-call",
                message: format!(
                    "`.{member}(…)` is a method call: {}",
                    crate::idioms::method_fix(member)
                ),
                span,
            }),
        }
    }

    pub(super) fn store_command(&mut self, name: &mut String, span: Span) -> R {
        let reads = self.stores.as_deref_mut().expect("the caller has stores");
        if reads.collects() {
            reads.record(name, None);
            return Ok(());
        }
        self.called_store(name, span).map(|_| ())
    }

    /// A `match` on a store's resource or mutation reads its status.
    pub(super) fn store_outcome(&mut self, name: &str) {
        if let Some(reads) = self.stores.as_deref_mut() {
            reads.record(name, Some("pending"));
        }
    }

    /// A mutation can refresh a store's resource: its owner asks again, as the store would.
    pub(super) fn store_refreshes(&mut self, refreshes: &[(String, Span)]) -> R {
        for (name, span) in refreshes {
            let reads = self.stores.as_deref_mut().expect("the caller has stores");
            if reads.collects() {
                reads.record(name, None);
            } else if let Some((alias, member)) = name.split_once('.') {
                if let Some(reads) = self.store(alias) {
                    reads.refreshed(alias, member, *span)?;
                }
            }
        }
        Ok(())
    }

    /// Refuse `bind=desk.draft`.
    pub(super) fn store_binding(&self, attrs: &[Attr]) -> R {
        if self.stores.is_none() {
            return Ok(());
        }
        for a in attrs.iter().filter(|a| a.name == "bind") {
            let mut value = &a.value;
            while let Expr::Member(of, member, span) = value {
                if let Expr::Ident(alias, _) = &**of {
                    if let Some(reads) = self.store(alias) {
                        return Err(reads.bound(alias, member, *span));
                    }
                }
                value = of;
            }
        }
        Ok(())
    }

    fn collect(&mut self, e: &mut Expr) -> Result<bool, SyntaxError> {
        let reads = self.stores.as_deref_mut().expect("the caller has stores");
        match e {
            Expr::Ident(name, _) => {
                let recorded = reads.record(name, None);
                let found = recorded.is_some();
                if let Some(recorded) = recorded {
                    *name = recorded;
                }
                Ok(found)
            }
            Expr::Call(call, args, span) => {
                let status = STATUS_CALLS.iter().find(|c| **c == call.as_str()).copied();
                if let (Some(status), [Expr::Ident(target, _), rest @ ..]) =
                    (status, args.as_slice())
                {
                    if let Some(name) = reads.record(target, Some(status)) {
                        if !rest.is_empty() {
                            return Err(SyntaxError {
                                id: "syntax-store-access",
                                message: format!(
                                    "`{status}({target}, …)` asks for one key, which only the store can do. Give the store a `derive` that asks it, and read that here"
                                ),
                                span: *span,
                            });
                        }
                        *e = Expr::Ident(name, *span);
                        return Ok(true);
                    }
                    return Ok(false);
                }
                reads.record(call, None);
                Ok(false)
            }
            _ => Ok(false),
        }
    }
}
