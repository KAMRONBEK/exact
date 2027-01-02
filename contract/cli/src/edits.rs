//! Multi-file `contract check` and machine-applicable `exact_diag::Fix` edit harvesting
//! (`LLP 1223.003` D2).
//!
//! Produces one canonical edit schema aligned with `exact_diag::Fix` (`"sha256:<64-hex>"`
//! revisions, `"text"` replacements, and kebab-case `"machine-applicable" | "possibly-wrong" | "none"`
//! applicability) consumable directly by both `contract check --fix` and `exact fix`.

mod picked_path;
mod rewrite;
mod size_prop;
mod slate_legacy;
use rewrite::{
    extract_backticked_after, extract_missing_match_arms, find_app_uses_close_bracket,
    find_match_insert_point, ident_at, insert_virtualized_attr, needs_argument_comma,
    parse_refinement_bounds, rewrite_brace_call_parens, rewrite_exact_idiom,
    rewrite_method_form_call, sibling_use_fix,
};
pub(crate) use slate_legacy::record_copy_replacement;

use crate::CompileError;
use contract_syntax::Span;
use sha2::{Digest, Sha256};
use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::path::Path;

/// Fix applicability aligned with `exact_diag::Applicability` (`LLP 1223.003` D2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixApplicability {
    /// Safe to apply mechanically without user confirmation.
    MachineApplicable,
    /// Plausible repair that needs author review; never auto-applied.
    PossiblyWrong,
    /// Guidance only.
    None,
}

impl FixApplicability {
    /// Kebab-case wire string matching `exact_diag::Applicability`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MachineApplicable => "machine-applicable",
            Self::PossiblyWrong => "possibly-wrong",
            Self::None => "none",
        }
    }
}

/// Single UTF-8 byte replacement aligned with `exact_diag::Replacement`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextReplacement {
    /// Inclusive start UTF-8 byte offset.
    pub start: usize,
    /// Exclusive end UTF-8 byte offset.
    pub end: usize,
    /// Replacement text.
    pub text: String,
}

/// Per-file edit bundle carrying `"sha256:<64-hex>"` revision aligned with `exact_diag::FileEdit`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileReplacement {
    /// File path as authored/resolved.
    pub file: String,
    /// `"sha256:<64-hex>"` digest of the file content this edit targets.
    pub revision: String,
    /// Non-overlapping replacements in UTF-8 byte order.
    pub replacements: Vec<TextReplacement>,
}

/// Structured diagnostic fix aligned with `exact_diag::Fix`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagnosticFix {
    /// Human-readable title describing the repair.
    pub title: String,
    /// Safety classification.
    pub applicability: FixApplicability,
    /// Per-file byte replacements.
    pub files: Vec<FileReplacement>,
}

impl DiagnosticFix {
    /// Serialize into `exact_diag::Fix`-compatible JSON (`action.kind = "edit"`).
    pub fn to_json_value(&self) -> serde_json::Value {
        serde_json::json!({
            "title": self.title,
            "applicability": self.applicability.as_str(),
            "action": {
                "kind": "edit",
                "files": self.files.iter().map(|f| serde_json::json!({
                    "file": f.file,
                    "revision": f.revision,
                    "replacements": f.replacements.iter().map(|r| serde_json::json!({
                        "start": r.start,
                        "end": r.end,
                        "text": r.text,
                    })).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
            }
        })
    }
}

/// One diagnostic from `check_path` / `check_path_source` together with harvested fixes
/// and typed `?` hole metadata when `error.id == "type-hole"`.
#[derive(Debug, Clone, PartialEq)]
pub struct CheckDiagnostic {
    /// Compiler diagnostic (error or warning).
    pub error: CompileError,
    /// Structured typed-hole metadata directly from `contract_types` (never prose-parsed).
    pub hole: Option<contract_types::HoleInfo>,
    /// Harvested structured edits (may be empty).
    pub fixes: Vec<DiagnosticFix>,
}

impl CheckDiagnostic {
    /// Serialize the diagnostic, hole metadata and fixes captured by this check.
    pub fn to_json_value(&self) -> serde_json::Value {
        self.error.json_with_edits(self.hole.as_ref(), &self.fixes)
    }
}

impl From<CompileError> for CheckDiagnostic {
    fn from(error: CompileError) -> Self {
        CheckDiagnostic {
            error,
            hole: None,
            fixes: Vec::new(),
        }
    }
}

/// Serialize a [`contract_types::HoleInfo`] into canonical structured JSON.
pub fn hole_info_json(info: &contract_types::HoleInfo) -> serde_json::Value {
    serde_json::json!({
        "context": info.context,
        "expected": info.expected,
        "inScope": info.in_scope.iter().map(|(n, t)| serde_json::json!({
            "name": n,
            "type": t,
        })).collect::<Vec<_>>(),
        "candidates": info.candidates,
    })
}

/// Multi-file check report produced by [`check_path`] and [`check_path_source`].
#[derive(Debug, Clone)]
pub struct CheckReport {
    /// Entry file display path.
    pub file: String,
    /// True iff no error-severity diagnostic was emitted (warnings alone keep `ok = true`).
    pub ok: bool,
    /// All diagnostics in compiler order (uncapped for `type-hole` and `analyze-read-after-assign`).
    pub diagnostics: Vec<CheckDiagnostic>,
    /// Exact source texts observed for every file referenced in diagnostics.
    pub files: BTreeMap<String, String>,
}

impl CheckReport {
    /// Count of error-severity (non-warning) diagnostics.
    pub fn error_count(&self) -> usize {
        self.diagnostics
            .iter()
            .filter(|d| !d.error.is_warning())
            .count()
    }

    /// Serialize to JSON for `contract check --json`.
    pub fn to_json_value(&self) -> serde_json::Value {
        serde_json::json!({
            "file": self.file,
            "ok": self.ok,
            "errors": self.error_count(),
            "diagnostics": self.diagnostics.iter().map(CheckDiagnostic::to_json_value).collect::<Vec<_>>(),
        })
    }
}

/// Compute `"sha256:<64-hex>"` matching `exact_diag::revision`.
pub fn sha256_revision(text: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let digest = Sha256::digest(text.as_bytes());
    let mut out = String::with_capacity(7 + 64);
    out.push_str("sha256:");
    for byte in digest {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0xf) as usize] as char);
    }
    out
}

