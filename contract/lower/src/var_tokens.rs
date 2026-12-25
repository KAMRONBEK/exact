//! @ref LLP 1153 D6. Resolve design tokens while loading. An element
//! declaration can shadow a token, so leave those calls for the expanded
//! view where the compiler knows each reader's ancestors and bindings.
//!
//! For names with no element declaration,
//! - A name the design declares is the token. A fallback is never used, and
//!   the app is warned once (`forma-var-fallback`).
//! - Any other `var()` in a style row is refused, fallback or not, so a typo
//!   never ships the fallback (`forma-unknown-token`, naming the design's
//!   tokens of the kinds the row takes). The refused row is dropped, so the
//!   passes after the loader say nothing more of it.
//! - The host's own custom properties, the safe area where a box is
//!   (`var(--exact-safe-area-inset-top)`, LLP 1123 D9), are no token: they
//!   are left for the kernel, which reads them.
//! - A component's argument, a `fn`'s result and a `derive`'s value that is
//!   one `var()` naming a token is that token, as a row reads it once the
//!   component is expanded or the call made. A prop published as a CSS
//!   custom property keeps the original text. Any other argument is
//!   left as written, since it may be text; where it reaches a style row, a
//!   `var()` in it naming no token is refused there ([`carried`]).

mod bindings;
mod scoped;
pub(crate) use scoped::{placed, Properties};

use crate::{tags, LowerError};
use contract_syntax::{Attr, DesignSource, Expr, File, Node, Span, TemplatePart, ThemeDecl};
use contract_types::{Checked, Ty};
use exact_forma as forma;

/// The tokens an app declares, as a `var()` may name them.
#[derive(Debug, Clone, Default)]
pub struct Tokens {
    properties: scoped::Declarations,
    /// Each token's name as written, with its kind when the design checks.
    names: Vec<(String, Option<forma::Kind>)>,
    /// Whether the app has a design (`app.forma`, a package's, an inline
    /// `theme`).
    designed: bool,
    /// Whether the design parsed. One that does not is refused where the
    /// design is read, so its `var()`s are written as names and refused no
    /// further.
    parsed: bool,
}

impl Tokens {
    /// Build `Tokens` from an already-parsed app design and optional pre-folded result,
    /// avoiding redundant Forma parses and folds during `sources::Loader::finish`.
    pub fn from_parsed(
        design_present: bool,
        parsed_design: Option<&forma::Design>,
        design_parsed: bool,
        packages: &[DesignSource],
        theme: Option<&ThemeDecl>,
        pre_folded: Option<&forma::Folding>,
    ) -> Tokens {
        let designed = design_present || theme.is_some() || !packages.is_empty();
        if let Some(folding) = pre_folded {
            let names = folding
                .design
                .tokens
                .iter()
                .zip(&folding.tokens)
                .filter(|(decl, _)| !decl.name.value.starts_with(crate::params::PREFIX))
                .map(|(decl, tok)| (decl.name.value.clone(), Some(tok.kind)))
                .collect();
            return Tokens {
                names,
                designed,
                parsed: design_parsed,
                ..Self::default()
            };
        }
        let own = if design_present {
            parsed_design.cloned()
        } else {
            theme.map(crate::theme::inline_design)
        };
        let Some(mut merged) = crate::theme::packages::merge(own, packages).0 else {
            return Tokens {
                names: Vec::new(),
                designed,
                parsed: design_parsed,
                ..Self::default()
            };
        };
        let names: Vec<String> = merged.tokens.iter().map(|t| t.name.value.clone()).collect();
        crate::theme::stand_in_profiles(&mut merged);
        let kinds = forma::check_design(merged, crate::theme::vocab_ref())
            .ok()
            .map(|f| f.tokens.into_iter().map(|t| t.kind).collect::<Vec<_>>())
            .filter(|kinds| kinds.len() == names.len());
        let names = names
            .into_iter()
            .enumerate()
            .filter(|(_, n)| !n.starts_with(crate::params::PREFIX))
            .map(|(i, n)| (n, kinds.as_ref().map(|k| k[i])))
            .collect();
        Tokens {
            names,
            designed,
            parsed: design_parsed,
            ..Self::default()
        }
    }

    /// The tokens of the app's design (`app.forma`'s text), its packages'
    /// designs and an inline `theme`.
    pub fn of(
        design: Option<&str>,
        packages: &[DesignSource],
        theme: Option<&ThemeDecl>,
    ) -> Tokens {
        let (own, parsed) = match design {
            Some(text) => match forma::parse(text) {
                Ok(d) => (Some(d), true),
                Err(_) => (None, false),
            },
            None => (None, true),
        };
        Self::from_parsed(
            design.is_some(),
            own.as_ref(),
            parsed,
            packages,
            theme,
            None,
        )
    }

