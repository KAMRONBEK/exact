//! A recursive-descent parser over the lexer's tokens.
//!
//! Every rejection carries a stable id (`syntax-…`), a message, and a span.
//! A refused top-level declaration is skipped to the next line that starts
//! in the first column, so one run reports each declaration's first error.

use crate::ast::*;
use crate::lexer::{escape, template_expr_end, LexError, Lexer, SourceToken as Token, TokenKind};
use crate::members::Deferred;
use crate::Span;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

mod anatomy;
mod attrs;
pub(crate) mod blocks;
mod collections;
mod color_profile;
mod component;
mod decls;
mod decorations;
mod drag;
mod enums;
mod expr;
mod fault_steps;
pub(crate) use expr::MAX_TREE_DEPTH;
mod json;
mod keyframes;
mod layout_step;
mod media_session;
mod midi;
mod migration;
pub(crate) use migration::{
    attribute_value_end, parsed_with_edits, parsed_with_edits_mode, shorten_optional_types,
};
mod names;
mod on_block;
pub use names::is_reserved;
use names::unique_attrs;
mod params;
mod parts;
mod properties;
#[path = "routes.rs"]
mod routes;
mod screenshot;
mod sequence;
mod slate;
mod sounds;
mod source_decl;
mod states;
mod steps;
mod stores;
mod theme;
mod tool;
mod view;
mod vnext;
mod vnext_decls;
use steps::LAUNCH;
pub use steps::{is_launch, same_launch};

/// How to write an element whose attributes take several lines, for a `:` after the last one.
const ATTRIBUTE_LINES: &str = "an element's `:` ends its own first line. After attributes on lines of their own, write its children on the next lines, indented like those attributes, with no `:` between";

/// A parse failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxError {
    /// Stable id.
    pub id: &'static str,
    /// What went wrong.
    pub message: String,
    /// Where.
    pub span: Span,
}

impl From<LexError> for SyntaxError {
    fn from(e: LexError) -> Self {
        SyntaxError {
            id: e.id,
            message: e.message,
            span: e.span,
        }
    }
}

impl std::fmt::Display for SyntaxError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} [{}] {}", self.span, self.id, self.message)
    }
}

/// With this many refusals in a file, later passes do not check what parsed.
pub const MAX_REFUSALS: usize = 20;

/// Parse one file.
pub fn parse(src: &str) -> Result<File, SyntaxError> {
    parse_source(src, 0)
}

/// Parse a file with the loader's source identity on every token and error.
pub fn parse_source(src: &str, source_id: u32) -> Result<File, SyntaxError> {
    parse_source_all(src, source_id).map_err(|mut all| all.swap_remove(0))
}

/// Parse a file and report every refusal: each
/// line that does not lex, else each top-level declaration that does not
/// parse — a refused declaration is skipped to the next line that starts in
/// the first column, and parsing goes on from there — and within a component
/// each member that does not parse.
pub fn parse_source_all(src: &str, source_id: u32) -> Result<File, Vec<SyntaxError>> {
    parse_source_partial(src, source_id).map_err(|partial| partial.errors)
}

/// A file some of which was refused: what parsed, when later passes can
/// check it, and the names of what was refused.
#[derive(Debug)]
pub struct Partial {
    /// The declarations and members that parsed; `None` when the file's
    /// declarations cannot all be told apart (a line that does not lex, or
    /// [`MAX_REFUSALS`] reached) or its first component was refused, which
    /// would make another component the app.
    pub file: Option<Box<File>>,
    /// Every refusal, as [`parse_source_all`] reports them.
    pub errors: Vec<SyntaxError>,
    /// The names the refused declarations and members declared: what a later
    /// pass says about one of them may be only that it is missing.
    pub hidden: Vec<Hidden>,
    /// Whether the file took a name for a store that another file may declare. In a program
    /// without one, [`parse_source_without_stores`] says what is wrong.
    pub stores: bool,
}

/// [`parse_source_all`], keeping what parsed beside the refusals.
pub fn parse_source_partial(src: &str, source_id: u32) -> Result<File, Partial> {
    parsed_with_edits(src, source_id).0
}

/// [`parse_source_partial`] without running cross-file post-merge vNext normalization
/// (`LLP 1223.001` D1: multi-file `sources.rs` runs [`crate::normalize_merged`] after `scope::rescope`).
pub fn parse_source_partial_raw(src: &str, source_id: u32) -> Result<File, Partial> {
    migration::parsed_with_edits_mode(src, source_id, false, true).0
}

/// [`parse_source_partial_raw`] of a file whose program declares no store.
pub fn parse_source_without_stores(src: &str, source_id: u32) -> Result<File, Partial> {
    migration::parsed_with_edits_mode(src, source_id, false, false).0
}

/// Return the original tokens and, for layout, the grammar events from the same parse.
pub(crate) fn parse_tokens<'s>(
    src: &'s str,
    tokens: Vec<Token<'s>>,
    normalize: bool,
    emit_cst: bool,
) -> Result<(File, Vec<Token<'s>>, Vec<blocks::CstEvent>), SyntaxError> {
    let mut p = Parser::for_file(tokens, src);
    p.cst = emit_cst.then(blocks::CstSink::default);
    p.other_stores = !normalize;
    let file = p
        .declarations(false, normalize)
        .map_err(|mut partial| partial.errors.swap_remove(0))?;
    Ok((file, p.tokens, p.cst.map_or_else(Vec::new, |s| s.events)))
}

/// Parse `src` with the zero-cost CST event sink enabled, returning the lossless
/// raw token stream and completed grammar events (even on partial/malformed inputs).
pub(crate) fn parse_cst_events(
    src: &str,
) -> (Vec<crate::lex_raw::RawToken>, Vec<blocks::CstEvent>) {
    let (tokens, raw, _lex_errors) = Lexer::tokenize_with_raw(src, Span::point(1, 1));
    let mut p = Parser::for_file(tokens, src);
    p.cst = Some(blocks::CstSink::default());
    let _ = p.file_all();
    let events = p.cst.map_or_else(Vec::new, |s| s.events);
    (raw, events)
}