/// Convert a 1-based `(line, col, end_col)` [`Span`] into clamped UTF-8 byte offsets `[start, end)`.
pub fn span_byte_range(text: &str, span: Span) -> Option<(usize, usize)> {
    let start = match span.line {
        0 => return None,
        1 => 0,
        n => text.match_indices('\n').nth(n as usize - 2)?.0 + 1,
    };
    let line = text[start..].split('\n').next()?;
    Some(on_line(line, start, span))
}

/// Resolve spans against one immutable source, indexing lines as they are requested.
pub fn span_ranges(text: &str) -> impl FnMut(Span) -> Option<(usize, usize)> + '_ {
    let mut breaks = Vec::new();
    move |span| indexed_range(text, &mut breaks, span)
}

/// Resolve a file's byte spans to diagnostic ranges with character columns.
pub fn diagnostic_ranges(
    file: String,
    text: &str,
) -> impl FnMut(Span) -> Option<exact_diag::Range> + '_ {
    let mut lookup = span_ranges(text);
    move |span| {
        let Some((start, end)) = lookup(span) else {
            // The lexer places EOF on the next line even without a final newline.
            return (span.col == 1
                && span.end_col == 1
                && span.line as usize == text.lines().count() + 1)
                .then(|| exact_diag::Range::in_text(&file, text, text.len(), text.len()));
        };
        let prefix = text[..start].rsplit('\n').next().unwrap();
        Some(exact_diag::Range {
            file: file.clone(),
            start,
            end,
            line: span.line as usize,
            column: prefix.chars().count() + 1,
        })
    }
}

fn indexed_range(text: &str, breaks: &mut Vec<usize>, span: Span) -> Option<(usize, usize)> {
    let line = span.line.checked_sub(1)? as usize;
    while breaks.len() <= line {
        let start = breaks.last().map_or(0, |at| at + 1);
        let rest = text.get(start..)?;
        breaks.push(start + rest.find('\n').unwrap_or(rest.len()));
    }
    let start = line.checked_sub(1).map_or(0, |i| breaks[i] + 1);
    Some(on_line(&text[start..breaks[line]], start, span))
}

pub(crate) fn on_line(line: &str, start: usize, span: Span) -> (usize, usize) {
    let at = |col: u32| start + line.floor_char_boundary(col.saturating_sub(1) as usize);
    (at(span.col), at(span.end_col.max(span.col)))
}

/// Unambiguous non-Contract tag aliases harvested as `MachineApplicable` renames.
fn unambiguous_tag_rename(tag: &str) -> Option<&'static str> {
    Some(match tag {
        "hstack" => "row",
        "vstack" => "column",
        "divider" => "hr",
        "span" => "text",
        "img" => "image",
        _ => return None,
    })
}

fn single_edit_fix(
    title: impl Into<String>,
    applicability: FixApplicability,
    file: &str,
    revision: String,
    span: (usize, usize),
    replacement: impl Into<String>,
) -> DiagnosticFix {
    DiagnosticFix {
        title: title.into(),
        applicability,
        files: vec![FileReplacement {
            file: file.to_string(),
            revision,
            replacements: vec![TextReplacement {
                start: span.0,
                end: span.1,
                text: replacement.into(),
            }],
        }],
    }
}

