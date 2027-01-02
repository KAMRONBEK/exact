//! Compiler admission for state waits; the engine evaluates the resulting bytecode.
use crate::api::Until;
use contract::CompileError;
use contract_syntax::{BinOp, Expr, Lexer, Span, TokenKind};
use exact_session_host::Revisions;
use std::{ops::Range, path::Path};

/// Compile a wait's expression against the app at `app` with `session`, which compiles it as the
/// engine or page that answers.
pub fn compile(
    session: contract::CompileSession,
    app: &Path,
    expression: &str,
) -> Result<Until, String> {
    compile_checked(session, app, expression, true)
}

fn compile_checked(
    mut session: contract::CompileSession,
    app: &Path,
    expression: &str,
    boolean: bool,
) -> Result<Until, String> {
    let path = app.join("app.contract");
    let mut source = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    if expression.lines().all(|line| {
        let line = line.trim_start();
        line.is_empty() || line.starts_with("//")
    }) {
        return Err("no expression after --state".into());
    }
    // Parse the one expression first, so it cannot introduce declarations.
    let probe =
        format!("component Probe\n  derive observation = {expression}\n  view\n    text \"\"\n");
    let file = contract_syntax::parse(&probe).map_err(|_| unparsed(expression))?;
    let root = &file.components[0];
    if root.derives.len() != 1 || !root.states.is_empty() || root.view.len() != 1 {
        return Err("give one Contract expression".into());
    }
    let whole = 0..expression.len();
    let mut parts = vec![whole];
    let mut contextual = None;
    if let Expr::Binary(
        BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge,
        left,
        right,
        _,
    ) = &root.derives[0].expr
    {
        parts.extend(operands(expression)?);
        let empty = |e: &Expr| {
            matches!(e, Expr::None(_)) || matches!(e, Expr::List(items, _) if items.is_empty())
        };
        contextual = match (empty(left), empty(right)) {
            (true, false) => Some(1),
            (false, true) => Some(2),
            _ => None,
        };
    }
    let parsed = contract_syntax::parse(&source).map_err(|e| {
        let error = CompileError {
            file: Some(path.as_path().into()),
            ..e.into()
        };
        error.to_string()
    })?;
    let root = parsed
        .components
        .first()
        .ok_or("add a root component to app.contract")?;
    // Derives can read later members. Insert them at the opening indent
    // because a continued expression can reach column one inside the block.
    let tokens = Lexer::tokenize(&source, 1).map_err(|e| e.message)?;
    let body = tokens
        .windows(2)
        .find(|pair| pair[0].kind == TokenKind::Indent && pair[0].span.line > root.span.line)
        .ok_or("indent the root component's body in app.contract")?;
    let [offset, _] = crate::authored::Shift::range(&source, body[0].span);
    let indent = " ".repeat(body[1].span.col as usize - 1);
    let mut prefix = "sessionWaitObservation".to_owned();
    while source.contains(&prefix) || expression.contains(&prefix) {
        prefix.push('X');
    }
    let names: Vec<_> = (0..parts.len()).map(|i| format!("{prefix}{i}")).collect();
    let mut declarations = String::new();
    let mut inserted = vec![];
    let mut line = source[..offset as usize].matches('\n').count() as u32 + 1;
    for (i, part) in parts.into_iter().enumerate() {
        let mut head = format!("{indent}derive {} = ", names[i]);
        if contextual == Some(i) {
            // The untaken arm supplies the other operand's type without reading it again.
            head += &format!("false ? {} : ", names[3 - i]);
        }
        let text = &expression[part.clone()];
        declarations += &format!("{head}{text}\n");
        let lines = text.matches('\n').count() as u32 + 1;
        inserted.push(Inserted {
            bytes: part,
            head: head.len(),
            lines: line..line + lines,
        });
        line += lines;
    }
    let authored = source.clone();
    source.insert_str(offset as usize, &declarations);
    session.set_contract_overlay(&path, source);
    let plan = session.compile_path(&path).map_err(|mut error| {
        let in_app = error.file.as_deref() == Some(path.as_path());
        let part = inserted
            .iter()
            .find(|part| in_app && part.lines.contains(&error.span.line));
        if let Some(part) = part {
            error.span = part.in_expression(expression, error.span);
            error.file = Some(Path::new(ARGUMENT).into());
            for (name, role) in
                names
                    .iter()
                    .zip(["", "the left operand of ", "the right operand of "])
            {
                if error.message.contains(name) {
                    error.message = error
                        .message
                        .replace(&format!("`{name}`"), &format!("{role}`{expression}`"))
                        .replace(name, expression);
                }
            }
            return error.to_string();
        }
        // The app's own error: compile the app as written for the lines it gives.
        session.set_contract_overlay(&path, authored);
        session
            .compile_path(&path)
            .err()
            .unwrap_or(error)
            .to_string()
    })?;
    let derive = plan
        .derives
        .iter()
        .find(|d| plan.str(d.name) == names[0])
        .ok_or("compiler omitted the state expression")?;
    let kind = plan.type_(derive.ty).kind;
    if boolean && kind != exact_plan::TypeKind::Bool {
        return Err(format!(
            "state expression `{expression}` must be boolean; has {}",
            format!("{kind:?}").to_lowercase()
        ));
    }
    let schema = exact_plan_observe::state_schema(&plan)?;
    let plan = plan.encode();
    let paths = crate::observed::paths(&plan, &names)?;
    Ok(Until::State {
        expression: expression.into(),
        read: exact_session_host::StateRead { paths, schema },
        plan,
        names,
    })
}

