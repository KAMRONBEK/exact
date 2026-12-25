use super::*;
use contract_lower::{
    tags::{self, AttrTarget, PropTy},
    var_tokens::{whole_var, Tokens},
    vocab,
};
use contract_syntax::Param;
use lex_raw::{scan_raw, RawKind};

fn hover(text: String) -> Value {
    json!({"contents":{"kind":"plaintext","value":text}})
}

fn labels(params: &[Param]) -> Vec<String> {
    params
        .iter()
        .map(|p| {
            let ty =
                p.ty.as_ref()
                    .map(ToString::to_string)
                    .unwrap_or_else(|| "?".into());
            format!("{}: {ty}", p.name)
        })
        .collect()
}

impl Symbol {
    fn at(&self, span: Span) -> bool {
        (self.line, self.col) == (span.line, span.col)
    }

    fn parameters(&self, source: &str) -> Option<Vec<Param>> {
        let parsed = completion::parse(source)?;
        let here = |span| self.at(parsed.names.name(span));
        if self.kind == "fn" {
            return Some(parsed.fns.into_iter().find(|f| here(f.span))?.params);
        }
        let props = parsed.components.into_iter().find(|c| here(c.span))?.props;
        Some(props.into_iter().filter(Param::is_authored).collect())
    }
}

impl Server {
    pub(super) fn describe(&self, def: &Symbol) -> Option<Value> {
        let source = self.indexed_text(&def.file)?;
        let (a, b) = def.offsets(&source)?;
        let name = &source[a..b];
        let kind = match def.kind.as_str() {
            "component" => {
                let params = def.parameters(&source)?;
                return Some(hover(format!(
                    "component {name}({})",
                    labels(&params).join(", ")
                )));
            }
            "shape" => "type",
            kind => kind,
        };
        let mut line = format!("{kind} {name}");
        let mut ty = def.ty.clone();
        if kind == "prop" && ty.is_none() {
            ty = completion::parse(&source)?
                .components
                .into_iter()
                .flat_map(|c| c.props)
                .find(|p| def.at(p.span))?
                .ty
                .map(|t| t.to_string());
        }
        if let Some(ty) = ty {
            line.push_str(": ");
            line.push_str(&ty);
        }
        Some(hover(line))
    }
}

impl Symbols {
    fn target(&self, file: &Path, span: Span) -> Option<&Symbol> {
        let here = |s: &&Symbol| s.file == file && s.at(span);
        self.definitions.iter().find(here).or_else(|| {
            let edge = self.references.iter().find(here)?;
            self.definitions.get(edge.to?)
        })
    }
}

// Use the spelling in this file. The loader can rename declarations when
// two files export the same name.
fn callable(parsed: &contract_syntax::File, name: &str, component: bool) -> Option<Span> {
    if component {
        if let Some(c) = parsed.components.iter().find(|c| c.name == name) {
            return Some(parsed.names.name(c.span));
        }
    }
    if let Some(f) = parsed.fns.iter().find(|f| f.name == name) {
        return Some(parsed.names.name(f.span));
    }
    parsed
        .uses
        .iter()
        .flat_map(|u| &u.names)
        .find(|n| contract_syntax::UseName::local(n) == name)
        .map(|n| n.span)
}

// Count only separators belonging to the innermost open call. The compiler
// scanner keeps punctuation in strings, comments and templates together.
struct Call<'a> {
    name: &'a str,
    start: usize,
    active: usize,
    named: Option<&'a str>,
    supplied: Vec<&'a str>,
}

fn call(prefix: &str) -> Option<Call<'_>> {
    let tokens = scan_raw(prefix);
    let template = tokens.last().filter(|t| t.kind == RawKind::Template);
    let interpolation = template.and_then(|t| t.text(prefix).rsplit_once("${"));
    if let Some((_, expr)) = interpolation.filter(|(before, _)| !before.ends_with('\\')) {
        if let Some(mut inner) = open_call(expr, scan_raw(expr)) {
            inner.start += prefix.len() - expr.len();
            return Some(inner);
        }
    }
    open_call(prefix, tokens)
}