    /// Names of the kinds that `attr` takes, by its own check of a literal of each kind.
    pub fn for_attribute(&self, attr: &Attr) -> Vec<&str> {
        use exact_kernel_style::style::theme::{admits, Kind as K};
        let rows = tags::rows(attr);
        let span = attr.span;
        let mut kinds = kinds(attr);
        kinds.retain(|kind| {
            let (row, value, ty) = match kind {
                forma::Kind::Color => (K::Color, Expr::Str("#000000".into(), span), Ty::String),
                forma::Kind::Length => (K::Length, Expr::Str("1px".into(), span), Ty::String),
                forma::Kind::Number => (K::Number, Expr::Number(1.0, span), Ty::Number),
                _ => return true,
            };
            let literal = Attr {
                value,
                ..attr.clone()
            };
            let (cx, scope, shapes) = Default::default();
            rows.iter().all(|r| admits(row, *r))
                && crate::values::check_style_value(&cx, &literal, &rows, &ty, &[], &scope, &shapes)
                    .is_ok()
        });
        // These two read lengths and no token.
        let literal_only = matches!(
            attr.name.as_str(),
            "-exact-additional-safe-area" | "-exact-safe-area-padding"
        );
        if literal_only || kinds.is_empty() {
            return Vec::new();
        }
        self.matching(&kinds)
    }

    /// The checked kind of a design token, for editor queries.
    pub fn kind(&self, name: &str) -> Option<forma::Kind> {
        self.names.iter().find(|(n, _)| n == name)?.1
    }

    fn matching(&self, kinds: &[forma::Kind]) -> Vec<&str> {
        self.names
            .iter()
            .filter(|(_, k)| k.is_none_or(|k| kinds.contains(&k)))
            .map(|(n, _)| n.as_str())
            .collect()
    }

    fn declares(&self, name: &str) -> bool {
        !self.parsed || self.names.iter().any(|(n, _)| n == name)
    }
}

/// What [`rewrite`] reports: the rows it refused, and the fallbacks it
/// dropped.
#[derive(Debug, Default)]
pub struct Rewritten {
    /// Each style row refused, and dropped from the file.
    pub refused: Vec<LowerError>,
    /// Each `var()` whose fallback was dropped: where, and the call as
    /// written.
    pub fallbacks: Vec<(Span, String)>,
}

/// Resolve token reads in a single source unit, keeping element reads for placement.
pub fn rewrite(file: &mut File, tokens: &Tokens) -> Rewritten {
    let mut all = tokens.clone();
    all.declare_elements(file);
    let tokens = &all;
    let mut out = rewrite_rows(file, tokens);
    let inputs = rewrite_inputs(file, tokens);
    out.refused.extend(inputs.refused);
    out.fallbacks.extend(inputs.fallbacks);
    out
}

/// Resolve style rows before the loader scopes keyframe and motion names.
pub fn rewrite_rows(file: &mut File, tokens: &Tokens) -> Rewritten {
    let mut out = Rewritten::default();
    for s in file
        .styles
        .iter_mut()
        .chain(&mut file.decorations)
        .chain(&mut file.atoms)
    {
        rows(&mut s.attrs, tokens, &mut out);
    }
    if !file.keyframes.is_empty() {
        let mut design = tokens.clone();
        design.properties.clear();
        for frame in file.keyframes.iter_mut().flat_map(|k| &mut k.frames) {
            rows(&mut frame.attrs, &design, &mut out);
        }
    }
    bindings::rewrite(file, tokens, &mut out);
    for c in file.components.iter_mut().chain(file.members.as_mut()) {
        rewrite_element_attrs(&mut c.view, &mut |attrs| rows(attrs, tokens, &mut out));
    }
    out
}

/// Resolve whole token references after imports have their program names.
/// A value forwarded to a custom property must reach the browser as CSS.
pub fn rewrite_inputs(file: &mut File, tokens: &Tokens) -> Rewritten {
    let published = bindings::published_inputs(file);
    let mut out = Rewritten::default();
    bindings::check_scoped_inputs(file, tokens, &mut out);
    let mut rewrite = |e: &mut Expr| {
        if !published.contains(&e.span()) {
            value(e, tokens, Mode::Whole, &mut out, &mut None);
        }
    };
    for f in &mut file.fns {
        rewrite(&mut f.body);
    }
    for c in file.components.iter_mut().chain(file.members.as_mut()) {
        for d in &mut c.derives {
            rewrite(&mut d.expr);
        }
        arguments(&mut c.view, &mut rewrite);
    }
    out
}

/// An app's design as [`Tokens::of`] reads it: `app.forma`'s text, its
/// packages' designs and an inline `theme`, plus lazily computed [`Tokens`]
/// so [`carried`] never re-parses/re-folds the design per `var(` attribute.
pub(crate) struct Noted {
    design: Option<String>,
    packages: Vec<DesignSource>,
    theme: Option<ThemeDecl>,
    tokens: Option<Tokens>,
}

/// Note `file`'s design for the rows [`carried`] checks, as lowering starts.
pub(crate) fn note(cx: &mut crate::cx::LowerCx, file: &File) {
    let design = file.design.as_ref().map(|d| d.text.clone());
    cx.var_design = Some(Noted {
        design,
        packages: file.package_designs.clone(),
        theme: file.theme.clone(),
        tokens: None,
    });
}

