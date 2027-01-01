//! The messages the compiler's sources give each diagnostic id, with `…` for
//! each value a `format!` fills in.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use syn::punctuated::Punctuated;
use syn::visit::{self, Visit};
use syn::{Expr, Lit, Pat, Stmt, Token};

#[derive(Clone)]
struct Text {
    value: String,
    formatted: bool,
}

#[derive(Clone)]
enum Binding {
    Expr(Expr),
    Texts(Vec<Text>),
    Tuples(Vec<Vec<Expr>>),
}

type Bindings = BTreeMap<String, Binding>;
type ExprMap = BTreeMap<String, Expr>;
type Undo = Vec<(String, Option<Binding>)>;
pub type Messages = BTreeMap<String, BTreeSet<String>>;

const CRATES: &[&str] = &["syntax", "types", "analyze", "lower", "cli", "../forma"];
const STYLE_NAMES: &[&str] = &["style_names.rs", "style_rows.rs"];
const FORMAT_COMBINATIONS_CAP: usize = 16;

pub fn read() -> Messages {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut paths = Vec::new();
    for name in CRATES {
        sources(&root.join(name).join("src"), &mut paths);
    }
    paths.sort();
    let files: Vec<_> = paths
        .iter()
        .map(|path| {
            let text = std::fs::read_to_string(path).unwrap();
            syn::parse_file(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        })
        .collect();
    let mut shared_constants = ModuleConstants::default();
    files.iter().for_each(|file| shared_constants.collect(file));
    let mut shared_constants = unique(shared_constants.0);
    // This refusal is shared with hosts and lives outside the compiler crates.
    for (name, remedy) in [
        ("SPLIT_REMEDY", exact_plan::Plan::SPLIT_REMEDY),
        ("VISIT_SPLIT_REMEDY", exact_plan::Plan::VISIT_SPLIT_REMEDY),
    ] {
        shared_constants.insert(name.into(), syn::parse_quote!(#remedy));
    }
    let mut shared_functions = Functions::new(true);
    files
        .iter()
        .for_each(|file| shared_functions.visit_file(file));
    let shared_functions = unique(shared_functions.entries);
    let mut found = Messages::new();
    for file in &files {
        let mut file_constants = ModuleConstants::default();
        file_constants.collect(file);
        let file_constants = unique(file_constants.0);
        let mut file_functions = Functions::new(false);
        file_functions.visit_file(file);
        let file_functions = unique(file_functions.entries);
        Reader {
            shared_constants: &shared_constants,
            file_constants: &file_constants,
            shared_functions: &shared_functions,
            file_functions: &file_functions,
            locals: Bindings::new(),
            closure_depth: 0,
            found: &mut found,
        }
        .visit_file(file);
    }
    found
}

fn unique(mut entries: BTreeMap<String, Vec<Expr>>) -> ExprMap {
    entries.retain(|_, items| items.len() == 1);
    entries
        .into_iter()
        .map(|(name, mut items)| (name, items.pop().unwrap()))
        .collect()
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy();
        if path.is_dir() && name != "tests" {
            sources(&path, out);
        } else if name.ends_with(".rs")
            && !name.ends_with("tests.rs")
            && !STYLE_NAMES.contains(&name.as_ref())
        {
            out.push(path);
        }
    }
}

fn is_id(text: &str) -> bool {
    let word = |w: &str| {
        !w.is_empty()
            && w.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    };
    text.contains('-') && text.split('-').all(word)
}

fn is_sentence(text: &Text) -> bool {
    let words = text
        .value
        .split_whitespace()
        .filter(|w| w.chars().any(char::is_alphabetic))
        .count();
    words > 1 || (text.formatted && words == 1 && text.value.ends_with('.'))
}

fn is_test(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|attr| {
        let cfg_test = || {
            attr.parse_args::<syn::Path>()
                .is_ok_and(|p| p.is_ident("test"))
        };
        attr.path().is_ident("test") || (attr.path().is_ident("cfg") && cfg_test())
    })
}

fn arguments(mac: &syn::Macro) -> Vec<Expr> {
    mac.parse_body_with(Punctuated::<Expr, Token![,]>::parse_terminated)
        .map(|args| args.into_iter().collect())
        .unwrap_or_default()
}

fn json_object(mac: &syn::Macro) -> Option<Vec<(String, Expr)>> {
    let parser = |input: syn::parse::ParseStream<'_>| {
        let content;
        syn::braced!(content in input);
        let mut pairs = Vec::new();
        while !content.is_empty() {
            let key: syn::LitStr = content.parse()?;
            content.parse::<Token![:]>()?;
            let value: Expr = content.parse()?;
            pairs.push((key.value(), value));
            if !content.peek(Token![,]) {
                break;
            }
            content.parse::<Token![,]>()?;
        }
        Ok(pairs)
    };
    mac.parse_body_with(parser).ok()
}

