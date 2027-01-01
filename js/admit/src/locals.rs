mod compiler;

use oxc_allocator::Allocator;
use oxc_ast::{
    ast::{
        AssignmentOperator, AssignmentTarget, BinaryOperator, BindingPattern,
        ComputedMemberExpression, Expression, ForStatementInit, LogicalOperator, UnaryOperator,
        VariableDeclarationKind,
    },
    AstKind,
};
use oxc_parser::{Parser, ParserReturn};
use oxc_semantic::{AstNodes, NodeId, Semantic, SemanticBuilder, SymbolFlags, SymbolId};
use oxc_span::{GetSpan, SourceType, Span};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(crate) struct Locals {
    pub parsed: bool,
    pub confined: bool,
    pub actor: bool,
    pub random_calls: HashSet<usize>,
    pub confined_reads: HashSet<usize>,
    data_properties: HashSet<usize>,
    pub uses_intl: bool,
    pub native_intl: Option<super::Finding>,
    pub locale: Option<super::Finding>,
    pub view_comparisons: HashSet<usize>,
    pub crypto_probes: HashSet<usize>,
    pub crypto_calls: HashSet<usize>,
    pub methods: HashSet<usize>,
    pub failed_inputs: HashMap<usize, usize>,
    pub names: HashSet<(usize, usize)>,
    // Closing brackets of proven members and of arrays, which have no key.
    pub safe_brackets: HashSet<usize>,
    // Use the full parse even when a segment starts in the middle of a receiver.
    runtime_members: HashSet<usize>,
    pub unproved_members: HashSet<usize>,
    // Ibex evaluates an asserted operand even in `typeof window!`.
    pub asserted_typeof: HashSet<usize>,
    // Reads of an unbound host global in a function body.
    pub function_reads: HashSet<usize>,
    // The ones that run while the module loads, whatever the values it tests.
    pub load_reads: HashSet<usize>,
    // Erased spans in source order and whether they end a statement.
    types: Vec<(Span, bool)>,
}

impl Locals {
    pub fn runtime_key(&self, start: usize, end: usize) -> bool {
        self.runtime_members.contains(&end) || self.data_properties.contains(&start)
    }