/// A file's `var()` tokens and carried-row tracking for one lowering pass.
pub(crate) struct FileTokens<'a> {
    file: &'a File,
    tokens: std::cell::OnceCell<Tokens>,
    own: std::cell::OnceCell<std::collections::BTreeSet<Span>>,
    carried_rows: Vec<Attr>,
    #[cfg(test)]
    checked_clones: usize,
}

impl<'a> FileTokens<'a> {
    pub(crate) fn new(file: &'a File) -> Self {
        Self {
            file,
            tokens: std::cell::OnceCell::new(),
            own: std::cell::OnceCell::new(),
            carried_rows: Vec::new(),
            #[cfg(test)]
            checked_clones: 0,
        }
    }

    pub(crate) fn carried_rows(&self) -> &[Attr] {
        &self.carried_rows
    }

    fn get(&self) -> &Tokens {
        self.tokens.get_or_init(|| {
            let mut tokens = Tokens::of(
                self.file.design.as_ref().map(|d| d.text.as_str()),
                &self.file.package_designs,
                self.file.theme.as_ref(),
            );
            tokens.declare_elements(self.file);
            tokens
        })
    }

    fn own_literals(&self) -> &std::collections::BTreeSet<Span> {
        self.own.get_or_init(|| {
            let literal = |e: &&Expr| matches!(e, Expr::Str(..) | Expr::Template(..));
            self.file
                .components
                .iter()
                .chain(&self.file.members)
                .flat_map(|c| {
                    Node::walk(&c.view).flat_map(|node| match node {
                        Node::Element { attrs, .. } => attrs.as_slice(),
                        _ => &[],
                    })
                })
                .filter(|a| tags::style(&a.name))
                .flat_map(|a| a.value.walk().filter(literal).map(Expr::span))
                .collect()
        })
    }
}

fn rewrite_element_attrs(nodes: &mut [Node], write_attrs: &mut impl FnMut(&mut Vec<Attr>)) {
    for node in nodes {
        if let Node::Element { attrs, .. } = node {
            write_attrs(attrs);
        }
        for list in node.child_lists_mut() {
            rewrite_element_attrs(list, write_attrs);
        }
    }
}

fn mentions(e: &Expr, at: &impl Fn(Span) -> bool) -> bool {
    let named = |s: &str, span| {
        s.as_bytes()
            .windows(4)
            .any(|w| w.eq_ignore_ascii_case(b"var("))
            && at(span)
    };
    match e {
        Expr::Str(s, span) => named(s, *span),
        Expr::Template(parts, span) => parts.iter().any(|p| match p {
            TemplatePart::Text(t) => named(t, *span),
            TemplatePart::Expr(e) => mentions(e, at),
        }),
        Expr::Ternary(_, l, r, _)
        | Expr::Match {
            some: l, none: r, ..
        }
        | Expr::Let {
            value: l, body: r, ..
        } => mentions(l, at) || mentions(r, at),
        Expr::Binary(contract_syntax::BinOp::Add, l, r, _) => mentions(l, at) || mentions(r, at),
        Expr::EnumMatch { arms, .. } => arms.iter().any(|arm| mentions(&arm.body, at)),
        Expr::Typed(inner, ..) => mentions(inner, at),
        _ => false,
    }
}

/// Whether `a` is a style row carrying a foreign `var()` outside a `let` value.
fn is_carried_candidate(a: &Attr, file: &FileTokens<'_>) -> bool {
    // Index the file's literals only when a style actually mentions var().
    let foreign = |span| !file.own_literals().contains(&span);
    tags::style(&a.name)
        && mentions(&a.value, &foreign)
        && !a
            .value
            .walk()
            .any(|e| matches!(e, Expr::Let { value, .. } if mentions(value, &foreign)))
}

/// A fallback is dropped only when a declared token replaces its call.
/// Refused rows keep their authored text for the diagnostic in `carried`.
fn carried_value(a: &Attr, file: &FileTokens<'_>) -> Option<(Expr, Rewritten)> {
    if !is_carried_candidate(a, file) {
        return None;
    }
    let mut written = a.value.clone();
    let (mut out, mut refused) = (Rewritten::default(), None);
    value(&mut written, file.get(), Mode::Row, &mut out, &mut refused);
    (refused.is_none() && written != a.value).then_some((written, out))
}

/// Rewrite carried `var(--token)` calls on an already-expanded view in place
/// (used for selective expansion after `components::prepare_with_expanded_tier`).
pub(crate) fn carry_view(view: &mut [Node], file: &FileTokens<'_>) {
    rewrite_element_attrs(view, &mut |attrs| {
        for a in attrs {
            if let Some((written, _)) = carried_value(a, file) {
                a.value = written;
            }
        }
    });
}