fn literal(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Lit(lit) => match &lit.lit {
            Lit::Str(text) => Some(text.value()),
            _ => None,
        },
        _ => None,
    }
}

fn last(block: &syn::Block) -> Option<&Expr> {
    match block.stmts.last() {
        Some(Stmt::Expr(expr, None)) => Some(expr),
        _ => None,
    }
}

fn pat_ident(pat: &Pat) -> Option<String> {
    match pat {
        Pat::Ident(name) => Some(name.ident.to_string()),
        Pat::Type(typed) => pat_ident(&typed.pat),
        Pat::Reference(inner) => pat_ident(&inner.pat),
        _ => None,
    }
}

fn bind_undo(locals: &mut Bindings, undo: &mut Undo, name: String, value: Binding) {
    let prev = locals.insert(name.clone(), value);
    undo.push((name, prev));
}

fn restore_undo(locals: &mut Bindings, undo: Undo) {
    for (name, prev) in undo.into_iter().rev() {
        match prev {
            Some(value) => {
                locals.insert(name, value);
            }
            None => {
                locals.remove(&name);
            }
        }
    }
}

fn shadow_pat_undo(pat: &Pat, locals: &mut Bindings, undo: &mut Undo) {
    match pat {
        Pat::Ident(name) => {
            bind_undo(
                locals,
                undo,
                name.ident.to_string(),
                Binding::Texts(Vec::new()),
            );
        }
        Pat::Type(typed) => shadow_pat_undo(&typed.pat, locals, undo),
        Pat::Reference(inner) => shadow_pat_undo(&inner.pat, locals, undo),
        Pat::Tuple(tuple) => tuple
            .elems
            .iter()
            .for_each(|p| shadow_pat_undo(p, locals, undo)),
        Pat::TupleStruct(tuple) => tuple
            .elems
            .iter()
            .for_each(|p| shadow_pat_undo(p, locals, undo)),
        Pat::Struct(item) => item
            .fields
            .iter()
            .for_each(|f| shadow_pat_undo(&f.pat, locals, undo)),
        Pat::Or(or) => or
            .cases
            .iter()
            .for_each(|p| shadow_pat_undo(p, locals, undo)),
        Pat::Slice(slice) => slice
            .elems
            .iter()
            .for_each(|p| shadow_pat_undo(p, locals, undo)),
        _ => {}
    }
}

fn params_of(sig: &syn::Signature) -> Bindings {
    let mut locals = Bindings::new();
    let mut unused = Undo::new();
    for arg in &sig.inputs {
        if let syn::FnArg::Typed(typed) = arg {
            shadow_pat_undo(&typed.pat, &mut locals, &mut unused);
        }
    }
    locals
}

fn extract_tuple(expr: &Expr) -> Option<Vec<Expr>> {
    match expr {
        Expr::Tuple(tuple) => Some(tuple.elems.iter().cloned().collect()),
        Expr::Paren(inner) => extract_tuple(&inner.expr),
        Expr::Reference(inner) => extract_tuple(&inner.expr),
        Expr::Call(call) if call.args.len() == 1 => {
            let Expr::Path(path) = &*call.func else {
                return None;
            };
            let ident = path.path.segments.last()?.ident.to_string();
            matches!(ident.as_str(), "Some" | "Ok" | "Err")
                .then(|| extract_tuple(&call.args[0]))
                .flatten()
        }
        _ => None,
    }
}