fn open_call(prefix: &str, tokens: Vec<lex_raw::RawToken>) -> Option<Call<'_>> {
    let mut previous = None;
    let mut stack: Vec<Option<Call>> = Vec::new();
    for token in tokens.into_iter().filter(|t| !t.is_trivia()) {
        match token.text(prefix) {
            "(" => stack.push(previous.map(|t: lex_raw::RawToken| Call {
                name: t.text(prefix),
                start: t.start as usize,
                active: 0,
                named: None,
                supplied: Vec::new(),
            })),
            "[" | "{" => stack.push(None),
            "}" if stack.is_empty() => return None,
            ")" | "]" | "}" => {
                stack.pop();
            }
            "," | "=" => {
                if let Some(Some(call)) = stack.last_mut() {
                    let key = previous.map(|t| t.text(prefix));
                    if token.text(prefix) == "," {
                        call.active += 1;
                        if let Some(key) = call.named.take().or(key) {
                            call.supplied.push(key);
                        }
                    } else {
                        call.named = key;
                    }
                }
            }
            _ => {}
        }
        previous = (token.kind == RawKind::Ident).then_some(token);
    }
    stack.into_iter().rev().flatten().next()
}

impl Server {
    fn declared(&mut self, file: &Path, call: &Call) -> Option<(bool, Vec<Param>)> {
        let doc = self.docs.get(file)?;
        if doc.text[..call.start].trim_end().ends_with('.') {
            return None;
        }
        let parsed = match contract_syntax::parse_source_partial_raw(&doc.parsed, 0) {
            Ok(parsed) => parsed,
            Err(_) => {
                // A buffer first opened mid-call may have no parseable revision.
                let rest = doc.text[call.start..]
                    .split_once('\n')
                    .map_or("", |(_, tail)| tail);
                let source = format!("{}?\n{rest}", &doc.text[..call.start]);
                let parsed = completion::parse(&source)?;
                self.compiler.set_contract_overlay(file, source);
                parsed
            }
        };
        let line = doc.text[..call.start].rsplit('\n').next()?;
        let site = callable(&parsed, call.name, line.trim().is_empty());
        let member = parsed.members.as_ref().map(|m| parsed.names.name(m.span));
        let span = site.or(member)?;
        let app = self.root(file);
        let (_, symbols) = self.symbols(file, &app, false, false)?;
        let mut def = symbols.target(file, span)?;
        if site.is_none() {
            let listing = completion::parse(&self.indexed_text(&def.file)?)?;
            def = symbols.target(&def.file, callable(&listing, call.name, true)?)?;
        }
        if !matches!(def.kind.as_str(), "component" | "fn") {
            return None;
        }
        Some((
            def.kind == "component",
            def.parameters(&self.indexed_text(&def.file)?)?,
        ))
    }

    pub(super) fn signature(&mut self, file: &Path, pos: &Value) -> Option<Value> {
        let text = self.docs.get(file)?.text.clone();
        let (_, start, col) = self.cursor(&text, pos)?;
        let call = call(&text[..start + col])?;
        let name = call.name;
        let mut active = Some(call.active);
        let (label, params) = if let Some((component, params)) = self.declared(file, &call) {
            if component {
                active = params.iter().position(|p| {
                    let key = p.name.as_str();
                    call.named
                        .map_or_else(|| !call.supplied.contains(&key), |n| key == n)
                });
            }
            let params = labels(&params);
            (format!("{name}({})", params.join(", ")), params)
        } else {
            let parts = contract::functions::signature_parts(exact_plan::Stdlib::from_name(name)?);
            if !parts.0.contains('(') {
                return None;
            }
            parts
        };
        let parameters: Vec<_> = params.iter().map(|p| json!({"label":p})).collect();
        let mut help =
            json!({"signatures":[{"label":label,"parameters":parameters}],"activeSignature":0});
        if let Some(i) = active.filter(|i| *i < params.len()) {
            help["activeParameter"] = json!(i);
        }
        Some(help)
    }