/// Rewrite `var(--token)` calls that component expansion carried into style rows
/// (including composite values like `"1px solid var(--ink)"`). Rows that fail
/// token resolution or bind a carried `var()` in `let` stay as written so
/// `carried` refuses unknown tokens with their authored words and `let`-bound
/// derives keep text semantics.
pub(crate) fn carry<'a>(
    checked: &Checked<'a>,
    file: &mut FileTokens<'_>,
) -> (Option<Checked<'a>>, Vec<(Span, String)>) {
    let will_change = Node::walk(&checked.expanded.root.view).any(|node| match node {
        Node::Element { attrs, .. } => attrs.iter().any(|a| carried_value(a, file).is_some()),
        _ => false,
    });
    if !will_change {
        return (None, Vec::new());
    }
    #[cfg(test)]
    {
        file.checked_clones += 1;
    }
    let mut next = Checked {
        file: checked.file,
        types: checked.types.clone(),
        expanded: checked.expanded.clone(),
    };
    let (mut carried_rows, mut fallbacks) = (Vec::new(), Vec::new());
    let mut said = std::collections::BTreeSet::new();
    let own = file.own_literals();
    rewrite_element_attrs(&mut next.expanded.root.view, &mut |attrs| {
        for a in attrs {
            let Some((written, out)) = carried_value(a, file) else {
                continue;
            };
            a.value = written;
            carried_rows.push(a.clone());
            // Keep distinct calls in one literal, but count that literal only once
            // when expansion carries it into several rows.
            let start = fallbacks.len();
            fallbacks.extend(
                out.fallbacks
                    .into_iter()
                    .filter(|(span, _)| !own.contains(span) && !said.contains(span)),
            );
            said.extend(fallbacks[start..].iter().map(|(span, _)| *span));
        }
    });
    file.carried_rows = carried_rows;
    (Some(next), fallbacks)
}

/// Rewrite each declared `var(--token)` inside `e` as its token name, leaving
/// literals that fail validation unchanged (used for `forma uses` motion sites).
pub(crate) fn write_names(e: &mut Expr, tokens: &Tokens) {
    value(e, tokens, Mode::Row, &mut Rewritten::default(), &mut None);
}

/// A style row's `var()` that reached it through a component's argument,
/// which the loader writes only when the argument is one `var()` naming a
/// token: one naming no token is refused as the loader refuses it in a row,
/// naming the tokens the row takes.
pub(crate) fn carried(cx: &mut crate::cx::LowerCx, a: &Attr) -> Result<(), LowerError> {
    if !tags::style(&a.name) || !mentions(&a.value, &|_| true) {
        return Ok(());
    }
    let Some(noted) = cx.var_design.as_mut() else {
        return Ok(());
    };
    let tokens = noted.tokens.get_or_insert_with(|| {
        Tokens::of(
            noted.design.as_deref(),
            &noted.packages,
            noted.theme.as_ref(),
        )
    });
    let (mut out, mut refused) = (Rewritten::default(), None);
    value(
        &mut a.value.clone(),
        tokens,
        Mode::Row,
        &mut out,
        &mut refused,
    );
    match refused {
        Some((why, literal, span)) => Err(refusal(a, why, &literal, span, tokens)),
        None => Ok(()),
    }
}

/// The one warning for every fallback [`rewrite`] dropped, at the first.
pub fn fallback_warning(fallbacks: &[(Span, String)]) -> Option<LowerError> {
    let (span, call) = fallbacks.first()?;
    let name = call_name(call);
    let others = match fallbacks.len() - 1 {
        0 => String::new(),
        1 => "; one other `var()` in this app has a fallback, ignored likewise".into(),
        n => format!("; {n} other `var()`s in this app have fallbacks, ignored likewise"),
    };
    Some(LowerError {
        id: "forma-var-fallback",
        message: format!("`{call}`: `{name}` is a token of the design, so the fallback is never used and is ignored (Exact never leaves a token undefined): write `var(--{name})`{others}"),
        span: *span,
    })
}

fn call_name(call: &str) -> &str {
    let inner = call.get(4..).unwrap_or_default().trim_start();
    let inner = inner.strip_prefix("--").unwrap_or(inner);
    inner.split([',', ')']).next().unwrap_or_default().trim()
}

fn arguments(list: &mut [Node], rewrite: &mut impl FnMut(&mut Expr)) {
    for node in list {
        if let Node::Use { args, .. } = node {
            for a in args {
                rewrite(&mut a.value);
            }
        }
        for children in node.child_lists_mut() {
            arguments(children, rewrite);
        }
    }
}

/// A list's style rows rewritten; one with a `var()` no token answers is
/// refused and dropped.
fn rows(list: &mut Vec<Attr>, tokens: &Tokens, out: &mut Rewritten) {
    list.retain_mut(|a| {
        if !tags::style(&a.name) {
            return true;
        }
        let mut refused = None;
        value(&mut a.value, tokens, Mode::Row, out, &mut refused);
        match refused {
            None => true,
            Some((why, literal, span)) => {
                out.refused.push(refusal(a, why, &literal, span, tokens));
                false
            }
        }
    });
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    /// A style row's value: every `var()` written or refused.
    Row,
    /// A component's argument: a literal that is one `var()` naming a
    /// token, written; the rest left.
    Whole,
}

/// Why a `var()` is refused.
#[derive(Debug, PartialEq)]
enum Why {
    /// It names no token; whether it has a fallback.
    Unknown(String, bool),
    /// Its argument is no custom property name.
    Unnamed,
    /// Its name is computed (a template's hole).
    Computed,
}