#[derive(Default)]
struct FileFixCache {
    breaks: Vec<usize>,
    revision: OnceCell<String>,
    retired: OnceCell<Vec<(usize, usize, String)>>,
}

impl FileFixCache {
    fn revision(&self, text: &str) -> String {
        self.revision.get_or_init(|| sha256_revision(text)).clone()
    }
    fn retired(&self, text: &str) -> &[(usize, usize, String)] {
        self.retired
            .get_or_init(|| contract_syntax::migrate::retired_edits(text))
    }
}

/// Harvest structured edits for a single `CompileError` given its exact file text.
pub fn fixes_for_error(error: &CompileError, file_display: &str, text: &str) -> Vec<DiagnosticFix> {
    let range = span_byte_range(text, error.span);
    fixes_for_error_with_hole(
        error,
        None,
        file_display,
        text,
        range,
        &FileFixCache::default(),
    )
}

/// Harvest structured edits for a single `CompileError`, preferring typed [`HoleInfo`]
/// over prose fallback when available.
fn fixes_for_error_with_hole(
    error: &CompileError,
    hole: Option<&contract_types::HoleInfo>,
    file_display: &str,
    text: &str,
    range: Option<(usize, usize)>,
    cache: &FileFixCache,
) -> Vec<DiagnosticFix> {
    let mut fixes = Vec::new();
    let mut push = |title: String, app, span, rep: String| {
        fixes.push(single_edit_fix(
            title,
            app,
            file_display,
            cache.revision(text),
            span,
            rep,
        ));
    };

    // Only a complete method rewrite is safe. A nearby edit can remove the name alone.
    // `syntax-method-form`: `length(xs)` -> `xs.length`, `method(recv, args)` -> `recv.method(args)`.
    if error.id == "syntax-method-form" {
        if let Some((start, _)) = range {
            if let Some((call_end, replacement)) = rewrite_method_form_call(text, start) {
                push(
                    format!("Rewrite as method call `{replacement}`"),
                    FixApplicability::MachineApplicable,
                    (start, call_end),
                    replacement,
                );
                return fixes;
            }
        }
    } else if contract_syntax::migrate::is_retired(&error.id) {
        if let Some((start, end)) = range {
            let retired = cache.retired(text);
            let first = retired.partition_point(|(s, ..)| *s < start.saturating_sub(2));
            let matching: Vec<TextReplacement> = retired[first..]
                .iter()
                .take_while(|(s, ..)| *s <= end + 2)
                .map(|(s, e, t)| TextReplacement {
                    start: *s,
                    end: *e,
                    text: t.clone(),
                })
                .collect();
            if !matching.is_empty() {
                return vec![DiagnosticFix {
                    title: format!("Rewrite retired spelling ({})", error.id),
                    applicability: FixApplicability::MachineApplicable,
                    files: vec![FileReplacement {
                        file: file_display.to_string(),
                        revision: cache.revision(text),
                        replacements: matching,
                    }],
                }];
            }
        }
    }

    // `syntax-brace-call-parens`: `text "hi"` inside `{ ... }` -> `text("hi")`.
    if error.id == "syntax-brace-call-parens" {
        if let Some((start, _)) = range {
            if let Some((rs, re, rep)) = rewrite_brace_call_parens(text, start) {
                push(
                    "Wrap element arguments in parentheses".into(),
                    FixApplicability::MachineApplicable,
                    (rs, re),
                    rep,
                );
                return fixes;
            }
        }
    }

    // `syntax-nested-optional`: add the record the message declares and write its name.
    if error.id == "syntax-nested-optional" {
        let declared = error.message.split('`').find(|q| q.starts_with("type "));
        let name = declared.and_then(|d| d.split(' ').nth(1));
        // A type of several lines has only its last `?` as the span.
        let written = range.filter(|&(start, _)| !text[start..].starts_with('?'));
        if let (Some(declared), Some(name), Some((start, end))) = (declared, name, written) {
            let title = format!("Declare `{declared}` and write `{name}?`");
            push(
                title,
                FixApplicability::MachineApplicable,
                (start, end),
                format!("{name}?"),
            );
            let gap = if text.ends_with('\n') { "\n" } else { "\n\n" };
            fixes[0].files[0].replacements.push(TextReplacement {
                start: text.len(),
                end: text.len(),
                text: format!("{gap}{declared}\n"),
            });
            return fixes;
        }
    }

    let read_path = |range| {
        picked_path::picked_path_fix(error, file_display, text, range, cache.revision(text))
    };
    if let Some(fix) = range.and_then(read_path) {
        return vec![fix];
    }

    // Renamed element / style / event attributes via canonical `contract_lower::tags::renamed`.
    if matches!(
        error.id.as_str(),
        "lower-unknown-attr" | "lower-renamed-attr" | "type-unknown-prop" | "syntax-renamed-attr"
    ) {
        if let Some((start, end)) = range {
            let (ts, te, tok) = ident_at(text, start, end);
            if let Some(new_name) = contract_lower::tags::renamed(tok).filter(|n| !n.contains(' '))
            {
                push(
                    format!("Rename `{tok}` to `{new_name}`"),
                    FixApplicability::MachineApplicable,
                    (ts, te),
                    new_name.into(),
                );
                return fixes;
            }
        }
    }

    // Unambiguous tag renames (`hstack` -> `row`, `vstack` -> `column`, `divider` -> `hr`, `span` -> `text`, `img` -> `image`).
    if error.id == "lower-unknown-tag" {
        if let Some((start, end)) = range {
            let (ts, te, tok) = ident_at(text, start, end);
            if let Some(new_tag) = unambiguous_tag_rename(tok) {
                push(
                    format!("Rename tag `{tok}` to `{new_tag}`"),
                    FixApplicability::MachineApplicable,
                    (ts, te),
                    new_tag.into(),
                );
                return fixes;
            }
        }
    }

    // Exact-equivalent method/Math idiom rewrites (`contains` -> `includes`, `replace` -> `replaceAll`,
    //    `substring` -> `slice`, `Math.floor/ceil/round` -> `floor/ceil/round`).
    if matches!(
        error.id.as_str(),
        "type-unknown-method"
            | "type-refused-idiom"
            | "type-unknown-name"
            | "type-unknown-field"
            | "type-member-non-record"
            | "syntax-refused-idiom"
            | "syntax-method-call"
    ) {
        if let Some((start, end)) = range {
            if let Some((rs, re, rep, title)) = rewrite_exact_idiom(text, start, end) {
                push(title, FixApplicability::MachineApplicable, (rs, re), rep);
                return fixes;
            }
        }
    }

    if error.id == "lower-level-without-heading" {
        if let Some((at, _)) = range.filter(|&(start, end)| &text[start..end] == "aria-level") {
            let role = if needs_argument_comma(&text[..at]) {
                "role=\"heading\", "
            } else {
                "role=\"heading\" "
            };
            push(
                "Mark this element as a heading".into(),
                FixApplicability::PossiblyWrong,
                (at, at),
                role.into(),
            );
            return fixes;
        }
    }

    // `lower-list-virtualized`: insert `virtualized=true` on `list`.
    if error.id == "lower-list-virtualized" {
        if let Some((start, end)) = range {
            if let Some((ins, ins_text)) = insert_virtualized_attr(text, start, end) {
                push(
                    "Add `virtualized=true` to `list`".into(),
                    FixApplicability::MachineApplicable,
                    (ins, ins),
                    ins_text,
                );
                return fixes;
            }
        }
    }

    // Contract Slate v1 / LLP 1249 local retired spellings (`exact fix`).
    if error.id == "type-unknown-prop" {
        if let Some(fix) = size_prop::size_prop_fix(error, file_display, text, cache) {
            return vec![fix];
        }
    }

    if let Some(fix) = slate_legacy::slate_legacy_fix(error, file_display, text, range, cache) {
        fixes.push(fix);
        return fixes;
    }

    // `PossiblyWrong` suggestions (never auto-applied).
    if error.id == "syntax-no-out-member" {
        if let Some((start, end)) = range {
            let (ts, te, tok) = ident_at(text, start, end);
            if tok == "out" {
                push(
                    "Replace `out` with `derive`".into(),
                    FixApplicability::PossiblyWrong,
                    (ts, te),
                    "derive".into(),
                );
            }
        }
    } else if error.id == "type-hole" {
        if let Some((start, end)) = range {
            let owned_fallback;
            let info = match hole {
                Some(h) => Some(h),
                None => {
                    owned_fallback = contract_types::HoleInfo::from_message(&error.message);
                    owned_fallback.as_ref()
                }
            };
            if let Some(cand) = info
                .filter(|i| i.candidates.len() == 1)
                .map(|i| &i.candidates[0])
            {
                push(
                    format!("Fill typed hole `?` with `{cand}`"),
                    FixApplicability::PossiblyWrong,
                    (start, end.max(start + 1).min(text.len())),
                    cand.clone(),
                );
            }
        }
    } else if error.id == "type-refinement-unproved" {
        if let Some((start, end)) = range {
            if let Some((lo, hi)) = parse_refinement_bounds(&error.message) {
                let expr_src = text[start..end].trim();
                if !expr_src.is_empty() {
                    let rep = format!("max({lo}, min({hi}, {expr_src}))");
                    push(
                        format!("Clamp expression with `{rep}`"),
                        FixApplicability::PossiblyWrong,
                        (start, end),
                        rep,
                    );
                }
            }
        }
    } else if error.id == "analyze-undeclared-capability" {
        if let Some(cap) = extract_backticked_after(&error.message, "declare `")
            .or_else(|| extract_backticked_after(&error.message, "add `"))
        {
            if let Some(close) = find_app_uses_close_bracket(text) {
                let sep = if text[..close].trim_end().ends_with('[') {
                    ""
                } else {
                    ", "
                };
                push(
                    format!("Add `{cap}` to `app ... uses [...]`"),
                    FixApplicability::PossiblyWrong,
                    (close, close),
                    format!("{sep}{cap}"),
                );
            }
        }
    } else if error.id == "type-match-nonexhaustive" {
        let missing = extract_missing_match_arms(&error.message);
        if !missing.is_empty() {
            if let Some((start, _)) = range {
                if let Some((insert_at, braced)) = find_match_insert_point(text, start) {
                    let match_line_start = text[..start].rfind('\n').map_or(0, |i| i + 1);
                    let base_indent = text[match_line_start..start]
                        .chars()
                        .take_while(|c| *c == ' ')
                        .count();
                    let arm_indent = " ".repeat(base_indent + 2);
                    let body_indent = " ".repeat(base_indent + 4);
                    let is_expr_match = braced && text[start..insert_at].contains("=>");
                    let inserted: String = missing
                        .iter()
                        .map(|m| {
                            if is_expr_match {
                                format!("{arm_indent}case {m} => ?\n")
                            } else if braced {
                                format!("{arm_indent}case {m} {{ ? }}\n")
                            } else {
                                format!("{arm_indent}{m}:\n{body_indent}?\n")
                            }
                        })
                        .collect();
                    let title = if missing.len() == 1 {
                        if is_expr_match {
                            format!("Insert missing arm `case {} => ?`", missing[0])
                        } else if braced {
                            format!("Insert missing arm `case {} {{ ? }}`", missing[0])
                        } else {
                            format!("Insert missing arm `{}: ?`", missing[0])
                        }
                    } else {
                        format!("Insert {} missing match arms", missing.len())
                    };
                    push(
                        title,
                        FixApplicability::PossiblyWrong,
                        (insert_at, insert_at),
                        inserted,
                    );
                }
            }
        }
    }

    fixes
}