fn extract_tuples(expr: &Expr) -> Option<Vec<Vec<Expr>>> {
    let mut out = Vec::new();
    match expr {
        Expr::Match(arms) => {
            for arm in &arms.arms {
                if let Some(tuple) = extract_tuple(&arm.body) {
                    out.push(tuple);
                }
            }
        }
        Expr::If(branch) => {
            if let Some(tuple) = last(&branch.then_branch).and_then(extract_tuple) {
                out.push(tuple);
            }
            if let Some((_, other)) = &branch.else_branch {
                if let Some(mut more) = extract_tuples(other) {
                    out.append(&mut more);
                } else if let Some(tuple) = extract_tuple(other) {
                    out.push(tuple);
                }
            }
        }
        _ => return None,
    }
    (!out.is_empty()).then_some(out)
}

fn pat_tuple_elems(pat: &Pat) -> Option<&Punctuated<Pat, Token![,]>> {
    match pat {
        Pat::Tuple(tuple) => Some(&tuple.elems),
        Pat::TupleStruct(tuple) if tuple.elems.len() == 1 => pat_tuple_elems(&tuple.elems[0]),
        Pat::Reference(inner) => pat_tuple_elems(&inner.pat),
        _ => None,
    }
}

fn stmt_destructures(stmts: &[Stmt], name: &str) -> bool {
    stmts.iter().any(|stmt| match stmt {
        Stmt::Expr(Expr::If(branch), _) => match &*branch.cond {
            Expr::Let(expr_let) => {
                pat_tuple_elems(&expr_let.pat).is_some()
                    && matches!(&*expr_let.expr, Expr::Path(p) if p.path.is_ident(name))
            }
            _ => false,
        },
        _ => false,
    })
}

fn tuple_array_columns(expr: &Expr, width: usize) -> Option<Vec<Vec<Expr>>> {
    match expr {
        Expr::Try(inner) => tuple_array_columns(&inner.expr, width),
        Expr::Paren(inner) => tuple_array_columns(&inner.expr, width),
        Expr::Reference(inner) => tuple_array_columns(&inner.expr, width),
        Expr::MethodCall(call) => tuple_array_columns(&call.receiver, width),
        Expr::Array(array) if !array.elems.is_empty() => {
            let mut columns = vec![Vec::new(); width];
            for elem in &array.elems {
                let Expr::Tuple(tuple) = elem else {
                    return None;
                };
                if tuple.elems.len() != width {
                    return None;
                }
                for (column, item) in columns.iter_mut().zip(&tuple.elems) {
                    column.push(item.clone());
                }
            }
            Some(columns)
        }
        _ => None,
    }
}

#[derive(Default)]
struct ModuleConstants(BTreeMap<String, Vec<Expr>>);

impl ModuleConstants {
    fn collect(&mut self, file: &syn::File) {
        self.collect_items(&file.items);
    }

    fn collect_items(&mut self, items: &[syn::Item]) {
        for item in items {
            match item {
                syn::Item::Const(constant) if !is_test(&constant.attrs) => {
                    self.0
                        .entry(constant.ident.to_string())
                        .or_default()
                        .push((*constant.expr).clone());
                }
                syn::Item::Mod(module) if !is_test(&module.attrs) => {
                    if let Some((_, nested)) = &module.content {
                        self.collect_items(nested);
                    }
                }
                _ => {}
            }
        }
    }
}

struct Functions {
    include_methods: bool,
    entries: BTreeMap<String, Vec<Expr>>,
}

impl Functions {
    fn new(include_methods: bool) -> Self {
        Self {
            include_methods,
            entries: BTreeMap::new(),
        }
    }

    fn add(&mut self, attrs: &[syn::Attribute], name: &syn::Ident, block: &syn::Block) {
        if !is_test(attrs) {
            let bodies = self.entries.entry(name.to_string()).or_default();
            bodies.extend(last(block).cloned());
        }
    }
}

impl<'a> Visit<'a> for Functions {
    fn visit_item_mod(&mut self, item: &'a syn::ItemMod) {
        if !is_test(&item.attrs) {
            visit::visit_item_mod(self, item);
        }
    }

    fn visit_item_fn(&mut self, item: &'a syn::ItemFn) {
        self.add(&item.attrs, &item.sig.ident, &item.block);
    }

    fn visit_impl_item_fn(&mut self, item: &'a syn::ImplItemFn) {
        if self.include_methods {
            self.add(&item.attrs, &item.sig.ident, &item.block);
        }
    }
}

