//! Total `(origin × position × guard)` JS/TS static admission pass
//! (LLP 1192 D3.1, amending LLP 1172.005 E17).
//!
//! Static admission pairs with execution-realm defense in depth (disabling
//! string code generation / CSP without `'unsafe-eval'`).
#![forbid(unsafe_code)]

mod analysis;
pub mod contract_types;
mod grants;
mod lex;
mod locals;
pub mod secrets;
use analysis::{
    brace_opens_object_literal, eval_const_string_expr, find_matching_rparen, inspect_bracket_key,
    is_assignment_target, is_computed_member_bracket, is_continuation,
    is_forbidden_builtin_specifier, is_foreign_global, is_nondeterministic_global,
    is_provably_numeric_bracket, is_safe_math_member, may_have_ts_type_annotation,
    static_member_after, ConstStrEval,
};
pub use grants::{app_grant_export, check_app_grants, entry_source, GrantError, GrantExport};
use lex::{follows_name_op, import_meta_at, tokenize, Tok, TokKind};
pub use locals::check_actor_globals;
use std::{borrow::Cow, cell::OnceCell, ops::Range};

/// The standard package that is TypeScript itself. No host has a provider or a declaration for it.
pub const CONVEX: &str = "@exact/convex";

/// The part of [`CONVEX`] that sends files. It is a module of its own because it needs `exact:http`.
pub const CONVEX_UPLOAD: &str = "@exact/convex/upload";

/// The part of [`CONVEX`] that keeps a sign-in in a web page.
pub const CONVEX_STORAGE: &str = "@exact/convex/storage";

/// The part of [`CONVEX`] that leaves a sign-in in a cookie of the auth server.
pub const CONVEX_COOKIE: &str = "@exact/convex/cookie";

/// Why a function outside the session actor cannot use [`CONVEX`].
pub const CONVEX_NEEDS_ACTOR: &str = "`@exact/convex` keeps a connection open, which needs a session actor. In app.json, name its functions in `dataActor`, as in \"dataActor\": {\"scope\": \"session-reset\", \"sources\": [\"messages\"]}.";

/// Why a web app that inlines its `app.ts` cannot use [`CONVEX`].
pub const CONVEX_NEEDS_MODULE: &str =
    "`@exact/convex` runs in the page. In app.json, add \"modules\": [\"app-sources\"].";