    pub fn erase_types(&self, tokens: &mut Vec<super::Tok<'_>>) {
        if self.types.is_empty() {
            return;
        }
        let mut spans = self.types.iter().copied().peekable();
        let mut end = 0;
        tokens.retain_mut(|tok| {
            while let Some((span, statement)) =
                spans.next_if(|(s, _)| s.start as usize <= tok.start)
            {
                end = end.max(span.end as usize);
                if statement && tok.start < span.end as usize {
                    tok.kind = super::TokKind::Other(';');
                    return true;
                }
            }
            tok.start >= end
        });
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Scope {
    Confined,
    Module,
    /// An entry that no bundler gives its imports.
    Standalone,
}

/// Escapes and concatenations can split any of the literal names.
pub(crate) fn might_use_intl(src: &str) -> bool {
    src.contains("Intl")
        || src.contains('[') && (src.contains('+') || src.contains("${"))
        || src.contains("Locale")
        || src.contains("locale")
        || src.contains("format")
        || src.as_bytes().contains(&b'\\')
}

// Plain object literals also contain colons. They need no scope analysis
// until a caller asks about a binding or a computed key. When JS parsing
// fails on a module, reuse the same arena to analyze it as TypeScript once.
pub(crate) fn parses_as_js_or_analyze_ts(src: &str) -> Option<Locals> {
    let mut allocator = Allocator::default();
    let parsed = Parser::new(&allocator, src, SourceType::mjs()).parse();
    if parsed.diagnostics.is_empty() {
        return None;
    }
    drop(parsed);
    allocator.reset();
    Some(analyze_typescript(src, Scope::Module, &allocator))
}

pub(crate) fn analyze_typescript(src: &str, scope: Scope, allocator: &Allocator) -> Locals {
    let parsed = Parser::new(allocator, src, SourceType::ts()).parse();
    build_locals(src, scope, &parsed)
}

// Origin segments can be incomplete JavaScript. Require a complete parse
// before exempting any reference or member site in the segment.
pub(crate) fn analyze(src: &str, scope: Scope) -> Locals {
    let mut allocator = Allocator::default();
    let parsed = Parser::new(&allocator, src, SourceType::mjs()).parse();
    if !parsed.diagnostics.is_empty() && matches!(scope, Scope::Module) {
        drop(parsed);
        allocator.reset();
        return analyze_typescript(src, scope, &allocator);
    }
    build_locals(src, scope, &parsed)
}

fn build_locals(src: &str, scope: Scope, parsed: &ParserReturn<'_>) -> Locals {
    if !parsed.diagnostics.is_empty() {
        return Locals::default();
    }
    let built = SemanticBuilder::new()
        .with_build_nodes(true)
        .with_check_syntax_error(true)
        .build(&parsed.program);
    if !built.diagnostics.is_empty() {
        return Locals::default();
    }
    let mut locals = Locals {
        parsed: true,
        confined: matches!(scope, Scope::Confined),
        ..Default::default()
    };
    let typescript = parsed.program.source_type.is_typescript();
    let nodes = built.semantic.nodes();
    if typescript {
        for node in nodes.iter() {
            // An assertion can end a statement without a semicolon, or sit
            // inside a test such as `typeof window as string !== "undefined"`.
            let suffix = |operand: Span| {
                let end = node.span().end;
                let boundary = nodes
                    .ancestor_kinds(node.id())
                    .take_while(|parent| parent.span().end == end)
                    .any(AstKind::is_statement);
                (Span::new(operand.end, end), boundary)
            };
            let erased = match node.kind() {
                AstKind::UnaryExpression(e)
                    if e.operator == UnaryOperator::Typeof && e.argument.is_typescript_syntax() =>
                {
                    locals.asserted_typeof.insert(e.span.start as usize);
                    continue;
                }
                AstKind::TSTypeAliasDeclaration(_) | AstKind::TSInterfaceDeclaration(_) => {
                    (node.span(), true)
                }
                AstKind::ImportDeclaration(d) if d.import_kind.is_type() => (d.span, true),
                AstKind::ExportNamedDeclaration(d) if d.export_kind.is_type() => (d.span, true),
                AstKind::ExportFromDeclaration(d) if d.export_kind.is_type() => (d.span, true),
                AstKind::ExportAllDeclaration(d) if d.export_kind.is_type() => (d.span, true),
                AstKind::ImportSpecifier(s) if s.import_kind.is_type() => (s.span, false),
                AstKind::ExportSpecifier(s) if s.export_kind.is_type() => (s.span, false),
                AstKind::TSTypeAnnotation(_)
                | AstKind::TSTypeParameterDeclaration(_)
                | AstKind::TSTypeParameterInstantiation(_) => (node.span(), false),
                AstKind::TSAsExpression(e) => suffix(e.expression.span()),
                AstKind::TSSatisfiesExpression(e) => suffix(e.expression.span()),
                AstKind::TSTypeAssertion(e) => {
                    (Span::new(e.span.start, e.expression.span().start), false)
                }
                // The `!` of `let x!: T` stands before the annotation.
                AstKind::VariableDeclarator(d) if d.definite => {
                    let Some(annotation) = &d.type_annotation else {
                        continue;
                    };
                    (Span::new(d.id.span().end, annotation.span.end), false)
                }
                // In `typeof x!.p`, the member still evaluates x.
                AstKind::TSNonNullExpression(e) => suffix(e.expression.span()),
                _ => continue,
            };
            locals.types.push(erased);
        }
        locals.types.sort_unstable_by_key(|(span, _)| span.start);
    }
    let scoping = built.semantic.scoping();
    let mut facts = None;
    let checked_name = |name: &str| name == "crypto" || super::is_foreign_global(name);
    let bound = |symbol: Option<SymbolId>, node: NodeId| {
        symbol.is_some_and(|symbol| {
            !typescript
                || (runtime_binding(&built.semantic, symbol, scope)
                    && !in_merged(&built.semantic, node))
        })
    };
    for node in nodes.iter() {
        let span = match node.kind() {
            AstKind::BindingIdentifier(id)
                if locals.confined
                    && id.name == "constructor"
                    && compiler::simple_binding(nodes.parent_kind(node.id())) =>
            {
                locals.confined_reads.insert(id.span.start as usize);
                continue;
            }
            AstKind::IdentifierReference(id)
                if locals.confined
                    && id.name == "constructor"
                    && !matches!(
                        nodes.parent_kind(node.id()),
                        AstKind::AssignmentTargetPropertyIdentifier(_)
                    )
                    && id
                        .reference_id
                        .get()
                        .and_then(|r| scoping.get_reference(r).symbol_id())
                        .is_some_and(|symbol| {
                            compiler::simple_binding(nodes.kind(scoping.symbol_declaration(symbol)))
                        }) =>
            {
                locals.confined_reads.insert(id.span.start as usize);
                continue;
            }
            AstKind::IdentifierReference(id)
                if locals.confined
                    && matches!(id.name.as_str(), "Function" | "globalThis")
                    && built.semantic.is_unresolved_reference(node.id())
                    && match id.name.as_str() {
                        "Function" => compiler::function_read(&built.semantic, node.id()).is_some(),
                        _ => guest_slot(&built.semantic, node.id()).is_some(),
                    } =>
            {
                locals.confined_reads.insert(id.span.start as usize);
                continue;
            }
            AstKind::StaticMemberExpression(m) => {
                if matches!(scope, Scope::Confined)
                    && m.property.name == "random"
                    && m.object.is_specific_id("Math")
                    && built.semantic.is_unresolved_reference(m.object.node_id())
                    && matches!(nodes.parent_kind(node.id()), AstKind::CallExpression(c)
                        if c.callee.node_id() == node.id() && !c.optional && !m.optional)
                {
                    locals.random_calls.insert(m.span.start as usize);
                }
                if m.property.name == "constructor" {
                    let start = m.property.span.start as usize;
                    if view_comparison(&built.semantic, m).is_some() {
                        locals.view_comparisons.insert(start);
                    } else if matches!(scope, Scope::Confined)
                        && member_read(&built.semantic, node.id())
                    {
                        locals.confined_reads.insert(start);
                    }
                }
                if m.property.name == "crypto" && m.object.is_specific_id("globalThis") {
                    crypto_probe(&built.semantic, node.id(), &mut locals);
                }
                continue;
            }
            // The complete bundle owns key proofs. Callers and writes
            // can be in a different origin from the member.
            AstKind::ComputedMemberExpression(member) => {
                let known =
                    facts.get_or_insert_with(|| key_references(&built.semantic, typescript));
                if matches!(
                    classify(&member.expression, known, 0),
                    Some(Fact::Index | Fact::Name(_))
                ) && !(typescript && in_merged(&built.semantic, node.id()))
                    || !typescript && record_lookup(&built.semantic, member, &mut locals).is_some()
                {
                    locals.safe_brackets.insert(member.span.end as usize);
                } else if typescript {
                    locals.unproved_members.insert(member.span.end as usize);
                } else if matches!(scope, Scope::Confined) {
                    locals.runtime_members.insert(member.span.end as usize);
                }
                continue;
            }
            AstKind::ObjectProperty(p)
                if matches!(scope, Scope::Confined)
                    && !p.method
                    && p.kind == oxc_ast::ast::PropertyKind::Init =>
            {
                if p.computed {
                    locals.data_properties.insert(p.span.start as usize);
                } else if !p.shorthand
                    && p.key.is_identifier()
                    && p.key.is_specific_static_name("constructor")
                {
                    locals.confined_reads.insert(p.key.span().start as usize);
                }
                continue;
            }
            // Without semicolons an array can follow what looks like its receiver.
            AstKind::ArrayExpression(_) | AstKind::ArrayAssignmentTarget(_) => {
                locals.safe_brackets.insert(node.kind().span().end as usize);
                continue;
            }
            // An enum member is emitted as a string key.
            AstKind::TSEnumMember(member) => member.id.span(),
            // Only the static name is inert. A computed key, parameter
            // initializer or method body can still read a host global.
            AstKind::IdentifierName(id) if checked_name(&id.name) || id.name == "with" => {
                match nodes.parent_kind(node.id()) {
                    AstKind::MethodDefinition(_) => {}
                    AstKind::ObjectProperty(p) if p.method || p.kind.is_accessor() => {}
                    _ => continue,
                }
                locals.methods.insert(id.span.start as usize);
                id.span
            }
            // The module's own name for a value it exports.
            AstKind::ImportSpecifier(spec)
                if checked_name(&spec.imported.name())
                    && spec.imported.span() != spec.local.span =>
            {
                spec.imported.span()
            }
            AstKind::ExportSpecifier(spec) if spec.exported.name() == "crypto" => {
                spec.exported.span()
            }
            AstKind::BindingIdentifier(id)
                if checked_name(&id.name) && bound(id.symbol_id.get(), node.id()) =>
            {
                id.span
            }
            AstKind::IdentifierReference(id)
                if checked_name(&id.name)
                    && id.reference_id.get().is_some_and(|r| {
                        bound(scoping.get_reference(r).symbol_id(), node.id())
                    }) =>
            {
                id.span
            }
            AstKind::IdentifierReference(id)
                if super::is_host_global(&id.name)
                    || locals.confined && matches!(id.name.as_str(), "fetch" | "globalThis") =>
            {
                let read = id.reference_id.get().is_some_and(|r| {
                    let reference = scoping.get_reference(r);
                    reference.symbol_id().is_none() && reference.is_read() && !reference.is_write()
                });
                if read
                    && in_function_body(nodes, node.id(), id.span)
                    && !(id.name == "fetch" && typeof_probe(nodes, node.id()))
                {
                    locals.function_reads.insert(id.span.start as usize);
                    if runs_at_load(nodes, node.id()) {
                        locals.load_reads.insert(id.span.start as usize);
                    }
                }
                continue;
            }
            _ => continue,
        };
        locals
            .names
            .insert((span.start as usize, span.end as usize));
    }
    if !locals.runtime_members.is_empty() || might_use_intl(src) {
        intl_usage(
            src,
            &built.semantic,
            facts.as_deref().unwrap_or_default(),
            &mut locals,
        );
    }
    locals
}

/// Parameters and their defaults are outside the body. So are a class's computed names, static
/// blocks and field initializers, unless a function holds the class.
fn in_function_body(nodes: &AstNodes<'_>, id: NodeId, read: Span) -> bool {
    nodes.ancestor_kinds(id).any(|kind| match kind {
        AstKind::FunctionBody(_) => true,
        AstKind::ArrowFunctionExpression(arrow) => arrow.body.span().contains_inclusive(read),
        _ => false,
    })
}

/// Whether loading the module certainly reaches this read: each function around it is called
/// where it stands, and no test, loop, `catch` or earlier exit comes between. An async call
/// only rejects a promise, and a generator call runs nothing.
fn runs_at_load(nodes: &AstNodes<'_>, read: NodeId) -> bool {
    let mut start = nodes.kind(read).span().start;
    let mut id = read;
    loop {
        let parent = nodes.parent_id(id);
        let is = |node: &dyn GetSpan| node.span() == nodes.kind(id).span();
        let deferred = match nodes.kind(parent) {
            AstKind::Function(f) => Some(f.r#async || f.generator),
            AstKind::ArrowFunctionExpression(f) => Some(f.r#async),
            _ => None,
        };
        if let Some(deferred) = deferred {
            let call = called_in_place(nodes, parent)
                .filter(|_| !deferred && !exits_before(nodes, parent, read));
            let Some(call) = call else {
                return false;
            };
            start = nodes.kind(call).span().start;
            id = call;
            continue;
        }
        let reached = match nodes.kind(parent) {
            AstKind::Program(_) => return true,
            AstKind::FormalParameter(_)
            | AstKind::AssignmentPattern(_)
            | AstKind::AssignmentTargetWithDefault(_)
            | AstKind::AssignmentTargetPropertyIdentifier(_)
            | AstKind::SwitchCase(_)
            | AstKind::CatchClause(_)
            | AstKind::DoWhileStatement(_) => false,
            AstKind::IfStatement(s) => is(&s.test),
            AstKind::ConditionalExpression(e) => is(&e.test),
            AstKind::LogicalExpression(e) => is(&e.left),
            AstKind::AssignmentExpression(e) => !e.operator.is_logical() || !is(&e.right),
            // The rest of an optional chain can be skipped.
            AstKind::ChainExpression(e) => e.span.start == start,
            AstKind::WhileStatement(s) => is(&s.test),
            AstKind::ForStatement(s) => s.init.as_ref().is_some_and(|init| is(init)),
            AstKind::ForInStatement(s) => is(&s.right),
            AstKind::ForOfStatement(s) => is(&s.right),
            AstKind::TryStatement(s) => s.handler.is_none() || !is(&*s.block),
            AstKind::PropertyDefinition(p) => p.r#static || is(&p.key),
            AstKind::AccessorProperty(p) => p.r#static || is(&p.key),
            _ => true,
        };
        if !reached {
            return false;
        }
        id = parent;
    }
}

/// The expression that calls a function literal where it stands: `f()`, `new f()`, `f.call()`.
fn called_in_place(nodes: &AstNodes<'_>, function: NodeId) -> Option<NodeId> {
    let mut id = function;
    loop {
        let parent = nodes.parent_id(id);
        match nodes.kind(parent) {
            AstKind::ParenthesizedExpression(_) => {}
            AstKind::StaticMemberExpression(m)
                if m.object.node_id() == id
                    && matches!(m.property.name.as_str(), "call" | "apply") => {}
            AstKind::CallExpression(c) => return (c.callee.node_id() == id).then_some(parent),
            AstKind::NewExpression(c) => return (c.callee.node_id() == id).then_some(parent),
            _ => return None,
        }
        id = parent;
    }
}

/// Whether a statement before `read` can leave `function` or skip a part of it.
fn exits_before(nodes: &AstNodes<'_>, function: NodeId, read: NodeId) -> bool {
    let span = nodes.kind(read).span();
    (function.index() + 1..read.index()).any(|index| {
        let id = NodeId::from_usize(index);
        let kind = nodes.kind(id);
        matches!(
            kind,
            AstKind::ReturnStatement(_)
                | AstKind::ThrowStatement(_)
                | AstKind::BreakStatement(_)
                | AstKind::ContinueStatement(_)
        ) && kind.span().end <= span.start
            && nodes
                .ancestor_ids(id)
                .find(|&id| nodes.kind(id).is_function_like())
                == Some(function)
    })
}

fn unmodified(sem: &Semantic<'_>, name: &str) -> bool {
    let scopes = sem.scoping();
    scopes
        .root_unresolved_references()
        .get(name)
        .is_some_and(|refs| refs.iter().all(|&r| !scopes.get_reference(r).is_write()))
}

// Match only these guest slots and calls. A prefix could also grant access
// to the carrier's private host functions.
fn guest_slot(sem: &Semantic<'_>, id: NodeId) -> Option<()> {
    let nodes = sem.nodes();
    let slot = |key: &str| matches!(key, "__zod_globalConfig" | "__zod_globalRegistry");
    let mut parents = nodes.ancestor_kinds(id);
    let assign = match parents.next()? {
        AstKind::StaticMemberExpression(m) if m.property.name == "Object" && !m.optional => {
            let AstKind::StaticMemberExpression(method) = parents.next()? else {
                return None;
            };
            return (!method.optional
                && matches!(method.property.name.as_str(), "entries" | "fromEntries")
                && matches!(parents.next()?, AstKind::CallExpression(call)
                    if !call.optional && call.callee.node_id() == method.node_id.get()))
            .then_some(());
        }
        AstKind::StaticMemberExpression(m) if slot(&m.property.name) => {
            return matches!(
                parents.next()?,
                AstKind::VariableDeclarator(_) | AstKind::StaticMemberExpression(_)
            )
            .then_some(());
        }
        AstKind::AssignmentExpression(a) if a.operator == AssignmentOperator::Assign => a,
        _ => return None,
    };
    // Transpiled nullish assignment caches the receiver. Its only other
    // use must initialize the same slot in the right arm.
    let AssignmentTarget::AssignmentTargetIdentifier(tmp) = &assign.left else {
        return None;
    };
    let scopes = sem.scoping();
    let symbol = scopes.get_reference(tmp.reference_id.get()?).symbol_id()?;
    let decl = scopes.symbol_declaration(symbol);
    if !matches!(nodes.kind(decl), AstKind::VariableDeclarator(d) if d.init.is_none())
        || !matches!(
            nodes.parent_kind(nodes.parent_id(decl)),
            AstKind::Program(_)
        )
        || !scopes.symbol_redeclarations(symbol).is_empty()
        || scopes.get_resolved_reference_ids(symbol).len() != 2
    {
        return None;
    }
    let AstKind::ParenthesizedExpression(_) = parents.next()? else {
        return None;
    };
    let AstKind::StaticMemberExpression(get) = parents.next()? else {
        return None;
    };
    let AstKind::LogicalExpression(or) = parents.next()? else {
        return None;
    };
    let Expression::AssignmentExpression(set) = or.right.get_inner_expression() else {
        return None;
    };
    let AssignmentTarget::StaticMemberExpression(put) = &set.left else {
        return None;
    };
    (slot(&get.property.name)
        && or.operator == LogicalOperator::Coalesce
        && or.left.node_id() == get.node_id.get()
        && set.operator == AssignmentOperator::Assign
        && put.property.name == get.property.name
        && binding(sem, &put.object)? == symbol)
        .then_some(())
}

fn member_read(semantic: &Semantic<'_>, mut id: NodeId) -> bool {
    let nodes = semantic.nodes();
    loop {
        match nodes.parent_kind(id) {
            AstKind::ParenthesizedExpression(_) | AstKind::ChainExpression(_) => {
                id = nodes.parent_id(id)
            }
            AstKind::UpdateExpression(_)
            | AstKind::ArrayAssignmentTarget(_)
            | AstKind::AssignmentTargetRest(_) => return false,
            AstKind::AssignmentTargetPropertyProperty(p) => return p.binding.node_id() != id,
            AstKind::AssignmentTargetWithDefault(d) => return d.binding.node_id() != id,
            AstKind::UnaryExpression(e) => return e.operator != UnaryOperator::Delete,
            AstKind::AssignmentExpression(e) => return e.left.node_id() != id,
            AstKind::ForOfStatement(e) => return e.left.node_id() != id,
            AstKind::ForInStatement(e) => return e.left.node_id() != id,
            _ => return true,
        }
    }
}

/// Whether a TypeScript declaration still binds its name once types are erased.
/// `declare`, types and overload signatures leave a read of the host global.
fn runtime_binding(semantic: &Semantic<'_>, symbol: SymbolId, scope: Scope) -> bool {
    let scopes = semantic.scoping();
    let flags = scopes.symbol_flags(symbol);
    let first = semantic.nodes().kind(scopes.symbol_declaration(symbol));
    // A parameter property also emits a class field, whose name is not a local.
    if flags.is_ambient() || matches!(first, AstKind::FormalParameter(p) if p.has_modifier()) {
        return false;
    }
    // `import x = N.y` can name a type alone.
    let imported = matches!(
        first,
        AstKind::ImportSpecifier(_)
            | AstKind::ImportDefaultSpecifier(_)
            | AstKind::ImportNamespaceSpecifier(_)
    ) && !flags.contains(SymbolFlags::TypeImport);
    flags.intersects(SymbolFlags::Variable | SymbolFlags::Class)
        || has_body(semantic, symbol)
        || imported && !matches!(scope, Scope::Standalone)
}

fn has_body(semantic: &Semantic<'_>, symbol: SymbolId) -> bool {
    let scopes = semantic.scoping();
    let again = scopes.symbol_redeclarations(symbol).iter();
    std::iter::once(scopes.symbol_declaration(symbol))
        .chain(again.map(|again| again.declaration))
        .any(|id| matches!(semantic.nodes().kind(id), AstKind::Function(f) if f.body.is_some()))
}

/// A name in a namespace or enum body can be a member of another declaration
/// that merges with it, so its lexical binding proves nothing.
fn in_merged(semantic: &Semantic<'_>, node: NodeId) -> bool {
    semantic.nodes().ancestor_kinds(node).any(|kind| {
        matches!(
            kind,
            AstKind::TSNamespaceDeclaration(_) | AstKind::TSEnumDeclaration(_)
        )
    })
}

const FORMATTERS: [&str; 3] = ["toLocaleString", "toLocaleDateString", "toLocaleTimeString"];

// Keep the strongest requirement (the minimum) when names meet. A single
// formatter index is enough to name a refused call at the member site.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum IntlUse {
    Formatter(u8),
    PossibleFormatter,
    Manifest,
    Global,
    /// `call` and `apply` run the function they are read from.
    Invoke,
    None,
}

fn intl_property(name: &str) -> IntlUse {
    match name {
        "Intl" => IntlUse::Global,
        "localeCompare" | "toLocaleLowerCase" | "toLocaleUpperCase" | "formatToParts"
        | "formatRangeToParts" => IntlUse::Manifest,
        "call" | "apply" => IntlUse::Invoke,
        _ => match FORMATTERS.iter().position(|&s| s == name) {
            Some(i) => IntlUse::Formatter(i as u8),
            None => IntlUse::None,
        },
    }
}

fn joined_name(src: &str, expression: &Expression<'_>) -> Option<IntlUse> {
    let expr = expression.get_inner_expression();
    if !matches!(
        expr,
        Expression::BinaryExpression(_) | Expression::TemplateLiteral(_)
    ) {
        return None;
    }
    let tokens = super::tokenize(expr.span().source_text(src)).ok()?;
    let mut end = 0;
    let super::ConstStrEval::Value(key) = super::eval_const_string_expr(&tokens, &mut end, 0)
    else {
        return None;
    };
    (end == tokens.len()).then(|| intl_property(&key))
}

// A local can hold the key or the whole list. A second use of the list
// can mutate it or pass it to code that does, even for a const binding.
fn initializer<'a>(
    sem: &Semantic<'a>,
    expr: &'a Expression<'a>,
    list: bool,
) -> Option<&'a Expression<'a>> {
    let expr = expr.get_inner_expression();
    let Some(symbol) = binding(sem, expr) else {
        return Some(expr);
    };
    let scopes = sem.scoping();
    let AstKind::VariableDeclarator(var) = sem.nodes().kind(scopes.symbol_declaration(symbol))
    else {
        return None;
    };
    if !matches!(var.id, BindingPattern::BindingIdentifier(_))
        || !scopes.symbol_redeclarations(symbol).is_empty()
        || scopes.symbol_is_mutated(symbol)
        || list && scopes.get_resolved_reference_ids(symbol).len() != 1
    {
        return None;
    }
    Some(var.init.as_ref()?.get_inner_expression())
}

fn runtime_key_usage<'a>(
    src: &str,
    sem: &Semantic<'a>,
    known: &[Option<Fact>],
    key: &'a Expression<'a>,
) -> Option<IntlUse> {
    let key = initializer(sem, key, false)?;
    let usage = |name: &Expression<'_>| match classify(name, known, 0) {
        Some(Fact::Name(usage)) => Some(usage),
        Some(Fact::Index) => Some(IntlUse::None),
        _ => joined_name(src, name),
    };
    match key {
        Expression::ComputedMemberExpression(item) => {
            let Expression::ArrayExpression(array) = initializer(sem, &item.object, true)? else {
                return None;
            };
            array
                .elements
                .iter()
                .try_fold(IntlUse::None, |acc, element| {
                    Some(acc.min(usage(element.as_expression()?)?))
                })
        }
        Expression::CallExpression(call) => {
            let symbol = match &call.callee {
                Expression::StaticMemberExpression(m) if m.property.name == "for" => &m.object,
                callee => callee,
            };
            (symbol.is_specific_id("Symbol")
                && sem.is_unresolved_reference(symbol.node_id())
                && unmodified(sem, "Symbol"))
            .then_some(IntlUse::None)
        }
        _ => usage(key),
    }
}