type WordKind<'a> = TokenKind<Cow<'a, str>>;
struct Parser<'src> {
    source: &'src str,
    lines: Vec<&'src str>,
    #[cfg(test)]
    spelling_work: migration::SpellingWork,
    #[cfg(test)]
    expression_work: usize,
    tokens: Vec<Token<'src>>,
    pos: usize,
    last_content_span: Option<Span>,
    names: NameSpans,
    margin_ranges: Vec<(Span, Span, Span)>,
    /// Expression IDs index this file's ranges, including its interpolations.
    expression_ranges: Vec<(Span, Span)>,
    /// Expressions (and prefix operators) open around the current token.
    depth: u32,
    /// Types open around the current token (`option<…>`, `action(…)`).
    type_depth: usize,
    /// Statements open around the current token.
    stmt_depth: usize,
    view_depth: usize,
    /// The tree depth of the expression last parsed.
    last: usize,
    /// Free calls of a method's name (`trim(s)`), each with its refusal: refused
    /// at the end of the file unless the file declares a `fn`, shape or action
    /// of that name (LLP 1116.015 D2).
    free: Vec<(String, SyntaxError, Vec<crate::migrate::Edit>, bool)>,
    retired: Vec<SyntaxError>,
    edits: Vec<crate::migrate::Edit>,
    canonical_option_edits: Option<Vec<crate::migrate::Edit>>,
    /// The types whose nested optional was refused, in order.
    nested_optionals: Vec<String>,
    /// Method calls (`s.trim()`, `xs.length`): refused at the end of the file
    /// when it declares a `fn`, shape or action of that name, which the
    /// rewritten call would reach where TypeScript's method never would
    /// (LLP 1116.016 D2).
    methods: Vec<(String, Span, bool)>,
    /// Whether the parser is in a members block (LLP 1091.002): each
    /// `free` and `methods` entry records it.
    in_block: bool,
    /// Whether a refused component member is recorded and skipped.
    recover: bool,
    /// The refusals recorded inside a declaration that was kept.
    recovered: Vec<SyntaxError>,
    /// What the refused declarations and members named ([`Partial::hidden`]).
    hidden: Vec<Hidden>,
    /// Whether a component was refused before any component parsed.
    first_refused: bool,
    /// Deterministic sequential counter for synthetic option binders.
    opt_seq: u32,
    /// Optional parser-driven lossless CST event sink (`None` during normal compile).
    cst: Option<blocks::CstSink>,
    /// When true, `binary()` stops before `===` so `assert lhs === rhs` can consume it.
    stop_before_strict_eq: bool,
    /// The alias of each `use * as alias` line, with the members called through it
    /// and the refusals of those that are not called.
    namespaces: BTreeMap<String, (Vec<UseName>, Vec<SyntaxError>)>,
    /// The types and the stores that this file declares, and whether each is a store.
    declared_types: BTreeMap<String, bool>,
    /// The words of its `use` lines.
    used_names: BTreeSet<String>,
    /// The names that can be a store in the component being read, and whether each is known to
    /// be one: an inject's type can be declared in another file.
    store_aliases: BTreeMap<String, bool>,
    /// Whether a name that this file does not declare can be a store of another file.
    other_stores: bool,
    /// Whether a call `alias.name(…)` was kept for the lifting of stores to decide.
    store_called: bool,
}

type R<T> = Result<T, SyntaxError>;

fn duplicate<T>(what: &str, name: &str, span: Span, first: Span) -> R<T> {
    Err(SyntaxError {
        id: "syntax-duplicate-declaration",
        message: format!("{what} `{name}` is declared twice; first declared at {first}"),
        span,
    })
}

impl<'src> Parser<'src> {
    fn named_ident(&mut self, owner: Span) -> R<String> {
        let (name, span) = self.ident()?;
        self.names.names.insert(owner, span);
        Ok(name)
    }

    fn source_ident(&mut self, owner: Span) -> R<String> {
        let (name, span) = self.ident()?;
        self.names.sources.insert(owner, span);
        Ok(name)
    }