/// Why a native host cannot use the browser stores of [`CONVEX`].
pub const CONVEX_KEPT_IN_PAGE: &str = "`keptInStorage` and `cookieAccount` of `@exact/convex` need a web page. On Linux, iOS and macOS, pass `convexAccount` the `read`, `write` and `remove` of `exact:secrets` for a `secret.keep` name. Test a web app with `exact test web`.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModuleOrigin {
    AppAuthored,
    NodeModules,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GrantedCapabilities {
    pub clock: bool,
    pub timers: bool,
    pub crypto_random: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Disposition {
    AdmittedGuardedProbe,
    AdmittedBridgedE14,
    /// `grant` is the line in `grants` that admits the call, if one does.
    AdmittedLazyTrap {
        grant: Option<&'static str>,
    },
    Refused,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub symbol: String,
    pub line: usize,
    pub byte_start: usize,
    pub byte_end: usize,
    pub in_function: bool,
    /// When `true`, the finding is an object-literal shorthand property (`{ window }`)
    /// so trap rewriting emits `window: new function(){throw ...}()` to preserve valid JS syntax.
    pub shorthand_key: bool,
    pub disposition: Disposition,
    pub reason: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdmissionReport {
    /// Segment-relative lines of keys, reads and entropy calls needing confinement.
    pub runtime_keys: Vec<usize>,
    pub findings: Vec<Finding>,
    pub admitted_traps: Vec<Finding>,
    pub bridged_e14: Vec<Finding>,
    pub guarded_probes: Vec<Finding>,
}

impl AdmissionReport {
    /// Strict admission passes ONLY when zero refusals AND zero unwrapped lazy
    /// traps exist (fail-closed when no trap-rewriting pass has run).
    pub fn passed(&self) -> bool {
        self.findings.is_empty() && self.admitted_traps.is_empty()
    }

    /// Passes once the bundler's lazy-trap rewriter wraps every site in `admitted_traps`.
    pub fn passed_after_trap_rewrite(&self) -> bool {
        self.findings.is_empty()
    }
}

/// Origin boundaries in an emitted module can separate a binding from its uses.
pub struct Bundle<'a> {
    src: &'a str,
    locals: OnceCell<locals::Locals>,
}

impl<'a> Bundle<'a> {
    pub fn new(src: &'a str) -> Self {
        Self {
            src,
            locals: OnceCell::new(),
        }
    }

    pub fn confined_stateless(src: &'a str) -> Result<Self, &'static str> {
        Self::confined_native(src, false)
    }

    /// Only for a bytecode-only producer that binds the corresponding profile.
    /// Incomplete segments never establish a new member or property site.
    pub fn confined_native(src: &'a str, actor: bool) -> Result<Self, &'static str> {
        let mut locals = locals::analyze(src, locals::Scope::Confined);
        locals.actor = actor;
        if !locals.parsed {
            return Err("Expected a complete JavaScript module for confined Ibex.");
        }
        Ok(Self {
            src,
            locals: OnceCell::from(locals),
        })
    }

    fn locals(&self) -> &locals::Locals {
        self.locals
            .get_or_init(|| locals::analyze(self.src, locals::Scope::Module))
    }

    /// Return the manifest flag and the first unsupported use on a host without Intl.
    pub fn intl(&self) -> (bool, Option<&Finding>) {
        self.intl_for_host(false)
    }

    /// Skip Locale and DisplayNames on hosts that supply them and report the first remaining unsupported use.
    pub fn intl_for_host(&self, locale: bool) -> (bool, Option<&Finding>) {
        if self.locals.get().is_none() && !locals::might_use_intl(self.src) {
            return (false, None);
        }
        let locals = self.locals();
        let required = if locale { None } else { locals.locale.as_ref() };
        (locals.uses_intl, required.or(locals.native_intl.as_ref()))
    }

    /// Byte offset of a call whose argument failed the proof for this lookup.
    pub fn unproved_input(&self, member_end: usize) -> Option<usize> {
        self.locals.get()?.failed_inputs.get(&member_end).copied()
    }

    /// Findings and trap offsets are relative to the segment.
    pub fn admit_segment(
        &self,
        range: Range<usize>,
        origin: ModuleOrigin,
        grants: GrantedCapabilities,
    ) -> Result<(Cow<'a, str>, AdmissionReport), AdmissionReport> {
        let report = inspect(self, range.clone(), origin, grants);
        if !report.passed_after_trap_rewrite() {
            return Err(report);
        }
        Ok((rewrite(&self.src[range], &report), report))
    }
}

const INTL_UNAVAILABLE: &str = "Native app.ts calls have no Intl provider. Return the raw value \
    and use formatNumber or formatDate in Contract, or format it with an app helper.";

fn intl_remedy(symbol: &str) -> &'static str {
    match symbol {
        "Intl.Locale" => {
            "This carrier cannot infer likely regions. Use Intl.Locale in a \
                bundled app on iOS, macOS, Android or Windows, or import a direct function from exact:app."
        }
        "Intl.DisplayNames" => {
            "Use Intl.DisplayNames in a bundled app on iOS, macOS, Android or Windows, \
                or import a direct function from exact:app for localized names."
        }
        _ => INTL_UNAVAILABLE,
    }
}

/// Standalone app entries have neither a trap rewriter nor an Intl provider.
pub fn check_standalone(src: &str, grants: GrantedCapabilities) -> Result<(), Finding> {
    // The compiler reads app.ts as TypeScript even when a generic call would
    // also parse as JavaScript comparisons.
    let bundle = Bundle {
        src,
        locals: OnceCell::from(locals::analyze_typescript(
            src,
            locals::Scope::Standalone,
            &Default::default(),
        )),
    };
    let report = inspect(&bundle, 0..src.len(), ModuleOrigin::AppAuthored, grants);
    match report
        .findings
        .first()
        .or(report.admitted_traps.first())
        .or_else(|| bundle.intl().1)
    {
        Some(finding) => Err(finding.clone()),
        None => Ok(()),
    }
}

/// Inspects JS/TS source under the total `(origin × position × guard)` table.
pub fn admit_source(
    src: &str,
    origin: ModuleOrigin,
    grants: GrantedCapabilities,
) -> AdmissionReport {
    inspect(&Bundle::new(src), 0..src.len(), origin, grants)
}

fn restricted_property(name: &str) -> bool {
    matches!(name, "constructor" | "eval" | "Function" | "require")
}

fn is_host_global(name: &str) -> bool {
    matches!(name, "crypto" | "Date" | "Math" | "setTimeout")
        || is_foreign_global(name)
        || is_nondeterministic_global(name)
}

fn inspect(
    bundle: &Bundle<'_>,
    range: Range<usize>,
    origin: ModuleOrigin,
    grants: GrantedCapabilities,
) -> AdmissionReport {
    let base = range.start;
    let src = &bundle.src[range];
    let package = origin == ModuleOrigin::NodeModules;
    let confined_read = |start: usize| {
        package
            && bundle
                .locals
                .get()
                .is_some_and(|p| p.confined_reads.contains(&(base + start)))
    };
    let whole_module = src.len() == bundle.src.len();
    let mut report = AdmissionReport {
        runtime_keys: Vec::new(),
        findings: Vec::new(),
        admitted_traps: Vec::new(),
        bridged_e14: Vec::new(),
        guarded_probes: Vec::new(),
    };
    let mut tokens = match tokenize(src) {
        Ok(t) => t,
        Err(err) => {
            report.findings.push(err);
            return report;
        }
    };

    if whole_module && bundle.locals.get().is_none() && may_have_ts_type_annotation(&tokens) {
        if let Some(ts_locals) = locals::parses_as_js_or_analyze_ts(src) {
            let _ = bundle.locals.set(ts_locals);
        }
    }
    let parsed = bundle.locals.get().filter(|_| whole_module);
    if let Some(parsed) = parsed {
        parsed.erase_types(&mut tokens);
    }

    const BRACE_FN: u8 = 1 << 0;
    const BRACE_ASYNC: u8 = 1 << 1;
    const BRACE_OBJ: u8 = 1 << 2;
    const BRACE_EXPR: u8 = 1 << 3;
    const BRACE_CLASS: u8 = 1 << 4;
    let mut brace_flags: Vec<u8> = Vec::with_capacity(16);
    // For each open `(`, the brace depth at which `of` can be the loop keyword: that of a
    // `for (` until its first `;`. In a function body inside the header, `of` is a variable.
    let mut paren_for_depth: Vec<Option<usize>> = Vec::with_capacity(8);
    let mut fn_depth = 0usize;
    let mut pending_fn_paren_depth: Option<usize> = None;
    let mut pending_fn_is_expr = false;
    let mut pending_async = false;
    let mut pending_class_braces: Vec<(bool, usize)> = Vec::new();
    let mut paren_depth = 0usize;
    let mut last_rbrace_was_expr = false;

    let mut i = 0usize;
    while i < tokens.len() {
        let tok = &tokens[i];
        let is_expr_pos = i > 0
            && !matches!(
                &tokens[i - 1].kind,
                TokKind::Other(';') | TokKind::LBrace | TokKind::RBrace | TokKind::ControlRParen
            )
            && !matches!(
                &tokens[i - 1].kind,
                TokKind::Ident(id) if matches!(id.as_ref(), "export" | "default" | "async")
            );
        match &tok.kind {
            TokKind::Ident(id) if id == "async" => {
                pending_async = true;
            }
            TokKind::Ident(id) if id == "function" => {
                pending_fn_paren_depth = Some(paren_depth);
                let prev_async_expr = i >= 2
                    && matches!(&tokens[i - 1].kind, TokKind::Ident(a) if a == "async")
                    && !matches!(
                        &tokens[i - 2].kind,
                        TokKind::Other(';')
                            | TokKind::LBrace
                            | TokKind::RBrace
                            | TokKind::ControlRParen
                    )
                    && !matches!(
                        &tokens[i - 2].kind,
                        TokKind::Ident(id) if matches!(id.as_ref(), "export" | "default")
                    );
                pending_fn_is_expr = is_expr_pos || prev_async_expr;
            }
            TokKind::Ident(id) if id == "class" => {
                pending_class_braces.push((is_expr_pos, paren_depth));
                pending_async = false;
            }
            TokKind::Other('=')
                if matches!(
                    tokens.get(i + 1).map(|t| &t.kind),
                    Some(TokKind::Other('>'))
                ) =>
            {
                if matches!(tokens.get(i + 2).map(|t| &t.kind), Some(TokKind::LBrace)) {
                    pending_fn_paren_depth = Some(paren_depth);
                    pending_fn_is_expr = true;
                }
            }
            TokKind::LParen => {
                let is_for = i > 0
                    && ((matches!(&tokens[i - 1].kind, TokKind::Ident(id) if id == "for")
                        && !follows_name_op(&tokens, i - 1))
                        || (i >= 2
                            && matches!(&tokens[i - 1].kind, TokKind::Ident(id) if id == "await")
                            && matches!(&tokens[i - 2].kind, TokKind::Ident(id) if id == "for")
                            && !follows_name_op(&tokens, i - 2)));
                paren_for_depth.push(is_for.then_some(brace_flags.len()));
                paren_depth += 1;
            }
            TokKind::RParen | TokKind::ControlRParen => {
                let _ = paren_for_depth.pop();
                paren_depth = paren_depth.saturating_sub(1);
            }
            TokKind::LBrace => {
                let class_expr = if pending_class_braces
                    .last()
                    .is_some_and(|&(_, pd)| pd == paren_depth)
                {
                    pending_class_braces.pop().map(|(is_e, _)| is_e)
                } else {
                    None
                };
                let is_class = class_expr.is_some();
                let is_fn = !is_class && pending_fn_paren_depth == Some(paren_depth);
                let is_async = is_fn && pending_async;
                let is_obj = !is_class
                    && brace_opens_object_literal(&tokens, i, pending_fn_paren_depth.is_some());
                let is_expr = is_obj || class_expr == Some(true) || (is_fn && pending_fn_is_expr);
                if is_fn {
                    pending_fn_paren_depth = None;
                    pending_fn_is_expr = false;
                    pending_async = false;
                    fn_depth += 1;
                }
                let mut flags = 0u8;
                if is_fn {
                    flags |= BRACE_FN;
                }
                if is_async {
                    flags |= BRACE_ASYNC;
                }
                if is_obj {
                    flags |= BRACE_OBJ;
                }
                if is_expr {
                    flags |= BRACE_EXPR;
                }
                if is_class {
                    flags |= BRACE_CLASS;
                }
                brace_flags.push(flags);
            }
            TokKind::RBrace => {
                if let Some(flags) = brace_flags.pop() {
                    if flags & BRACE_FN != 0 {
                        fn_depth = fn_depth.saturating_sub(1);
                    }
                    last_rbrace_was_expr = flags & BRACE_EXPR != 0;
                } else {
                    last_rbrace_was_expr = false;
                }
            }
            TokKind::Other(';') => {
                pending_async = false;
                if let Some(depth) = paren_for_depth.last_mut() {
                    *depth = None;
                }
            }
            _ => {}
        }

        let in_fn = fn_depth > 0;
        let top_brace = brace_flags.last().copied().unwrap_or(0);
        let in_obj_literal = top_brace & BRACE_OBJ != 0;
        let in_class_body = top_brace & BRACE_CLASS != 0;
        let is_name = follows_name_op(&tokens, i);
        let prev_is_typeof = i > 0
            && matches!(&tokens[i - 1].kind, TokKind::Ident(id) if id == "typeof")
            && !follows_name_op(&tokens, i - 1)
            && !parsed.is_some_and(|p| p.asserted_typeof.contains(&tokens[i - 1].start));
        let in_prop_key_pos =
            i > 0 && matches!(tokens[i - 1].kind, TokKind::LBrace | TokKind::Other(','));

        // Check the key expression even when the caller may select the property at run time.
        if matches!(tok.kind, TokKind::LBracket) {
            if let Some((eval, close)) = inspect_bracket_key(&tokens, i) {
                let end = tokens[close].end;
                let safe = || bundle.locals().safe_brackets.contains(&(base + end));
                let is_computed_prop_key = in_prop_key_pos
                    && matches!(
                        tokens.get(close + 1).map(|t| &t.kind),
                        Some(TokKind::Other(':'))
                    );
                match eval {
                    ConstStrEval::TooDeep => {
                        report.findings.push(Finding {
                            symbol: "[<deep>]".into(),
                            line: tok.line,
                            byte_start: tok.start,
                            byte_end: end,
                            in_function: in_fn,
                            shorthand_key: false,
                            disposition: Disposition::Refused,
                            reason: "computed property expression nesting exceeds limit",
                        });
                        i = close + 1;
                        continue;
                    }
                    ConstStrEval::Value(key) => {
                        if restricted_property(&key) && !safe() {
                            report.findings.push(Finding {
                                symbol: format!("[\"{key}\"]"),
                                line: tok.line,
                                byte_start: tok.start,
                                byte_end: end,
                                in_function: in_fn,
                                shorthand_key: false,
                                disposition: Disposition::Refused,
                                reason: "computed dynamic code/require property access is build-refused",
                            });
                            i = close + 1;
                            continue;
                        }
                    }
                    ConstStrEval::Dynamic => {
                        let in_for_of_lhs =
                            paren_for_depth.last().copied().flatten() == Some(brace_flags.len());
                        let in_async_context = !in_fn
                            || pending_async
                            || brace_flags
                                .iter()
                                .rev()
                                .find(|&&f| f & BRACE_FN != 0)
                                .is_some_and(|&f| f & BRACE_ASYNC != 0);
                        if (is_computed_member_bracket(
                            &tokens,
                            i,
                            in_for_of_lhs,
                            in_async_context,
                            last_rbrace_was_expr,
                        ) || is_computed_prop_key
                            || parsed.is_some_and(|p| p.unproved_members.contains(&end)))
                            && !is_provably_numeric_bracket(&tokens, i, close)
                            && !safe()
                        {
                            if bundle.locals().runtime_key(base + tok.start, base + end) {
                                report.runtime_keys.push(tok.line);
                                i += 1;
                                continue;
                            }
                            report.findings.push(Finding {
                                symbol: "[<dynamic>]".into(),
                                line: tok.line,
                                byte_start: tok.start,
                                byte_end: end,
                                in_function: in_fn,
                                shorthand_key: false,
                                disposition: Disposition::Refused,
                                reason:
                                    "unresolved dynamic computed member/property key is build-refused",
                            });
                        }
                    }
                }
            }
        }

        // Quoted destructuring / object property key naming dynamic code or require
        // (e.g. `const {"constructor": make} = Math.abs`) — ALWAYS build-refused!
        if let TokKind::Str(key) = &tok.kind {
            if in_prop_key_pos
                && restricted_property(key)
                && matches!(
                    tokens.get(i + 1).map(|t| &t.kind),
                    Some(TokKind::Other(':'))
                )
            {
                report.findings.push(Finding {
                    symbol: format!("\"{key}\":"),
                    line: tok.line,
                    byte_start: tok.start,
                    byte_end: tokens[i + 1].end,
                    in_function: in_fn,
                    shorthand_key: false,
                    disposition: Disposition::Refused,
                    reason: "quoted dynamic code/require property key is build-refused",
                });
                i += 2;
                continue;
            }
        }

        if confined_read(tok.start) {
            report.runtime_keys.push(tok.line);
            i += 1;
            continue;
        }
        if is_name {
            if let TokKind::Ident(prop) = &tok.kind {
                // A class declares each of its private names, so none reaches a built-in member.
                if tokens[i - 1].kind != TokKind::Other('#')
                    && restricted_property(prop)
                    && !bundle
                        .locals()
                        .view_comparisons
                        .contains(&(base + tok.start))
                {
                    report.findings.push(Finding {
                        symbol: format!(".{prop}"),
                        line: tok.line,
                        byte_start: tokens[i - 1].start,
                        byte_end: tok.end,
                        in_function: in_fn,
                        shorthand_key: false,
                        disposition: Disposition::Refused,
                        reason: "member dynamic code/require access (.constructor/.eval/.Function/.require) is build-refused",
                    });
                }
            }
            i += 1;
            continue;
        }

        // Guarded probe 1: ONLY exact non-evaluating `"prop" in globalThis`
        // (must NOT be followed by `.`, `?.`, `[`, `(`, or `` ` ``).
        if let TokKind::Str(prop) = &tok.kind {
            if matches!(tokens.get(i + 1).map(|t| &t.kind), Some(TokKind::Ident(id)) if id == "in")
                && matches!(tokens.get(i + 2).map(|t| &t.kind), Some(TokKind::Ident(id)) if id == "globalThis")
                && tokens.get(i + 3).is_none_or(|t| !is_continuation(&t.kind))
            {
                report.guarded_probes.push(Finding {
                    symbol: format!("\"{prop}\" in globalThis"),
                    line: tok.line,
                    byte_start: tok.start,
                    byte_end: tokens[i + 2].end,
                    in_function: in_fn,
                    shorthand_key: false,
                    disposition: Disposition::AdmittedGuardedProbe,
                    reason: "recognized feature-detection probe",
                });
                i += 3;
                continue;
            }
        }

        let mut refuse = |symbol, byte_end, reason| {
            report.findings.push(Finding {
                symbol,
                line: tok.line,
                byte_start: tok.start,
                byte_end,
                in_function: in_fn,
                shorthand_key: false,
                disposition: Disposition::Refused,
                reason,
            });
        };
        // Dynamic code identifiers — ALWAYS build-refused across all origins!
        if matches!(&tok.kind, TokKind::Ident(id) if id == "eval") {
            refuse(
                "eval".into(),
                tok.end,
                "eval is build-refused across all origins",
            );
            i += 1;
            continue;
        }
        if matches!(&tok.kind, TokKind::Ident(id) if id == "new")
            && matches!(tokens.get(i + 1).map(|t| &t.kind), Some(TokKind::Ident(f)) if f == "Function")
        {
            if confined_read(tokens[i + 1].start) {
                i += 1;
                continue;
            }
            refuse(
                "new Function".into(),
                tokens[i + 1].end,
                "dynamic Function constructor is build-refused",
            );
            i += 2;
            continue;
        }
        if matches!(&tok.kind, TokKind::Ident(id) if id == "Function") {
            refuse(
                "Function".into(),
                tok.end,
                "dynamic Function invocation is build-refused",
            );
            i += 1;
            continue;
        }
        let import_refusal = if import_meta_at(&tokens, i) {
            let reason = if static_member_after(&tokens, i + 2)
                .is_some_and(|(key, _, _)| key == "env")
            {
                "Declare the public setting in app.json env and bundle the read as import.meta.env.NAME."
            } else {
                "App logic has no module URL. Pass the URL as an argument or use an explicit configured URL."
            };
            Some(("import.meta", i + 2, reason))
        } else if matches!(&tok.kind, TokKind::Ident(id) if id == "import")
            && matches!(tokens.get(i + 1).map(|t| &t.kind), Some(TokKind::LParen))
        {
            Some(("import(...)", i + 1, "dynamic import() is build-refused"))
        } else {
            None
        };
        if let Some((symbol, last, reason)) = import_refusal {
            refuse(symbol.into(), tokens[last].end, reason);
            i = last + 1;
            continue;
        }
        // `with (...)` creates dynamic object environments and is forbidden in ES modules.
        if matches!(&tok.kind, TokKind::Ident(id) if id == "with")
            && matches!(tokens.get(i + 1).map(|t| &t.kind), Some(TokKind::LParen))
            && !bundle.locals().methods.contains(&(base + tok.start))
        {
            refuse(
                "with".into(),
                tok.end,
                "with statement creates dynamic object scope and is build-refused",
            );
            i += 1;
            continue;
        }
        // Confined local bindings were handled above. A class constructor defines a method.
        if matches!(&tok.kind, TokKind::Ident(id) if id == "constructor") {
            let prev_is_expr_op = i > 0
                && matches!(
                    &tokens[i - 1].kind,
                    TokKind::LParen
                        | TokKind::LBracket
                        | TokKind::Dot
                        | TokKind::OptDot
                        | TokKind::Other(
                            '=' | ',' | ':' | '?' | '!' | '+' | '-' | '*' | '/' | '&' | '|' | '^'
                        )
                );
            let is_class_ctor = in_class_body
                && !prev_is_expr_op
                && matches!(tokens.get(i + 1).map(|t| &t.kind), Some(TokKind::LParen));
            if !is_class_ctor {
                refuse(
                    "constructor".into(),
                    tok.end,
                    "constructor identifier/destructuring access is build-refused",
                );
                i += 1;
                continue;
            }
        }
        if matches!(&tok.kind, TokKind::Ident(id) if id == "require") {
            if matches!(tokens.get(i + 1).map(|t| &t.kind), Some(TokKind::LParen)) {
                if let Some(close) = find_matching_rparen(&tokens, i + 1) {
                    let mut at = i + 2;
                    match eval_const_string_expr(&tokens, &mut at, 0) {
                        ConstStrEval::TooDeep => {
                            refuse(
                                "require(<deep>)".into(),
                                tokens[close].end,
                                "require() specifier nesting exceeds limit",
                            );
                            i = close + 1;
                            continue;
                        }
                        ConstStrEval::Value(spec) if at == close => {
                            if is_forbidden_builtin_specifier(&spec) {
                                refuse(
                                    spec.into_owned(),
                                    tokens[close].end,
                                    "builtin host module require() is build-refused",
                                );
                            }
                            i = close + 1;
                            continue;
                        }
                        _ => {
                            refuse(
                                "require(<dynamic>)".into(),
                                tokens[close].end,
                                "dynamic require() specifier is build-refused",
                            );
                        }
                    }
                }
            } else {
                // Any non-direct `require` reference (`const load = require`, `(require)(...)`,
                // `require?.(...)`) escapes static specifier validation and is build-refused.
                refuse(
                    "require".into(),
                    tok.end,
                    "aliased or indirect require reference is build-refused",
                );
                i += 1;
                continue;
            }
        }
        if matches!(&tok.kind, TokKind::Ident(id) if id == "from" || id == "import") {
            if let Some(TokKind::Str(spec)) = tokens.get(i + 1).map(|t| &t.kind) {
                if is_forbidden_builtin_specifier(spec) {
                    refuse(
                        spec.as_ref().to_owned(),
                        tokens[i + 1].end,
                        "builtin host module import is build-refused",
                    );
                    i += 2;
                    continue;
                }
            }
        }

        if let TokKind::Ident(name) = &tok.kind {
            // Skip explicit object-literal property keys (`{ window: 1 }`).
            let is_object_key = matches!(
                tokens.get(i + 1).map(|t| &t.kind),
                Some(TokKind::Other(':'))
            ) && (i == 0
                || matches!(tokens[i - 1].kind, TokKind::LBrace | TokKind::Other(',')));
            if is_object_key {
                i += 1;
                continue;
            }

            // Guarded probe 2: ONLY non-evaluating `typeof <ident>` or `typeof <ident>.<prop>`
            // (must NOT be followed by `.`, `?.`, `(`, `[`, or `` ` ``).
            let mut absent_member = false;
            if prev_is_typeof {
                let dot_member = if matches!(tokens.get(i + 1).map(|t| &t.kind), Some(TokKind::Dot))
                {
                    match tokens.get(i + 2) {
                        Some(Tok {
                            kind: TokKind::Ident(m),
                            end,
                            ..
                        }) => Some((m.as_ref(), i + 3, *end)),
                        _ => None,
                    }
                } else {
                    None
                };
                let (sym, after_idx, end) = match dot_member {
                    Some((m, next_i, e)) if !matches!(m, "constructor" | "eval" | "Function") => {
                        (format!("typeof {name}.{m}"), next_i, e)
                    }
                    Some(_) => (String::new(), 0, 0),
                    None => (format!("typeof {name}"), i + 1, tok.end),
                };
                let probe = !sym.is_empty()
                    && tokens
                        .get(after_idx)
                        .is_none_or(|t| !is_continuation(&t.kind));
                // The member form evaluates `<ident>` and throws where no native realm
                // defines it, so a name this pass knows to be absent is checked below as
                // a read. A package may hold the probe behind a guard this pass does not
                // recognize, so there the read is trapped at the top level too.
                absent_member = probe
                    && dot_member.is_some()
                    && (is_foreign_global(name)
                        || is_nondeterministic_global(name)
                        || name == "setTimeout");
                if probe && !absent_member {
                    report.guarded_probes.push(Finding {
                        symbol: sym,
                        line: tok.line,
                        byte_start: tok.start,
                        byte_end: end,
                        in_function: in_fn,
                        shorthand_key: false,
                        disposition: Disposition::AdmittedGuardedProbe,
                        reason: "recognized non-evaluating typeof feature-detection probe",
                    });
                    i = after_idx;
                    if dot_member.is_none() && is_foreign_global(name) {
                        if let Some(read) = guarded_read(&tokens, after_idx, name) {
                            report.guarded_probes.push(Finding {
                                symbol: format!("{name}.{}", read.0),
                                line: tokens[read.1].line,
                                byte_start: tokens[read.1].start,
                                byte_end: read.2,
                                in_function: in_fn,
                                shorthand_key: false,
                                disposition: Disposition::AdmittedGuardedProbe,
                                reason: "read guarded by its own typeof probe; the guard is false in every native realm",
                            });
                            i = read.3;
                        }
                    }
                    continue;
                }
            }

            let name_str = name.as_ref();
            let deferred_browser = |name: &str| {
                let at = base + tok.start;
                is_foreign_global(name)
                    && !matches!(name, "process" | "global")
                    && !(i > 0 && tokens[i - 1].kind == TokKind::Spread)
                    && bundle.locals.get().is_some_and(|p| {
                        p.confined && p.function_reads.contains(&at) && !p.load_reads.contains(&at)
                    })
            };
            if name_str == "globalThis" {
                let (sym, next, end, trap) = match static_member_after(&tokens, i) {
                    Some((m, next, e)) => (
                        format!("globalThis.{m}"),
                        next,
                        e,
                        deferred_browser(&m) && !is_assignment_target(&tokens, i, next),
                    ),
                    None => ("globalThis".into(), i + 1, tok.end, false),
                };
                let probe = sym == "globalThis.crypto"
                    && bundle.locals().crypto_probes.contains(&(base + tok.start));
                let (entries, disposition, reason) = if trap {
                    (
                        &mut report.admitted_traps,
                        Disposition::AdmittedLazyTrap { grant: None },
                        "replaced by a throw that names the global",
                    )
                } else if probe {
                    (
                        &mut report.guarded_probes,
                        Disposition::AdmittedGuardedProbe,
                        "guarded crypto reference with checked uses",
                    )
                } else {
                    let reason = if sym == "globalThis.Intl" {
                        INTL_UNAVAILABLE
                    } else {
                        "unguarded globalThis access is build-refused"
                    };
                    (&mut report.findings, Disposition::Refused, reason)
                };
                entries.push(Finding {
                    symbol: sym,
                    line: tok.line,
                    byte_start: tok.start,
                    byte_end: end,
                    in_function: trap || in_fn,
                    shorthand_key: false,
                    disposition,
                    reason,
                });
                i = next;
                continue;
            }

            // The member can start in a different origin from its receiver.
            let possible_call = match tokens.get(i + 2).map(|t| &t.kind) {
                Some(TokKind::Ident(method)) => locals::crypto_method(method),
                None => !whole_module,
                _ => false,
            };
            let crypto_call =
                possible_call && bundle.locals().crypto_calls.contains(&(base + tok.start));
            // A package may keep an unused HTTP fallback in a method. The actor
            // has no global fetch. Trap only a proven read of the unbound name.
            let actor_fetch = name_str == "fetch"
                && package
                && bundle
                    .locals
                    .get()
                    .is_some_and(|p| p.actor && p.function_reads.contains(&(base + tok.start)));
            if !crypto_call && !actor_fetch && !is_host_global(name_str) {
                i += 1;
                continue;
            }

            // Detect object-literal shorthand property (`{ window }` or `{ a: 1, window }`)
            // so lazy-trap rewriting preserves the property key as `window: <trap>`.
            let is_shorthand = in_obj_literal
                && i > 0
                && matches!(tokens[i - 1].kind, TokKind::LBrace | TokKind::Other(','))
                && matches!(
                    tokens.get(i + 1).map(|t| &t.kind),
                    Some(TokKind::RBrace | TokKind::Other(','))
                );

            // The scan above takes the body of a method for a block.
            // A throw in a function that runs at load would stop the app before it starts.
            let in_function = || {
                let (at, locals) = (base + tok.start, bundle.locals());
                (in_fn || locals.function_reads.contains(&at)) && !locals.load_reads.contains(&at)
            };
            let mut bridge = |symbol, byte_end, reason| {
                report.bridged_e14.push(Finding {
                    symbol,
                    line: tok.line,
                    byte_start: tok.start,
                    byte_end,
                    in_function: in_fn,
                    shorthand_key: false,
                    disposition: Disposition::AdmittedBridgedE14,
                    reason,
                });
            };
            if crypto_call
                || name_str == "crypto"
                    && !bundle
                        .locals()
                        .names
                        .contains(&(base + tok.start, base + tok.end))
            {
                let static_mem = static_member_after(&tokens, i);
                let digest = static_mem
                    .as_ref()
                    .filter(|(m, _, _)| m == "subtle")
                    .and_then(|(_, ni, _)| static_member_after(&tokens, ni - 1))
                    .filter(|(m, ni, _)| {
                        m == "digest"
                            && matches!(
                                (
                                    tokens.get(*ni).map(|t| &t.kind),
                                    tokens.get(ni + 1).map(|t| &t.kind),
                                ),
                                (Some(TokKind::LParen), _)
                                    | (Some(TokKind::OptDot), Some(TokKind::LParen))
                            )
                    });
                let (sym, next_i, end) = match (&digest, &static_mem) {
                    (Some((_, ni, e)), _) => ("crypto.subtle.digest".into(), *ni, *e),
                    (None, Some((m, ni, e))) => (format!("crypto.{m}"), *ni, *e),
                    (None, None) => ("crypto".into(), i + 1, tok.end),
                };
                let assign_lhs = is_assignment_target(&tokens, i, next_i);
                if !assign_lhs
                    && grants.crypto_random
                    && (digest.is_some()
                        || matches!(sym.as_str(), "crypto.getRandomValues" | "crypto.randomUUID"))
                {
                    bridge(sym, end, "bridged E14 deterministic crypto under grant");
                } else {
                    let granted = digest.is_some()
                        || matches!(sym.as_str(), "crypto.getRandomValues" | "crypto.randomUUID");
                    record_ungranted(
                        &mut report,
                        sym,
                        tok.line,
                        tok.start,
                        end,
                        package,
                        !assign_lhs && in_function(),
                        granted.then_some("crypto.random"),
                        is_shorthand,
                        "crypto grant missing or unresolved crypto alias/access",
                    );
                }
                i = next_i;
                continue;
            }

            if name_str == "Date" {
                let static_mem = static_member_after(&tokens, i);
                if let Some((ref prop, ni, _)) = static_mem {
                    if !is_assignment_target(&tokens, i, ni)
                        && matches!(prop.as_ref(), "UTC" | "parse")
                    {
                        i = ni;
                        continue;
                    }
                }
                let (sym, next_i, end) = match &static_mem {
                    Some((m, ni, e)) if m == "now" => ("Date.now".into(), *ni, *e),
                    _ => ("Date".into(), i + 1, tok.end),
                };
                let assign_lhs = is_assignment_target(&tokens, i, next_i);
                if !assign_lhs && grants.clock {
                    bridge(sym, end, "bridged E14 deterministic clock under grant");
                } else {
                    record_ungranted(
                        &mut report,
                        sym,
                        tok.line,
                        tok.start,
                        end,
                        package,
                        !assign_lhs && in_function(),
                        Some("clock"),
                        is_shorthand,
                        "ungranted Date clock access or alias",
                    );
                }
                i = next_i;
                continue;
            }

            // Inherited members and an alias of `Math` could reach a function constructor or
            // an unchecked `random`.
            if name_str == "Math" {
                let static_mem = static_member_after(&tokens, i);
                // Only a stateless build finds these calls, so no other output names the grant.
                let random_call = || {
                    let locals = bundle.locals.get();
                    locals.is_some_and(|p| p.random_calls.contains(&(base + tok.start)))
                };
                match static_mem {
                    Some((ref prop, ni, _))
                        if !is_assignment_target(&tokens, i, ni) && is_safe_math_member(prop) =>
                    {
                        i = ni;
                        continue;
                    }
                    Some((ref prop, ni, end))
                        if prop == "random" && package && grants.crypto_random && random_call() =>
                    {
                        bridge(
                            "Math.random".into(),
                            end,
                            "stateless dependency draws session entropy under crypto.random",
                        );
                        // Shared output would carry the call to a host that refuses it.
                        report.runtime_keys.push(tok.line);
                        i = ni;
                        continue;
                    }
                    Some((ref prop, ni, e)) if prop == "constructor" => {
                        report.findings.push(Finding {
                            symbol: "Math.constructor".into(),
                            line: tok.line,
                            byte_start: tok.start,
                            byte_end: e,
                            in_function: in_fn,
                            shorthand_key: false,
                            disposition: Disposition::Refused,
                            reason: "member dynamic code access (.constructor) is build-refused",
                        });
                        i = ni;
                        continue;
                    }
                    Some((prop, ni, e)) => {
                        let assign_lhs = is_assignment_target(&tokens, i, ni);
                        let granted = package && random_call();
                        record_ungranted(
                            &mut report,
                            format!("Math.{prop}"),
                            tok.line,
                            tok.start,
                            e,
                            package,
                            !assign_lhs && in_function(),
                            granted.then_some("crypto.random"),
                            false,
                            if granted {
                                "this call in a package needs the `crypto.random` grant"
                            } else {
                                "non-allowlisted Math member (random or alias-exposing inherited method)"
                            },
                        );
                        i = ni;
                        continue;
                    }
                    None => {
                        let bare_assign_lhs = is_assignment_target(&tokens, i, i + 1);
                        record_ungranted(
                            &mut report,
                            "Math".into(),
                            tok.line,
                            tok.start,
                            tok.end,
                            package,
                            !bare_assign_lhs && in_function(),
                            None,
                            is_shorthand,
                            "unresolved Math alias or dynamic computed access",
                        );
                        i += 1;
                        continue;
                    }
                }
            }

            if name_str == "setTimeout" {
                let bare_assign_lhs = is_assignment_target(&tokens, i, i + 1);
                if !bare_assign_lhs && grants.timers {
                    bridge(
                        "setTimeout".into(),
                        tok.end,
                        "bridged E14 deterministic timer under grant",
                    );
                } else {
                    record_ungranted(
                        &mut report,
                        "setTimeout".into(),
                        tok.line,
                        tok.start,
                        tok.end,
                        package,
                        !bare_assign_lhs && (absent_member || in_function()),
                        None,
                        is_shorthand,
                        "ungranted setTimeout",
                    );
                }
                i += 1;
                continue;
            }

            if actor_fetch
                || (is_foreign_global(name_str)
                    && !bundle
                        .locals()
                        .names
                        .contains(&(base + tok.start, base + tok.end)))
                || is_nondeterministic_global(name_str)
            {
                let bare_assign_lhs = is_assignment_target(&tokens, i, i + 1);
                record_ungranted(
                    &mut report,
                    name_str.to_owned(),
                    tok.line,
                    tok.start,
                    tok.end,
                    package || deferred_browser(name_str),
                    !bare_assign_lhs
                        && !(i > 0 && tokens[i - 1].kind == TokKind::Spread)
                        && (absent_member || in_function()),
                    None,
                    is_shorthand,
                    "foreign host or nondeterministic global",
                );
                i += 1;
                continue;
            }
        }
        i += 1;
    }
    report
}

/// Runs admission and rewrites any admitted `node_modules` lazy-trap sites to explicit
/// throws so emitted bundles never retain unrewritten forbidden globals, preserving
/// valid syntax for shorthand object properties. A trap throws the `ReferenceError`
/// that a read of an absent global raises, with a message that names the global and the
/// grant that admits the call.
pub fn admit_and_rewrite_traps(
    src: &str,
    origin: ModuleOrigin,
    grants: GrantedCapabilities,
) -> Result<(String, AdmissionReport), AdmissionReport> {
    Bundle::new(src)
        .admit_segment(0..src.len(), origin, grants)
        .map(|(text, report)| (text.into_owned(), report))
}

fn rewrite<'a>(src: &'a str, report: &AdmissionReport) -> Cow<'a, str> {
    if report.admitted_traps.is_empty() {
        return Cow::Borrowed(src);
    }
    let traps = &report.admitted_traps;
    let mut rewritten = String::with_capacity(src.len() + traps.len() * 72);
    let mut cursor = 0usize;
    // Inspection consumes each trap's tokens before it records the next site.
    for trap in traps {
        rewritten.push_str(&src[cursor..trap.byte_start]);
        if trap.shorthand_key {
            rewritten.push_str(&src[trap.byte_start..trap.byte_end]);
            rewritten.push_str(": ");
        }
        // This expression can follow `new`, and a line that ends without a semicolon.
        rewritten.push_str("new function(){throw new ReferenceError(\"Native code may not read `");
        for ch in trap.symbol.chars() {
            match ch {
                '\\' => rewritten.push_str("\\\\"),
                '"' => rewritten.push_str("\\\""),
                _ => rewritten.push(ch),
            }
        }
        rewritten.push('`');
        if let Disposition::AdmittedLazyTrap { grant: Some(grant) } = trap.disposition {
            rewritten.push_str(" without the `");
            rewritten.push_str(grant);
            rewritten.push_str("` grant");
        }
        rewritten.push_str("\")}()");
        cursor = trap.byte_end;
    }
    rewritten.push_str(&src[cursor..]);
    Cow::Owned(rewritten)
}

