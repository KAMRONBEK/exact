//! Check literal media sources in the app's bundled folders. For native hosts,
//! also collect complete SVG paths an image can select (LLP 1240.003 D4).

mod points;

use crate::LowerError;
use contract_syntax::{Component, Expr, File, Node, Span, Stmt, TemplatePart};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// The folders the build bundles into the app.
const BUNDLED: &[&str] = &["assets", "deck"];

/// Literal bundled paths, and SVG image files checked by the native parser
/// (LLP 1011.001 D5), once per place written.
pub(crate) fn check<'a>(
    view: impl Iterator<Item = &'a Node>,
    root: &Path,
    native: bool,
    mut reads: Option<&mut crate::LowerReads>,
) -> (Vec<LowerError>, Vec<LowerError>) {
    let (mut out, mut warnings) = (Vec::new(), Vec::new());
    let mut images = HashMap::new();
    let mut seen = HashSet::new();
    sources(view, |what, source, span| {
        // Inlined components can repeat a literal at the same source location.
        if !seen.insert((what, source.clone(), span)) {
            return;
        }
        match what {
            MARKER => return out.extend(marker_refusal(root, &source, span)),
            points::SOURCE | points::COLOR => {
                return out.extend(points::refusal(what, root, &source, span));
            }
            _ => {}
        }
        out.extend(refusal(what, &source, span));
        if what != "image source" {
            return;
        }
        let Some(path) = svg_path(&source) else {
            return;
        };
        let result = images
            .entry(path.to_owned())
            .or_insert_with(|| image_svg(root, path, reads.as_deref_mut()));
        let diagnostic = |reason: &str, fix: &str| LowerError {
            id: "lower-image-svg",
            message: format!("image source `{source}` on native hosts: {reason}. To fix it, {fix}"),
            span,
        };
        match result {
            Ok(reasons) => warnings.extend(reasons.iter().map(|reason| diagnostic(
                reason, "rewrite the named construct as static SVG shapes or use a raster image; use inline SVG for animation",
            ))),
            Err(reason) => {
                let target = if native { &mut out } else { &mut warnings };
                target.push(diagnostic(
                    &format!("the SVG parser refuses this file: {reason}"),
                    "correct the SVG or use a raster image",
                ));
            }
        }
    });
    (out, warnings)
}

/// Complete SVG paths in image results, in source order.
pub fn image_svg_paths(file: &File) -> Vec<String> {
    SvgImages::collect(file).paths
}

/// A direct source keeps its diagnostics even if another image selects
/// the same file through a match or a list.
#[derive(Default)]
pub struct SvgImages {
    paths: Vec<String>,
    direct: HashMap<String, bool>,
}

impl SvgImages {
    /// Collect complete paths without enumerating the app's files.
    pub fn collect(file: &File) -> Self {
        let mut images = Self::default();
        if !may_select_svg(file) {
            return images;
        }
        let trace = has_image_candidate(file);
        let phase =
            contract_syntax::progress::phase("svg_images", || [("trace", usize::from(trace))]);
        if trace {
            let expanded = contract_syntax::inline::expand_for_sources(file).unwrap_or_default();
            visit_images(file, &expanded.root, |_, path, _, direct| {
                images
                    .direct
                    .entry(path.to_owned())
                    .and_modify(|required| *required |= direct)
                    .or_insert_with(|| {
                        images.paths.push(path.to_owned());
                        direct
                    });
            });
        }
        phase.end(|| [("paths", images.paths.len())]);
        images
    }

    /// The source graph also watches missing files. A link encountered
    /// through a match or a list must resolve inside the app.
    pub fn paths<'a>(&'a self, root: &'a Path) -> impl Iterator<Item = &'a Path> {
        self.paths.iter().filter_map(move |path| {
            let relative = Path::new(path);
            (self.direct[path] || inside_app(root, relative)).then_some(relative)
        })
    }

    /// Only a direct source can make an invalid SVG a build error.
    pub fn direct(&self, path: &Path) -> bool {
        path.to_str()
            .is_some_and(|s| self.direct.get(s) == Some(&true))
    }
}