    fn peek(&self) -> &Token<'src> {
        &self.tokens[self.pos.min(self.tokens.len() - 1)]
    }

    fn peek_kind(&self) -> &WordKind<'src> {
        &self.peek().kind
    }

    fn peek2(&self) -> &WordKind<'src> {
        &self.tokens[(self.pos + 1).min(self.tokens.len() - 1)].kind
    }

    fn is_content(token: &Token<'_>) -> bool {
        !matches!(
            token.kind,
            TokenKind::Newline | TokenKind::Indent | TokenKind::Dedent | TokenKind::Eof
        )
    }

    fn refresh_last_content(&mut self) {
        self.last_content_span = self.tokens[..self.pos]
            .iter()
            .rev()
            .find(|t| Self::is_content(t))
            .map(|t| t.span);
    }

    #[inline]
    fn bump(&mut self) -> Span {
        let token = self.peek();
        let span = token.span;
        if Self::is_content(token) {
            self.last_content_span = Some(span);
        }
        if self.pos < self.tokens.len() - 1 {
            self.pos += 1;
        }
        span
    }

    fn next(&mut self) -> Token<'src> {
        let token = self.peek().clone();
        self.bump();
        token
    }

    fn at_ident(&self, word: &str) -> bool {
        matches!(self.peek_kind(), TokenKind::Ident(w) if w == word)
    }

    fn at_punct(&self, p: &str) -> bool {
        matches!(self.peek_kind(), TokenKind::Punct(q) if *q == p)
    }

    fn eat_punct(&mut self, p: &str) -> bool {
        if self.at_punct(p) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn err<T>(&self, id: &'static str, message: impl Into<String>) -> R<T> {
        Err(SyntaxError {
            id,
            message: message.into(),
            span: self.peek().span,
        })
    }

    fn expect_punct(&mut self, p: &'static str) -> R<Span> {
        if self.at_punct(p) {
            Ok(self.bump())
        } else {
            self.err(
                "syntax-expected",
                format!("expected `{p}`, found {}", describe(self.peek_kind())),
            )
        }
    }

    fn expect_word(&mut self, w: &'static str) -> R<Span> {
        if self.at_ident(w) {
            Ok(self.bump())
        } else {
            self.err(
                "syntax-expected",
                format!("expected `{w}`, found {}", describe(self.peek_kind())),
            )
        }
    }

    fn newline(&mut self) -> R<()> {
        match self.peek_kind() {
            TokenKind::Newline => {
                self.bump();
                Ok(())
            }
            TokenKind::Eof => Ok(()),
            // The indented cases of a `match` expression end its line too.
            _ if self.pos > 0 && matches!(self.tokens[self.pos - 1].kind, TokenKind::Dedent) => {
                Ok(())
            }
            other => {
                // `if filter = "all"`: a comparison was meant. `x = a if c else b`:
                // Python's conditional. `save: action(string)`: a typed action prop.
                let before = self.pos.checked_sub(1).map(|i| &self.tokens[i].kind);
                let hint = match other {
                    TokenKind::Punct("=") => "; `==` compares, and only a statement assigns",
                    TokenKind::Ident(w) if w == "if" => {
                        "; a value chosen by a condition is `cond ? a : b`"
                    }
                    TokenKind::Punct("(") if matches!(before, Some(TokenKind::Ident(w)) if w == "action") => {
                        "; an action prop is declared `action`, and what it is called with is inferred"
                    }
                    _ => "",
                };
                self.err(
                    "syntax-expected-newline",
                    format!("expected end of line, found {}{hint}", describe(other)),
                )
            }
        }
    }

    /// Consume `Indent`, run `body` until the matching `Dedent`.
    fn block<T>(&mut self, item: impl FnMut(&mut Self) -> R<T>) -> R<Vec<T>> {
        if !matches!(self.peek_kind(), TokenKind::Indent) {
            return Ok(Vec::new());
        }
        self.bump();
        self.block_rest(item)
    }

    fn block_rest<T>(&mut self, mut item: impl FnMut(&mut Self) -> R<T>) -> R<Vec<T>> {
        let mut out = Vec::new();
        while self.block_more() {
            out.push(item(self)?);
        }
        Ok(out)
    }

    fn block_more(&mut self) -> bool {
        loop {
            match self.peek_kind() {
                TokenKind::Dedent => {
                    self.bump();
                    return false;
                }
                TokenKind::Eof => return false,
                TokenKind::Newline => {
                    self.bump();
                }
                _ => return true,
            }
        }
    }

    fn required_block<T>(
        &mut self,
        span: Span,
        construct: &str,
        item: impl FnMut(&mut Self) -> R<T>,
    ) -> R<Vec<T>> {
        let body = self.block(item)?;
        if body.is_empty() {
            return Err(SyntaxError {
                id: "syntax-empty-block",
                message: format!("`{construct}` needs a non-empty indented body"),
                span,
            });
        }
        Ok(body)
    }

    // ---- declarations -----------------------------------------------------

    #[cfg(test)]
    fn file(&mut self) -> R<File> {
        self.declarations(false, true)
            .map_err(|mut partial| partial.errors.swap_remove(0))
    }

    fn file_all(&mut self) -> Result<File, Partial> {
        self.declarations(true, true)
    }

    fn file_all_raw(&mut self) -> Result<File, Partial> {
        self.declarations(true, false)
    }

    /// The file's declarations. With `recover`, a refused declaration is
    /// recorded and parsing resumes at the next line starting in column 1,
    /// and a refused component member at the next member.
    fn declarations(&mut self, recover: bool, normalize: bool) -> Result<File, Partial> {
        self.recover = recover;
        // A call can stand above the `use` line that names its alias.
        for (at, line) in self.tokens.windows(4).enumerate() {
            if let [TokenKind::Ident(u), TokenKind::Punct("*"), TokenKind::Ident(a), TokenKind::Ident(alias)] =
                [&line[0].kind, &line[1].kind, &line[2].kind, &line[3].kind]
            {
                let disabled = at > 0 && matches!(self.tokens[at - 1].kind, TokenKind::Punct("/-"));
                if u == "use" && a == "as" && !disabled {
                    self.namespaces
                        .insert(alias.clone().into_owned(), Default::default());
                }
            }
        }
        self.scan_declared_types();
        let mut file = File::default();
        let mut errors = Vec::new();
        loop {
            let start = self.pos;
            self.in_block = false;
            self.store_aliases.clear();
            let declared = self.declaration(&mut file);
            errors.append(&mut self.recovered);
            match declared {
                Ok(true) => {}
                Ok(false) => {
                    for u in &mut file.uses {
                        if let Some((called, uncalled)) =
                            (u.namespace.as_ref()).and_then(|alias| self.namespaces.get(alias))
                        {
                            u.names.clone_from(called);
                            u.uncalled.clone_from(uncalled);
                        }
                    }
                    let declared = |name: &str| {
                        file.fns.iter().any(|f| f.name == name)
                            || file.shapes.iter().any(|s| s.name == name)
                            || file
                                .components
                                .iter()
                                .any(|c| c.actions.iter().any(|a| a.name == name))
                    };
                    // Whether a method's name is an action is the whole
                    // component's to decide where another file may declare it
                    // (LLP 1091.002): in a members block, and anywhere in a
                    // file whose components list members files.
                    let host = file.components.iter().any(|c| !c.members.lines.is_empty());
                    let mut deferred = Vec::new();
                    // A free call of a refused declaration's or member's name may
                    // be a call of it, as of one that parsed.
                    let free = std::mem::take(&mut self.free);
                    for (name, error, edits, in_block) in free {
                        if declared(&name) || self.hidden.iter().any(|h| h.name == name) {
                            continue;
                        }
                        if in_block || host {
                            deferred.push(Deferred {
                                name,
                                if_action: false,
                                in_block,
                                error,
                            });
                        } else {
                            errors.push(error);
                            self.edits.extend(edits);
                        }
                    }
                    errors.append(&mut self.retired);
                    for (n, span, in_block) in std::mem::take(&mut self.methods) {
                        let call = if n == "length" {
                            ".length".to_string()
                        } else {
                            format!(".{n}(…)")
                        };
                        let error = SyntaxError {
                            id: "syntax-method-shadowed",
                            message: format!(
                                "rename this file's `{n}`: `{call}` is the built-in method, as in TypeScript, where a function named `{n}` never replaces it"
                            ),
                            span,
                        };
                        if declared(&n) {
                            errors.push(error);
                        } else if in_block || host {
                            let message = format!(
                                "rename the action `{n}`, which another of this component's files declares: `{call}` is the built-in method, as in TypeScript, where a function named `{n}` never replaces it"
                            );
                            let error = SyntaxError { message, ..error };
                            deferred.push(Deferred {
                                name: n,
                                if_action: true,
                                in_block,
                                error,
                            });
                        }
                    }
                    if !file.components.is_empty() {
                        errors.extend(file.properties.iter().map(|p| SyntaxError {
                            id: "syntax-property-component",
                            message: "a property lives in the test file beside the app".into(),
                            span: p.span,
                        }));
                    }
                    file.deferred = deferred;
                    self.names.expressions.0.insert(
                        self.tokens[0].span.source_id,
                        std::mem::take(&mut self.expression_ranges),
                    );
                    file.names = std::mem::take(&mut self.names);
                    self.store_names_taken(&mut file);
                    crate::normalize_vnext::mark_noops(&mut file);
                    if errors.is_empty() {
                        if !normalize {
                            return Ok(file);
                        }
                        match crate::normalize_vnext::normalize_merged(&mut file) {
                            Ok(()) => return Ok(file),
                            Err(e) => {
                                errors.push(e);
                                return Err(self.partial(None, errors));
                            }
                        }
                    }
                    errors.sort_by_key(|e| (e.span.line, e.span.col));
                    let checked = !self.first_refused && errors.len() < MAX_REFUSALS;
                    let kept = checked.then_some(file);
                    return Err(self.partial(kept, errors));
                }
                Err(e) => {
                    errors.push(e);
                    if !recover {
                        return Err(self.partial(None, errors));
                    }
                    self.refused(start, &file);
                    // A declaration refused where it began is stepped past.
                    if self.pos == start {
                        self.bump();
                    }
                    self.skip_to_declaration();
                }
            }
        }
    }

    fn partial(&mut self, file: Option<File>, errors: Vec<SyntaxError>) -> Partial {
        Partial {
            file: file.map(Box::new),
            stores: self.store_called || errors.iter().any(|e| e.id == crate::stores::ACCESS),
            errors,
            hidden: std::mem::take(&mut self.hidden),
        }
    }

    /// What the declaration refused at token `start` named: a `use` line's
    /// names, else the word after its keyword (`component Card`, `fn total`).
    fn refused(&mut self, start: usize, file: &File) {
        let line: Vec<&WordKind<'_>> = self.tokens[start..]
            .iter()
            .map(|t| &t.kind)
            .take_while(|k| !matches!(k, TokenKind::Newline | TokenKind::Indent | TokenKind::Eof))
            .collect();
        let word = |kind: &str, k: &WordKind<'_>| match k {
            TokenKind::Ident(w) => Some(Hidden {
                name: w.to_string(),
                kind: kind.into(),
                component: None,
                lines: None,
            }),
            _ => None,
        };
        match line.as_slice() {
            [TokenKind::Ident(k), rest @ ..] if k == "use" => self.hidden.extend(
                rest.iter()
                    .take_while(|t| !matches!(t, TokenKind::Ident(w) if w == "from"))
                    .filter_map(|t| word(k, t))
                    .filter(|w| w.name != "as"),
            ),
            [TokenKind::Ident(k), name, ..] => {
                if k == "component" && file.components.is_empty() {
                    self.first_refused = true;
                }
                self.hidden.extend(word(k, name));
                // The name can be what was refused, and most apps use this one.
                if k == "routes" {
                    self.hidden.extend(word(k, &TokenKind::Ident("nav".into())));
                }
            }
            _ => {}
        }
    }

    /// Past a refused declaration: to the next token that begins a line in
    /// the first column, where every declaration begins (possibly the token
    /// the refusal stopped at), or the end.
    fn skip_to_declaration(&mut self) {
        while !matches!(self.peek_kind(), TokenKind::Eof) {
            let at_line_start = self.pos > 0
                && matches!(
                    self.tokens[self.pos - 1].kind,
                    TokenKind::Newline | TokenKind::Dedent
                );
            if at_line_start
                && self.peek().span.col == 1
                && matches!(self.peek_kind(), TokenKind::Ident(_))
            {
                return;
            }
            self.bump();
        }
    }

    /// One top-level declaration into `file`; `false` at the end.
    fn declaration(&mut self, file: &mut File) -> R<bool> {
        {
            match self.peek_kind() {
                TokenKind::Eof => return Ok(false),
                TokenKind::Newline | TokenKind::Punct(";") => {
                    self.bump();
                }
                TokenKind::Punct("/-") => {
                    let sm = self.mark();
                    self.bump();
                    let _ = self.discarding(|p| {
                        let mut dummy = File::default();
                        p.declaration(&mut dummy)
                    })?;
                    self.finish(sm, crate::cst::SyntaxKind::SlashdashItem);
                }
                TokenKind::Ident(w) if w == "font" => file.fonts.push(self.font_decl()?),
                TokenKind::Ident(w) if w == "sound" => file.sounds.push(self.sound_decl()?),
                TokenKind::Ident(w) if w == "routes" => {
                    if file.routes.is_some() {
                        return self.err(
                            "route-duplicate",
                            "an app declares exactly one `routes` table",
                        );
                    }
                    file.routes = Some(self.routes_decl()?);
                }
                TokenKind::Ident(w) if w == "shape" => {
                    return self.err(
                        "syntax-legacy-shape",
                        "`shape Name` was retired in Contract Slate v1: write `type Name = { field: Type, ... }`",
                    );
                }
                TokenKind::Ident(w) if w == "type" => file.shapes.push(self.slate_type_decl()?),
                TokenKind::Ident(w) if w == "collection" => {
                    self.collection(collections::ORDER_DIRECTIONS)?
                }
                TokenKind::Ident(w) if w == "enum" => {
                    if matches!(
                        self.tokens.get(self.pos + 2).map(|t| &t.kind),
                        Some(TokenKind::Punct("="))
                    ) {
                        if self.is_slate_enum_eq_ahead() {
                            file.enums.push(self.slate_enum_eq_decl()?);
                        } else {
                            let span = self.expect_word("enum")?;
                            let name = self.named_ident(span)?;
                            self.parse_enum_vocab(name, span)?;
                        }
                    } else {
                        return self.err(
                            "syntax-legacy-enum",
                            "legacy block `enum Name` was retired in Contract Slate v1: write `enum Name = Variant | Variant(field: Type)`",
                        );
                    }
                }
                TokenKind::Ident(w) if w == "style" => self.parse_style_vnext(file)?,
                TokenKind::Ident(w) if w == "api" => self.parse_api_decl(file)?,
                TokenKind::Ident(w) if w == "assert" => self.parse_assert_decl()?,
                TokenKind::Ident(w) if w == "preview" => self.parse_preview_decl()?,
                TokenKind::Ident(w) if w == "app" => self.parse_app_decl()?,
                TokenKind::Ident(w) if w == "data" => self.parse_data_decl()?,
                TokenKind::Ident(w) if w == "decoration" => {
                    file.decorations.push(self.decoration()?)
                }
                TokenKind::Ident(w) if w == "atom" => file.atoms.push(self.atom()?),
                TokenKind::Ident(w) if w == "keyframes" => {
                    let decl = self.keyframes_decl()?;
                    if let Some(first) = file.keyframes.iter().find(|k| k.name == decl.name) {
                        return duplicate("keyframes", &decl.name, decl.span, first.span);
                    }
                    file.keyframes.push(decl);
                }
                TokenKind::Ident(w) if w == "timeline" => {
                    let span = self.expect_word("timeline")?;
                    let name = self.named_ident(span)?;
                    self.newline()?;
                    if let Some(first) = file.timelines.iter().find(|t| t.name == name) {
                        return duplicate("timeline", &name, span, first.span);
                    }
                    file.timelines.push(TimelineDecl { name, span });
                }
                TokenKind::Ident(w) if w == "color-profile" => self.color_profile(file)?,
                TokenKind::Ident(w) if w == "theme" => self.theme(file)?,
                TokenKind::Ident(w) if w == "fn" => file.fns.push(self.fn_decl()?),
                TokenKind::Ident(w) if w == "source" => {
                    let decl = self.source_decl()?;
                    if let Some(first) = file.sources.iter().find(|s| s.name == decl.name) {
                        return duplicate("source", &decl.name, decl.span, first.span);
                    }
                    file.sources.push(decl);
                }
                TokenKind::Ident(w) if w == "test" => file.tests.push(self.test_decl()?),
                TokenKind::Ident(w) if matches!(w.as_ref(), "always" | "after" | "never") => {
                    file.properties.push(self.property_decl()?);
                }
                TokenKind::Ident(w) if LAUNCH.contains(&w.as_ref()) => {
                    let line = self.shared_launch(&file.launch)?;
                    file.launch.push(line);
                }
                TokenKind::Ident(w) if w == "component" || w == "store" => {
                    let store = w == "store";
                    let component = match store {
                        true => self.store()?,
                        false => self.component()?,
                    };
                    let components = &mut file.components;
                    if let Some(first) = components.iter().find(|c| c.name == component.name) {
                        let kind = if store { "store" } else { "component" };
                        return duplicate(kind, &component.name, component.span, first.span);
                    }
                    // The root is the first component, so the stores stand after them all.
                    let at = match store {
                        true => components.len(),
                        false => components.iter().take_while(|c| !c.stores.declared).count(),
                    };
                    components.insert(at, component);
                }
                TokenKind::Ident(w) if w == "members" => {
                    let block = self.members_block()?;
                    if let Some(first) = &file.members {
                        return duplicate("members block", &block.name, block.span, first.span);
                    }
                    file.members = Some(block);
                }
                TokenKind::Ident(w) if w == "use" => file.uses.push(self.use_decl()?),
                other => {
                    if let Some(e) = self.continued_expression("syntax-expected-declaration") {
                        return e;
                    }
                    if let TokenKind::Ident(w) = other {
                        if matches!(w.as_ref(), "const" | "let" | "var") {
                            let message = format!("found `{w}`: {}", names::CONSTANT);
                            return self.err("syntax-expected-declaration", message);
                        }
                    }
                    return self.err(
                        "syntax-expected-declaration",
                        format!(
                        "expected `routes`, `font`, `sound`, `type`, `enum`, `data`, `style`, `decoration`, `atom`, `keyframes`, `timeline`, `color-profile`, `theme`, `fn`, `source`, `use`, `component`, `store`, or `members`, found {}",
                        describe(other)
                    ),
                    );
                }
            }
        }
        Ok(true)
    }

    /// The name `alias.member` that a call through a `use * as alias` line has in this file.
    fn namespace_member(&mut self, alias: &str, member: String, span: Span) -> String {
        let local = format!("{alias}.{member}");
        if let Some((called, _)) = self.namespaces.get_mut(alias) {
            if !called.iter().any(|n| n.name == member) {
                called.push(UseName {
                    name: member,
                    alias: Some(local.clone()),
                    span,
                });
            }
        }
        local
    }

    /// Refuse `alias.member` where it is not a call. The `.` is the next token.
    fn namespace_only_calls<T>(&mut self, alias: &str) -> R<T> {
        self.bump();
        let (member, _) = self.field_name()?;
        Err(self.not_a_call(alias, &member))
    }

    #[cold]
    fn not_a_call(&self, alias: &str, member: &str) -> SyntaxError {
        SyntaxError {
            id: "contract-use-namespace",
            message: format!("`{alias}`, from `use * as {alias}`, can only be called through, as in `{alias}.{member}(…)` in an expression or an action: import a component, a style or a type by name, as in `use {member} from …`"),
            span: self.tokens[self.pos - 1].span,
        }
    }

    /// `use A, B as C from "./file.contract"` (LLP 1017 P8, LLP 1091 D2), or
    /// `use * as alias from "./file.contract"`.
    /// Only a `.contract` file may be used: no TypeScript, no behaviours —
    /// data comes from the app's data source and formatting from the roster
    /// or a `fn` (LLP 1004 D4).
    fn use_decl(&mut self) -> R<UseDecl> {
        let span = self.expect_word("use")?;
        let mut namespace = None;
        let names = if self.at_punct("{") {
            self.parse_grouped_use_names(span)?
        } else if self.eat_punct("*") {
            self.expect_word("as")?;
            let (alias, alias_span) = self.ident()?;
            self.names.names.insert(span, alias_span);
            namespace = Some(alias);
            Vec::new()
        } else {
            let mut names = Vec::new();
            loop {
                let (name, name_span) = self.ident()?;
                if names.is_empty() {
                    self.names.names.insert(span, name_span);
                }
                let alias = if self.at_ident("as") {
                    self.bump();
                    Some(self.ident()?.0)
                } else {
                    None
                };
                names.push(UseName {
                    name,
                    alias,
                    span: name_span,
                });
                if !self.eat_punct(",") {
                    break;
                }
            }
            names
        };
        self.expect_word("from")?;
        let path = match self.peek_kind() {
            TokenKind::Str(s) => {
                let s = s.clone();
                self.bump();
                s
            }
            other => {
                let found = describe(other);
                return self.err(
                    "syntax-expected-path",
                    format!("expected a file path in quotes, found {found}"),
                );
            }
        };
        // A relative path names a `.contract` file; `exact:name` and a
        // package name are resolved by the driver (LLP 1091 D8/D9). Any other
        // file — TypeScript, JavaScript, JSON — is never Contract's to load.
        let relative = path.starts_with("./") || path.starts_with("../");
        let other = [".ts", ".tsx", ".js", ".mjs", ".cjs", ".json"]
            .iter()
            .any(|ext| path.ends_with(ext));
        if (relative && !path.ends_with(".contract")) || other {
            return Err(SyntaxError {
                id: "contract-no-imports",
                message: format!("`use … from \"{path}\"` is not admitted: only a `.contract` file may be used — data comes from the app's Rust data source and formatting from the stdlib roster"),
                span,
            });
        }
        let by_platform = self.at_ident("by");
        if by_platform {
            self.bump();
            self.expect_word("platform")?;
            if !relative {
                return Err(SyntaxError {
                    id: "contract-use-path",
                    message: format!("`by platform` chooses between files beside each other: name a `./` or `../` `.contract` file, not `{path}`"),
                    span,
                });
            }
        }
        self.newline()?;
        Ok(UseDecl {
            names,
            namespace,
            uncalled: Vec::new(),
            path,
            by_platform,
            span,
        })
    }

    /// `fn name(param: type, …): type = expr` (LLP 1017 P5).
    fn fn_decl(&mut self) -> R<FnDecl> {
        let span = self.expect_word("fn")?;
        let name = self.named_ident(span)?;
        self.expect_punct("(")?;
        let mut params = Vec::new();
        while !self.at_punct(")") {
            let (pname, pspan) = self.ident()?;
            if let Some(first) = params.iter().find(|p: &&Param| p.name == pname) {
                return duplicate("function parameter", &pname, pspan, first.span);
            }
            self.expect_punct(":")?;
            let ty = self.type_expr()?;
            self.parse_optional_refinement(crate::ast::vnext::RefinementTarget::FnParam {
                func: name.clone(),
                param: pname.clone(),
            })?;
            params.push(Param {
                name: pname,
                ty: Some(ty),
                span: pspan,
            });
            if !self.eat_punct(",") {
                break;
            }
        }
        self.expect_punct(")")?;
        if self.at_punct(":") {
            return self.err(
                "syntax-legacy-fn-return",
                "legacy `: ReturnType` on `fn` was retired in Contract Slate v1: write `fn name(...) -> ReturnType`",
            );
        }
        self.expect_punct("->")?;
        let ret = self.type_expr()?;
        self.parse_optional_refinement(crate::ast::vnext::RefinementTarget::FnRet {
            func: name.clone(),
        })?;
        let body = if self.at_punct("{") {
            return self.err(
                "syntax-legacy-brace-block",
                "braced `{ ... }` `fn` bodies were retired in Contract Slate v1: write `fn name(...) -> Ret = expr` or `fn name(...) -> Ret:` with an indented body",
            );
        } else if self.eat_block_colon() {
            self.newline()?;
            if !matches!(self.peek_kind(), TokenKind::Indent) {
                return self.err(
                    "syntax-empty-block",
                    "`fn` body after `:` needs an indented block",
                );
            }
            self.bump();
            self.parse_indented_fn_body()?
        } else {
            self.expect_punct("=")?;
            // LLP 1116.017 D2: the body may start on the next line, indented: one
            // expression, as after `= (`.
            if matches!(self.peek_kind(), TokenKind::Newline)
                && matches!(self.peek2(), TokenKind::Indent)
            {
                self.bump();
                self.bump();
                self.parse_indented_fn_body()?
            } else {
                self.on_its_line("fn")?;
                let body = self.expr()?;
                self.newline()?;
                body
            }
        };
        Ok(FnDecl {
            name,
            params,
            ret,
            body,
            span,
        })
    }

    /// One line of `attr=literal` pairs, through its newline: a `style`'s
    /// (several to a line, each name once) or a keyframe's.
    fn literal_line(&mut self, owner: &str) -> R<Vec<Attr>> {
        let mut attrs = Vec::new();
        while !matches!(
            self.peek_kind(),
            TokenKind::Newline | TokenKind::Eof | TokenKind::Punct("}" | ";")
        ) {
            let (aname, aspan) = match (self.peek_kind(), self.peek2()) {
                (TokenKind::Ident(n), TokenKind::Punct("=")) => {
                    let name = n.clone();
                    (name, self.bump())
                }
                // CSS's `background-color: "…"`: the row it meant,
                // rewritten (LLP 1088 D7.4).
                (TokenKind::Ident(n), TokenKind::Punct(":")) => {
                    let n = n.clone();
                    let value = match &self.tokens[(self.pos + 2).min(self.tokens.len() - 1)].kind {
                        TokenKind::Str(v) => format!("{v:?}"),
                        TokenKind::Number(v) => v.to_string(),
                        _ => "…".into(),
                    };
                    return self.err(
                        "syntax-expected-attr",
                        format!("`{n}:` is CSS's declaration; a line of `{owner}` is `attr=literal`: write `{n}={value}`"),
                    );
                }
                (other, _) => {
                    let found = describe(other);
                    return self.err(
                        "syntax-expected-attr",
                        format!("expected `attr=literal` in `{owner}`, found {found}"),
                    );
                }
            };
            Self::check_property_owner(&aname, aspan, owner)?;
            self.bump();
            let value = self.attr_value()?;
            let value = self.apply_physical_unit(value)?;
            self.unquoted_unit(&aname, &value)?;
            // A `timeline`'s name is a constant too (LLP 1055.002 D2).
            let timeline = matches!(aname.as_ref(), "animation-timeline" | "animationTimeline")
                && matches!(value, Expr::Ident(..));
            if !timeline && !matches!(value, Expr::Number(..) | Expr::Str(..) | Expr::Bool(..)) {
                return Err(SyntaxError {
                    id: "contract-style-literal",
                    message: format!("`{aname}` in `{owner}` must be a literal: a style is constant, and a node's own attribute may compute"),
                    span: aspan,
                });
            }
            self.record_extent(aspan);
            attrs.push(Attr {
                name: aname.into_owned(),
                value,
                span: aspan,
                written: true,
            });
        }
        self.item_end()?;
        Ok(attrs)
    }

    fn action(&mut self, comp_name: &str) -> R<Action> {
        let span = self.expect_word("action")?;
        let name = self.named_ident(span)?;
        let mut params = Vec::new();
        if self.eat_punct("(") {
            while !self.at_punct(")") {
                let (pname, pspan) = self.ident()?;
                if let Some(first) = params.iter().find(|p: &&Param| p.name == pname) {
                    return duplicate("action parameter", &pname, pspan, first.span);
                }
                let ty = if self.eat_punct(":") {
                    let t = self.type_expr()?;
                    self.parse_optional_refinement(
                        crate::ast::vnext::RefinementTarget::ActionParam {
                            component: comp_name.to_string(),
                            action: name.clone(),
                            param: pname.clone(),
                        },
                    )?;
                    Some(t)
                } else {
                    None
                };
                params.push(Param {
                    name: pname,
                    ty,
                    span: pspan,
                });
                if !self.eat_punct(",") {
                    break;
                }
            }
            self.expect_punct(")")?;
        }
        // @ref LLP 1035.005.000 D1 — the body is the one statement of effects.
        if self.at_ident("writes") {
            return self.err(
                "syntax-writes-clause",
                format!(
                    "`{name}`'s effects are inferred from its body: delete the `writes` clause"
                ),
            );
        }
        let (requires, body) = self.action_body(span)?;
        Ok(Action {
            name,
            params,
            requires,
            body,
            span,
        })
    }

    pub(super) fn stmt(&mut self, action: Span) -> R<Stmt> {
        const MAX_STMT_DEPTH: usize = 64;
        if self.stmt_depth >= MAX_STMT_DEPTH {
            return self.err(
                "syntax-statement-depth",
                format!("statements nest more than {MAX_STMT_DEPTH} levels deep"),
            );
        }
        self.stmt_depth += 1;
        let result = self.stmt_inner(action);
        self.stmt_depth -= 1;
        result
    }

    fn stmt_inner(&mut self, action: Span) -> R<Stmt> {
        if self.at_ident("if") {
            return self.stmt_if(action);
        }
        if self.at_ident("match") {
            return self.stmt_match(action);
        }
        if self.at_write() {
            return self.collection_write(action);
        }
        // `send` is a keyword only where the send statement starts: `send`
        // then a name. Elsewhere (`send = x`, `send(x)`, a prop or state
        // named `send`) it is an ordinary name.
        if self.at_ident("send") && matches!(self.peek2(), TokenKind::Ident(_)) {
            let span = self.expect_word("send")?;
            let target = self.named_ident(span)?;
            self.not_of_a_store(&target, "send")?;
            self.expect_punct("=")?;
            let source = self.parse_source_target(span)?;
            self.expect_punct("(")?;
            let mut args = self.call_args()?;
            if source == "commitTextRange" {
                args = self.range_args(args, span)?;
            }
            let key = self.view_key()?;
            self.item_end()?;
            return Ok(Stmt::Send {
                key,
                target,
                source,
                args,
                span,
            });
        }
        // Resource verbs remain ordinary names in assignments and calls.
        if matches!(self.peek2(), TokenKind::Ident(_)) {
            let more = self.at_ident("more");
            let retry = self.at_ident("retry");
            if more || retry || self.at_ident("refresh") {
                let refresh = !more && !retry;
                let span = self.bump();
                // A resource can have the name `all`.
                let all =
                    refresh && self.at_ident("all") && matches!(self.peek2(), TokenKind::Ident(_));
                if all {
                    self.bump();
                }
                let target = self.named_ident(span)?;
                self.not_of_a_store(
                    &target,
                    if more {
                        "more"
                    } else if retry {
                        "retry"
                    } else {
                        "refresh"
                    },
                )?;
                self.item_end()?;
                return Ok(if more {
                    Stmt::More { target, span }
                } else if retry {
                    Stmt::Retry {
                        target,
                        visit: None,
                        span,
                    }
                } else {
                    Stmt::Refresh {
                        target,
                        all,
                        visit: None,
                        span,
                    }
                });
            }
        }
        // The verb of a kept state (LLP 1172.009 E7), an ordinary name elsewhere as `refresh` is.
        if self.at_ident("forget") && matches!(self.peek2(), TokenKind::Ident(_)) {
            self.bump();
            let (target, span) = self.ident()?;
            self.not_of_a_store(&target, "forget")?;
            self.item_end()?;
            return Ok(Stmt::Command {
                name: crate::inline::forget::FORGET.into(),
                args: vec![Expr::Ident(target, span)],
                span,
            });
        }
        // @ref LLP 1035.005.000 D2 — `let` starts a statement only before a
        // name, as `send` does; `let = x` assigns a state named `let`.
        if self.at_ident("let") && matches!(self.peek2(), TokenKind::Ident(_)) {
            self.bump();
            let (name, span) = self.ident()?;
            self.expect_punct("=")?;
            let expr = self.expr()?;
            self.item_end()?;
            return Ok(Stmt::Let { name, expr, span });
        }
        let (name, span) = self.ident()?;
        if self.eat_punct("=") {
            let expr = self.expr()?;
            self.record_extent(span);
            self.item_end()?;
            return Ok(Stmt::Assign {
                target: name,
                expr,
                span,
            });
        }
        let name = if self.namespaces.contains_key(&name) && self.eat_punct(".") {
            let (member, at) = self.ident()?;
            self.namespace_member(&name, member, at)
        } else if name.contains('-') && self.eat_punct(".") {
            format!("{name}.{}", self.ident()?.0)
        } else if self.reads_store(&name) && self.at_punct(".") {
            self.store_call(&name)?
        } else {
            name
        };
        if self.eat_punct("(") {
            let args = self.call_args()?;
            self.item_end()?;
            return Ok(Stmt::Command { name, args, span });
        }
        // A bare name is most often a call of another action written without
        // its parentheses.
        if matches!(
            self.peek_kind(),
            TokenKind::Newline | TokenKind::Dedent | TokenKind::Eof | TokenKind::Punct("}" | ";")
        ) {
            return Err(SyntaxError {
                id: "syntax-expected-statement",
                message: format!(
                    "write `{name}()` to call the action or command `{name}`; a name alone is not a statement (`{name} = expr` assigns a state)"
                ),
                span,
            });
        }
        self.err(
            "syntax-expected-statement",
            "expected `slot = expr`, `let name = expr`, a call of an action or command `name(args)`, `send mutation = source(args)`, `refresh resource`, `more resource`, `retry resource`, `forget state`, `if cond`, or `match option`",
        )
    }

    // ---- view -------------------------------------------------------------

    fn enter_view_site(&mut self) -> R<()> {
        // The compiler accepts at most 256 nested sites. Refuse before constructing
        // a deeper AST: all later compiler passes recursively walk this tree.
        if self.view_depth >= 256 {
            return self.err("syntax-view-depth", "views nest more than 256 sites deep");
        }
        self.view_depth += 1;
        Ok(())
    }

    fn node(&mut self, out: &mut Vec<Node>) -> R<()> {
        // Restore the caller's depth even if an `elif` entered more sites.
        let depth = self.view_depth;
        self.enter_view_site()?;
        let result = self.node_inner(out);
        self.view_depth = depth;
        result
    }

    fn node_inner(&mut self, out: &mut Vec<Node>) -> R<()> {
        if self.at_slashdash() {
            return self.skip_slashdash_node(false);
        }
        if self.at_punct("@") {
            return self.node_section(false, out);
        }
        if self.at_punct("?") {
            return self.node_hole(out);
        }
        if self.at_state() {
            return self.err(
                "syntax-state",
                "a state part (`:disabled`) goes under its node, before the node's children",
            );
        }
        let span = self.peek().span;
        let TokenKind::Ident(word_ref) = self.peek_kind() else {
            let found = describe(self.peek_kind());
            let found = format!("expected a view node, found {found}");
            return self.err(
                "syntax-expected-node",
                if self.at_punct(":") {
                    format!("{found}; {ATTRIBUTE_LINES}")
                } else {
                    found
                },
            );
        };
        if self.at_continuation() {
            let word = word_ref.clone();
            return self.err(
                "syntax-continuation-indent",
                format!(
                    "`{word}=` continues an element's attributes only on a line indented deeper than the element's; a child begins with a tag or component name"
                ),
            );
        }
        if matches!(self.peek2(), TokenKind::Punct("."))
            && self.namespaces.contains_key(word_ref.as_ref())
        {
            let alias = word_ref.clone();
            self.bump();
            return self.namespace_only_calls(&alias);
        }
        match word_ref.as_ref() {
            // @ref LLP 1035.005.000 D9 — `provide` is a component section;
            // the nested view form, whose scope was its subtree, is gone.
            "provide" => {
                let name = match self.peek2() {
                    TokenKind::Ident(name) => name.clone(),
                    _ => "name".into(),
                };
                self.err(
                    "syntax-provide-in-view",
                    format!(
                        "`provide` is a component section, not a view node: write `provide` \
                         beside `props` and `inject`, with `{name} = …` (or `{name}` alone, \
                         for the value of that name) indented under it; it reaches the \
                         component's whole view"
                    ),
                )
            }
            "empty" => self.node_empty(span, out),
            "with" if matches!(self.peek2(), TokenKind::Ident(w) if w == "style") => {
                self.node_with_style(false, out)
            }
            "children" => self.node_children(span, out),
            "if" => self.node_if(span, out),
            "for" => self.node_for(span, out),
            // @ref LLP 1116.015 D1 — the view's former words, refused with the edit.
            "when" => {
                self.retired_view(span, "if");
                self.node_if(span, out)
            }
            "each" => {
                self.retired_view(span, "for");
                self.node_for(span, out)
            }
            "match" => self.node_match(span, out),
            "else" | "case" => {
                let msg = names::stray(word_ref);
                self.err("syntax-stray-keyword", msg)
            }
            "map" | "filter" if matches!(self.peek2(), TokenKind::Punct("(")) => {
                let word = word_ref.clone();
                self.err(
                    "syntax-map-view",
                    format!("`{word}` makes a value, not view nodes: repeat children with `for x in xs key=x.id`"),
                )
            }
            // `xs.map(x => …)` as a view line: the JSX habit, as a method call.
            _ if matches!(self.peek2(), TokenKind::Punct("."))
                && matches!(
                    self.tokens.get(self.pos + 2).map(|t| &t.kind),
                    Some(TokenKind::Ident(m)) if matches!(m.as_ref(), "map" | "filter" | "forEach")
                ) =>
            {
                let word = word_ref.clone();
                self.err(
                    "syntax-map-view",
                    format!("`{word}.map(…)` makes a value, not view nodes: repeat children with `for x in {word} key=x.id`"),
                )
            }
            word => {
                let is_component = word.chars().next().is_some_and(char::is_uppercase);
                let word = word.to_owned();
                if is_component {
                    self.node_use(word, span, out)
                } else {
                    self.node_element(word, span, out)
                }
            }
        }
    }
}

fn describe(k: &WordKind<'_>) -> String {
    match k {
        TokenKind::Ident(w) => format!("`{w}`"),
        TokenKind::Number(n) => format!("number {n}"),
        TokenKind::Unit(n, u) => format!("unit `{n}{u}`"),
        TokenKind::Str(_) => "a string".into(),
        TokenKind::Template(_) => "a template string".into(),
        TokenKind::Punct(p) => format!("`{p}`"),
        TokenKind::Newline => "end of line".into(),
        TokenKind::Indent => "an indented block".into(),
        TokenKind::Dedent => "the end of a block".into(),
        TokenKind::Eof => "end of file".into(),
    }
}