/// Whether a statement can end after this token. The words excluded here take the
/// `typeof` that follows them as their operand or type.
pub(crate) fn ends_operand(kind: &TokKind<'_>) -> bool {
    use TokKind::*;
    match kind {
        Num | Str(_) | Regex | RParen | RBracket | TemplateEnd | PostfixUpdate => true,
        Ident(word) => !matches!(
            word.as_ref(),
            "typeof"
                | "void"
                | "delete"
                | "await"
                | "in"
                | "instanceof"
                | "as"
                | "satisfies"
                | "keyof"
        ),
        _ => false,
    }
}

/// `typeof X !== "undefined" && X.p` (or `? X.p`, `&& typeof X.p`, `=== "object"`, or
/// the bundler's `typeof X < "u"`): a foreign global no native realm defines, read only
/// behind a check that it exists, so the read never runs. Returns the property, the
/// read's first token, its end byte and the index after it.
fn guarded_read<'a>(
    tokens: &'a [Tok<'a>],
    at: usize,
    name: &str,
) -> Option<(Cow<'a, str>, usize, usize, usize)> {
    use TokKind::*;
    // The comparison must be the whole test. An operator on its left that binds tighter
    // than `&&` takes the `typeof` or the comparison as an operand, and the read can run:
    // `flag || typeof X !== "undefined" ? X.p : 0`, `!typeof X !== "undefined" && X.p`.
    let before = |back: usize| (at - 2).checked_sub(back).map(|i| &tokens[i].kind);
    let whole_test = match (before(2), before(1)) {
        (_, None) => true,
        (_, Some(LParen | LBracket | LBrace | RBrace | ControlRParen)) => true,
        (_, Some(Other(',' | ';' | ':'))) => true,
        (_, Some(Ident(word))) if word == "return" => true,
        // `typeof` cannot continue an operand, so on a new line it starts a statement.
        (_, Some(kind)) if tokens[at - 3].line < tokens[at - 2].line && ends_operand(kind) => true,
        (Some(Other('&')), Some(Other('&'))) | (Some(Other('=')), Some(Other('>'))) => true,
        (left, Some(Other('='))) => !matches!(left, Some(Other('=' | '!' | '<' | '>'))),
        (left, Some(Other('?'))) => !matches!(left, Some(Other('?'))),
        _ => false,
    };
    if !whole_test {
        return None;
    }
    let other = |i: usize, c: char| tokens.get(i).is_some_and(|t| t.kind == TokKind::Other(c));
    let (op, mut i) = match (other(at, '!'), other(at, '='), other(at, '<')) {
        (true, _, _) => ('!', at + 1),
        (_, true, _) => ('=', at + 1),
        (_, _, true) => ('<', at + 1),
        _ => return None,
    };
    if op != '<' {
        if !other(i, '=') {
            return None;
        }
        i += if other(i + 1, '=') { 2 } else { 1 };
    }
    let Some(TokKind::Str(kind)) = tokens.get(i).map(|t| &t.kind) else {
        return None;
    };
    let exists = match op {
        '!' => kind == "undefined",
        '=' => matches!(kind.as_ref(), "object" | "function"),
        _ => kind == "u",
    };
    if !exists {
        return None;
    }
    i += 1;
    i += if other(i, '&') && other(i + 1, '&') {
        2
    } else if other(i, '?') {
        1
    } else {
        return None;
    };
    // `typeof X.p` behind the guard is the same read of `X`.
    if matches!(tokens.get(i).map(|t| &t.kind), Some(Ident(word)) if word == "typeof") {
        i += 1;
    }
    if !matches!(tokens.get(i).map(|t| &t.kind), Some(TokKind::Ident(n)) if n == name) {
        return None;
    }
    let (prop, next, end) = static_member_after(tokens, i)?;
    if restricted_property(&prop)
        || is_assignment_target(tokens, i, next)
        || tokens.get(next).is_some_and(|t| is_continuation(&t.kind))
    {
        return None;
    }
    Some((prop, i, end, next))
}