/// Compute a `MachineApplicable` fix for a single file's `UseFix` lines via `sources::uses::apply`.
fn use_fix_to_diagnostic_fix(
    file_display: &str,
    orig_text: &str,
    lines: &[crate::sources::UseLine],
    cache: &FileFixCache,
) -> Option<DiagnosticFix> {
    if lines.is_empty() {
        return None;
    }
    let updated = crate::sources::apply_use_lines(orig_text, lines);
    if updated == orig_text {
        return None;
    }
    let (start, end, rep) = minimal_diff_range(orig_text, &updated);
    let title = if lines.len() == 1 {
        format!("Add `{}`", lines[0].text)
    } else {
        format!("Update {} `use` lines", lines.len())
    };
    Some(single_edit_fix(
        title,
        FixApplicability::MachineApplicable,
        file_display,
        cache.revision(orig_text),
        (start, end),
        rep,
    ))
}

fn minimal_diff_range(old: &str, new: &str) -> (usize, usize, String) {
    let ob = old.as_bytes();
    let nb = new.as_bytes();
    let mut prefix = 0usize;
    let max_pre = ob.len().min(nb.len());
    while prefix < max_pre && ob[prefix] == nb[prefix] {
        prefix += 1;
    }
    while prefix > 0 && (!old.is_char_boundary(prefix) || !new.is_char_boundary(prefix)) {
        prefix -= 1;
    }
    let mut old_end = ob.len();
    let mut new_end = nb.len();
    while old_end > prefix && new_end > prefix && ob[old_end - 1] == nb[new_end - 1] {
        old_end -= 1;
        new_end -= 1;
    }
    while old_end < ob.len() && !old.is_char_boundary(old_end) {
        old_end += 1;
        new_end += 1;
    }
    (prefix, old_end, new[prefix..new_end].to_string())
}

