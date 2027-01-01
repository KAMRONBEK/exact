//! The data split's shared library (LLP 1191 D2.3): what every route module repeats, moved
//! once into the runtime module.
//!
//! Each route module is its route's whole activation, and the control, resource, mutation and
//! router machinery in it is the same in every route. Top-level functions and declarations
//! with identical text across routes can move into `regionLibrary` in the runtime module.
//! A constant can move when no code reassigns it, a `let` when no route destructures into it.
//! Each route first calls `regionLibrary` with `$c`, the context of its bindings that the moved
//! code reads (a getter each, or the root or a hoisted function) or writes (a setter). It
//! reads moved constants and accesses each moved `let` through the same handle, `$`.
//! Moved code reads its siblings directly and its route only through `$c`. Moving a
//! declaration ahead of the route body is safe when its initializer runs no app code. An
//! initializer may name an earlier declaration (a decoder that two sources share) if that one
//! moves as well and keeps its value.
use super::derive_tables::{complete, functions, numbered, table, Table};
use crate::chunk_api::CONTEXT;
use oxc_ast::{ast, AstKind};
use oxc_span::GetSpan;
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// The runtime's function that declares the shared code; a route module receives it.
pub(super) const LIBRARY: &str = "regionLibrary";
/// The setter parameter of a written context name.
const VALUE: &str = "$v";
/// The route's handle on the shared library.
const SHARED: &str = "$";
const HEAD: &str = "export default function(r){";

/// One use of a binding of the activation's scope.
pub(super) struct Use {
    pub(super) at: usize,
    pub(super) write: bool,
    shorthand: bool,
    pub(super) destructures: bool,
    callee: bool,
}

/// A top-level statement of an activation, and the bindings it may move as.
pub(super) struct Statement {
    pub(super) start: usize,
    pub(super) end: usize,
    /// Empty when the statement runs something and so stays.
    pub(super) names: Vec<String>,
    pub(super) hoisted: bool,
    /// A `let`: code on either side may write it, so a route reads it through the library.
    pub(super) live: bool,
    /// The bindings of a declaration whose initializers run nothing but read other bindings, and
    /// those it reads. `share` moves it after them.
    follows: Option<(Vec<String>, BTreeSet<String>)>,
    /// Set when the statement declares derives that share a factory.
    pub(super) table: Option<Table>,
    /// The derives it reads by their number.
    pub(super) numbered: Vec<String>,
}

/// One route module, with disjoint top-level statements in source order.
pub(super) struct Activation {
    pub(super) source: String,
    body: (usize, usize),
    pub(super) statements: Vec<Statement>,
    pub(super) bound: BTreeMap<String, Vec<Use>>,
    pub(super) globals: Vec<(String, usize)>,
    /// Each conditional that calls a top-level function as its first arm, `test?arm(…):…`.
    /// The test and top-level callee of each conditional's first arm.
    pub(super) dispatches: Vec<(String, String)>,
    /// The name of every binding in the module, at any depth.
    pub(super) symbols: HashSet<String>,
}

impl Statement {
    /// Lets the statement move as the bindings that `follows` names.
    pub(super) fn settle(&mut self) {
        if let Some((names, _)) = &self.follows {
            self.names = names.clone();
        }
    }

    /// The code that a view brings with it. The rest of a table is there once for all entries.
    pub(super) fn bytes(&self) -> usize {
        match &self.table {
            Some(table) => table.rows.iter().map(|row| row.len() + ",".len()).sum(),
            None => self.end - self.start,
        }
    }
}

impl Activation {
    pub(super) fn text(&self, s: &Statement) -> &str {
        &self.source[s.start..s.end]
    }

    pub(super) fn declarations(&self) -> impl DoubleEndedIterator<Item = (&str, usize)> {
        self.statements
            .iter()
            .enumerate()
            .flat_map(|(i, s)| s.names.iter().map(move |n| (n.as_str(), i)))
    }

    /// Pass the root or a hoisted function by value if nothing reassigns it. Other bindings
    /// may still be uninitialized when the library and route exchange handles.
    pub(super) fn context_fields(
        &self,
        declarations: &BTreeMap<&str, usize>,
        context: &BTreeMap<String, bool>,
    ) -> String {
        crate::resource::comma(context.iter().map(|(name, written)| {
            let initialized = declarations
                .get(name.as_str())
                .map_or(name == "r", |&i| self.statements[i].hoisted);
            if initialized && !self.bound[name].iter().any(|u| u.write) {
                name.clone()
            } else {
                accessor((name, written))
            }
        }))
    }