struct Reader<'a> {
    shared_constants: &'a ExprMap,
    file_constants: &'a ExprMap,
    shared_functions: &'a ExprMap,
    file_functions: &'a ExprMap,
    locals: Bindings,
    closure_depth: usize,
    found: &'a mut Messages,
}

impl Reader<'_> {
    fn closure_bound_texts(&self, name: &str) -> Option<&[Text]> {
        match self.locals.get(name) {
            Some(Binding::Texts(texts)) if !texts.is_empty() => Some(texts),
            _ => None,
        }
    }

    fn format_arg_texts<'b>(&'b self, expr: &Expr) -> Option<&'b [Text]> {
        let Expr::Path(path) = expr else {
            return None;
        };
        let ident = path.path.get_ident()?;
        self.closure_bound_texts(&ident.to_string())
    }

    fn format_texts(&self, format: &str, args: &[Expr]) -> Vec<Text> {
        let mut partials = vec![String::new()];
        let mut positional = 0usize;
        let mut chars = format.chars().peekable();
        while let Some(c) = chars.next() {
            if matches!(c, '{' | '}') && chars.peek() == Some(&c) {
                chars.next();
                for part in &mut partials {
                    part.push(c);
                }
            } else if c == '{' {
                let mut spec = String::new();
                for inner in chars.by_ref() {
                    if inner == '}' {
                        break;
                    }
                    spec.push(inner);
                }
                let replacement = if spec.is_empty() {
                    let arg = args.get(positional);
                    positional += 1;
                    arg.and_then(|expr| self.format_arg_texts(expr))
                } else if spec.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                    self.closure_bound_texts(&spec)
                } else {
                    None
                };
                if let Some(texts) = replacement {
                    if partials.len().saturating_mul(texts.len()) <= FORMAT_COMBINATIONS_CAP {
                        let mut expanded = Vec::with_capacity(partials.len() * texts.len());
                        for part in &partials {
                            for text in texts {
                                expanded.push(format!("{part}{}", text.value));
                            }
                        }
                        partials = expanded;
                        continue;
                    }
                }
                for part in &mut partials {
                    part.push('…');
                }
            } else {
                for part in &mut partials {
                    part.push(c);
                }
            }
        }
        partials
            .into_iter()
            .map(|text| Text {
                value: text.split_whitespace().collect::<Vec<_>>().join(" "),
                formatted: true,
            })
            .collect()
    }

    fn texts(&self, expr: &Expr, depth: usize) -> Vec<Text> {
        if depth == 0 {
            return Vec::new();
        }
        let next = |expr: &Expr| self.texts(expr, depth - 1);
        match expr {
            Expr::Lit(_) => literal(expr)
                .into_iter()
                .map(|value| Text {
                    value,
                    formatted: false,
                })
                .collect(),
            Expr::Macro(m) if m.mac.path.is_ident("format") => {
                let args = arguments(&m.mac);
                let Some(format) = args.first().and_then(literal) else {
                    return Vec::new();
                };
                self.format_texts(&format, &args[1..])
            }
            Expr::Call(call) => match &*call.func {
                Expr::Path(path) => path
                    .path
                    .segments
                    .last()
                    .map(|s| self.returned(&s.ident, depth)),
                _ => None,
            }
            .unwrap_or_default(),
            Expr::MethodCall(call) => {
                let returned = self.returned(&call.method, depth);
                if !returned.is_empty() {
                    returned
                } else if matches!(
                    call.method.to_string().as_str(),
                    "map_or_else" | "map_or" | "unwrap_or_else" | "unwrap_or" | "or_else"
                ) {
                    call.args.iter().flat_map(next).collect()
                } else if call.args.is_empty() {
                    next(&call.receiver)
                } else {
                    Vec::new()
                }
            }
            Expr::Closure(closure) => next(&closure.body),
            Expr::Try(inner) => next(&inner.expr),
            Expr::Array(array) => array.elems.iter().flat_map(next).collect(),
            Expr::Reference(inner) => next(&inner.expr),
            Expr::Paren(inner) => next(&inner.expr),
            Expr::Block(inner) => last(&inner.block).map(next).unwrap_or_default(),
            Expr::If(branch) => {
                let mut out = last(&branch.then_branch).map(next).unwrap_or_default();
                if let Some((_, other)) = &branch.else_branch {
                    out.extend(next(other));
                }
                out
            }
            Expr::Match(arms) => arms.arms.iter().flat_map(|arm| next(&arm.body)).collect(),
            Expr::Path(path) => {
                let Some(name) = path.path.segments.last() else {
                    return Vec::new();
                };
                let name = name.ident.to_string();
                match self.locals.get(&name) {
                    Some(Binding::Texts(texts)) => texts.clone(),
                    Some(Binding::Expr(expr)) => next(expr),
                    Some(Binding::Tuples(_)) => Vec::new(),
                    None => self
                        .file_constants
                        .get(&name)
                        .or_else(|| self.shared_constants.get(&name))
                        .map(next)
                        .unwrap_or_default(),
                }
            }
            _ => Vec::new(),
        }
    }

    fn returned(&self, function: &syn::Ident, depth: usize) -> Vec<Text> {
        let name = function.to_string();
        if self.locals.contains_key(&name) {
            return Vec::new();
        }
        self.file_functions
            .get(&name)
            .or_else(|| self.shared_functions.get(&name))
            .map(|body| self.texts(body, depth - 1))
            .unwrap_or_default()
    }

    fn ids(&self, expr: &Expr) -> Vec<String> {
        let texts = self.texts(expr, 4);
        if texts.iter().all(|text| is_id(&text.value)) {
            texts.into_iter().map(|text| text.value).collect()
        } else {
            Vec::new()
        }
    }

    fn sentences(&self, expr: &Expr) -> Vec<String> {
        self.texts(expr, 12)
            .into_iter()
            .filter(is_sentence)
            .map(|text| text.value)
            .collect()
    }

    fn record(&mut self, ids: Vec<String>, sentences: Vec<String>) {
        for id in ids {
            let messages = self.found.entry(id).or_default();
            messages.extend(sentences.iter().cloned());
        }
    }

    fn pairs<'e>(&mut self, exprs: impl IntoIterator<Item = &'e Expr>) {
        let exprs: Vec<_> = exprs.into_iter().collect();
        for (at, expr) in exprs.iter().enumerate() {
            let ids = self.ids(expr);
            if ids.is_empty() {
                continue;
            }
            let mut after = exprs[at + 1..].iter().map(|e| self.sentences(e));
            let sentences = after.find(|s| !s.is_empty()).unwrap_or_default();
            self.record(ids, sentences);
        }
    }

    fn bind_local(&mut self, local: &syn::Local, undo: &mut Undo) {
        let Some(init) = &local.init else {
            shadow_pat_undo(&local.pat, &mut self.locals, undo);
            return;
        };
        if let Some(name) = pat_ident(&local.pat) {
            bind_undo(
                &mut self.locals,
                undo,
                name,
                Binding::Expr((*init.expr).clone()),
            );
            return;
        }
        if let Pat::Tuple(tuple) = &local.pat {
            if let Some(columns) = tuple_array_columns(&init.expr, tuple.elems.len()) {
                for (pat, items) in tuple.elems.iter().zip(columns) {
                    if let Some(name) = pat_ident(pat) {
                        let texts: Vec<Text> =
                            items.iter().flat_map(|item| self.texts(item, 4)).collect();
                        let value = if !texts.is_empty() && texts.iter().all(|t| is_id(&t.value)) {
                            Binding::Texts(texts)
                        } else {
                            Binding::Texts(Vec::new())
                        };
                        bind_undo(&mut self.locals, undo, name, value);
                    }
                }
                return;
            }
        }
        shadow_pat_undo(&local.pat, &mut self.locals, undo);
    }

    fn within(&mut self, locals: Bindings, visit: impl FnOnce(&mut Self)) {
        let outer = std::mem::replace(&mut self.locals, locals);
        visit(self);
        self.locals = outer;
    }

    fn local_closure(&self, func: &Expr) -> Option<syn::ExprClosure> {
        let Expr::Path(path) = func else {
            return None;
        };
        let name = path.path.get_ident()?.to_string();
        match self.locals.get(&name) {
            Some(Binding::Expr(Expr::Closure(closure))) => Some(closure.clone()),
            _ => None,
        }
    }
}