/// Multi-file check entrypoint reading `path` from disk (and all `use` targets).
pub fn check_path(path: &Path) -> CheckReport {
    check_disk(&mut crate::cx::CompileCx::empty(), path)
}

fn check_disk(cx: &mut crate::cx::CompileCx<'_>, path: &Path) -> CheckReport {
    let display = path.to_string_lossy().to_string();
    let src = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            return CheckReport {
                file: display,
                ok: false,
                diagnostics: vec![CheckDiagnostic {
                    error: CompileError {
                        pass: "use",
                        id: "contract-unreadable".into(),
                        message: format!("{}: {e}", path.display()),
                        span: Span::default(),
                        file: Some(path.into()),
                        related: Box::new([]),
                    },
                    hole: None,
                    fixes: Vec::new(),
                }],
                files: BTreeMap::new(),
            };
        }
    };
    check_path_source_in(cx, path, &src)
}

/// Multi-file check entrypoint over an in-memory root snapshot `src` at `path` scoped by a
/// compiler-wide [`WorkspacePolicy`](crate::WorkspacePolicy) (`LLP 1238.001` D3).
pub fn check_path_source_with_policy(
    path: &Path,
    src: &str,
    policy: &crate::WorkspacePolicy,
) -> CheckReport {
    let mut cx = crate::cx::CompileCx::empty();
    cx.policy = Some(crate::workspace_policy::ActivePolicy::from_policy(policy));
    check_path_source_in(&mut cx, path, src)
}