/// The first refusal in a value: why, the literal's text, where.
type Refused = Option<(Why, String, Span)>;

/// Rewrite a value's literals in place, through `?:`, `match`, `let`, `+`
/// and a template's text.
fn value(e: &mut Expr, tokens: &Tokens, mode: Mode, out: &mut Rewritten, refused: &mut Refused) {
    if let Expr::Template(parts, _) = e {
        if completed(parts, tokens) {
            return;
        }
    }
    match e {
        Expr::Str(s, span) => {
            if mode == Mode::Whole && whole_var(s).is_none() {
                return;
            }
            match text(s, tokens, false, &mut None) {
                Ok(Some((next, fallbacks))) => {
                    out.fallbacks
                        .extend(fallbacks.into_iter().map(|f| (*span, f)));
                    *s = next;
                }
                Ok(None) => {}
                Err(why) if mode == Mode::Row && refused.is_none() => {
                    *refused = Some((why, s.clone(), *span));
                }
                Err(_) => {}
            }
        }
        Expr::Template(parts, span) if mode == Mode::Row => {
            let mut quote = None;
            let n = parts.len();
            for i in 0..n {
                let hole = i + 1 < n && matches!(parts[i + 1], TemplatePart::Expr(_));
                // A literal in a hole (an argument, once expanded) is more of the
                // template's CSS: a string it opens or closes is the template's.
                let (s, at) = match &mut parts[i] {
                    TemplatePart::Text(s) => (s, *span),
                    TemplatePart::Expr(Expr::Str(s, own)) => (s, *own),
                    TemplatePart::Expr(e) => {
                        if quote.is_none() {
                            value(e, tokens, mode, out, refused);
                        }
                        continue;
                    }
                };
                match text(s, tokens, hole, &mut quote) {
                    Ok(Some((next, fallbacks))) => {
                        out.fallbacks.extend(fallbacks.into_iter().map(|f| (at, f)));
                        *s = next;
                    }
                    Ok(None) => {}
                    Err(why) => {
                        if refused.is_none() {
                            *refused = Some((why, s.clone(), at));
                        }
                    }
                }
            }
        }
        Expr::Ternary(_, yes, no, _) => {
            value(yes, tokens, mode, out, refused);
            value(no, tokens, mode, out, refused);
        }
        Expr::EnumMatch { arms, .. } => {
            for arm in arms {
                value(&mut arm.body, tokens, mode, out, refused);
            }
        }
        Expr::Match { some, none, .. } => {
            value(some, tokens, mode, out, refused);
            value(none, tokens, mode, out, refused);
        }
        Expr::Let { value: v, body, .. } => {
            value(v, tokens, mode, out, refused);
            value(body, tokens, mode, out, refused);
        }
        Expr::Binary(contract_syntax::BinOp::Add, left, right, _) => {
            value(left, tokens, mode, out, refused);
            value(right, tokens, mode, out, refused);
        }
        Expr::Typed(inner, ..) => {
            let authored = inner.clone();
            value(inner, tokens, mode, out, refused);
            if *inner != authored {
                // Its type admitted the argument as written, which the row no longer holds.
                *e = (**inner).clone();
            }
        }
        _ => {}
    }
}

/// Write a template that is one `var()` whose name its holes complete
/// (`` `var(--type-${t})` ``) as that name (`` `type-${t}` ``), which the
/// runtime reads against the design as it reads a name from data, when a
/// token of the design has the name's written start and end. Whether it was
/// written.
fn completed(parts: &mut Vec<TemplatePart>, tokens: &Tokens) -> bool {
    let n = parts.len();
    let (Some(TemplatePart::Text(first)), Some(TemplatePart::Text(last))) =
        (parts.first(), parts.last())
    else {
        return false;
    };
    if n < 3 {
        return false;
    }
    let first = first.trim_start();
    let Some(start) = first
        .get(..6)
        .filter(|p| p.eq_ignore_ascii_case("var(--"))
        .map(|_| &first[6..])
    else {
        return false;
    };
    let Some(end) = last.trim_end().strip_suffix(')') else {
        return false;
    };
    let name = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.';
    // Only the name's own text between the holes: a space, a comma (a
    // fallback) or another call makes it more than a name.
    let inner = parts[1..n - 1].iter().all(|p| match p {
        TemplatePart::Text(t) => t.chars().all(name),
        TemplatePart::Expr(_) => true,
    });
    if !inner || !start.chars().all(name) || !end.chars().all(name) {
        return false;
    }
    if !tokens
        .names
        .iter()
        .any(|(t, _)| t.starts_with(start) && t.ends_with(end) && t.len() > start.len() + end.len())
    {
        return false;
    }
    let (start, end) = (start.to_string(), end.to_string());
    if let Some(TemplatePart::Text(t)) = parts.first_mut() {
        *t = start;
    }
    if let Some(TemplatePart::Text(t)) = parts.last_mut() {
        *t = end;
    }
    // As the parser writes a template, with no empty text.
    parts.retain(|p| !matches!(p, TemplatePart::Text(t) if t.is_empty()));
    true
}