/// Expansion substitutes expressions into templates. The last nonempty
/// literal must end in ".svg" or supply the final part of that extension.
pub fn may_select_svg(file: &File) -> bool {
    fn ending(text: &str) -> bool {
        let n = text.len().min(4);
        n != 0 && text.as_bytes()[text.len() - n..].eq_ignore_ascii_case(&b".svg"[4 - n..])
    }

    let candidate = |expr: &Expr| {
        expr.walk().any(|part| match part {
            Expr::Str(text, _) => ending(text),
            Expr::Template(parts, _) => parts
                .iter()
                .any(|p| matches!(p, TemplatePart::Text(text) if ending(text))),
            _ => false,
        })
    };
    fn in_body(body: &[Stmt], candidate: fn(&Expr) -> bool) -> bool {
        body.iter().any(|stmt| {
            stmt.exprs().any(candidate)
                || stmt
                    .blocks()
                    .into_iter()
                    .any(|block| in_body(block, candidate))
        })
    }
    file.fns.iter().any(|f| candidate(&f.body))
        || file
            .data_decls()
            .iter()
            .filter_map(|d| d.inline_expr.as_ref())
            .any(candidate)
        || file.components.iter().any(|c| {
            c.bindings().any(|b| candidate(&b.expr))
                || Node::walk(&c.view).flat_map(Node::exprs).any(candidate)
                || c.actions
                    .iter()
                    .any(|action| in_body(&action.body, candidate))
        })
        || file
            .vnext()
            .is_some_and(|v| v.prop_defaults.values().any(candidate))
        || file.routes.iter().flat_map(|r| &r.rows).any(|r| {
            ending(&r.name)
                || r.query_params
                    .iter()
                    .any(|q| q.default_value.as_deref().is_some_and(ending))
        })
}

fn inside_app(root: &Path, relative: &Path) -> bool {
    let mut path = root.to_owned();
    for part in relative {
        path.push(part);
        if path.is_symlink() {
            let (Ok(target), Ok(app)) = (path.canonicalize(), root.canonicalize()) else {
                return false;
            };
            if !target.starts_with(app) {
                return false;
            }
        }
    }
    true
}

fn literal(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Str(s, _) => Some(s.clone()),
        Expr::Template(parts, _) => crate::symbols::constant(parts),
        _ => None,
    }
}

#[derive(Clone)]
enum Local<'a> {
    Value(&'a Expr),
    Parameter(usize),
    Argument(&'a Expr, std::rc::Rc<Locals<'a>>),
    Unknown,
}

type Locals<'a> = Vec<(&'a str, Local<'a>)>;

fn arguments<'a>(
    params: &'a [contract_syntax::Param],
    args: &'a [Expr],
    locals: &[(&'a str, Local<'a>)],
) -> Locals<'a> {
    let caller = std::rc::Rc::new(locals.to_vec());
    params
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let arg = args
                .get(i)
                .map_or(Local::Unknown, |e| Local::Argument(e, caller.clone()));
            (p.name.as_str(), arg)
        })
        .collect()
}

// Only the merged file has both the image and the declaration that supplies its path.
// A suffix in a text helper alone cannot make an image select a drawing.
fn has_image_candidate(file: &File) -> bool {
    file.components
        .iter()
        .flat_map(|c| Node::walk(&c.view))
        .any(|node| {
            let Node::Element {
                tag, positional, ..
            } = node
            else {
                return false;
            };
            tag == "image"
                && positional
                    .first()
                    .is_some_and(|e| literal(e).is_none_or(|source| svg_path(&source).is_some()))
        })
}

/// Visit complete SVG image paths in the expanded entry, retaining the spelling
/// and source range of each literal even when several uses share a path.
pub fn visit_svg_images(file: &File, visit: impl FnMut(&str, &str, Span, bool)) {
    if !may_select_svg(file) || !has_image_candidate(file) {
        return;
    }
    // Android diagnostics need each argument's own span, even for equal calls.
    let expanded = contract_syntax::expand(file).unwrap_or_default();
    visit_images(file, &expanded.root, visit);
}

fn visit_images(file: &File, root: &Component, mut visit: impl FnMut(&str, &str, Span, bool)) {
    Scope::collect(file, root, &mut |expr, direct| {
        if let Some(source) = literal(expr) {
            if let Some(path) = svg_path(&source) {
                visit(&source, path, expr.span(), direct);
            }
        }
    });
}

#[derive(Default)]
struct Trace<'a> {
    values: HashSet<(&'a str, Vec<&'a str>)>,
    active: HashSet<*const Expr>,
    cycles: usize,
    declarations: HashMap<(*const Expr, Vec<&'a str>), Vec<Source<'a>>>,
}