/// Multi-file check entrypoint over an in-memory root snapshot `src` at `path` (supports `--stdin`).
pub fn check_path_source(path: &Path, src: &str) -> CheckReport {
    let mut cx = crate::cx::CompileCx::empty();
    check_path_source_in(&mut cx, path, src)
}

pub(crate) fn check_path_source_in(
    cx: &mut crate::cx::CompileCx<'_>,
    path: &Path,
    src: &str,
) -> CheckReport {
    let display = path.to_string_lossy().to_string();
    let mut files = BTreeMap::new();
    files.insert(display.clone(), src.to_string());

    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let prev_canon = cx
        .contract_overlays
        .insert(canonical.clone(), std::sync::Arc::<str>::from(src));
    let prev_raw = (canonical != path)
        .then(|| {
            cx.contract_overlays
                .insert(path.to_path_buf(), std::sync::Arc::<str>::from(src))
        })
        .flatten();

    let mut warnings = Vec::new();
    let (compiled, checked) = crate::lowered::check_path_with_holes(cx, path, src, &mut warnings);
    warnings.sort_by_key(crate::warning_rank);

    // Harvest multi-file missing-`use` fixes when any `contract-use-missing` fired.
    let mut fix_caches: BTreeMap<String, FileFixCache> = BTreeMap::new();
    let mut use_fixes_by_file: BTreeMap<String, Vec<DiagnosticFix>> = BTreeMap::new();
    if let Err(ref errs) = compiled {
        if errs.iter().any(|e| e.id == "contract-use-missing") {
            let app_root = path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."))
                .canonicalize()
                .unwrap_or_else(|_| {
                    path.parent()
                        .filter(|p| !p.as_os_str().is_empty())
                        .unwrap_or_else(|| Path::new("."))
                        .to_path_buf()
                });
            if let Ok(ufixes) = crate::sources::collect_use_fixes(cx, path, src, &app_root) {
                for uf in ufixes {
                    let fdisp = display_for_target(&display, &canonical, &uf.path);
                    let ftext = if uf.path == canonical || uf.path == path {
                        src.to_string()
                    } else {
                        crate::workspace_policy::diagnostic_source(
                            cx.policy.as_mut(),
                            &uf.path,
                            checked.texts.get(&uf.path),
                        )
                        .unwrap_or_default()
                    };
                    let ftext = files.entry(fdisp.clone()).or_insert(ftext);
                    let cache = fix_caches.entry(fdisp.clone()).or_default();
                    if let Some(df) = use_fix_to_diagnostic_fix(&fdisp, ftext, &uf.lines, cache) {
                        use_fixes_by_file.entry(fdisp).or_default().push(df);
                    }
                }
            }
        }
    }

    let mut diagnostics = Vec::new();
    let ok = compiled.is_ok();
    let mut display_cache: BTreeMap<std::path::PathBuf, String> = BTreeMap::new();
    for err in compiled.err().into_iter().flatten().chain(warnings) {
        let p = err.file.as_deref().unwrap_or(path);
        let fdisp = if p == path || p == canonical {
            display.clone()
        } else {
            display_cache
                .entry(p.to_path_buf())
                .or_insert_with(|| display_for_target(&display, &canonical, p))
                .clone()
        };
        // A related location in another file is shown with that file's text.
        for other in err.related.iter().filter_map(|r| r.file.as_deref()) {
            let key = other.to_string_lossy().into_owned();
            let held = checked.texts.get(other).filter(|_| other != canonical);
            if held.is_some() && !files.contains_key(&key) {
                let policy = cx.policy.as_mut();
                let text = crate::workspace_policy::diagnostic_source(policy, other, held);
                files.extend(text.map(|text| (key, text)));
            }
        }
        let ftext = files.entry(fdisp.clone()).or_insert_with(|| {
            if p == canonical {
                src.to_string()
            } else {
                crate::workspace_policy::diagnostic_source(
                    cx.policy.as_mut(),
                    p,
                    checked.texts.get(p),
                )
                .unwrap_or_default()
            }
        });
        let hole = if err.id == "type-hole" {
            checked
                .holes
                .get(&(
                    err.span.source_id,
                    err.span.line,
                    err.span.col,
                    err.span.end_col,
                ))
                .cloned()
                .or_else(|| {
                    let mut matches = checked.holes.iter().filter(|((_, l, c, ec), _)| {
                        *l == err.span.line && *c == err.span.col && *ec == err.span.end_col
                    });
                    match (matches.next(), matches.next()) {
                        (Some((_, info)), None) => Some(info.clone()),
                        _ => None,
                    }
                })
        } else {
            None
        };
        let mut fixes = if err.id == "contract-use-missing" {
            use_fixes_by_file.remove(&fdisp).unwrap_or_default()
        } else {
            Vec::new()
        };
        if fixes.is_empty() && !ftext.is_empty() {
            let cache = fix_caches.entry(fdisp.clone()).or_default();
            let range = indexed_range(ftext, &mut cache.breaks, err.span);
            fixes = fixes_for_error_with_hole(&err, hole.as_ref(), &fdisp, ftext, range, cache);
            if fixes.is_empty() {
                fixes.extend(sibling_use_fix(
                    cx.policy.as_mut(),
                    &err,
                    p,
                    &fdisp,
                    ftext,
                    cache,
                ));
            }
        }
        diagnostics.push(CheckDiagnostic {
            error: err,
            hole,
            fixes,
        });
    }

    if let Some(prev) = prev_canon {
        cx.contract_overlays.insert(canonical.clone(), prev);
    } else {
        cx.contract_overlays.remove(&canonical);
    }
    if canonical != path {
        if let Some(prev) = prev_raw {
            cx.contract_overlays.insert(path.to_path_buf(), prev);
        } else {
            cx.contract_overlays.remove(path);
        }
    }

    CheckReport {
        file: display,
        ok,
        diagnostics,
        files,
    }
}