/// What an error in the expression names in place of a file.
const ARGUMENT: &str = "--state";

/// A part of the expression as the value of a derive in a source.
struct Inserted {
    /// Its bytes in the expression.
    bytes: Range<usize>,
    /// The bytes before the value on the derive's first line.
    head: usize,
    lines: Range<u32>,
}

impl Inserted {
    /// Where `span` of that source starts in the expression. A position past the value is its end.
    fn in_expression(&self, expression: &str, span: Span) -> Span {
        let text = &expression[self.bytes.clone()];
        let row = span.line.saturating_sub(self.lines.start) as usize;
        let above: usize = text.split_inclusive('\n').take(row).map(str::len).sum();
        let head = if row == 0 { self.head } else { 0 };
        let start = above + (span.col as usize).saturating_sub(1 + head);
        let start = self.bytes.start + start.min(text.trim_end().len());
        let at = exact_diag::Range::in_text(ARGUMENT, expression, start, start);
        Span::point(at.line as u32, at.column as u32)
    }
}

/// Why the expression does not parse. Nothing follows it in this source, so one that stops short
/// is refused at its end.
fn unparsed(expression: &str) -> String {
    const HEAD: &str = "  derive observation = ";
    let source = format!("component Probe\n  view\n    text \"\"\n{HEAD}{expression}\n");
    match contract_syntax::parse(&source) {
        Err(error) if !expression.trim().is_empty() => {
            let at = Inserted {
                bytes: 0..expression.len(),
                head: HEAD.len(),
                lines: 4..5,
            };
            let error = CompileError {
                file: Some(Path::new(ARGUMENT).into()),
                span: at.in_expression(expression, error.span),
                ..error.into()
            };
            error.to_string()
        }
        _ => "give one Contract expression".into(),
    }
}

/// `range` of `text` without the whitespace at its ends.
fn trimmed(text: &str, range: Range<usize>) -> Range<usize> {
    let part = &text[range.clone()];
    let start = range.start + part.len() - part.trim_start().len();
    start..start + part.trim().len()
}

// The parser identifies the comparison; its lexer's ranges retain whole operands.
fn operands(expression: &str) -> Result<[Range<usize>; 2], String> {
    let mut range = trimmed(expression, 0..expression.len());
    if expression[range.clone()].contains('\n') {
        return Err("give a single-line state expression".into());
    }
    loop {
        let source = &expression[range.clone()];
        let tokens = Lexer::tokenize(source, 1).map_err(|e| e.message)?;
        let mut depth = 0;
        let mut split = None;
        let mut outer_end = None;
        for token in &tokens {
            let TokenKind::Punct(punct) = token.kind else {
                continue;
            };
            match punct {
                "(" | "[" | "{" => depth += 1,
                ")" | "]" | "}" => {
                    depth -= 1;
                    if depth == 0 && outer_end.is_none() {
                        outer_end = Some(token.span.col as usize - 1);
                    }
                }
                "==" | "!=" | "<" | "<=" | ">" | ">="
                    if split.is_none_or(|(at, _, _)| depth <= at) =>
                {
                    split = Some((
                        depth,
                        token.span.col as usize - 1,
                        token.span.end_col as usize - 1,
                    ))
                }
                _ => {}
            }
        }
        if source.starts_with('(') && outer_end == Some(source.len() - 1) {
            range = trimmed(expression, range.start + 1..range.end - 1);
            continue;
        }
        let (_, start, end) = split.ok_or("compiler comparison has no operator range")?;
        return Ok([
            trimmed(expression, range.start..range.start + start),
            trimmed(expression, range.start + end..range.end),
        ]);
    }
}

/// Whether the expression holds over a host's (or the session engine's) answer for its
/// paths: what satisfied it, or the last value seen.
pub fn evaluate(until: &Until, answer: Result<Vec<String>, String>) -> Result<String, String> {
    let Until::State { expression, .. } = until else {
        return Err("not a state wait".into());
    };
    observation(expression, values(until, answer)?)
}

/// The expression and its operands evaluated over an answer; a refusal names its cause.
pub fn values(until: &Until, answer: Result<Vec<String>, String>) -> Result<Vec<String>, String> {
    let Until::State {
        expression,
        plan,
        names,
        read,
    } = until
    else {
        return Err("not a state wait".into());
    };
    answer
        .and_then(|values| crate::observed::observed(plan, names, &read.paths, &values))
        .map_err(|e| format!("state expression `{expression}`: {e}"))
}

pub fn observation(expression: &str, values: Vec<String>) -> Result<String, String> {
    let value = values
        .first()
        .ok_or_else(|| format!("`{expression}` has no last value"))?;
    let mut seen = format!("`{expression}` = {value}");
    if values.len() == 3 {
        seen += &format!("; left = {}; right = {}", values[1], values[2]);
    }
    match value.as_str() {
        "true" => Ok(seen),
        _ => Err(seen),
    }
}

pub fn presented(
    engine: u64,
    applied: u64,
    presented: u64,
    wanted: u64,
    hostless: bool,
) -> Result<String, String> {
    let mut seen = format!(
        "revisions engine {engine} applied {applied} presented {presented}; wanted {wanted}"
    );
    if hostless {
        seen += "; presented equals applied on the session's engine";
    }
    if presented >= wanted {
        Ok(seen)
    } else {
        Err(seen)
    }
}

pub fn presented_on(at: Revisions, wanted: u64) -> Result<String, String> {
    presented(at.applied, at.applied, at.presented, wanted, false)
}

#[cfg(test)]
#[path = "condition_tests.rs"]
mod tests;
