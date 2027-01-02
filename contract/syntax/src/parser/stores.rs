//! `store Name(params):` and `store alias = Name(args)` (LLP 1035.005.004).

use super::*;
use crate::stores::StoreUse;

impl Parser<'_> {
    fn word(&self, at: usize) -> Option<&str> {
        match self.tokens.get(at).map(|t| &t.kind) {
            Some(TokenKind::Ident(w)) => Some(w.as_ref()),
            _ => None,
        }
    }

    /// Whether the token at `at` begins a line.
    fn begins_line(&self, at: usize) -> bool {
        let before = at.checked_sub(1).map(|at| &self.tokens[at].kind);
        matches!(
            before,
            None | Some(
                TokenKind::Newline | TokenKind::Indent | TokenKind::Dedent | TokenKind::Punct(";")
            )
        )
    }

    /// Find the types and the stores of the file, which can stand below the components, and the
    /// names that it takes from other files.
    pub(super) fn scan_declared_types(&mut self) {
        let mut depth = 0usize;
        for at in 0..self.tokens.len() {
            match &self.tokens[at].kind {
                TokenKind::Indent => depth += 1,
                TokenKind::Dedent => depth = depth.saturating_sub(1),
                TokenKind::Ident(w) if depth == 0 => {
                    let store = w == "store";
                    if store || w == "type" || w == "enum" {
                        if let Some(name) = self.word(at + 1).map(str::to_owned) {
                            self.declared_types.insert(name, store);
                        }
                    }
                    if w == "use" && self.begins_line(at) {
                        let line = self.tokens[at + 1..].iter().map(|token| &token.kind);
                        let line = line.take_while(|kind| **kind != TokenKind::Newline);
                        self.used_names.extend(line.filter_map(|kind| match kind {
                            TokenKind::Ident(name) => Some(name.clone().into_owned()),
                            _ => None,
                        }));
                    }
                }
                _ => {}
            }
        }
    }

    /// Find the stores of the component that starts here. A call through a store can stand above
    /// the line that names the store.
    pub(super) fn scan_stores(&mut self) {
        let mut inject = false;
        let mut depth = 0usize;
        for at in self.pos..self.tokens.len() {
            let punct = |n: usize, p: &str| matches!(self.tokens.get(at + n).map(|t| &t.kind), Some(TokenKind::Punct(q)) if *q == p);
            match &self.tokens[at].kind {
                TokenKind::Indent => depth += 1,
                TokenKind::Dedent => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return;
                    }
                }
                // A section or a member of the component's body.
                TokenKind::Ident(w) if depth == 1 && self.begins_line(at) => {
                    inject = w == "inject";
                    if w == "store" && punct(2, "=") {
                        if let Some(alias) = self.word(at + 1).map(str::to_owned) {
                            self.store_aliases.insert(alias, true);
                        }
                    }
                }
                TokenKind::Ident(name) if inject && punct(1, ":") => {
                    let Some(ty) = self.word(at + 2) else {
                        continue;
                    };
                    let store = self.declared_types.get(ty).copied();
                    // A name in lower case that the file does not bring in is a type such as
                    // `string`.
                    let unknown = ty.starts_with(|c: char| c.is_ascii_uppercase())
                        || self.used_names.contains(ty);
                    if store.unwrap_or(unknown) {
                        let name = name.clone().into_owned();
                        self.store_aliases.insert(name, store.is_some());
                    }
                }
                _ => {}
            }
        }
    }

    /// Whether `name` can be a store here, and then whether it is known to be one. A members
    /// block does not see the component's `store` lines.
    fn store_here(&self, name: &str) -> Option<bool> {
        let known = self.store_aliases.get(name).copied();
        let known = known.or(self.in_block.then_some(false));
        known.filter(|known| *known || self.other_stores)
    }

    /// Whether `name` can be a store here.
    pub(super) fn reads_store(&self, name: &str) -> bool {
        self.store_here(name).is_some()
    }

    /// `store alias = Name(args)`.
    pub(super) fn store_line(&mut self, c: &Component, block: bool) -> R<StoreUse> {
        let span = self.bump();
        if block {
            return Err(SyntaxError {
                id: "syntax-members-section",
                message:
                    "write the `store` line in the component's own body, beside its `members` line"
                        .into(),
                span,
            });
        }
        let alias = self.named_ident(span)?;
        self.expect_punct("=")?;
        let named = self.peek().span;
        let store = self.source_ident(span)?;
        self.expect_punct("(")?;
        let args = self.call_args()?;
        self.newline()?;
        Ok(StoreUse {
            alias,
            store,
            args,
            at: crate::members::Splice::after(c),
            below: c.members.lines.len(),
            named,
            span,
        })
    }

    /// Why the line that begins with `word` cannot stand in a store.
    pub(super) fn store_section(&self, word: &str) -> Option<SyntaxError> {
        let instead = match word {
            "state" | "derive" | "query" | "resource" | "mutation" | "action" | "members"
            | "task" | "inject" | "store"
            // Refused once the members of every file are together.
            | "sequence" => return None,
            "view" | "fragment" | "chrome" | "parts" => {
                "Write a component that takes the store with `inject:`"
            }
            "props" | "in" | "params" => {
                "Write its inputs in parentheses after its name, as in `store Order(id: string):`"
            }
            "event" | "in-out" | "out" | "slot" | "bind" | "report" => {
                "Write it in the component that reads the store"
            }
            "provide" => "Provide the store from the component that owns it",
            "collect" => "Write it in the root component",
            "tool" => {
                "Write the tool in the root component, with an action there that calls the store's"
            }
            "requires" | "always" | "after" | "never" => {
                "Write the condition in the component that owns the store"
            }
            _ => return None,
        };
        Some(SyntaxError {
            id: "syntax-store-member",
            message: format!("a store cannot have `{word}`. {instead}"),
            span: self.peek().span,
        })
    }

    /// Refuse a statement or clause that changes a store's member from outside it.
    pub(super) fn not_of_a_store(&self, alias: &str, word: &str) -> R<()> {
        let Some(known) = self.store_here(alias).filter(|_| self.at_punct(".")) else {
            return Ok(());
        };
        let TokenKind::Ident(member) = self.peek2() else {
            return Ok(());
        };
        Err(crate::stores::outside(
            &format!("{word} {alias}.{member}"),
            alias,
            known,
            self.peek().span,
        ))
    }

    /// What `refreshes` names: a resource, or one of a store as `alias.member`.
    pub(super) fn refreshed_resource(&mut self, name: (String, Span)) -> R<(String, Span)> {
        if !self.at_punct(".") || !self.reads_store(&name.0) {
            return Ok(name);
        }
        self.bump();
        let (member, span) = self.ident()?;
        self.store_called = true;
        Ok((format!("{}.{member}", name.0), span))
    }

    /// The name that `alias.member(…)` calls, in an action.
    pub(super) fn store_call(&mut self, alias: &str) -> R<String> {
        self.bump();
        let (member, span) = self.ident()?;
        if self.at_punct("=") {
            let written = format!("{alias}.{member} = …");
            let known = self.store_here(alias) == Some(true);
            return Err(crate::stores::outside(&written, alias, known, span));
        }
        self.store_called = true;
        Ok(format!("{alias}.{member}"))
    }

    /// Record each `api` that a store could be taken for.
    pub(super) fn store_names_taken(&self, file: &mut File) {
        if self.store_called {
            file.names.vnext_mut().store_calls = true;
        }
        let Some(vnext) = file.names.vnext() else {
            return;
        };
        let apis: std::collections::BTreeSet<_> =
            vnext.api_aliases.keys().map(|(api, _)| api).collect();
        for c in &mut file.components {
            let owned = c.stores.owned.iter().map(|s| &s.alias);
            let names = owned.chain(c.injects.iter().map(|p| &p.name));
            c.stores.apis = names.filter(|name| apis.contains(name)).cloned().collect();
        }
    }
}