#[derive(Clone, PartialEq)]
enum Source<'a> {
    Literal(&'a Expr),
    Parameter(usize, Vec<&'a str>),
}

enum Output<'a, 'v> {
    Component(&'v mut dyn FnMut(&Expr, bool)),
    Declaration(&'v mut Vec<Source<'a>>),
}

impl<'a> Output<'a, '_> {
    fn emit(&mut self, source: Source<'a>, direct: bool) {
        match self {
            Self::Component(visit) => {
                if let Source::Literal(expr) = source {
                    visit(expr, direct);
                }
            }
            Self::Declaration(sources) => {
                if !sources.contains(&source) {
                    sources.push(source);
                }
            }
        }
    }
}

struct Scope<'a> {
    file: &'a File,
    component: &'a Component,
    actions: HashMap<&'a str, &'a contract_syntax::Action>,
    values: HashMap<&'a str, Vec<(&'a Expr, Locals<'a>)>>,
    images: Vec<(&'a Expr, Locals<'a>)>,
}

impl<'a> Scope<'a> {
    fn collect(file: &'a File, component: &'a Component, visit: &mut impl FnMut(&Expr, bool)) {
        let mut scope = Self {
            file,
            component,
            // Before type checking, the first declaration of a name wins.
            actions: component
                .actions
                .iter()
                .rev()
                .map(|a| (a.name.as_str(), a))
                .collect(),
            values: HashMap::new(),
            images: vec![],
        };
        for binding in component.bindings() {
            scope
                .values
                .entry(&binding.name)
                .or_default()
                .push((&binding.expr, vec![]));
        }
        // A handler may be declared after the image it changes.
        scope.nodes(&component.view, &mut vec![]);
        for action in &component.actions {
            let mut locals = action
                .params
                .iter()
                .map(|p| (p.name.as_str(), Local::Unknown))
                .collect();
            scope.writes(&action.body, &mut locals);
        }
        let mut seen = Trace::default();
        for (image, locals) in &scope.images {
            scope.results(
                image,
                locals,
                &[],
                true,
                &mut seen,
                &mut Output::Component(visit),
            );
        }
    }

    fn writes(&mut self, body: &'a [Stmt], locals: &mut Locals<'a>) {
        let depth = locals.len();
        for stmt in body {
            match stmt {
                Stmt::Assign { target, expr, .. } => self
                    .values
                    .entry(target)
                    .or_default()
                    .push((expr, locals.clone())),
                Stmt::Let { name, expr, .. } => locals.push((name, Local::Value(expr))),
                Stmt::Match {
                    subject,
                    some,
                    none,
                    ..
                } => {
                    locals.push((&some.0, Local::Value(subject)));
                    self.writes(&some.1, locals);
                    locals.pop();
                    self.writes(none, locals);
                }
                Stmt::MatchArms { arms, .. } => {
                    for arm in arms {
                        let depth = locals.len();
                        for name in arm.pattern.bindings() {
                            locals.push((name, Local::Unknown));
                        }
                        self.writes(&arm.body, locals);
                        locals.truncate(depth);
                    }
                }
                _ => {
                    for block in stmt.blocks() {
                        self.writes(block, locals);
                    }
                }
            }
        }
        locals.truncate(depth);
    }

    fn nodes(&mut self, nodes: &'a [Node], locals: &mut Locals<'a>) {
        for node in nodes {
            media(node, |what, value| {
                if what == "image source" {
                    self.images.push((value, locals.clone()));
                }
            });
            for part in node.exprs().flat_map(Expr::walk) {
                let Expr::Call(name, args, _) = part else {
                    continue;
                };
                let Some(&action) = self.actions.get(name.as_str()) else {
                    continue;
                };
                self.writes(&action.body, &mut arguments(&action.params, args, locals));
            }
            for (children, binds) in node.scoped_child_lists() {
                let depth = locals.len();
                for name in binds.iter() {
                    let value = match node {
                        Node::Each { var, list, .. } if var == name => Some(list),
                        Node::Match { subject, .. } => Some(subject),
                        Node::Let { value, .. } => Some(value),
                        _ => None,
                    };
                    locals.push((name, value.map_or(Local::Unknown, Local::Value)));
                }
                self.nodes(children, locals);
                locals.truncate(depth);
            }
        }
    }