/// `text` as one `var()` call and nothing else, its parentheses balanced:
/// the name it gives and whether it writes a fallback; `None` for any other
/// text.
pub fn whole_var(text: &str) -> Option<(String, bool)> {
    let text = text.trim();
    match calls(text, false, &mut None).as_slice() {
        [Found::Call { at, name, fallback }] if at.start == 0 && at.end == text.len() => {
            Some((name.clone(), fallback.is_some()))
        }
        _ => None,
    }
}

/// A `var(` in a literal's text.
#[derive(Debug, PartialEq)]
enum Found {
    /// A whole call: its bytes, its name and its fallback as written.
    Call {
        at: std::ops::Range<usize>,
        name: String,
        fallback: Option<String>,
    },
    /// One with no name, or whose name a template's hole computes.
    Bad(Why),
}

fn adjacent(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')
}

/// `text` with each `var()` naming a token written as the name, and each
/// call whose fallback it dropped; `None` when it has no `var()`. `hole`:
/// a template's hole follows the text. `quote`: the quote a template's
/// earlier text left open, and this text leaves open.
fn text(
    text: &str,
    tokens: &Tokens,
    hole: bool,
    quote: &mut Option<char>,
) -> Result<Option<(String, Vec<String>)>, Why> {
    let found = calls(text, hole, quote);
    if found.is_empty() {
        return Ok(None);
    }
    let (mut out, mut fallbacks, mut at) = (String::new(), Vec::new(), 0);
    for f in found {
        match f {
            Found::Call {
                at: range,
                name,
                fallback,
            } => {
                if host_property(&name) {
                    continue;
                }
                let scoped = tokens.properties.contains_key(&name);
                if !tokens.declares(&name) {
                    if scoped {
                        continue;
                    }
                    return Err(Why::Unknown(name, fallback.is_some()));
                }
                // A design that does not parse names no token: its refusal
                // fails the build, and no fallback is said to be unused.
                if fallback.is_some() && tokens.parsed {
                    fallbacks.push(text[range.clone()].to_string());
                }
                if scoped {
                    continue;
                }
                // A CSS substitution cannot join two tokens into a new design name.
                out.push_str(&text[at..range.start]);
                if out.ends_with(adjacent) {
                    out.push(' ');
                }
                out.push_str(&name);
                if text[range.end..].starts_with(adjacent) {
                    out.push(' ');
                }
                at = range.end;
            }
            Found::Bad(why) => return Err(why),
        }
    }
    out.push_str(&text[at..]);
    Ok(Some((out, fallbacks)))
}

/// Whether `e` reads a custom property that an element declares. Its value is known where the row is placed.
pub(crate) fn reads_property(e: &Expr) -> bool {
    scoped::reference(e, |name| !host_property(name)).is_some()
}

/// Whether `name` (after its `--`) is a custom property the host sets.
pub(crate) fn host_property(name: &str) -> bool {
    use exact_kernel_style::style::env;
    let edge = |prefix: &str| {
        name.strip_prefix(prefix.trim_start_matches('-'))
            .and_then(env::Edge::from_name)
            .is_some()
    };
    name == env::KEYBOARD_BOTTOM.trim_start_matches('-')
        || env::BAR_INSETS.iter().any(|v| name == &v[2..])
        || env::InlineInset::parse(name).is_some()
        || edge(env::LOCAL_PREFIX)
        || edge(env::WINDOW_PREFIX)
        || edge(env::SCREEN_PREFIX)
        || env::Region::ALL.iter().any(|r| edge(r.prefix()))
}

/// Each `var(` in `text` outside a quoted string, in order.
fn calls(text: &str, hole: bool, quote: &mut Option<char>) -> Vec<Found> {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    let skip = |j: usize| j + text[j..].len() - text[j..].trim_start().len();
    let mut found = Vec::new();
    let mut i = 0;
    while let Some(c) = text[i..].chars().next() {
        if let Some(q) = *quote {
            if c == q {
                *quote = None;
            }
            i += c.len_utf8();
            continue;
        }
        if c == '"' || c == '\'' {
            *quote = Some(c);
            i += 1;
            continue;
        }
        let opens = text
            .get(i..i + 4)
            .is_some_and(|s| s.eq_ignore_ascii_case("var("))
            && !text[..i].chars().next_back().is_some_and(word);
        if !opens {
            i += c.len_utf8();
            continue;
        }
        let start = skip(i + 4);
        // The name ends where its characters do; a name the hole computes
        // reaches the text's end with a hole after it.
        let ends_open = |j: usize| j >= text.len() && hole;
        let Some(rest) = text[start..].strip_prefix("--") else {
            found.push(Found::Bad(if ends_open(start) {
                Why::Computed
            } else {
                Why::Unnamed
            }));
            i = start.max(i + 4);
            continue;
        };
        let name_at = text.len() - rest.len();
        let name_end = name_at
            + rest
                .find(|c: char| !(word(c) || c == '.'))
                .unwrap_or(rest.len());
        let name = &text[name_at..name_end];
        let after = skip(name_end);
        match text.as_bytes().get(after) {
            Some(b')') if !name.is_empty() => {
                found.push(Found::Call {
                    at: i..after + 1,
                    name: name.to_string(),
                    fallback: None,
                });
                i = after + 1;
            }
            Some(b',') if !name.is_empty() => match close(text, after + 1) {
                Some(end) => {
                    found.push(Found::Call {
                        at: i..end + 1,
                        name: name.to_string(),
                        fallback: Some(text[after + 1..end].trim().to_string()),
                    });
                    i = end + 1;
                }
                None => {
                    found.push(Found::Bad(if hole { Why::Computed } else { Why::Unnamed }));
                    i = text.len();
                }
            },
            _ => {
                found.push(Found::Bad(if ends_open(after) {
                    Why::Computed
                } else {
                    Why::Unnamed
                }));
                i = after.max(i + 4);
            }
        }
    }
    found
}