// A private table of arrows cannot give a callback its receiver. Its
// inherited toLocaleString calls toString on an ordinary object.
fn arrow_dispatch<'a>(sem: &Semantic<'a>, m: &'a ComputedMemberExpression<'a>) -> Option<()> {
    let AstKind::CallExpression(call) = sem.nodes().parent_kind(m.node_id.get()) else {
        return None;
    };
    if call.callee.node_id() != m.node_id.get() {
        return None;
    }
    let Expression::ObjectExpression(obj) = initializer(sem, &m.object, true)? else {
        return None;
    };
    for prop in &obj.properties {
        let p = prop.as_property()?;
        if p.computed || p.kind.is_accessor() || p.key.static_name()?.as_str()? == "__proto__" {
            return None;
        }
        match initializer(sem, &p.value, false)? {
            Expression::ArrowFunctionExpression(_) => (),
            Expression::CallExpression(factory) => {
                let Expression::ArrowFunctionExpression(f) =
                    initializer(sem, &factory.callee, false)?
                else {
                    return None;
                };
                if f.r#async
                    || !matches!(f.get_expression()?, Expression::ArrowFunctionExpression(_))
                {
                    return None;
                }
            }
            _ => return None,
        }
    }
    Some(())
}

fn directly_called(semantic: &Semantic<'_>, known: &[Option<Fact>], mut id: NodeId) -> bool {
    let nodes = semantic.nodes();
    loop {
        match nodes.parent_kind(id) {
            AstKind::ParenthesizedExpression(_)
            | AstKind::ChainExpression(_)
            | AstKind::TSAsExpression(_)
            | AstKind::TSSatisfiesExpression(_)
            | AstKind::TSInstantiationExpression(_)
            | AstKind::TSNonNullExpression(_)
            | AstKind::TSTypeAssertion(_) => id = nodes.parent_id(id),
            AstKind::CallExpression(call) => return call.callee.node_id() == id,
            kind => {
                let Some(member) = kind.as_member_expression_kind() else {
                    return false;
                };
                let invokes = match (member.static_property_name(), kind) {
                    (Some(name), _) => matches!(name.as_str(), Some("call" | "apply")),
                    // One name can hide another here, as in `c ? "call" : "localeCompare"`.
                    (None, AstKind::ComputedMemberExpression(m)) => matches!(
                        classify(&m.expression, known, 0),
                        Some(Fact::Name(usage)) if usage != IntlUse::None
                    ),
                    _ => false,
                };
                if member.object().node_id() != id || !invokes {
                    return false;
                }
                id = nodes.parent_id(id);
            }
        }
    }
}