    // A declaration can be reached along many paths. Record its literals and
    // the fields read from each parameter once, then substitute at each call.
    fn declaration(
        &self,
        body: &'a Expr,
        params: &'a [contract_syntax::Param],
        fields: &[&'a str],
        seen: &mut Trace<'a>,
    ) -> Vec<Source<'a>> {
        let key = (std::ptr::from_ref(body), fields.to_vec());
        if let Some(sources) = seen.declarations.get(&key) {
            return sources.clone();
        }
        // Collection precedes the type check that rejects recursion.
        if !seen.active.insert(body) {
            seen.cycles += 1;
            return vec![];
        }
        let cycles = seen.cycles;
        let locals: Locals = params
            .iter()
            .enumerate()
            .map(|(i, param)| (param.name.as_str(), Local::Parameter(i)))
            .collect();
        let mut sources = vec![];
        self.results(
            body,
            &locals,
            fields,
            false,
            seen,
            &mut Output::Declaration(&mut sources),
        );
        seen.active.remove(&key.0);
        // A back edge cut off a result that another caller can reach.
        if seen.cycles == cycles {
            seen.declarations.insert(key, sources.clone());
        }
        sources
    }

    fn results(
        &self,
        e: &'a Expr,
        locals: &[(&'a str, Local<'a>)],
        fields: &[&'a str],
        direct: bool,
        seen: &mut Trace<'a>,
        visit: &mut Output<'a, '_>,
    ) {
        match e {
            Expr::Ident(name, _) => {
                if let Some(i) = locals.iter().rposition(|(local, _)| local == name) {
                    let (value, env) = match &locals[i].1 {
                        Local::Value(value) => (value, &locals[..i]),
                        Local::Argument(value, caller) => (value, caller.as_slice()),
                        Local::Parameter(i) => {
                            visit.emit(Source::Parameter(*i, fields.to_vec()), false);
                            return;
                        }
                        Local::Unknown => return,
                    };
                    self.results(value, env, fields, false, seen, visit);
                } else if let Some(values) = self
                    .values
                    .get(name.as_str())
                    .filter(|_| matches!(visit, Output::Component(_)))
                {
                    // State assignments can read the previous value, including through another slot.
                    if seen.values.insert((name, fields.to_vec())) {
                        for (value, env) in values {
                            self.results(value, env, fields, false, seen, visit);
                        }
                    }
                } else if let Some(value) = self
                    .file
                    .data_decls()
                    .iter()
                    .find(|d| d.name == name.trim_end_matches('@'))
                    .filter(|_| {
                        matches!(visit, Output::Declaration(_))
                            || !self.file.shadows_data(self.component, name)
                    })
                    .and_then(|d| d.inline_expr.as_ref())
                {
                    for source in self.declaration(value, &[], fields, seen) {
                        visit.emit(source, false);
                    }
                }
            }
            Expr::Member(base, field, _) => {
                // The source graph also runs on ill-typed input such as x = x.icon.
                if fields.iter().any(|key| std::ptr::eq(*key, field.as_str())) {
                    return;
                }
                let mut path = fields.to_vec();
                path.push(field);
                self.results(base, locals, &path, false, seen, visit);
            }
            Expr::Call(_, args, _) | Expr::RecordUpdate { fields: args, .. } => {
                if let Expr::Call(name, _, _) = e {
                    if let Some(f) = self.file.fns.iter().find(|f| f.name == *name) {
                        for source in self.declaration(&f.body, &f.params, fields, seen) {
                            match source {
                                Source::Parameter(i, path) => {
                                    if let Some(arg) = args.get(i) {
                                        self.results(arg, locals, &path, false, seen, visit);
                                    }
                                }
                                literal => visit.emit(literal, false),
                            }
                        }
                        return;
                    }
                    if name == "at" && args.len() == 2 {
                        return self.results(&args[0], locals, fields, false, seen, visit);
                    }
                }
                let Some((field, rest)) = fields.split_last() else {
                    return;
                };
                if let Some(value) = args.iter().find_map(|arg| match arg {
                    Expr::NamedArg(key, value, _) if key == field => Some(value),
                    _ => None,
                }) {
                    self.results(value, locals, rest, false, seen, visit);
                } else if let Expr::RecordUpdate { base, .. } = e {
                    self.results(base, locals, fields, false, seen, visit);
                }
            }
            Expr::List(entries, _) => {
                for entry in entries {
                    self.results(entry, locals, fields, false, seen, visit);
                }
            }
            Expr::Some(value, _) | Expr::Typed(value, ..) => {
                self.results(value, locals, fields, false, seen, visit)
            }
            Expr::Ternary(..)
            | Expr::Let { .. }
            | Expr::Match { .. }
            | Expr::EnumMatch { outcome: None, .. } => {
                let direct = direct && matches!(e, Expr::Ternary(..) | Expr::Let { .. });
                for (result, binds) in e.scoped_operands().skip(1) {
                    let mut env = locals.to_vec();
                    for name in binds.iter() {
                        let value = match e {
                            Expr::Match { subject, .. } => Some(subject.as_ref()),
                            Expr::Let { value, .. } => Some(value.as_ref()),
                            _ => None,
                        };
                        env.push((name, value.map_or(Local::Unknown, Local::Value)));
                    }
                    self.results(result, &env, fields, direct, seen, visit);
                }
            }
            Expr::Str(..) | Expr::Template(..) if fields.is_empty() => {
                visit.emit(Source::Literal(e), direct)
            }
            _ => {}
        }
    }
}

fn sources<'a>(
    view: impl Iterator<Item = &'a Node>,
    mut visit: impl FnMut(&'static str, String, Span),
) {
    for node in view {
        media(node, |what, value| {
            literals(value, &mut |source, span| visit(what, source, span))
        });
        let Node::Element { tag, attrs, .. } = node else {
            continue;
        };
        // The view of `@exact/maps`, whose records have no element of their own.
        for list in attrs.iter().filter(|_| tag == "exact-map") {
            for part in list.value.walk() {
                let Expr::NamedArg(name, value, _) = part else {
                    continue;
                };
                let what = match (list.name.as_str(), name.as_str()) {
                    ("markers", "image") => MARKER,
                    ("points", "src") => points::SOURCE,
                    ("points", "color") => points::COLOR,
                    _ => continue,
                };
                literals(value, &mut |source, span| visit(what, source, span));
            }
        }
    }
}

const MARKER: &str = "marker image";

fn extension(source: &str) -> Option<&str> {
    Path::new(source).extension()?.to_str()
}

/// A map finds a marker's picture among the app's own files, or by its name in SF Symbols.
fn marker_refusal(root: &Path, source: &str, span: Span) -> Option<LowerError> {
    let message = if let Some(symbol) = source.strip_prefix("symbol:") {
        if symbol.starts_with("sf/") {
            return None;
        }
        match exact_kernel_style::apple_symbol_name(symbol) {
            "" => format!("{MARKER} `{source}` is no SF Symbol. Write `symbol:sf/<name>`."),
            sf => format!(
                "{MARKER} `{source}` is a role. On a map, write its SF Symbol, `symbol:sf/{sf}`."
            ),
        }
    } else if source.starts_with("assets/")
        && !is_outside(source)
        && matches!(extension(source), Some("png" | "jpg" | "jpeg" | "webp"))
        && root.join(source).is_file()
    {
        return None;
    } else {
        format!("{MARKER} `{source}` is not a file of the app. Add a PNG or JPEG file under assets/ and write \"assets/<name>\".")
    };
    Some(LowerError {
        id: "lower-asset-path",
        message,
        span,
    })
}

fn media<'a>(node: &'a Node, mut source: impl FnMut(&'static str, &'a Expr)) {
    let Node::Element {
        tag,
        positional,
        attrs,
        ..
    } = node
    else {
        return;
    };
    let what = match tag.as_str() {
        "image" => "image source",
        "video" => "video source",
        "audio" => "audio source",
        "source" => "media source",
        _ => return,
    };
    if let Some(value) = positional.first() {
        source(what, value);
    }
    if tag == "image" {
        for a in attrs.iter().filter(|a| a.name == "placeholder") {
            source("image placeholder", &a.value);
        }
    } else {
        for a in attrs {
            match a.name.as_str() {
                "src" => source(what, &a.value),
                "poster" => source("video poster", &a.value),
                _ => {}
            }
        }
    }
}