/// The index of the `)` that closes a function whose argument starts at
/// `from`, past nested parentheses and quoted strings.
fn close(text: &str, from: usize) -> Option<usize> {
    let (mut depth, mut quote) = (0usize, None);
    for (k, c) in text[from..].char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '(') => depth += 1,
            (None, ')') if depth == 0 => return Some(from + k),
            (None, ')') => depth -= 1,
            _ => {}
        }
    }
    None
}

/// A row's refusal: what its `var()` names, or why it names nothing.
fn refusal(a: &Attr, why: Why, literal: &str, span: Span, tokens: &Tokens) -> LowerError {
    let written = format!("`{}=\"{literal}\"`", a.name);
    let (id, message) = match why {
        Why::Unnamed => (
            "lower-attr-value",
            format!("{written}: a `var()` names a token of the design as a custom property, `var(--name)`"),
        ),
        Why::Computed => (
            "lower-attr-value",
            format!("{written}: a `var()` names its token whole; a token's name from data is the value itself (`{}=name`), which the runtime reads against the design", a.name),
        ),
        Why::Unknown(name, fallback) => {
            let properties = tokens.properties.keys().map(String::as_str);
            if let Some(n) = contract_syntax::suggestion(&name, properties) {
                return LowerError {
                    id: "forma-unknown-token",
                    message: format!("In {written}, no element or design token declares `--{name}`. Did you mean `--{n}`?"),
                    span,
                };
            }
            let kinds = kinds(a);
            let said = kinds
                .iter()
                .map(|k| kind_words(*k))
                .collect::<Vec<_>>()
                .join(" or ");
            let declared = tokens.matching(&kinds);
            let listed = match declared.len() {
                0 if !tokens.designed => "this app has no design. Declare the token in `app.forma` or run `contract forma import css <stylesheet>`".to_string(),
                0 => format!("the design declares no {said} token"),
                n => {
                    let shown: Vec<String> = declared.iter().take(20).map(|n| format!("`{n}`")).collect();
                    let more = if n > 20 { format!(" and {} more", n - 20) } else { String::new() };
                    format!("its {said} tokens are {}{more}", shown.join(", "))
                }
            };
            let dotted = tokens
                .names
                .iter()
                .find(|(n, _)| n.contains('.') && n.replace('.', "-") == name)
                .map(|(n, _)| format!("; `var(--{n})` names `{n}`"))
                .unwrap_or_default();
            let role = crate::theme::role_named(&format!("-{name}"))
                .map(|(_, row)| format!("; `{row}` is a role, which a row names bare (`{}=\"{row}\"`)", a.name))
                .unwrap_or_default();
            let fallback = if fallback {
                "; the fallback is not used for a name the design lacks, so a misspelt name never ships it"
            } else {
                ""
            };
            (
                "forma-unknown-token",
                format!("{written}: `--{name}` is no token of this app's design; {listed}{dotted}{role}{fallback}"),
            )
        }
    };
    LowerError { id, message, span }
}

/// The token kinds a row takes, by its rows (LLP 1121 D3).
fn kinds(a: &Attr) -> Vec<forma::Kind> {
    use exact_kernel_style::style::theme::{admits, Kind as K};
    use forma::Kind as T;
    let name = contract_syntax::state::state_of(&a.name).map_or(a.name.as_str(), |(_, row)| row);
    if crate::motion::is_row(name) {
        return vec![T::Duration, T::Easing];
    }
    match name {
        "font" => return vec![T::Type],
        "font-family" => return vec![T::Family],
        _ => {}
    }
    let rows = tags::rows(&Attr {
        name: name.to_string(),
        ..a.clone()
    });
    [
        (K::Color, T::Color),
        (K::Length, T::Length),
        (K::Number, T::Number),
        (K::BoxShadow, T::BoxShadow),
        (K::TextShadow, T::TextShadow),
    ]
    .into_iter()
    .filter(|(k, _)| rows.iter().any(|r| admits(*k, *r)))
    .map(|(_, t)| t)
    .collect()
}

