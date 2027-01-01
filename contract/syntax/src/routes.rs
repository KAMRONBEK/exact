//! @ref LLP 1038 D2/D3, LLP 1209 D2 — indentation is parentage; declarative typed route syntax,
//! route-scoped typed query params, static redirects, and synchronous `when ... else redirect` guards.

use super::*;
use std::collections::{BTreeMap, BTreeSet};

/// What follows a refusal of a line that is no route.
const FORM: &str = "as in\n  routes nav:\n    list \"/\" List\n    item \"/items/:id\" Item";

const PRESENTATIONS: [&str; 6] = [
    "peer",
    "modal",
    "fullscreen",
    "modal-on-compact",
    "modalOnCompact",
    "inspector",
];

enum Line {
    Fragment(String, Span, Vec<Line>),
    Call(String, Span),
    Route(Box<RouteDecl>, Vec<Line>),
    Redirect(RouteRedirectDecl),
}

#[derive(Default)]
struct Expansion<'a> {
    fragments: BTreeMap<&'a str, (Span, &'a [Line], Vec<Span>)>,
    unused_rows: Vec<RouteDecl>,
    active: Vec<&'a str>,
    checked: BTreeSet<&'a str>,
    rows: Vec<RouteDecl>,
    redirects: Vec<RouteRedirectDecl>,
}