#[allow(clippy::too_many_arguments)]
fn record_ungranted(
    report: &mut AdmissionReport,
    symbol: String,
    line: usize,
    byte_start: usize,
    byte_end: usize,
    may_trap: bool,
    deferred: bool,
    grant: Option<&'static str>,
    shorthand_key: bool,
    reason: &'static str,
) {
    if may_trap && deferred {
        report.admitted_traps.push(Finding {
            symbol,
            line,
            byte_start,
            byte_end,
            in_function: true,
            shorthand_key,
            disposition: Disposition::AdmittedLazyTrap { grant },
            reason: "replaced by a throw that names the global",
        });
    } else {
        report.findings.push(Finding {
            symbol,
            line,
            byte_start,
            byte_end,
            in_function: deferred,
            shorthand_key: false,
            disposition: Disposition::Refused,
            reason,
        });
    }
}

#[cfg(test)]
#[test]
fn plain_properties_borrow_source_without_resolving_locals() {
    let src = "const obj = {first: '東京', second: `two`};";
    let bundle = Bundle::new(src);
    let report = inspect(
        &bundle,
        0..src.len(),
        ModuleOrigin::AppAuthored,
        Default::default(),
    );
    assert!(report.passed());
    assert!(bundle.locals.get().is_none());
    let mut words = Vec::new();
    for token in tokenize(src).unwrap() {
        if let TokKind::Ident(word) | TokKind::Str(word) = token.kind {
            assert!(matches!(word, Cow::Borrowed(_)));
            words.push(word);
        }
    }
    assert_eq!(words, ["const", "obj", "first", "東京", "second", "two"]);
}