    fn within(&self, at: usize) -> Option<usize> {
        let i = self.statements.partition_point(|s| s.end <= at);
        (self.statements.get(i)?.start <= at).then_some(i)
    }

    pub(super) fn references(&self) -> Vec<Vec<(&str, &Use)>> {
        let mut references = vec![Vec::new(); self.statements.len()];
        for (name, uses) in &self.bound {
            for u in uses {
                if let Some(i) = self.within(u.at) {
                    references[i].push((name.as_str(), u));
                }
            }
        }
        references
    }
}

pub(crate) fn word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(at, _)| {
        let ident = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
        !text[..at].chars().next_back().is_some_and(ident)
            && !text[at + word.len()..].chars().next().is_some_and(ident)
    })
}

/// A fresh symbol or empty collection still belongs to one activation. Only global
/// constructors and the global `Symbol()` qualify. Record any binding the initializer reads.
fn inert(
    e: &ast::Expression,
    source: &str,
    bound: &BTreeSet<&str>,
    reads: &mut BTreeSet<String>,
) -> bool {
    use ast::Expression as E;
    match e {
        E::Identifier(id) if bound.contains(id.name.as_str()) => {
            reads.insert(id.name.to_string());
            true
        }
        E::FunctionExpression(_)
        | E::BooleanLiteral(_)
        | E::NullLiteral(_)
        | E::NumericLiteral(_)
        | E::StringLiteral(_)
        | E::BigIntLiteral(_)
        | E::RegExpLiteral(_) => true,
        // An arrow keeps the activation's `this` and `arguments`.
        E::ArrowFunctionExpression(f) => {
            let text = &source[f.span.start as usize..f.span.end as usize];
            !["this", "arguments", "new.target"]
                .iter()
                .any(|w| word(text, w))
        }
        E::TemplateLiteral(t) => t.expressions.is_empty(),
        E::UnaryExpression(u) => {
            matches!(u.operator, ast::UnaryOperator::UnaryNegation)
                && matches!(u.argument, E::NumericLiteral(_) | E::BigIntLiteral(_))
        }
        E::CallExpression(call) => {
            matches!(&call.callee, E::Identifier(id)
                if id.name.as_str() == "Symbol" && !bound.contains("Symbol"))
                && call.arguments.is_empty()
        }
        E::NewExpression(n) => {
            matches!(&n.callee, E::Identifier(id)
                if ["Map", "Set", "WeakMap", "WeakSet"].contains(&id.name.as_str())
                    && !bound.contains(id.name.as_str()))
                && n.arguments.is_empty()
        }
        E::ArrayExpression(a) => a.elements.iter().all(|element| match element {
            ast::ArrayExpressionElement::Elision(_) => true,
            ast::ArrayExpressionElement::SpreadElement(_) => false,
            element => element
                .as_expression()
                .is_some_and(|e| inert(e, source, bound, reads)),
        }),
        E::ObjectExpression(o) => o.properties.iter().all(|p| match p {
            ast::ObjectPropertyKind::ObjectProperty(p) => {
                !p.computed && !p.shorthand && inert(&p.value, source, bound, reads)
            }
            ast::ObjectPropertyKind::SpreadProperty(_) => false,
        }),
        _ => false,
    }
}