fn svg_path(source: &str) -> Option<&str> {
    let path = source.trim_start_matches("./");
    (exact_plan::is_portable_asset_path(path)
        && path.to_ascii_lowercase().ends_with(".svg")
        && path
            .split_once('/')
            .is_some_and(|(dir, _)| BUNDLED.contains(&dir)))
    .then_some(path)
}

/// A literal SVG under a bundled folder; remote, mutable and computed
/// sources and files unavailable at build are the host's to check at run time.
fn image_svg(
    root: &Path,
    path: &str,
    reads: Option<&mut crate::LowerReads>,
) -> Result<Vec<String>, String> {
    let path = root.join(path);
    let read = std::fs::read(&path);
    if let Some(reads) = reads {
        let digest = read.as_deref().ok().map(crate::cx::digest);
        reads.assets.push(crate::cx::AssetRead::Svg(path, digest));
    }
    let Ok(bytes) = read else {
        return Ok(Vec::new());
    };
    // Native loaders identify raster formats by bytes, regardless of the suffix.
    if raster(&bytes) {
        return Ok(Vec::new());
    }
    let text = String::from_utf8(bytes).map_err(|e| e.to_string())?;
    exact_svg_file::parse(&text)
        .map(|document| document.warnings)
        .map_err(|e| e.to_string())
}