/// Apply all non-overlapping `MachineApplicable` fixes in `report` to disk.
/// Returns the number of replacements applied.
pub fn apply_machine_fixes(report: &CheckReport) -> Result<usize, String> {
    let mut by_file: BTreeMap<String, (String, Vec<TextReplacement>)> = BTreeMap::new();
    for diag in &report.diagnostics {
        for fix in &diag.fixes {
            if fix.applicability != FixApplicability::MachineApplicable {
                continue;
            }
            for f in &fix.files {
                let entry = by_file
                    .entry(f.file.clone())
                    .or_insert_with(|| (f.revision.clone(), Vec::new()));
                entry.1.extend(f.replacements.clone());
            }
        }
    }
    let mut applied = 0usize;
    for (file, (rev, reps)) in by_file {
        let current =
            std::fs::read_to_string(&file).map_err(|e| format!("cannot read `{file}`: {e}"))?;
        if sha256_revision(&current) != rev {
            return Err(format!("`{file}` changed since diagnostics were produced"));
        }
        let mut next = current;
        let count = apply_replacements(&mut next, reps);
        if count > 0 {
            std::fs::write(&file, next).map_err(|e| format!("cannot write `{file}`: {e}"))?;
            applied += count;
        }
    }
    Ok(applied)
}

/// Apply disjoint UTF-8 edits against the same source snapshot.
pub(crate) fn apply_replacements(current: &mut String, mut edits: Vec<TextReplacement>) -> usize {
    // Two diagnostics can ask for the same edit, with others between them.
    let mut asked = std::collections::HashSet::new();
    edits.retain(|r| asked.insert((r.start, r.end, r.text.clone())));
    edits.sort_by_key(|r| (r.start, r.end));
    let mut next = String::new();
    let mut cursor = 0;
    let mut count = 0;
    for r in edits {
        if r.start > r.end || !current.is_char_boundary(r.end) {
            continue;
        }
        if let Some(prefix) = current.get(cursor..r.start) {
            next.push_str(prefix);
            next.push_str(&r.text);
            cursor = r.end;
            count += 1;
        }
    }
    if count > 0 {
        next.push_str(&current[cursor..]);
        *current = next;
    }
    count
}

/// Run `check_path`, apply `MachineApplicable` fixes, and recheck in at most 2 bounded passes.
pub fn check_and_fix_path(path: &Path) -> Result<(CheckReport, usize), String> {
    let mut total_applied = 0usize;
    for _pass in 0..2 {
        let report = check_path(path);
        if report.ok {
            return Ok((report, total_applied));
        }
        let n = apply_machine_fixes(&report)?;
        if n == 0 {
            return Ok((report, total_applied));
        }
        total_applied += n;
    }
    Ok((check_path(path), total_applied))
}