/// Reads a route module (`export default function(r){...}`) as the browser will.
pub(super) fn read(source: &str) -> Result<Activation, String> {
    let allocator = oxc_allocator::Allocator::default();
    let parsed = oxc_parser::Parser::new(&allocator, source, oxc_span::SourceType::mjs()).parse();
    if let Some(error) = parsed.diagnostics.first() {
        return Err(format!("A route module does not parse: {error:?}"));
    }
    let built = oxc_semantic::SemanticBuilder::new()
        .with_build_nodes(true)
        .build(&parsed.program);
    let semantic = built.semantic;
    let function = match parsed.program.body.as_slice() {
        [ast::Statement::ExportDefaultDeclaration(d)] => match &d.declaration {
            ast::ExportDefaultDeclarationKind::FunctionDeclaration(f) => f,
            _ => return Err("A route module exports no function".into()),
        },
        _ => return Err("A route module is not one default export".into()),
    };
    let body = function.body.as_ref().ok_or("A route module has no body")?;
    let scope = function
        .scope_id
        .get()
        .ok_or("A route module has no scope")?;
    let scoping = semantic.scoping();
    let names: BTreeSet<&str> = scoping
        .get_bindings(scope)
        .keys()
        .map(|n| n.as_str())
        .collect();
    let functions = functions(&body.statements);
    let mut statements = Vec::with_capacity(body.statements.len());
    for statement in &body.statements {
        let span = statement.span();
        let (start, end) = (span.start as usize, span.end as usize);
        let mut reads = BTreeSet::new();
        let mut entries = None;
        let mut declared: Vec<String> = match statement {
            ast::Statement::FunctionDeclaration(f) => {
                f.id.iter().map(|id| id.name.to_string()).collect()
            }
            ast::Statement::VariableDeclaration(d)
                if matches!(
                    d.kind,
                    ast::VariableDeclarationKind::Const | ast::VariableDeclarationKind::Let
                ) =>
            {
                let live = d.kind == ast::VariableDeclarationKind::Let;
                let inert = d.declarations.iter().map(|declarator| {
                    let ast::BindingPattern::BindingIdentifier(id) = &declarator.id else {
                        return None;
                    };
                    let moves = match &declarator.init {
                        None => live,
                        // A second name is no longer than a read through the library.
                        Some(ast::Expression::Identifier(_)) => false,
                        Some(e) => inert(e, source, &names, &mut reads),
                    };
                    moves.then(|| id.name.to_string())
                });
                inert.collect::<Option<Vec<_>>>().unwrap_or_default()
            }
            ast::Statement::VariableDeclaration(d)
                if d.kind == ast::VariableDeclarationKind::Var =>
            {
                match table(d, &functions, source) {
                    Some((names, needed, table)) => {
                        reads = needed;
                        entries = Some(table);
                        names
                    }
                    None => vec![],
                }
            }
            _ => vec![],
        };
        let follows = (!declared.is_empty() && !reads.is_empty())
            .then(|| (std::mem::take(&mut declared), reads));
        statements.push(Statement {
            start,
            end,
            names: declared,
            hoisted: matches!(statement, ast::Statement::FunctionDeclaration(_)),
            live: matches!(statement, ast::Statement::VariableDeclaration(d)
                if d.kind == ast::VariableDeclarationKind::Let),
            follows,
            table: entries,
            numbered: numbered(statement, &functions),
        });
    }
    let nodes = semantic.nodes();
    let at = |id| {
        let node = scoping.get_reference(id).node_id();
        nodes.kind(node).span().start as usize
    };
    let mut bound = BTreeMap::new();
    for (name, &symbol) in scoping.get_bindings(scope) {
        let mut uses = vec![];
        for &id in scoping.get_resolved_reference_ids(symbol) {
            let reference = scoping.get_reference(id);
            let node = reference.node_id();
            let span = nodes.kind(node).span();
            let parent = nodes.parent_kind(node);
            uses.push(Use {
                at: span.start as usize,
                write: reference.is_write(),
                shorthand: matches!(parent, AstKind::ObjectProperty(p) if p.shorthand),
                destructures: matches!(parent, AstKind::AssignmentTargetPropertyIdentifier(_)),
                callee: matches!(parent, AstKind::CallExpression(c) if c.callee.span() == span),
            });
        }
        bound.insert(name.to_string(), uses);
    }

    let globals = scoping
        .root_unresolved_references()
        .iter()
        .flat_map(|(name, ids)| ids.iter().map(move |&id| (name.to_string(), at(id))))
        .collect();

    let mut dispatches = vec![];
    for node in nodes.iter() {
        let AstKind::ConditionalExpression(c) = node.kind() else {
            continue;
        };
        let ast::Expression::CallExpression(arm) = c.consequent.without_parentheses() else {
            continue;
        };
        let ast::Expression::Identifier(callee) = &arm.callee else {
            continue;
        };
        let top = scoping
            .get_reference(callee.reference_id())
            .symbol_id()
            .is_some_and(|symbol| scoping.symbol_scope_id(symbol) == scope);
        if top {
            let test = c.test.span();
            dispatches.push((
                source[test.start as usize..test.end as usize].to_owned(),
                callee.name.to_string(),
            ));
        }
    }

    Ok(Activation {
        source: source.to_owned(),
        body: (body.span.start as usize + 1, body.span.end as usize - 1),
        statements,
        bound,
        globals,
        dispatches,
        symbols: (scoping.symbol_names().collect::<HashSet<_>>().into_iter())
            .map(str::to_owned)
            .collect(),
    })
}