    pub(super) fn vocabulary(&mut self, file: &Path, pos: &Value, show: bool) -> Option<Value> {
        let text = &self.docs.get(file)?.text;
        let (row, offset, col) = self.cursor(text, pos)?;
        let indent = row.len() - row.trim_start().len();
        let context = completion::parents(&text[..offset], indent)
            .map(completion::head)
            .find(|head| matches!(*head, "view" | "style"))?;
        let tokens = scan_raw(row);
        let token = tokens
            .iter()
            .find(|t| (t.start as usize..t.end as usize).contains(&col))?;
        let word = token.text(row);
        let left = row[..token.start as usize].trim_end();
        let right = row[token.end as usize..].trim_start();
        if context == "view" && (token.kind == RawKind::Str || right.starts_with('=')) {
            let parent = completion::parents(&text[..offset], indent)
                .next()
                .filter(|s| completion::open(s));
            let start = offset - parent.map_or(0, str::len);
            let statement = text[start..offset + token.start as usize].trim_start();
            tags::tag(completion::head(statement))?;
            if call(statement).is_some_and(|c| c.start != 0) {
                return None;
            }
        }
        if token.kind == RawKind::Str {
            let property = left.strip_suffix('=')?.trim_end();
            let attr = scan_raw(property).pop()?.text(property);
            if !tags::style(attr) {
                return None;
            }
            let name = word.strip_prefix('"')?.trim_end_matches('"');
            let var = whole_var(name);
            let name = var.as_ref().map_or(name, |(key, _)| key.as_str());
            let path = contract::design_path(&self.root(file))?;
            let design = self.text(&path)?;
            let parsed = self.compiler.parse_design(&design).ok()?;
            let token = parsed.tokens.iter().find(|t| t.name.value == name)?;
            if show {
                let tokens = Tokens::from_parsed(true, Some(&parsed), true, &[], None, None);
                let kind = tokens.kind(name)?.name();
                return Some(hover(format!(
                    "token {name}: {kind} = {}",
                    token.value.value
                )));
            }
            let start = &token.name;
            let span = Span::at(start.line, start.col, start.col + name.len() as u32, 0);
            let (a, b) = contract::edits::span_byte_range(&design, span)?;
            return Some(json!({"uri":self.uri(&path)?,"range":self.range(&design,a,b)}));
        }
        if !show || token.kind != RawKind::Ident {
            return None;
        }
        let (mut text, note) = if right.starts_with('=') && !right.starts_with("==") {
            let values = vocab::literal_names(word);
            let kind = if tags::style(word) {
                "style property"
            } else {
                "attribute"
            };
            let mut note = vocab::host_note(word)
                .or_else(|| (word == "buttonStyle").then_some(vocab::BUTTON_DEFAULT_NOTE));
            let ty = if !values.is_empty() {
                values.join(" | ")
            } else if let Some(a) = vocab::compile_attr(word) {
                note = Some(a.note);
                a.accepts.into()
            } else {
                match tags::attr(word)? {
                    AttrTarget::Prop(p) | AttrTarget::InvertedBoolProp(p) => vocab::accepts(p)
                        .unwrap_or(match tags::prop_ty(p) {
                            PropTy::Str => "string",
                            PropTy::Bool => "bool",
                            PropTy::Float | PropTy::Int => "number",
                        })
                        .into(),
                    AttrTarget::Styles([first, ..]) => vocab::codec(*first),
                    AttrTarget::Handler(_) => "action".into(),
                    AttrTarget::Flex => "number or flex shorthand".into(),
                    AttrTarget::Shorthand => vocab::shorthand_rows(word)
                        .iter()
                        .map(|r| r.name())
                        .collect::<Vec<_>>()
                        .join(", "),
                    AttrTarget::RequiredLayout => "string".into(),
                    AttrTarget::Surface => "surface binding".into(),
                    AttrTarget::DataTransfer | AttrTarget::MediaMetadata => "record".into(),
                    AttrTarget::Styles([]) => return None,
                }
            };
            (format!("{kind} {word}: {ty}"), note)
        } else if left.is_empty() && context == "view" {
            let tag = tags::tag(word)?;
            (
                format!("tag {word}: {}", tag.node_type.name()),
                vocab::tag_note(word),
            )
        } else {
            return None;
        };
        if let Some(note) = note {
            text.push_str(" — ");
            text.push_str(note.split_inclusive(". ").next()?.trim());
        }
        Some(hover(text))
    }
}