fn raster(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes.starts_with(b"\xff\xd8\xff")
        || bytes.starts_with(b"GIF87a")
        || bytes.starts_with(b"GIF89a")
        || (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"))
        || bytes.starts_with(b"BM")
        || bytes.starts_with(b"II*\0")
        || bytes.starts_with(b"MM\0*")
        || bytes.starts_with(b"\0\0\x01\0")
        || (bytes.get(4..8) == Some(b"ftyp")
            && matches!(
                bytes.get(8..12),
                Some(b"avif" | b"avis" | b"heic" | b"heix" | b"hevc" | b"hevx" | b"mif1" | b"msf1")
            ))
}

/// The literal strings `e` can be: a string, a template of literals, either
/// arm of a choice.
fn literals(e: &Expr, visit: &mut impl FnMut(String, Span)) {
    match e {
        Expr::Ternary(_, a, b, _) => {
            literals(a, visit);
            literals(b, visit);
        }
        Expr::Let { body, .. } => literals(body, visit),
        Expr::Some(value, _) => literals(value, visit),
        Expr::Call(name, args, _) if name == contract_types::BUILTIN_SOME => {
            args.iter().for_each(|value| literals(value, visit));
        }
        _ => {
            if let Some(s) = literal(e) {
                visit(s, e.span());
            }
        }
    }
}

/// The refusal for one literal source, when it is a relative file path
/// whose first folder is not one the build bundles.
fn refusal(what: &str, source: &str, span: Span) -> Option<LowerError> {
    if !is_outside(source) {
        return None;
    }
    let name = source.rsplit(['/', '\\']).next().unwrap_or(source);
    // `Assets/` resolves on a Mac's case-insensitive volume and nowhere
    // case-sensitive (Linux, a web server): the folder's own spelling.
    let first = source.split('/').find(|s| !s.is_empty() && *s != ".");
    let message = match first.and_then(|f| BUNDLED.iter().find(|b| b.eq_ignore_ascii_case(f) && **b != f)) {
        Some(folder) => format!(
            "{what} `{source}` spells the {folder}/ folder in another case, which a case-sensitive file system (Linux, a web server) does not find; write it \"{folder}/…\" in lowercase"
        ),
        None => format!(
            "{what} `{source}` is outside assets/, the folder every host ships the app's pictures and media from; move the file under assets/ and write \"assets/{name}\""
        ),
    };
    Some(LowerError {
        id: "lower-asset-path",
        message,
        span,
    })
}

/// A relative file path (it has a folder or an extension) that leaves the
/// app or starts outside [`BUNDLED`]. A scheme (`https:`, `symbol:`,
/// `data:`, a package's), a host path (`/…`) and a bare word are not. Folders
/// are `/`-separated on every host, as for fonts and sounds
/// (`exact_plan::is_portable_asset_path`), so a backslash is outside.
fn is_outside(source: &str) -> bool {
    let scheme = source.split_once(':').is_some_and(|(s, _)| {
        s.starts_with(|c: char| c.is_ascii_alphabetic())
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    });
    if source.is_empty() || scheme || source.starts_with('/') || !source.contains(['/', '.', '\\'])
    {
        return false;
    }
    if source.contains('\\') || source.split('/').any(|s| s == "..") {
        return true;
    }
    let mut folders = source.split('/').filter(|s| !s.is_empty() && *s != ".");
    let first = folders.next();
    // `assets/` itself, with no file under it, names nothing either.
    !(first.is_some_and(|f| BUNDLED.contains(&f)) && folders.next().is_some())
}

#[cfg(test)]
#[path = "bundled_tests.rs"]
mod tests;