/// The shared library and each route's module with what it shares removed, or `None` when
/// nothing is the same in all of them. A client shell has one activation for all routes. `reserved` names
/// the runtime module's own bindings, which moved code may not read as globals. With `tables` the
/// derives of a table move as well, each in a statement of its own. The caller checks that the
/// library parses.
pub(super) fn share<'a>(
    modules: &BTreeMap<&'a str, String>,
    reserved: &[&str],
    tables: bool,
) -> Result<Option<(String, BTreeMap<&'a str, String>)>, String> {
    if modules.is_empty() {
        return Ok(None);
    }
    let mut read_all = Vec::with_capacity(modules.len());
    for (route, module) in modules {
        if !module.starts_with(HEAD) {
            return Err(format!("The {route} module does not open as an activation"));
        }
        let mut activation = read(module)?;
        // An activation that binds or reads a name the library needs, at any depth, keeps all
        // its code: a rewritten read inside its scope would reach its binding.
        let names = [CONTEXT, LIBRARY, VALUE, SHARED];
        if names.iter().any(|name| {
            activation.symbols.contains(*name) || activation.globals.iter().any(|(g, _)| g == name)
        }) {
            return Ok(None);
        }
        activation
            .globals
            .retain(|(g, _)| reserved.contains(&g.as_str()));
        for statement in &mut activation.statements {
            if tables || statement.table.is_none() {
                statement.settle();
            }
        }
        read_all.push((*route, activation));
    }
    let indexed: Vec<_> = read_all
        .iter()
        .map(|(route, a)| {
            let declarations = a.declarations().rev().collect::<BTreeMap<_, _>>();
            (*route, a, declarations, a.references())
        })
        .collect();
    let (_, first, _, refs) = &indexed[0];
    // A statement moves when every module declares its bindings with the same text, nothing
    // writes them, it destructures into no binding, and it reads the same activation bindings
    // in each. What its initializers read has moved ahead of it and cannot have changed.
    fn reads<'a>(
        a: &Activation,
        s: &Statement,
        uses: &[(&'a str, &Use)],
    ) -> Option<BTreeSet<&'a str>> {
        if a.globals
            .iter()
            .any(|(_, at)| (s.start..s.end).contains(at))
        {
            return None;
        }
        uses.iter()
            .map(|&(name, u)| (!u.destructures).then_some(name))
            .collect()
    }
    let mut shared: BTreeSet<String> = BTreeSet::new();
    let mut settled: BTreeSet<&str> = BTreeSet::new();
    'candidates: for (statement, uses) in first.statements.iter().zip(refs) {
        let Some(name) = statement.names.first() else {
            continue;
        };
        if let Some((_, needed)) = &statement.follows {
            if !needed.iter().all(|n| settled.contains(n.as_str())) {
                continue;
            }
        }
        let text = first.text(statement);
        let Some(names) = reads(first, statement, uses) else {
            continue;
        };
        for (_, other, declares, refs) in &indexed {
            let Some(&i) = declares.get(name.as_str()) else {
                continue 'candidates;
            };
            let s = &other.statements[i];
            if other.text(s) != text || s.names != statement.names {
                continue 'candidates;
            }
            // A route reaches a moved `let` through the library's handle: as a property it can
            // be read, written and assigned in order, but not destructured into.
            let refused = |u: &Use| if s.live { u.destructures } else { u.write };
            let refused = s.names.iter().any(|n| other.bound[n].iter().any(refused));
            if refused || reads(other, s, &refs[i]).as_ref() != Some(&names) {
                continue 'candidates;
            }
        }
        shared.extend(statement.names.iter().cloned());
        if !statement.live {
            settled.extend(statement.names.iter().map(String::as_str));
        }
    }
    let mut each = indexed.iter();
    if tables && !each.all(|(_, a, _, refs)| complete(a, refs, &shared)) {
        return share(modules, reserved, false);
    }
    let moves = |s: &Statement| !s.names.is_empty() && s.names.iter().all(|n| shared.contains(n));
    if shared.is_empty() {
        return Ok(None);
    }
    let mut live = BTreeSet::new();
    // The library, in the first module's order, each read of a route binding through `$c`.
    let (mut library, mut context) = (format!("function {LIBRARY}({CONTEXT}){{"), BTreeMap::new());
    for (statement, uses) in first.statements.iter().zip(refs).filter(|(s, _)| moves(s)) {
        if statement.live {
            live.extend(&statement.names);
        }
        let mut points: Vec<(usize, String)> = vec![];
        for &(name, u) in uses {
            if shared.contains(name) {
                continue;
            }
            *context.entry(name.to_owned()).or_insert(false) |= u.write;
            points.extend(through(CONTEXT, name, u));
        }
        let written = |range: std::ops::Range<usize>| {
            let mut points = points.clone();
            points.retain(|(at, _)| range.contains(at));
            splice(&first.source, range, &points, &[])
        };
        if let Some(table) = &statement.table {
            let head = written(table.head.clone());
            for (name, row) in statement.names.iter().zip(&table.rows) {
                let row = written(row.clone());
                library.push_str(&format!("var [{name}]{head}{row}]);"));
            }
            continue;
        }
        library.push_str(&written(statement.start..statement.end));
        if !library.ends_with([';', '}']) {
            library.push(';');
        }
    }
    let (mut returned, mut accessors) = (BTreeSet::new(), BTreeMap::new());
    let mut split = BTreeMap::new();
    for (route, activation, declarations, _) in &indexed {
        let fields = activation.context_fields(declarations, &context);
        let binding = format!("{LIBRARY}({{{fields}}})");
        let moving: Vec<bool> = activation.statements.iter().map(moves).collect();
        let moved = |at| activation.within(at).is_some_and(|i| moving[i]);
        let mut points = Vec::new();
        for name in &shared {
            for u in activation.bound[name].iter().filter(|u| !moved(u.at)) {
                if live.contains(name) {
                    *accessors.entry(name.clone()).or_insert(false) |= u.write;
                } else {
                    returned.insert(name.clone());
                }
                points.extend(through(SHARED, name, u));
            }
        }
        let head = if points.is_empty() {
            String::new()
        } else {
            format!("const {SHARED}={binding};")
        };
        // One line break stays after a statement that stays, none after one that moves.
        let cuts: Vec<_> = activation
            .statements
            .iter()
            .zip(&moving)
            .map(|(s, moves)| {
                let rest = &activation.source[s.end..];
                let after = s.end + rest.len() - rest.trim_start_matches('\n').len();
                if *moves {
                    s.start..after
                } else {
                    after.min(s.end + 1)..after
                }
            })
            .collect();
        let body = splice(
            &activation.source,
            activation.body.0..activation.body.1,
            &points,
            &cuts,
        );
        let module = format!("export default function(r,{LIBRARY}){{{head}{body}}}");
        let kept = moving.iter().filter(|moves| !**moves).count();
        if read(&module)?.statements.len() != kept + usize::from(!head.is_empty()) {
            return Err(format!(
                "The {route} module's statements merge without the library"
            ));
        }
        split.insert(*route, module);
    }

    let returned: Vec<String> = returned
        .into_iter()
        .chain(accessors.iter().map(accessor))
        .collect();
    library.push_str(&format!("return{{{}}}}}", returned.join(",")));
    Ok(Some((library, split)))
}

