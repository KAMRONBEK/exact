//! The edits that let a call size a component (`LLP 1223.001` D2).

use super::{
    apply_replacements, extract_backticked_after, DiagnosticFix, FileFixCache, FileReplacement,
    FixApplicability, TextReplacement,
};
use crate::CompileError;
use contract_syntax::ast::STYLE_LIST_ATTR;
use contract_syntax::lex_raw::{scan_raw, RawKind, RawToken};
use contract_syntax::{Attr, Component, Expr, File, Node, Span};

/// For a call that passes `style` to a component of this file without the prop: declare the
/// prop, and place the style on the component's outer element. Whether calls may size a
/// component is for the component to say, so these edits are never applied unasked.
pub(super) fn size_prop_fix(
    error: &CompileError,
    file_display: &str,
    text: &str,
    cache: &FileFixCache,
) -> Option<DiagnosticFix> {
    let name = extract_backticked_after(&error.message, "declare `style: sizing?` in `")?;
    let file = contract_syntax::parse_source_partial_raw(text, error.span.source_id).ok()?;
    // The message names the declaration. A call by another name means another file's.
    let views = file.components.iter().flat_map(|c| Node::walk(&c.view));
    let called = |node: &Node| match node {
        Node::Use {
            name: by,
            args,
            span,
            ..
        } => *by == name && (*span == error.span || args.iter().any(|a| a.span == error.span)),
        _ => false,
    };
    if !views.into_iter().any(called) {
        return None;
    }
    let component = named(&file, &name)?;
    let code = Code::new(text);
    let mut replacements = vec![
        code.declare(component)?,
        code.place(outer(&component.view)?)?,
    ];
    // The props can stand below the view.
    replacements.sort_by_key(|r| r.start);
    let mut edited = text.to_owned();
    apply_replacements(&mut edited, replacements.clone());
    let edited = contract_syntax::parse_source_partial_raw(&edited, 0).ok()?;
    let component = named(&edited, &name)?;
    let placed = component.props.iter().any(|p| p.name == "style")
        && outer(&component.view)?.1.iter().any(|a| {
            a.name == STYLE_LIST_ATTR
                && a.value
                    .walk()
                    .any(|e| matches!(e, Expr::Ident(name, _) if name == "style"))
        });
    placed.then(|| DiagnosticFix {
        title: format!("Let calls size `{name}`"),
        applicability: FixApplicability::PossiblyWrong,
        files: vec![FileReplacement {
            file: file_display.to_owned(),
            revision: cache.revision(text),
            replacements,
        }],
    })
}

fn named<'a>(file: &'a File, name: &str) -> Option<&'a Component> {
    file.components.iter().find(|c| c.name == name)
}

/// Where a view's one outer element is, and its attributes.
fn outer(view: &[Node]) -> Option<(Span, &[Attr])> {
    match view {
        [Node::Let { body, .. } | Node::WithStyle { body, .. }] => outer(body),
        [Node::Element { span, attrs, .. }] => Some((*span, attrs)),
        _ => None,
    }
}

/// A file's tokens without spacing and comments. Line ends stay.
struct Code<'a> {
    text: &'a str,
    tokens: Vec<RawToken>,
}

impl<'a> Code<'a> {
    fn new(text: &'a str) -> Self {
        let mut tokens = scan_raw(text);
        tokens.retain(|t| t.kind == RawKind::Newline || !t.is_trivia());
        Self { text, tokens }
    }

    fn is(&self, at: usize, word: &str) -> bool {
        self.tokens
            .get(at)
            .is_some_and(|t| t.text(self.text) == word)
    }

    fn at(&self, span: Span) -> Option<usize> {
        let place = (span.line, span.col);
        self.tokens.iter().position(|t| (t.line, t.col) == place)
    }

    /// The first of `ends` after `start` that no bracket encloses.
    fn end(&self, start: usize, ends: impl Fn(&RawToken) -> bool) -> Option<usize> {
        let mut depth = 0usize;
        for (at, token) in self.tokens.iter().enumerate().skip(start) {
            if depth == 0 && ends(token) {
                return Some(at);
            }
            match token.text(self.text) {
                "(" | "[" | "{" => depth += 1,
                ")" | "]" | "}" => depth = depth.checked_sub(1)?,
                _ => {}
            }
        }
        (depth == 0).then_some(self.tokens.len())
    }

    /// Write `added` last in the list that opens at `open` and ends at `close`.
    fn append(&self, open: usize, close: &str, added: &str) -> Option<TextReplacement> {
        let close = self.end(open + 1, |t| t.text(self.text) == close)?;
        let last = (open..close)
            .rev()
            .find(|&at| self.tokens[at].kind != RawKind::Newline)?;
        let comma = match self.tokens[last].text(self.text) {
            _ if last == open => "",
            "," => " ",
            _ => ", ",
        };
        Some(self.insert(last, format!("{comma}{added}")))
    }

    fn insert(&self, after: usize, text: String) -> TextReplacement {
        let end = self.tokens[after].end as usize;
        TextReplacement {
            start: end,
            end,
            text,
        }
    }

    fn declare(&self, component: &Component) -> Option<TextReplacement> {
        const PROP: &str = "style: sizing?";
        let name = (1..self.tokens.len())
            .find(|&at| self.is(at - 1, "component") && self.is(at, &component.name))?;
        if self.is(name + 1, "(") {
            return self.append(name + 1, ")", PROP);
        }
        let Some(last) = component.props.last() else {
            return Some(self.insert(name, format!("({PROP})")));
        };
        // A `props` block, or `in` lines: one more line like the last.
        let at = self.at(last.span)?;
        let start = self.tokens[at].start as usize;
        let line = self.text[..start].rfind('\n').map_or(0, |end| end + 1);
        let before = &self.text[line..start];
        if !matches!(before.trim(), "" | "in") {
            return None;
        }
        let end = self.end(at, |t| t.kind == RawKind::Newline)?;
        Some(self.insert(end - 1, format!("\n{before}{PROP}")))
    }

    fn place(&self, (span, attrs): (Span, &[Attr])) -> Option<TextReplacement> {
        const STYLE: &str = "style=[style]";
        if let Some(list) = attrs.iter().find(|a| a.name == STYLE_LIST_ATTR) {
            let open = self.at(list.span)? + 2;
            return self
                .is(open, "[")
                .then(|| self.append(open, "]", "style"))
                .flatten();
        }
        let tag = self.at(span)?;
        if self.is(tag + 1, "(") && self.tokens[tag].end == self.tokens[tag + 1].start {
            return self.append(tag + 1, ")", STYLE);
        }
        let mut end = self.end(tag + 1, |t| {
            t.kind == RawKind::Newline || t.text(self.text) == "{"
        })?;
        if self.is(end - 1, ":") {
            end -= 1;
        }
        Some(self.insert(end - 1, format!(" {STYLE}")))
    }
}
