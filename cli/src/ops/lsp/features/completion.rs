use super::*;
use contract_lower::{
    tags::{self, AttrTarget, PropTy},
    vocab,
};
use contract_syntax::{
    lex_raw::{scan_raw, RawKind},
    Attr, Expr, File, Node, Span,
};
use std::ops::Range;

/// The text from each enclosing line to the cursor's line, innermost first.
/// A line that closes an argument list belongs to the line that opened it.
pub(super) fn parents(text: &str, mut indent: usize) -> impl Iterator<Item = &str> {
    let mut start = text.len();
    text.split_inclusive('\n').rev().filter_map(move |line| {
        start -= line.len();
        let head = line.trim_start();
        let col = line.len() - head.len();
        if col >= indent || head.is_empty() || head.starts_with("//") || head.starts_with(')') {
            return None;
        }
        indent = col;
        Some(&text[start + col..])
    })
}

pub(super) fn head(s: &str) -> &str {
    s.split(|c: char| c.is_whitespace() || matches!(c, ':' | '('))
        .next()
        .unwrap_or("")
}

/// The element that holds a line. Control flow and `with style` add no element.
fn container<'a>(parents: impl Iterator<Item = &'a str>) -> &'a str {
    let mut heads = parents.map(head).peekable();
    while let Some(tag) = heads.next() {
        match tag {
            "if" | "elif" | "else" | "for" | "empty" | "match" | "case" | "with" => {}
            "view" if heads.peek() == Some(&"with") => {}
            _ => return tag,
        }
    }
    ""
}

/// Whether `text` leaves an argument list open.
pub(super) fn open(text: &str) -> bool {
    let depth = |n, t: contract_syntax::lex_raw::RawToken| match t.text(text) {
        "(" => n + 1,
        ")" => n - 1,
        _ => n,
    };
    scan_raw(text).into_iter().fold(0, depth) > 0
}

/// The declarations that parse, also beside a syntax error.
pub(super) fn parse(draft: &str) -> Option<File> {
    contract_syntax::parse_source_partial_raw(draft, 0)
        .or_else(|partial| partial.file.map(|file| *file).ok_or(()))
        .ok()
}