/// A kind in an author's words.
fn kind_words(kind: forma::Kind) -> &'static str {
    match kind {
        forma::Kind::Color => "colour",
        forma::Kind::BoxShadow => "box shadow",
        forma::Kind::TextShadow => "text shadow",
        other => other.name(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(names: &[&str]) -> Tokens {
        Tokens {
            names: names.iter().map(|n| (n.to_string(), None)).collect(),
            designed: true,
            parsed: true,
            ..Tokens::default()
        }
    }

    fn written(s: &str) -> Result<Option<String>, Why> {
        text(s, &tokens(&["ink", "space.row"]), false, &mut None).map(|o| o.map(|(s, _)| s))
    }

    #[test]
    fn a_declared_var_is_its_name_wherever_it_stands() {
        assert_eq!(written("var(--ink)").unwrap().as_deref(), Some("ink"));
        assert_eq!(written("VAR( --ink )").unwrap().as_deref(), Some("ink"));
        assert_eq!(
            written("1px solid var(--ink, #000)").unwrap().as_deref(),
            Some("1px solid ink")
        );
        assert_eq!(
            written("color-mix(in srgb, var(--ink) 50%, var(--ink, rgb(0 0 0)))")
                .unwrap()
                .as_deref(),
            Some("color-mix(in srgb, ink 50%, ink)")
        );
        assert_eq!(
            written("var(--space.row)").unwrap().as_deref(),
            Some("space.row")
        );
        // Quoted text, and a word ending in `var(`, are not calls.
        assert_eq!(written("'var(--x)', serif").unwrap(), None);
        assert_eq!(written("somevar(--x)").unwrap(), None);
    }

    #[test]
    fn any_other_var_is_refused() {
        assert_eq!(
            written("var(--inc)"),
            Err(Why::Unknown("inc".into(), false))
        );
        assert_eq!(
            written("var(--inc, red)"),
            Err(Why::Unknown("inc".into(), true))
        );
        assert_eq!(written("var(ink)"), Err(Why::Unnamed));
        assert_eq!(written("var(--ink"), Err(Why::Unnamed));
        // A name a template's hole completes.
        let t = tokens(&["ink"]);
        assert_eq!(text("var(--", &t, true, &mut None), Err(Why::Computed));
    }

    #[test]
    fn the_hosts_safe_area_is_left_for_the_kernel() {
        let region = "var(--exact-safe-area-corners-inset-top, 0px)";
        assert_eq!(written(region).unwrap().as_deref(), Some(region));
        assert!(written(&region.replace("top", "top-other")).is_err());
        let row = "calc(-1 * var(--exact-safe-area-inset-top)) var(--ink)";
        assert_eq!(
            written(row).unwrap().as_deref(),
            Some("calc(-1 * var(--exact-safe-area-inset-top)) ink")
        );
        assert_eq!(
            written("var(--exact-safe-area-inset-middle)"),
            Err(Why::Unknown("exact-safe-area-inset-middle".into(), false))
        );
    }

    #[test]
    fn a_fallback_is_kept_for_the_warning() {
        let t = tokens(&["ink"]);
        let (_, fallbacks) = text("var(--ink, #111)", &t, false, &mut None)
            .unwrap()
            .unwrap();
        assert_eq!(fallbacks, ["var(--ink, #111)"]);
        assert_eq!(call_name("var(--ink, #111)"), "ink");
        assert_eq!(whole_var(" var(--ink) "), Some(("ink".into(), false)));
        assert_eq!(
            whole_var("var(--ink, rgb(0 0 0))"),
            Some(("ink".into(), true))
        );
        assert_eq!(whole_var("color: var(--ink);"), None);
        assert_eq!(whole_var("var(--ink, #000) var(--paper)"), None);
    }

    #[test]
    fn carry_skips_cloning_checked_when_candidates_do_not_rewrite() {
        for (pad, expected) in [
            ("8px", None),
            ("var(--exact-safe-area-inset-top, 0px)", None),
            ("var(--missing, 0px)", None),
            ("var(--gap, 4px) var(--gap, 6px)", Some("gap gap")),
        ] {
            let src = format!(
                r#"theme
  gap = "8px"
component App
  view
    Box(pad="{pad}")
component Box
  props
    pad: string
  view
    column padding=pad
      text "hi" margin=pad
"#
            );
            let file = contract_syntax::parse(&src).unwrap();
            let checked = contract_types::check(&file, crate::tags::style).unwrap();
            let mut ft = FileTokens::new(&file);
            let (carried, fallbacks) = carry(&checked, &mut ft);
            if !pad.contains("var(") {
                assert!(ft.own.get().is_none() && ft.tokens.get().is_none());
            }
            assert_eq!(ft.checked_clones, usize::from(expected.is_some()), "{pad}");
            assert_eq!(carried.is_some(), expected.is_some(), "{pad}");
            let Some(expected) = expected else {
                assert!(ft.carried_rows().is_empty() && fallbacks.is_empty());
                continue;
            };
            assert_eq!(ft.carried_rows().len(), 2);
            for row in ft.carried_rows() {
                assert!(matches!(&row.value, Expr::Str(s, _) if s == expected));
            }
            let calls: Vec<_> = fallbacks.iter().map(|(_, call)| call.as_str()).collect();
            assert_eq!(calls, ["var(--gap, 4px)", "var(--gap, 6px)"]);
        }
    }
}