impl<'a> Visit<'a> for Reader<'_> {
    fn visit_item_mod(&mut self, item: &'a syn::ItemMod) {
        if !is_test(&item.attrs) {
            visit::visit_item_mod(self, item);
        }
    }

    fn visit_item_fn(&mut self, item: &'a syn::ItemFn) {
        if !is_test(&item.attrs) {
            self.within(params_of(&item.sig), |reader| {
                reader.visit_block(&item.block)
            });
        }
    }

    fn visit_impl_item_fn(&mut self, item: &'a syn::ImplItemFn) {
        if !is_test(&item.attrs) {
            self.within(params_of(&item.sig), |reader| {
                reader.visit_block(&item.block)
            });
        }
    }

    fn visit_block(&mut self, block: &'a syn::Block) {
        let mut undo = Undo::new();
        for (index, stmt) in block.stmts.iter().enumerate() {
            if let Stmt::Local(local) = stmt {
                if let (Some(name), Some(init)) = (pat_ident(&local.pat), &local.init) {
                    if stmt_destructures(&block.stmts[index + 1..], &name) {
                        if let Some(tuples) = extract_tuples(&init.expr) {
                            bind_undo(&mut self.locals, &mut undo, name, Binding::Tuples(tuples));
                            continue;
                        }
                    }
                }
            }
            self.visit_stmt(stmt);
            match stmt {
                Stmt::Local(local) => self.bind_local(local, &mut undo),
                Stmt::Item(syn::Item::Const(item)) if !is_test(&item.attrs) => {
                    bind_undo(
                        &mut self.locals,
                        &mut undo,
                        item.ident.to_string(),
                        Binding::Expr((*item.expr).clone()),
                    );
                }
                _ => {}
            }
        }
        restore_undo(&mut self.locals, undo);
    }

    fn visit_expr_if(&mut self, branch: &'a syn::ExprIf) {
        if let Expr::Let(expr_let) = &*branch.cond {
            if let (Some(pat_elems), Expr::Path(path)) =
                (pat_tuple_elems(&expr_let.pat), &*expr_let.expr)
            {
                if let Some(name) = path.path.get_ident().map(|i| i.to_string()) {
                    if let Some(Binding::Tuples(tuples)) = self.locals.get(&name).cloned() {
                        for tuple in tuples {
                            if tuple.len() != pat_elems.len() {
                                continue;
                            }
                            let values: Vec<Vec<Text>> =
                                tuple.iter().map(|elem| self.texts(elem, 12)).collect();
                            let mut undo = Undo::new();
                            for (pat, texts) in pat_elems.iter().zip(values) {
                                if let Some(var) = pat_ident(pat) {
                                    bind_undo(
                                        &mut self.locals,
                                        &mut undo,
                                        var,
                                        Binding::Texts(texts),
                                    );
                                } else {
                                    shadow_pat_undo(pat, &mut self.locals, &mut undo);
                                }
                            }
                            self.visit_block(&branch.then_branch);
                            restore_undo(&mut self.locals, undo);
                        }
                        if let Some((_, other)) = &branch.else_branch {
                            self.visit_expr(other);
                        }
                        return;
                    }
                }
            }
        }
        visit::visit_expr_if(self, branch);
    }

    fn visit_expr_closure(&mut self, closure: &'a syn::ExprClosure) {
        let mut undo = Undo::new();
        for input in &closure.inputs {
            shadow_pat_undo(input, &mut self.locals, &mut undo);
        }
        self.visit_expr(&closure.body);
        restore_undo(&mut self.locals, undo);
    }

    fn visit_expr_for_loop(&mut self, item: &'a syn::ExprForLoop) {
        self.visit_expr(&item.expr);
        let mut undo = Undo::new();
        shadow_pat_undo(&item.pat, &mut self.locals, &mut undo);
        self.visit_block(&item.body);
        restore_undo(&mut self.locals, undo);
    }

    fn visit_arm(&mut self, arm: &'a syn::Arm) {
        let mut undo = Undo::new();
        shadow_pat_undo(&arm.pat, &mut self.locals, &mut undo);
        if let Some((_, guard)) = &arm.guard {
            self.visit_expr(guard);
        }
        self.visit_expr(&arm.body);
        restore_undo(&mut self.locals, undo);
    }

    fn visit_expr_call(&mut self, call: &'a syn::ExprCall) {
        if self.closure_depth < 4 {
            if let Some(closure) = self.local_closure(&call.func) {
                for arg in &call.args {
                    self.visit_expr(arg);
                }
                let bound_args: Vec<Vec<Text>> =
                    call.args.iter().map(|arg| self.texts(arg, 12)).collect();
                let mut undo = Undo::new();
                for (index, input) in closure.inputs.iter().enumerate() {
                    if let Some(name) = pat_ident(input) {
                        let texts = bound_args.get(index).cloned().unwrap_or_default();
                        bind_undo(&mut self.locals, &mut undo, name, Binding::Texts(texts));
                    } else {
                        shadow_pat_undo(input, &mut self.locals, &mut undo);
                    }
                }
                self.closure_depth += 1;
                self.visit_expr(&closure.body);
                self.closure_depth -= 1;
                restore_undo(&mut self.locals, undo);
                return;
            }
        }
        self.pairs(&call.args);
        visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, call: &'a syn::ExprMethodCall) {
        self.pairs(&call.args);
        visit::visit_expr_method_call(self, call);
    }

    fn visit_expr_tuple(&mut self, tuple: &'a syn::ExprTuple) {
        self.pairs(&tuple.elems);
        visit::visit_expr_tuple(self, tuple);
    }

    fn visit_expr_struct(&mut self, item: &'a syn::ExprStruct) {
        let field = |name: &str| {
            let named =
                |f: &&syn::FieldValue| matches!(&f.member, syn::Member::Named(n) if n == name);
            item.fields.iter().find(named).map(|f| &f.expr)
        };
        let id = ["id", "code", "refusal"].into_iter().find_map(field);
        if let Some(id) = id {
            let rest = match item.rest.as_deref() {
                Some(Expr::Call(call)) => call.args.iter().collect(),
                _ => Vec::new(),
            };
            let given = field("message")
                .into_iter()
                .chain(field("remedy"))
                .chain(rest);
            let sentences = given.flat_map(|e| self.sentences(e)).collect();
            self.record(self.ids(id), sentences);
            for field in &item.fields {
                self.visit_expr(&field.expr);
            }
            if let Some(rest_expr) = item.rest.as_deref() {
                if let Expr::Call(call) = rest_expr {
                    if self.local_closure(&call.func).is_some() {
                        for arg in &call.args {
                            self.visit_expr(arg);
                        }
                        return;
                    }
                }
                self.visit_expr(rest_expr);
            }
            return;
        }
        visit::visit_expr_struct(self, item);
    }

    fn visit_macro(&mut self, mac: &'a syn::Macro) {
        let name = mac.path.segments.last().map(|s| s.ident.to_string());
        if name
            .as_deref()
            .is_some_and(|n| n.contains("assert") || n == "matches")
        {
            return;
        }
        if name.as_deref() == Some("json") {
            if let Some(pairs) = json_object(mac) {
                let id = pairs.iter().find(|(k, _)| k == "id").map(|(_, v)| v);
                let message = pairs.iter().find(|(k, _)| k == "message").map(|(_, v)| v);
                if let (Some(id), Some(message)) = (id, message) {
                    self.record(self.ids(id), self.sentences(message));
                }
                for (_, expr) in &pairs {
                    self.visit_expr(expr);
                }
                return;
            }
        }
        let arguments = arguments(mac);
        // Provider selection returns a formatted error. Preflight takes its
        // diagnostic code from the text before the first colon.
        if mac.path.is_ident("format") {
            if let Some(format) = arguments.first().and_then(literal) {
                if let Some((id, _)) = format.split_once(": ").filter(|(id, _)| is_id(id)) {
                    let reports = self.format_texts(&format, &arguments[1..]);
                    self.found
                        .entry(id.into())
                        .or_default()
                        .extend(reports.into_iter().map(|t| t.value));
                }
            }
        } else if arguments.is_empty() {
            let body = mac.tokens.to_string();
            let quoted = body.split('"').filter(|text| is_id(text));
            self.record(quoted.map(String::from).collect(), Vec::new());
        }
        for expr in arguments {
            self.visit_expr(&expr);
        }
    }
}