impl Server {
    pub(super) fn cursor<'a>(&self, text: &'a str, pos: &Value) -> Option<(&'a str, usize, usize)> {
        let line = pos["line"].as_u64()? as usize;
        let col = pos["character"].as_u64()? as usize;
        let mut rows = text.split('\n');
        let mut start = 0;
        for _ in 0..line {
            start += rows.next()?.len() + 1;
        }
        let row = rows.next()?;
        let mut byte = col;
        if !self.utf8 {
            let mut chars = row.chars();
            let mut n = 0;
            while n < col {
                n += chars.next()?.len_utf16();
            }
            if n != col {
                return None;
            }
            byte = row.len() - chars.as_str().len();
        }
        row.get(..byte)?;
        Some((row, start, byte))
    }

    pub(super) fn complete(&mut self, file: &Path, pos: &Value) -> Option<Value> {
        let text = self.docs.get(file)?.text.clone();
        let (row, offset, col) = self.cursor(&text, pos)?;
        let before = &row[..col];
        let tokens = scan_raw(before);
        let last = tokens.last()?;
        if last.kind == RawKind::Comment {
            return None;
        }
        let quoted =
            last.kind == RawKind::Str && (last.end - last.start == 1 || !before.ends_with('"'));
        let word = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
        let start = if quoted {
            last.start as usize + 1
        } else {
            before.trim_end_matches(word).len()
        };
        let end = col
            + row[col..]
                .chars()
                .take_while(|&c| word(c) || quoted && c == '.')
                .count();
        let line = u32::try_from(pos["line"].as_u64()?).ok()?.checked_add(1)?;
        let prefix = &row[start..col];
        let site = offset + start..offset + end;
        let range = self.range(&text, site.start, site.end);
        let mut items = Vec::new();
        let mut seen = BTreeSet::new();
        let mut add = |name: &str, kind: u8, string: bool| {
            if name.starts_with(prefix) && seen.insert(name.to_owned()) {
                let new = if string && !quoted {
                    format!("{name:?}")
                } else if string && quoted && !row[end..].starts_with('"') {
                    format!("{name}\"")
                } else {
                    name.to_string()
                };
                items.push(
                    json!({"label":name,"kind":kind,"textEdit":{"range":range,"newText":new}}),
                );
            }
        };
        let left = &row[..start - usize::from(quoted)];
        let ancestors = || parents(&text[..offset], row.len() - row.trim_start().len());
        let mut blocks = ancestors();
        let block = blocks
            .find(|s| matches!(head(s), "view" | "style"))
            .unwrap_or("");
        let view = block.starts_with("view");
        let style = block.starts_with("style ");
        let argument = ancestors().next().filter(|parent| open(parent));
        let tag = head(argument.unwrap_or(row.trim_start()));
        let root = self.root(file);
        if ancestors().any(|s| head(s) == "test") {
            let step = left.split_whitespace().collect::<Vec<_>>();
            let state = step == ["expect", "state"] && !quoted;
            let target = matches!(
                step.as_slice(),
                ["tap" | "type" | "scroll"]
                    | [
                        "expect",
                        "text" | "name" | "focused" | "enabled" | "disabled" | "layout"
                    ]
                    | ["expect", "tree", "has" | "missing"]
                    | ["remember", "layout" | "screenshot"]
            );
            if state || target {
                let graph = self
                    .compiler
                    .symbols_json(&root, None)
                    .unwrap_or_else(|e| e.json);
                let symbols: Symbols = serde_json::from_str(&graph).ok()?;
                let app = symbols
                    .definitions
                    .iter()
                    .find(|d| d.file == root && d.kind == "component");
                for d in &symbols.definitions {
                    if target && d.kind == "testId" {
                        add(&d.name, 12, true);
                    } else if state
                        && matches!(d.kind.as_str(), "state" | "derive" | "resource")
                        && app.is_some_and(|a| d.component.as_ref() == Some(&a.name))
                    {
                        add(&d.name, 6, false);
                    }
                }
            }
            return Some(Value::Array(items));
        }
        let value = left.trim_end().strip_suffix('=').and_then(|s| {
            let s = s.trim_end();
            let name = &s[s.trim_end_matches(word).len()..];
            tags::attr(name).map(|target| (name, target))
        });
        let literal = value.is_some();
        if let Some((name, target)) = value.filter(|(name, _)| {
            style && tags::style(name) || view && vocab::attributes(tag, &[]).any(|a| a == *name)
        }) {
            for v in vocab::literal_names(name) {
                add(v, 20, true);
            }
            if let AttrTarget::Prop(p) | AttrTarget::InvertedBoolProp(p) = target {
                if tags::prop_ty(p) == PropTy::Bool && !quoted {
                    add("true", 12, false);
                    add("false", 12, false);
                }
            }
            if tags::style(name) {
                let span = Span::default();
                let attr = Attr {
                    name: name.into(),
                    span,
                    written: true,
                    value: Expr::Str(String::new(), span),
                };
                let tokens = self.palette(&root, file).tokens();
                for token in tokens.for_attribute(&attr) {
                    add(token, 12, true);
                }
            }
        }
        if quoted {
            return Some(Value::Array(items));
        }
        let attributes = view
            && !literal
            && (left.ends_with(['(', ',']) || left.ends_with(char::is_whitespace))
            && (argument.is_some() || !left.trim().is_empty())
            && tags::tag(tag).is_some();
        if style && !literal && left.ends_with(char::is_whitespace) {
            for (name, _) in vocab::attrs() {
                if tags::style(name) {
                    add(name, 10, false);
                }
            }
        } else if attributes {
            let mut draft = text.to_string();
            let placeholder = if row[end..].trim_start().starts_with('=') {
                "completion"
            } else {
                "completion=?"
            };
            draft.replace_range(site.clone(), placeholder);
            let names = element_attributes(&draft, line, start).or_else(|| {
                // A broken sibling can hide the entire view. Ask the same parser
                // about just this element, preserving its continued arguments.
                let first = offset - argument.map_or(0, str::len);
                let first = draft[..first].rfind('\n').map_or(0, |i| i + 1);
                let element = &draft[first..];
                let mut depth = 0;
                let end = scan_raw(element)
                    .into_iter()
                    .find(|t| {
                        match t.text(element) {
                            "(" => depth += 1,
                            ")" => depth -= 1,
                            _ => {}
                        }
                        depth == 0 && t.kind == RawKind::Newline
                    })
                    .map_or(element.len(), |t| t.start as usize);
                let line = 3 + draft[first..offset].matches('\n').count() as u32;
                let line_text = element[..end].trim_end().trim_end_matches(':');
                let one = format!("component App:\n view:\n{line_text}");
                element_attributes(&one, line, start)
            });
            if let Some(names) = names {
                for name in names {
                    add(name, 10, false);
                }
            }
        } else if view && argument.is_none() && left.trim().is_empty() {
            let parent_tag = container(ancestors());
            for (name, _) in vocab::tags() {
                if vocab::child(parent_tag, name) {
                    add(name, 7, false);
                }
            }
            let owner = blocks.find_map(|s| s.strip_prefix("component ")).map(head);
            if vocab::child(parent_tag, "view") {
                for name in self.components_at(file, site, owner) {
                    add(&name, 7, false);
                }
            }
            return Some(Value::Array(items));
        }
        if !style && (!attributes || tags::tag(tag).is_some_and(|t| t.positional.is_some())) {
            let chain = left.trim_end_matches(|c| word(c) || c == '.');
            let at = if left.ends_with('.') {
                chain.len()
            } else {
                start
            };
            let path = left[at..].strip_suffix('.');
            let mut draft = text.to_string();
            draft.replace_range(offset + at..site.end, "?");
            for name in self
                .expression(file, &root, draft, line, at, path)
                .unwrap_or_default()
            {
                add(&name, if path.is_some() { 5 } else { 6 }, false);
            }
        }
        Some(Value::Array(items))
    }

    fn components_at(
        &mut self,
        file: &Path,
        site: Range<usize>,
        owner: Option<&str>,
    ) -> Vec<String> {
        let mut draft = self.docs[file].text.to_string();
        draft.replace_range(site, "?");
        let Some(parsed) = parse(&draft) else {
            return Vec::new();
        };
        let mut names: Vec<_> = parsed
            .components
            .into_iter()
            .map(|c| c.name)
            .filter(|n| Some(n.as_str()) != owner)
            .collect();
        if !parsed.uses.is_empty() {
            self.compiler.set_contract_overlay(file, draft);
            let graph = self
                .compiler
                .symbols_json(file, None)
                .unwrap_or_else(|e| e.json);
            if let Ok(symbols) = serde_json::from_str::<Symbols>(&graph) {
                for n in parsed.uses.into_iter().flat_map(|u| u.names) {
                    if symbols.references.iter().any(|r| {
                        r.file == file
                            && r.kind == "component"
                            && (r.line, r.col) == (n.span.line, n.span.col)
                    }) {
                        names.push(n.alias.unwrap_or(n.name));
                    }
                }
            }
        }
        names
    }

    // Replacing the receiver too keeps a dangling dot from hiding the lexical scope.
    fn expression<'a>(
        &mut self,
        file: &'a Path,
        mut root: &'a Path,
        draft: String,
        line: u32,
        col: usize,
        path: Option<&str>,
    ) -> Option<Vec<String>> {
        let draft: Arc<str> = draft.into();
        self.compiler.set_contract_overlay(file, draft.clone());
        let hole = loop {
            let entry = if root == file {
                draft.clone()
            } else {
                self.indexed_text(root)?.as_ref().into()
            };
            let report = self.compiler.check_path_source(root, &entry);
            let hole = report.diagnostics.into_iter().find_map(|d| {
                let e = d.error;
                (e.span.line == line
                    && e.span.col as usize == col + 1
                    && e.file.as_deref().unwrap_or(root) == file)
                    .then_some(d.hole)
                    .flatten()
            });
            if hole.is_some() || root == file {
                break hole?;
            }
            // The app does not use this file, so read it as its own entry.
            root = file;
        };
        let Some(path) = path else {
            return Some(hole.candidates);
        };
        // A store contributes qualified names to the scope. A local binding
        // shadows its alias, including when the binding itself has fields.
        let mut parts = path.split('.');
        let alias = parts.next()?;
        let lookup = |name: &str| hole.in_scope.iter().find(|(n, _)| n == name);
        let mut ty = if let Some((_, ty)) = lookup(alias) {
            ty.as_str()
        } else if let Some(member) = parts.next() {
            lookup(&format!("{alias}.{member}"))?.1.as_str()
        } else {
            let names = hole.in_scope.iter().filter_map(|(name, _)| {
                let (receiver, member) = name.split_once('.')?;
                (receiver == alias && !member.contains('.')).then(|| member.to_owned())
            });
            return Some(names.collect());
        };
        let graph = self
            .compiler
            .editor_symbols_json(root, None)
            .unwrap_or_else(|e| e.json);
        let symbols: Symbols = serde_json::from_str(&graph).ok()?;
        let fields = |ty: &str| {
            symbols
                .definitions
                .iter()
                .filter(|d| d.kind == "field" && d.owner.as_deref() == Some(ty))
                .collect::<Vec<_>>()
        };
        for part in parts {
            ty = fields(ty)
                .into_iter()
                .find(|d| d.name == part)?
                .ty
                .as_deref()?;
        }
        Some(fields(ty).into_iter().map(|d| d.name.clone()).collect())
    }
}

// Let the parser identify the element, including continued argument lists and
// attributes after the cursor. An assignment inside a nested call has no such site.
fn element_attributes(draft: &str, line: u32, col: usize) -> Option<Vec<&'static str>> {
    let parsed = parse(draft)?;
    for node in parsed.components.iter().flat_map(|c| Node::walk(&c.view)) {
        let Node::Element { tag, attrs, .. } = node else {
            continue;
        };
        if attrs.iter().any(|a| {
            a.name == "completion" && a.span.line == line && a.span.col as usize == col + 1
        }) {
            return Some(vocab::attributes(tag, attrs).collect());
        }
    }
    None
}