impl<'a> Expansion<'a> {
    // Check each body once, including unused fragments. A call may precede its declaration.
    fn check(&mut self, lines: &'a [Line], mount: Option<Span>, depth: usize) -> R<()> {
        for line in lines {
            match line {
                Line::Route(row, children) => {
                    if !self.active.is_empty() {
                        if row.tab
                            || row.notfound
                            || row.pattern.starts_with('/')
                            || row.pattern.is_empty()
                        {
                            let at = mount
                                .map(|s| format!(" mounted at {s}"))
                                .unwrap_or_default();
                            return Err(syntax_err(
                                "syntax-expected",
                                format!("use a relative child pattern in the fragment{at}"),
                                row.span,
                            ));
                        }
                        if mount.is_none() {
                            self.unused_rows.push((**row).clone());
                        }
                    }
                    self.check(children, mount, depth + 1)?;
                }
                Line::Call(name, span) => {
                    let Some((decl, body, calls)) = self.fragments.get_mut(name.as_str()) else {
                        return Err(syntax_err(
                            "syntax-expected",
                            format!("declare `fragment {name}():` in this routes block"),
                            *span,
                        ));
                    };
                    calls.push(*span);
                    if self.checked.contains(name.as_str()) {
                        continue;
                    }
                    let body = *body;
                    if self.active.contains(&name.as_str()) {
                        let at = mount
                            .map(|s| format!(" and mounted at {s}"))
                            .unwrap_or_default();
                        return Err(syntax_err(
                            "syntax-fragment-cycle",
                            format!("remove the recursive call to `{name}` declared at {decl}{at}"),
                            *span,
                        ));
                    }
                    if depth >= MAX_TREE_DEPTH {
                        return Err(syntax_err(
                            "syntax-expected",
                            "shorten the chain of route fragments",
                            *span,
                        ));
                    }
                    let mount = if self.active.is_empty() {
                        Some(*span)
                    } else {
                        mount
                    };
                    self.active.push(name);
                    self.check(body, mount, depth + 1)?;
                    self.active.pop();
                    self.checked.insert(name);
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn append(
        &mut self,
        lines: &'a [Line],
        parent: Option<usize>,
        mount: Option<Span>,
        depth: usize,
    ) -> R<()> {
        for line in lines {
            match line {
                Line::Fragment(..) => continue,
                Line::Redirect(r) => self.redirects.push(r.clone()),
                Line::Call(name, span) => {
                    let (_, body, _) = self.fragments[name.as_str()];
                    if depth >= MAX_TREE_DEPTH {
                        return Err(syntax_err("syntax-expected", "reduce route nesting", *span));
                    }
                    self.append(body, parent, mount.or(Some(*span)), depth + 1)?;
                }
                Line::Route(row, children) => {
                    let mut row = (**row).clone();
                    row.parent = parent;
                    row.mount = mount;
                    if let (Some(at), Some(index)) = (mount, parent) {
                        let base = &self.rows[index];
                        if base.notfound {
                            return Err(syntax_err(
                                "syntax-expected",
                                format!("mount the fragment at {at} under a named route"),
                                row.span,
                            ));
                        }
                        // A short, acyclic sequence of repeated calls can double the table at every level.
                        if self.rows.len() >= 8192 {
                            return Err(syntax_err("syntax-expected", format!("reduce the fragment at {at} to keep the route table within 8192 rows"), row.span));
                        }
                        row.name = format!("{}.{}", base.name, row.name);
                        row.pattern =
                            format!("{}/{}", base.pattern.trim_end_matches('/'), row.pattern);
                        row.path_params
                            .splice(..0, base.path_params.iter().cloned());
                    }
                    let index = self.rows.len();
                    self.rows.push(row);
                    self.append(children, Some(index), mount, depth + 1)?;
                }
            }
        }
        Ok(())
    }
}

fn syntax_err(id: &'static str, message: impl Into<String>, span: Span) -> SyntaxError {
    SyntaxError {
        id,
        message: message.into(),
        span,
    }
}

fn parse_param_kind(name: &str) -> RouteParamKindAst {
    match name {
        "string" => RouteParamKindAst::Text,
        "uint" => RouteParamKindAst::SafeUint,
        "int" => RouteParamKindAst::SafeInt,
        "bool" => RouteParamKindAst::Bool,
        other => RouteParamKindAst::Enum(other.to_owned()),
    }
}

/// Split inline `:name: type` annotations out of a quoted route pattern string
/// (e.g. `"/notes/:id: uint"` -> `("/notes/:id", [RoutePathParamDecl { name: "id", kind: SafeUint }])`).
fn normalize_typed_pattern(raw: &str, span: Span) -> R<(String, Vec<RoutePathParamDecl>)> {
    if !raw.contains(':') {
        return Ok((raw.to_owned(), Vec::new()));
    }
    let mut normalized = String::with_capacity(raw.len());
    let mut typed = Vec::new();
    let leading_slash = raw.starts_with('/');
    let mut first = true;
    for seg in raw.split('/') {
        if first && leading_slash && seg.is_empty() {
            first = false;
            continue;
        }
        first = false;
        if leading_slash || !normalized.is_empty() {
            normalized.push('/');
        }
        if let Some(rest) = seg.strip_prefix(':') {
            if let Some((param_name, raw_ty)) = rest.split_once(':') {
                let param_name = param_name.trim();
                let raw_ty = raw_ty.trim();
                if param_name.is_empty() || raw_ty.is_empty() {
                    return Err(syntax_err(
                        "syntax-route-param",
                        format!("malformed typed route parameter `{seg}`: expected `:name: type`"),
                        span,
                    ));
                }
                normalized.push(':');
                normalized.push_str(param_name);
                typed.push(RoutePathParamDecl {
                    name: param_name.to_owned(),
                    kind: parse_param_kind(raw_ty),
                    span,
                });
                continue;
            }
        }
        normalized.push_str(seg);
    }
    if normalized.is_empty() && leading_slash {
        normalized.push('/');
    }
    Ok((normalized, typed))
}

impl Parser<'_> {
    pub(super) fn routes_decl(&mut self) -> R<RoutesDecl> {
        let span = self.expect_word("routes")?;
        if !matches!(self.peek_kind(), TokenKind::Ident(_))
            || self.peek2() == &TokenKind::Punct("=")
        {
            let message = format!("`routes` takes the name of the router, {FORM}");
            return self.err("syntax-expected-name", message);
        }
        let slot = self.named_ident(span)?;
        let mut fields = Vec::new();
        self.attr_line(&mut Vec::new(), &mut fields, true, None)?;
        let lines = self.block_or_brace(|p| p.route_line(0, false))?;
        let mut expansion = Expansion::default();
        for line in &lines {
            if let Line::Fragment(name, span, body) = line {
                if let Some((first, ..)) =
                    expansion.fragments.insert(name, (*span, body, Vec::new()))
                {
                    return duplicate("route fragment", name, *span, first);
                }
            }
        }
        expansion.check(&lines, None, 0)?;
        for line in &lines {
            if let Line::Fragment(name, _, body) = line {
                if !expansion.checked.contains(name.as_str()) {
                    expansion.active.push(name);
                    expansion.check(body, None, 0)?;
                    expansion.active.pop();
                    expansion.checked.insert(name);
                }
            }
        }
        expansion.append(&lines, None, None, 0)?;
        Ok(RoutesDecl {
            slot,
            fields,
            rows: expansion.rows,
            fragments: expansion
                .fragments
                .into_iter()
                .map(|(name, (span, _, calls))| (name.to_owned(), (span, calls)))
                .collect(),
            unused_rows: expansion.unused_rows,
            redirects: expansion.redirects,
            span,
        })
    }

    fn parse_route_query_params(&mut self, query_params: &mut Vec<RouteQueryParamDecl>) -> R<()> {
        if self.peek_kind() != &TokenKind::Punct("?") {
            return Ok(());
        }
        self.next();
        loop {
            let qspan = self.peek().span;
            let qname = self.named_ident(qspan)?;
            let kind = if self.peek_kind() == &TokenKind::Punct(":") {
                self.next();
                let ty_word = self.named_ident(qspan)?;
                parse_param_kind(&ty_word)
            } else {
                RouteParamKindAst::Text
            };
            let mut identity = false;
            if self.at_ident("identity") {
                self.next();
                identity = true;
            }
            let default_value = if self.peek_kind() == &TokenKind::Punct("=") {
                self.next();
                Some(self.parse_query_default(qspan)?)
            } else {
                None
            };
            if !identity && self.at_ident("identity") {
                self.next();
                identity = true;
            }
            query_params.push(RouteQueryParamDecl {
                name: qname,
                kind,
                default_value,
                identity,
                span: qspan,
            });
            if self.peek_kind() == &TokenKind::Punct("&") {
                self.next();
            } else {
                break;
            }
        }
        Ok(())
    }

    fn route_target(&mut self, owner: Span) -> R<String> {
        let (mut name, mut span) = self.ident()?;
        while self.eat_punct(".") {
            let (part, at) = self.ident()?;
            name.push('.');
            name.push_str(&part);
            span.end_col = at.end_col;
        }
        self.names.names.insert(owner, span);
        Ok(name)
    }

    fn parse_route_guard_line(&mut self, row: &mut RouteDecl) -> R<()> {
        let span = self.peek().span;
        self.next();
        let condition = self.expr()?;
        if !self.at_ident("else") {
            return Err(syntax_err(
                "syntax-route-guard",
                "expected `else redirect <targetRoute>` after `when <condition>`",
                self.peek().span,
            ));
        }
        self.next();
        if !self.at_ident("redirect") {
            return Err(syntax_err(
                "syntax-route-guard",
                "expected `redirect <targetRoute>` after `else` in route guard",
                self.peek().span,
            ));
        }
        self.next();
        let redirect_to = self.route_target(span)?;
        self.item_end()?;
        if row.guard.is_some() {
            return Err(syntax_err(
                "syntax-route-guard",
                "a route may declare at most one `when ... else redirect` guard",
                span,
            ));
        }
        row.guard = Some(RouteGuardDecl {
            condition,
            redirect_to,
            span,
        });
        Ok(())
    }

    fn route_line(&mut self, depth: usize, fragment: bool) -> R<Line> {
        if depth >= MAX_TREE_DEPTH {
            return self.err("syntax-expected", "reduce route nesting");
        }
        if depth == 0 && self.at_ident("fragment") && matches!(self.peek2(), TokenKind::Ident(_)) {
            let span = self.next().span;
            let name = self.named_ident(span)?;
            self.expect_punct("(")?;
            self.expect_punct(")")?;
            let body = self.required_block_or_brace(span, "fragment", |p| p.route_line(1, true))?;
            return Ok(Line::Fragment(name, span, body));
        }
        if self.peek2() == &TokenKind::Punct("(") {
            if depth == 0 {
                return self.err(
                    "syntax-expected",
                    "call a route fragment under a parent route",
                );
            }
            let (name, span) = self.ident()?;
            self.next();
            self.expect_punct(")")?;
            self.item_end()?;
            return Ok(Line::Call(name, span));
        }
        if self.at_ident("redirect") {
            if fragment {
                return self.err(
                    "syntax-route-redirect",
                    "declare redirects outside route fragments",
                );
            }
            let span = self.peek().span;
            self.next();
            let raw_from = self.str_lit("a redirect source pattern")?;
            let (from_pattern, typed_params) = normalize_typed_pattern(&raw_from, span)?;
            if self.peek_kind() == &TokenKind::Punct("->") {
                self.next();
            } else {
                return Err(syntax_err(
                    "syntax-route-redirect",
                    "expected `-> <targetRoute>` after redirect pattern",
                    self.peek().span,
                ));
            }
            let to_route = self.route_target(span)?;
            let mut status = 302u32;
            let mut attrs = Vec::new();
            self.attr_line(&mut Vec::new(), &mut attrs, true, None)?;
            for a in attrs {
                if a.name == "status" {
                    if let Expr::Number(n, _) = a.value {
                        status = n as u32;
                    } else {
                        return Err(syntax_err(
                            "syntax-route-redirect",
                            "`status=` on `redirect` takes an HTTP status number (301, 302, 307, 308)",
                            a.span,
                        ));
                    }
                } else {
                    return Err(syntax_err(
                        "syntax-route-redirect",
                        format!("unknown field `{}` on `redirect`", a.name),
                        a.span,
                    ));
                }
            }
            self.item_end()?;
            return Ok(Line::Redirect(RouteRedirectDecl {
                from_pattern,
                typed_params,
                to_route,
                status,
                span,
            }));
        }

        let span = self.peek().span;
        let tab = self.at_ident("tab");
        if tab {
            self.next();
        }
        let wrong = |p: &Self| {
            let message = format!("a route is a name, an address and a component, {FORM}");
            p.err("syntax-expected-name", message)
        };
        let is_name = matches!(self.peek_kind(), TokenKind::Ident(_));
        if !is_name || matches!(self.peek2(), TokenKind::Punct(":" | "=" | "->")) {
            return wrong(self);
        }
        let name = self.named_ident(span)?;
        let notfound = name == "notfound" && !tab;
        let (pattern, path_params) = if notfound {
            (String::new(), Vec::new())
        } else {
            let raw = self.str_lit("a route pattern")?;
            normalize_typed_pattern(&raw, span)?
        };
        if self.at_punct("->") {
            return wrong(self);
        }
        // Optional route-scoped typed query params: `?edit: bool = false & sort: string = "relevance"`
        let mut query_params = Vec::new();
        self.parse_route_query_params(&mut query_params)?;
        // Optional presentation / split modifiers (`split`, `modal`, `fullscreen`,
        // `modal-on-compact`, `modalOnCompact`, or `inspector`). Reject duplicate `split` or duplicate
        // presentation modifiers in syntax while letting `split modal` reach type-checking
        // (`route-split-modal`, `LLP 1212.000` D2, `LLP 1212.002` D1).
        let mut split = false;
        let mut presentation: Option<String> = None;
        loop {
            match (self.peek_kind(), self.peek2()) {
                (TokenKind::Ident(w), k2) if w == "split" && k2 != &TokenKind::Punct("=") => {
                    if split {
                        return Err(syntax_err(
                            "syntax-route-presentation",
                            format!("duplicate `split` modifier on route `{name}`"),
                            self.peek().span,
                        ));
                    }
                    split = true;
                    self.next();
                }
                (TokenKind::Ident(w), k2)
                    if PRESENTATIONS.contains(&w.as_ref()) && k2 != &TokenKind::Punct("=") =>
                {
                    let word = if w == "modalOnCompact" {
                        "modal-on-compact".to_owned()
                    } else {
                        w.to_string()
                    };
                    if let Some(prev) = &presentation {
                        return Err(syntax_err(
                            "syntax-route-presentation",
                            format!(
                                "route `{name}` cannot combine presentation `{prev}` with `{word}`"
                            ),
                            self.peek().span,
                        ));
                    }
                    // An inspector attaches beside its parent's screen.
                    if word == "inspector" && depth == 0 {
                        return Err(syntax_err(
                            "syntax-route-presentation",
                            format!("nest `inspector` route `{name}` under the route it inspects"),
                            self.peek().span,
                        ));
                    }
                    presentation = Some(word);
                    self.next();
                }
                _ => break,
            }
        }
        // Optional screen component binding (UpperCamelCase identifier, not `name=value`).
        let component = match (self.peek_kind(), self.peek2()) {
            (TokenKind::Ident(w), k2)
                if w.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                    && k2 != &TokenKind::Punct("=") =>
            {
                Some(self.ident()?.0)
            }
            _ => None,
        };
        // @ref LLP 1048.003 D5 — `name=value` policy and route fields, as attributes.
        // Also accept an UpperCamelCase screen component written AFTER `render=build` / `pages=...`
        // (e.g. `article "/articles/:slug" render=build pages=... ArticlePage`, `LLP 1235` D1/D5).
        let mut fields = Vec::new();
        let mut positionals = Vec::new();
        self.attr_line(&mut positionals, &mut fields, false, None)?;
        let mut component = component;
        for pos in positionals {
            if component.is_none() {
                if let Expr::Ident(ref name, _) = pos {
                    if name.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
                        component = Some(name.clone());
                        continue;
                    }
                }
            }
            // `split` and the presentations stand before the screen.
            if let (Some(screen), Expr::Ident(word, _)) = (&component, &pos) {
                if word == "split" || PRESENTATIONS.contains(&word.as_str()) {
                    let message = format!(
                        "put `{word}` before the screen name on a route line, as in `{word} {screen}`"
                    );
                    return Err(syntax_err("syntax-expected", message, pos.span()));
                }
            }
            return Err(syntax_err(
                "syntax-expected",
                "unexpected positional expression on route line; expected `name=value` attributes or a screen component name",
                pos.span(),
            ));
        }
        let mut row = Box::new(RouteDecl {
            name,
            pattern,
            parent: None,
            mount: None,
            tab,
            notfound,
            split,
            presentation_written: presentation.is_some(),
            presentation,
            component,
            path_params,
            query_params,
            guard: None,
            fields,
            span,
        });
        // Optional leading clauses (`?query`, `name=value`, `when ... else redirect`)
        // strictly before any child routes or `redirect` rows (`LLP 1212.002` D1, `1223.000` D2).
        let mut children = Vec::new();
        let parse_child = |p: &mut Self| -> R<()> {
            let line_span = p.peek().span;
            if p.peek_kind() == &TokenKind::Punct("?") {
                if !children.is_empty() {
                    return Err(syntax_err(
                        "syntax-route-clause-order",
                        "indented `?query` clauses must appear before child routes",
                        line_span,
                    ));
                }
                p.parse_route_query_params(&mut row.query_params)?;
                p.item_end()?;
                return Ok(());
            }
            if p.at_continuation() {
                if !children.is_empty() {
                    return Err(syntax_err(
                        "syntax-route-clause-order",
                        "indented `field=value` route clauses must appear before child routes",
                        line_span,
                    ));
                }
                let mut extra = Vec::new();
                p.attr_line(&mut Vec::new(), &mut extra, true, None)?;
                p.item_end()?;
                for a in extra {
                    if row.fields.iter().any(|prev| prev.name == a.name) {
                        return Err(syntax_err(
                            "syntax-duplicate-attr",
                            format!("duplicate `{}=` attribute on route `{}`", a.name, row.name),
                            a.span,
                        ));
                    }
                    row.fields.push(a);
                }
                return Ok(());
            }
            if p.at_ident("when") {
                if !children.is_empty() {
                    return Err(syntax_err(
                        "syntax-route-clause-order",
                        "route `when` guards must appear before child routes",
                        line_span,
                    ));
                }
                return p.parse_route_guard_line(&mut row);
            }
            children.push(p.route_line(depth + 1, fragment)?);
            Ok(())
        };
        if self.at_punct("{") {
            self.block_or_brace(parse_child)?;
        } else {
            self.eat_block_colon();
            self.item_end()?;
            if matches!(self.peek_kind(), TokenKind::Indent) {
                self.block(parse_child)?;
            }
        }
        for field in row.fields.iter().filter(|a| a.name == "handoff") {
            if !matches!(field.value, Expr::Bool(_, _)) {
                return Err(syntax_err(
                    "syntax-expected",
                    "write `handoff=true` or `handoff=false` on the route",
                    field.span,
                ));
            }
        }
        Ok(Line::Route(row, children))
    }

    fn parse_query_default(&mut self, span: Span) -> R<String> {
        match self.peek_kind().clone() {
            TokenKind::Str(s) => {
                self.next();
                Ok(s)
            }
            TokenKind::Number(n) => {
                self.next();
                Ok(if n.fract() == 0.0 {
                    format!("{}", n as i64)
                } else {
                    n.to_string()
                })
            }
            TokenKind::Punct("-") => {
                self.next();
                if let TokenKind::Number(n) = self.peek_kind().clone() {
                    self.next();
                    Ok(if n.fract() == 0.0 {
                        format!("-{}", n as i64)
                    } else {
                        format!("-{n}")
                    })
                } else {
                    Err(syntax_err(
                        "syntax-route-query",
                        "expected a numeric default after `-`",
                        span,
                    ))
                }
            }
            TokenKind::Ident(w) => {
                self.next();
                Ok(w.into_owned())
            }
            _ => Err(syntax_err(
                "syntax-route-query",
                "expected a literal default value (`\"...\"`, number, `true`, `false`, or enum variant)",
                span,
            )),
        }
    }
}