/// The manifest records possible uses. Only a runtime dependency on the
/// missing provider prevents the native app carrier from running a bundle.
fn intl_usage(src: &str, semantic: &Semantic<'_>, known: &[Option<Fact>], locals: &mut Locals) {
    let nodes = semantic.nodes();
    let scopes = semantic.scoping();
    for node in nodes.iter() {
        let symbol = match node.kind() {
            AstKind::IdentifierReference(id) if id.name == "Intl" => {
                let Some(reference) = id.reference_id.get() else {
                    continue;
                };
                let reference = scopes.get_reference(reference);
                if !reference.is_value()
                    || reference.symbol_id().is_some_and(|symbol| {
                        let flags = scopes.symbol_flags(symbol);
                        // Overload signatures alone define nothing.
                        !flags.is_ambient() && (!flags.is_function() || has_body(semantic, symbol))
                    })
                {
                    continue;
                }
                locals.uses_intl = true;
                let parent = nodes
                    .ancestor_kinds(node.id())
                    .find(|kind| !matches!(kind, AstKind::ParenthesizedExpression(_)));
                if matches!(parent, Some(AstKind::UnaryExpression(op)) if op.operator == UnaryOperator::Typeof)
                {
                    continue;
                }
                let member = parent.and_then(|kind| kind.as_member_expression_kind());
                match member.and_then(|m| m.static_property_name()?.as_str()) {
                    Some(name) => format!("Intl.{name}"),
                    None => "Intl".to_owned(),
                }
            }
            kind => {
                let Some(member) = kind.as_member_expression_kind() else {
                    continue;
                };
                let usage =
                    if let Some(name) = member.static_property_name().and_then(|n| n.as_str()) {
                        intl_property(name)
                    } else if let AstKind::ComputedMemberExpression(m) = kind {
                        match classify(&m.expression, known, 0) {
                            Some(Fact::Name(usage)) => usage,
                            _ if locals.runtime_members.contains(&(m.span.end as usize)) => {
                                runtime_key_usage(src, semantic, known, &m.expression)
                                    .or_else(|| arrow_dispatch(semantic, m).map(|_| IntlUse::None))
                                    .unwrap_or(IntlUse::PossibleFormatter)
                            }
                            _ => joined_name(src, &m.expression).unwrap_or(IntlUse::None),
                        }
                    } else {
                        continue;
                    };
                match usage {
                    IntlUse::Formatter(i) => {
                        locals.uses_intl = true;
                        if !directly_called(semantic, known, node.id()) {
                            continue;
                        }
                        FORMATTERS[i as usize].to_owned()
                    }
                    IntlUse::PossibleFormatter => {
                        if !directly_called(semantic, known, node.id()) {
                            continue;
                        }
                        locals.uses_intl = true;
                        "possible locale formatter".to_owned()
                    }
                    IntlUse::Global if !member.object().is_specific_id("globalThis") => continue,
                    IntlUse::Global | IntlUse::Manifest => {
                        locals.uses_intl = true;
                        continue;
                    }
                    IntlUse::Invoke | IntlUse::None => continue,
                }
            }
        };
        let start = node.span().start as usize;
        let reason = super::intl_remedy(&symbol);
        let locale = matches!(symbol.as_str(), "Intl.Locale" | "Intl.DisplayNames");
        if locale && locals.locale.is_some() {
            continue;
        }
        let finding = super::Finding {
            symbol,
            line: 1 + src.as_bytes()[..start]
                .iter()
                .filter(|&&b| b == b'\n')
                .count(),
            byte_start: start,
            byte_end: node.span().end as usize,
            in_function: nodes
                .ancestor_kinds(node.id())
                .any(|kind| kind.is_function_like()),
            shorthand_key: false,
            disposition: super::Disposition::Refused,
            reason,
        };
        if locale {
            locals.locale = Some(finding);
        } else {
            locals.native_intl = Some(finding);
            break;
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fact {
    // Numbers, BigInts and the undefined result of an out-of-range code
    // point read. None can concatenate with another index under binary +.
    Index,
    Name(IntlUse),
    // Any primitive string is a valid receiver, but only a finite set
    // of unrestricted literals can establish a property name.
    Text,
}

impl Fact {
    fn join(self, other: Self) -> Option<Self> {
        use Fact::{Index, Name, Text};
        match (self, other) {
            (Index, Index) => Some(Index),
            (Index, _) | (_, Index) => None,
            (Name(a), Name(b)) => Some(Name(a.min(b))),
            _ => Some(Text),
        }
    }
}

fn string_fact(literal: Option<&str>) -> Fact {
    match literal {
        Some(name) if !super::restricted_property(name) => Fact::Name(intl_property(name)),
        _ => Fact::Text,
    }
}

fn classify(expr: &Expression<'_>, known: &[Option<Fact>], depth: usize) -> Option<Fact> {
    use Fact::{Index, Name, Text};
    if depth > 16 {
        return None;
    }
    let operand = |expr| classify(expr, known, depth + 1);
    // A type assertion returns its operand unchanged and proves nothing itself.
    match expr.get_inner_expression() {
        Expression::Identifier(id) => known[id.reference_id.get()?.index()],
        Expression::StringLiteral(s) => Some(string_fact(s.value.as_str())),
        Expression::TemplateLiteral(t) => {
            Some(string_fact(t.single_quasi().and_then(|s| s.as_str())))
        }
        Expression::NumericLiteral(_)
        | Expression::BigIntLiteral(_)
        | Expression::UpdateExpression(_) => Some(Index),
        Expression::UnaryExpression(unary) => matches!(
            unary.operator,
            UnaryOperator::UnaryPlus | UnaryOperator::UnaryNegation | UnaryOperator::BitwiseNot
        )
        .then_some(Index),
        Expression::BinaryExpression(binary) => match binary.operator {
            BinaryOperator::Addition => (operand(&binary.left) == Some(Index)
                && operand(&binary.right) == Some(Index))
            .then_some(Index),
            operator => (operator.is_arithmetic() || operator.is_bitwise()).then_some(Index),
        },
        Expression::ConditionalExpression(cond) => {
            operand(&cond.consequent)?.join(operand(&cond.alternate)?)
        }
        Expression::CallExpression(call) => {
            // The native realm freezes string intrinsics. An arbitrary
            // object's method of the same name can return any property.
            let Expression::StaticMemberExpression(method) = &call.callee else {
                return None;
            };
            (matches!(method.property.name.as_str(), "codePointAt" | "charCodeAt")
                && matches!(operand(&method.object), Some(Name(_) | Text)))
            .then_some(Index)
        }
        _ => None,
    }
}

fn after_write(parent: AstKind<'_>, fact: Fact, known: &[Option<Fact>]) -> Option<Fact> {
    use AssignmentOperator::{Addition, Assign, Subtraction};
    match parent {
        AstKind::UpdateExpression(_) if fact == Fact::Index => Some(fact),
        AstKind::AssignmentExpression(a)
            if matches!(a.left, AssignmentTarget::AssignmentTargetIdentifier(_))
                && (a.operator == Assign
                    || fact == Fact::Index && matches!(a.operator, Addition | Subtraction)) =>
        {
            fact.join(classify(&a.right, known, 0)?)
        }
        _ => None,
    }
}

// Only the boolean escapes. Keep both property reads and the short circuit
// intact because even a real view can override its constructor.
fn view_comparison(
    sem: &Semantic<'_>,
    ctor: &oxc_ast::ast::StaticMemberExpression<'_>,
) -> Option<()> {
    let nodes = sem.nodes();
    let mut parents = nodes.ancestor_kinds(ctor.node_id.get());
    let AstKind::StaticMemberExpression(name) = parents.next()? else {
        return None;
    };
    let AstKind::BinaryExpression(eq) = parents.next()? else {
        return None;
    };
    let AstKind::LogicalExpression(and) = parents.next()? else {
        return None;
    };
    let Expression::CallExpression(test) = &and.left else {
        return None;
    };
    let Expression::StaticMemberExpression(method) = &test.callee else {
        return None;
    };
    let [arg] = test.arguments.as_slice() else {
        return None;
    };
    (name.property.name == "name"
        && eq.operator == BinaryOperator::StrictEquality
        && matches!(eq.right, Expression::StringLiteral(_))
        && and.operator == LogicalOperator::And
        && test
            .callee
            .is_specific_member_access("ArrayBuffer", "isView")
        && sem.is_unresolved_reference(method.object.node_id())
        && binding(sem, arg.as_expression()?)? == binding(sem, &ctor.object)?)
    .then_some(())
}

pub(super) fn crypto_method(name: &str) -> bool {
    matches!(name, "getRandomValues" | "randomUUID" | "randomBytes")
}

// A package can cache the result of a presence test. Send calls through
// the same grant and trap checks as a free crypto reference at that site.
fn crypto_probe(sem: &Semantic<'_>, id: NodeId, locals: &mut Locals) -> Option<()> {
    let nodes = sem.nodes();
    let scopes = sem.scoping();
    let AstKind::ConditionalExpression(cond) = nodes.parent_kind(id) else {
        return None;
    };
    let Expression::LogicalExpression(test) = &cond.test else {
        return None;
    };
    let Expression::BinaryExpression(has) = &test.right else {
        return None;
    };
    let decl = nodes.parent_id(nodes.parent_id(id));
    let AstKind::VariableDeclarator(var) = nodes.kind(decl) else {
        return None;
    };
    if cond.consequent.node_id() != id
        || !cond.alternate.is_void_0()
        || test.operator != LogicalOperator::And
        || has.operator != BinaryOperator::In
        || !has.left.is_specific_string_literal("crypto")
        || !has.right.is_specific_id("globalThis")
        || !sem.is_unresolved_reference(has.right.node_id())
        || !matches!(
            nodes.parent_kind(nodes.parent_id(decl)),
            AstKind::Program(_)
        )
    {
        return None;
    }
    let symbol = var.id.get_binding_identifier()?.symbol_id.get()?;
    if !scopes.symbol_redeclarations(symbol).is_empty() {
        return None;
    }
    let mut calls = Vec::new();
    for r in scopes.get_resolved_references(symbol) {
        let id = r.node_id();
        match nodes.parent_kind(id) {
            AstKind::LogicalExpression(e)
                if e.operator == LogicalOperator::And && e.left.node_id() == id => {}
            AstKind::StaticMemberExpression(m) if crypto_method(&m.property.name) => {
                match nodes.parent_kind(m.node_id.get()) {
                    AstKind::UnaryExpression(u) if u.operator == UnaryOperator::Typeof => {}
                    AstKind::CallExpression(c) if c.callee.node_id() == m.node_id.get() => {
                        calls.push(m.span.start as usize)
                    }
                    _ => return None,
                }
            }
            _ => return None,
        }
    }
    locals.crypto_calls.extend(calls);
    locals
        .crypto_probes
        .insert(cond.consequent.span().start as usize);
    Some(())
}

pub(super) fn binding(sem: &Semantic<'_>, expr: &Expression<'_>) -> Option<SymbolId> {
    let Expression::Identifier(id) = expr else {
        return None;
    };
    sem.scoping()
        .get_reference(id.reference_id.get()?)
        .symbol_id()
}

// A fresh literal has no aliases. The frozen Object prototype contributes
// no enumerable keys. Reject a prototype setter even with a static name.
fn closed_record(arg: &Expression<'_>) -> bool {
    let Expression::ObjectExpression(obj) = arg else {
        return false;
    };
    !obj.properties.is_empty()
        && obj.properties.iter().all(|prop| {
            let Some(p) = prop.as_property() else {
                return false;
            };
            let Some(name) = p.key.static_name() else {
                return false;
            };
            !p.computed
                && !p.kind.is_accessor()
                && p.value.is_function()
                && name.as_str().is_some_and(|s| {
                    s != "__proto__"
                        && !super::restricted_property(s)
                        && matches!(intl_property(s), IntlUse::Invoke | IntlUse::None)
                })
        })
}

// The record only occurs as the loop source and the receiver of this
// read. A second write to the iteration variable would break the proof.
fn enumerated_key(
    sem: &Semantic<'_>,
    member: &ComputedMemberExpression<'_>,
    input: SymbolId,
) -> Option<()> {
    let scopes = sem.scoping();
    let nodes = sem.nodes();
    let key = binding(sem, &member.expression)?;
    let decl = scopes.symbol_declaration(key);
    let AstKind::ForInStatement(stmt) = nodes.parent_kind(nodes.parent_id(decl)) else {
        return None;
    };
    if binding(sem, &stmt.right)? != input
        || !stmt.body.span().contains_inclusive(member.span)
        || !scopes.symbol_redeclarations(key).is_empty()
        || scopes.get_resolved_references(key).any(|r| r.is_write())
        || scopes.get_resolved_reference_ids(input).len() != 2
    {
        return None;
    }
    let AstKind::VariableDeclarator(d) = nodes.kind(decl) else {
        return None;
    };
    matches!(d.id, BindingPattern::BindingIdentifier(_)).then_some(())
}

// For a deferred initializer the record survives in a closure. Only the
// truth test, the own-name lookup and clearing it to zero may also use it.
fn first_own_key(
    sem: &Semantic<'_>,
    member: &ComputedMemberExpression<'_>,
    input: SymbolId,
) -> Option<()> {
    let nodes = sem.nodes();
    let scopes = sem.scoping();
    let Expression::ComputedMemberExpression(key) = &member.expression else {
        return None;
    };
    let Expression::CallExpression(call) = &key.object else {
        return None;
    };
    let [arg] = call.arguments.as_slice() else {
        return None;
    };
    let arg = arg.as_expression()?;
    if !key.expression.is_number_0() || binding(sem, arg)? != input {
        return None;
    }
    let get = binding(sem, &call.callee)?;
    let id = scopes.symbol_declaration(get);
    let AstKind::VariableDeclarator(alias) = nodes.kind(id) else {
        return None;
    };
    let Expression::StaticMemberExpression(method) = alias.init.as_ref()? else {
        return None;
    };
    if !matches!(alias.id, BindingPattern::BindingIdentifier(_))
        || !matches!(nodes.parent_kind(nodes.parent_id(id)), AstKind::Program(_))
        || !scopes.symbol_redeclarations(get).is_empty()
        || scopes.symbol_is_mutated(get)
        || method.property.name != "getOwnPropertyNames"
        || !method.object.is_specific_id("Object")
        || !sem.is_unresolved_reference(method.object.node_id())
        || !unmodified(sem, "Object")
    {
        return None;
    }
    for r in scopes.get_resolved_references(input) {
        let id = r.node_id();
        if id == arg.node_id() || id == member.object.node_id() {
            continue;
        }
        match nodes.parent_kind(id) {
            AstKind::LogicalExpression(e)
                if e.operator == LogicalOperator::And && e.left.node_id() == id => {}
            AstKind::AssignmentExpression(e)
                if r.is_write()
                    && e.operator == AssignmentOperator::Assign
                    && e.right.is_number_0() => {}
            _ => return None,
        }
    }
    Some(())
}

fn arrow_parameter(nodes: &AstNodes<'_>, param: NodeId) -> Option<(SymbolId, usize)> {
    let arrow = nodes.parent_id(nodes.parent_id(param));
    let AstKind::ArrowFunctionExpression(f) = nodes.kind(arrow) else {
        return None;
    };
    let decl = nodes.parent_id(arrow);
    let AstKind::VariableDeclarator(d) = nodes.kind(decl) else {
        return None;
    };
    if !matches!(
        nodes.parent_kind(nodes.parent_id(decl)),
        AstKind::Program(_)
    ) {
        return None;
    }
    let pos = f
        .params
        .items
        .iter()
        .position(|p| p.node_id.get() == param)?;
    Some((d.id.get_binding_identifier()?.symbol_id.get()?, pos))
}

fn record_lookup(
    sem: &Semantic<'_>,
    member: &ComputedMemberExpression<'_>,
    locals: &mut Locals,
) -> Option<()> {
    let scopes = sem.scoping();
    let nodes = sem.nodes();
    let input = binding(sem, &member.object)?;
    let param = scopes.symbol_declaration(input);
    let AstKind::FormalParameter(p) = nodes.kind(param) else {
        return None;
    };
    if p.initializer.is_some()
        || !matches!(p.pattern, BindingPattern::BindingIdentifier(_))
        || !scopes.symbol_redeclarations(input).is_empty()
    {
        return None;
    }
    let (helper, pos) = arrow_parameter(nodes, param)?;
    if scopes.symbol_is_unused(helper) || !scopes.symbol_redeclarations(helper).is_empty() {
        return None;
    }
    // A method call would expose the record as `this`.
    match nodes.parent_kind(member.node_id.get()) {
        AstKind::ObjectProperty(_) => enumerated_key(sem, member, input)?,
        AstKind::SequenceExpression(_) => first_own_key(sem, member, input)?,
        _ => return None,
    }
    for r in scopes.get_resolved_references(helper) {
        let AstKind::CallExpression(call) = nodes.parent_kind(r.node_id()) else {
            return None;
        };
        if call.callee.node_id() != r.node_id() {
            return None;
        }
        if call.arguments.iter().take(pos).any(|a| a.is_spread())
            || !call
                .arguments
                .get(pos)
                .and_then(|a| a.as_expression())
                .is_some_and(closed_record)
        {
            locals
                .failed_inputs
                .insert(member.span.end as usize, call.span.start as usize);
            return None;
        }
    }
    Some(())
}

// A private function has a closed set of inputs only when every
// reference calls it directly. Passing the function on loses the proof.
fn parameter_fact(semantic: &Semantic<'_>, decl: NodeId, known: &[Option<Fact>]) -> Option<Fact> {
    let nodes = semantic.nodes();
    let scopes = semantic.scoping();
    let id = nodes.parent_id(nodes.parent_id(decl));
    let (symbol, position) = match nodes.kind(id) {
        AstKind::Function(f)
            if f.is_function_declaration()
                && f.params.items.len() == 1
                && matches!(
                    nodes.parent_kind(id),
                    AstKind::Program(_) | AstKind::FunctionBody(_)
                ) =>
        {
            (f.id.as_ref()?.symbol_id.get()?, 0)
        }
        AstKind::ArrowFunctionExpression(_) => arrow_parameter(nodes, decl)?,
        _ => return None,
    };
    if !scopes.symbol_redeclarations(symbol).is_empty() {
        return None;
    }
    let mut result: Option<Fact> = None;
    for r in scopes
        .get_resolved_references(symbol)
        .filter(|r| r.is_value())
    {
        let AstKind::CallExpression(call) = nodes.parent_kind(r.node_id()) else {
            return None;
        };
        if call.callee.node_id() != r.node_id()
            || call
                .arguments
                .iter()
                .take(position)
                .any(|arg| arg.is_spread())
        {
            return None;
        }
        let value = classify(call.arguments.get(position)?.as_expression()?, known, 0)?;
        result = Some(match result {
            Some(previous) => previous.join(value)?,
            None => value,
        });
    }
    result
}

// A direct statement in a function body initializes the binding for later
// statements. A loop inside a branch can only establish it within the loop.
fn initialized_until(semantic: &Semantic<'_>, declaration: NodeId) -> Option<u32> {
    let nodes = semantic.nodes();
    let statement = nodes.parent_id(declaration);
    match nodes.kind(statement) {
        AstKind::FunctionBody(body) => Some(body.span.end),
        AstKind::ForStatement(stmt) => {
            let Some(ForStatementInit::VariableDeclaration(init)) = &stmt.init else {
                return None;
            };
            if init.node_id.get() != declaration {
                return None;
            }
            Some(match nodes.parent_kind(statement) {
                AstKind::FunctionBody(body) => body.span.end,
                _ => stmt.span.end,
            })
        }
        _ => None,
    }
}

fn binding_fact(
    semantic: &Semantic<'_>,
    symbol: SymbolId,
    known: &[Option<Fact>],
) -> Option<(Fact, Option<std::ops::Range<u32>>)> {
    use VariableDeclarationKind::{Const, Let, Var};
    let nodes = semantic.nodes();
    let scopes = semantic.scoping();
    let id = scopes.symbol_declaration(symbol);
    match nodes.kind(id) {
        AstKind::FormalParameter(p)
            if p.initializer.is_none()
                && matches!(p.pattern, BindingPattern::BindingIdentifier(_)) =>
        {
            Some((parameter_fact(semantic, id, known)?, None))
        }
        AstKind::VariableDeclarator(d) if matches!(d.id, BindingPattern::BindingIdentifier(_)) => {
            let parent = nodes.parent_id(id);
            let AstKind::VariableDeclaration(vars) = nodes.kind(parent) else {
                return None;
            };
            let hoisted = match vars.kind {
                Const => None,
                _ if scopes.symbol_scope_id(symbol) == scopes.root_scope_id() => return None,
                Let => None,
                Var => Some(d.span.end..initialized_until(semantic, parent)?),
                _ => return None,
            };
            Some((classify(d.init.as_ref()?, known, 0)?, hoisted))
        }
        _ => None,
    }
}

// Each round uses only facts from earlier rounds. Four rounds cover a
// string argument, a code point local and a lookup through a helper.
fn key_references(semantic: &Semantic<'_>, typescript: bool) -> Vec<Option<Fact>> {
    let nodes = semantic.nodes();
    let scopes = semantic.scoping();
    let mut known = vec![None; scopes.references_len()];
    for _ in 0..4 {
        let mut next = known.clone();
        for symbol in scopes.symbol_ids() {
            let refs = scopes.get_resolved_reference_ids(symbol);
            if refs.is_empty()
                || known[refs[0].index()].is_some()
                || !scopes.symbol_redeclarations(symbol).is_empty()
                || scopes.symbol_flags(symbol).is_ambient()
            {
                continue;
            }
            let scope = scopes.symbol_scope_id(symbol);
            let Some((fact, hoisted)) = binding_fact(semantic, symbol, &known) else {
                continue;
            };
            let Some(fact) = scopes
                .get_resolved_references(symbol)
                .filter(|r| r.is_write())
                .try_fold(fact, |f, r| {
                    after_write(nodes.parent_kind(r.node_id()), f, &known)
                })
            else {
                continue;
            };
            for &id in refs {
                let r = scopes.get_reference(id);
                // A captured function can run before the hoisted initializer.
                if let Some(range) = &hoisted {
                    let pos = nodes.get_node(r.node_id()).span().start;
                    let function = scopes
                        .scope_ancestors(r.scope_id())
                        .find(|&s| scopes.scope_flags(s).is_function());
                    if !range.contains(&pos) || function != Some(scope) {
                        continue;
                    }
                }
                if !typescript || !in_merged(semantic, r.node_id()) {
                    next[id.index()] = Some(fact);
                }
            }
        }
        if known == next {
            break;
        }
        known = next;
    }
    known
}

fn typeof_probe(nodes: &AstNodes<'_>, node: NodeId) -> bool {
    let parent = nodes
        .ancestor_kinds(node)
        .find(|kind| !matches!(kind, AstKind::ParenthesizedExpression(_)));
    matches!(parent, Some(AstKind::UnaryExpression(e)) if e.operator == UnaryOperator::Typeof)
}

/// Check the complete emitted module, including code reached through imports.
/// A local function with the same name has no access to a host global.
pub fn check_actor_globals(src: &str) -> Result<(), String> {
    let arena = Allocator::default();
    let parsed = Parser::new(&arena, src, SourceType::mjs()).parse();
    let built = SemanticBuilder::new()
        .with_build_nodes(true)
        .build(&parsed.program);
    if !parsed.diagnostics.is_empty() || !built.diagnostics.is_empty() {
        return Err("Cannot resolve the dataActor bundle. Check app.ts and its imports.".into());
    }
    let scopes = built.semantic.scoping();
    let nodes = built.semantic.nodes();
    // Only the browser stores read this, and only apps that use one bundle it.
    if scopes
        .root_unresolved_references()
        .contains_key("__exactLogin")
    {
        return Err(crate::CONVEX_KEPT_IN_PAGE.into());
    }
    for name in ["fetch", "EventSource"] {
        let Some(reads) = scopes.root_unresolved_references().get(name) else {
            continue;
        };
        if !reads.iter().all(|&id| {
            let node = scopes.get_reference(id).node_id();
            name == "fetch" && typeof_probe(nodes, node)
        }) {
            return Err(format!("dataActor cannot use the global `{name}`. Await a declared native operation instead."));
        }
    }
    Ok(())
}