/// Helper used by `CompileError::to_json()` to attach harvested fixes when the file text is known.
pub(crate) fn fixes_for_compile_error(error: &CompileError) -> Vec<DiagnosticFix> {
    let Some(path) = error.file.as_deref() else {
        return Vec::new();
    };
    let Some(text) = std::fs::read_to_string(path).ok() else {
        return Vec::new();
    };
    fixes_for_error(error, &path.to_string_lossy(), &text)
}

pub(crate) fn display_for_target(
    entry_display: &str,
    entry_canon: &Path,
    candidate: &Path,
) -> String {
    let cand_canon = candidate
        .canonicalize()
        .unwrap_or_else(|_| candidate.to_path_buf());
    if cand_canon == entry_canon {
        entry_display.to_string()
    } else {
        candidate.to_string_lossy().to_string()
    }
}

/// Check the same source snapshot used to infer an optional action prop migration.
pub fn check_action_signatures(
    path: &Path,
    src: Option<&str>,
) -> (CheckReport, Option<DiagnosticFix>) {
    let mut cx = crate::cx::CompileCx::empty();
    cx.signatures = Some(Box::default());
    let report = match src {
        Some(src) => check_path_source_in(&mut cx, path, src),
        None => check_disk(&mut cx, path),
    };
    let fix = cx
        .signatures
        .filter(|_| report.ok)
        .and_then(|edits| edits.suggestion(&report));
    (report, fix)
}

#[derive(Default)]
pub(crate) struct SignatureEdits {
    pub(crate) interfaces: std::collections::BTreeSet<usize>,
    pub(crate) annotations: Vec<(Span, String)>,
    sources: BTreeMap<usize, (std::path::PathBuf, std::sync::Arc<str>)>,
}

impl SignatureEdits {
    pub(crate) fn capture(&mut self, sources: &crate::sources::Sources) {
        for (id, origin) in sources.origins.iter().enumerate() {
            // A platform sibling outside this check must match its interface.
            if matches!(origin, crate::resolve::Origin::App) && !self.interfaces.contains(&id) {
                self.sources
                    .insert(id, (sources.paths()[id].clone(), sources.texts[id].clone()));
            }
        }
    }

    fn suggestion(&self, report: &CheckReport) -> Option<DiagnosticFix> {
        let mut candidates = Vec::new();
        for (span, text) in &self.annotations {
            let id = span.source_id as usize;
            let Some((_, source)) = self.sources.get(&id) else {
                continue;
            };
            let Some((start, end)) = span_byte_range(source, *span) else {
                continue;
            };
            if source.get(start..end) == Some("action") {
                candidates.push((
                    id,
                    TextReplacement {
                        start,
                        end,
                        text: text.clone(),
                    },
                ));
            }
        }

        // Try forwarded declarations together. If one cannot be written in its
        // file, split only the failed batch and recheck each addition with all
        // edits already accepted.
        let mut accepted = Vec::new();
        let mut fix = None;
        let mut pending = vec![candidates.as_slice()];
        while let Some(batch) = pending.pop() {
            if batch.is_empty() {
                continue;
            }
            let before = accepted.len();
            accepted.extend_from_slice(batch);
            if let Some(valid) = self.validate(report, &accepted) {
                fix = Some(valid);
            } else {
                accepted.truncate(before);
                if batch.len() > 1 {
                    let (left, right) = batch.split_at(batch.len() / 2);
                    pending.extend([right, left]);
                }
            }
        }
        fix
    }

    fn validate(
        &self,
        report: &CheckReport,
        edits: &[(usize, TextReplacement)],
    ) -> Option<DiagnosticFix> {
        let mut grouped = BTreeMap::<usize, Vec<TextReplacement>>::new();
        for (id, edit) in edits {
            grouped.entry(*id).or_default().push(edit.clone());
        }
        let mut files = Vec::new();
        let mut cx = crate::cx::CompileCx::empty();
        let mut entry = report.files.get(&report.file)?.clone();
        for (id, mut replacements) in grouped {
            let (target, source) = self.sources.get(&id)?;
            replacements.sort_by_key(|r| r.start);
            let mut edited = source.to_string();
            if apply_replacements(&mut edited, replacements.clone()) != replacements.len() {
                return None;
            }
            if id == 0 {
                entry = edited;
            } else {
                cx.contract_overlays.insert(target.clone(), edited.into());
            }
            files.push(FileReplacement {
                file: if id == 0 {
                    report.file.clone()
                } else {
                    target.to_str()?.to_owned()
                },
                revision: sha256_revision(source),
                replacements,
            });
        }
        check_path_source_in(&mut cx, Path::new(&report.file), &entry)
            .ok
            .then_some(DiagnosticFix {
                title: "Declare the action signatures shared by all callers".into(),
                applicability: FixApplicability::MachineApplicable,
                files,
            })
    }
}