/// What reads `name` through `handle` at a use, inserted around it. A call through a handle
/// keeps the plain call's `this`.
pub(super) fn through(handle: &str, name: &str, u: &Use) -> Vec<(usize, String)> {
    match (u.shorthand, u.callee) {
        (true, _) => vec![(u.at, format!("{name}:{handle}."))],
        (false, true) => vec![
            (u.at, format!("(0,{handle}.")),
            (u.at + name.len(), ")".to_owned()),
        ],
        (false, false) => vec![(u.at, format!("{handle}."))],
    }
}

/// A getter for `name`, and a setter when it is written.
fn accessor((name, written): (&String, &bool)) -> String {
    match written {
        true => format!("get {name}(){{return {name}}},set {name}({VALUE}){{{name}={VALUE}}}"),
        false => format!("get {name}(){{return {name}}}"),
    }
}

/// `source[range]` with each prefix inserted at its point and each cut removed.
pub(super) fn splice(
    source: &str,
    range: std::ops::Range<usize>,
    points: &[(usize, String)],
    cuts: &[std::ops::Range<usize>],
) -> String {
    let mut edits: Vec<(usize, usize, &str)> = points
        .iter()
        .map(|(at, p)| (*at, *at, p.as_str()))
        .collect();
    edits.extend(cuts.iter().map(|cut| (cut.start, cut.end, "")));
    edits.sort();
    let (mut text, mut at) = (String::with_capacity(range.len()), range.start);
    for (start, end, insert) in edits {
        text.push_str(&source[at..start]);
        text.push_str(insert);
        at = end;
    }
    text.push_str(&source[at..range.end]);
    text
}
