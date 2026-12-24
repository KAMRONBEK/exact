use oxc_allocator::Allocator;
use oxc_ast::{
    ast::{
        AssignmentOperator, AssignmentTarget, BinaryOperator, BindingPattern, Expression,
        ForStatementInit, Statement, UnaryOperator, VariableDeclarationKind,
    },
    AstKind,
};
use oxc_parser::{Parser, ParserReturn};
use oxc_semantic::{NodeId, Semantic, SemanticBuilder, SymbolFlags, SymbolId};
use oxc_span::{GetSpan, SourceType, Span};
use std::collections::HashSet;

#[derive(Default)]
pub(crate) struct Locals {
    pub uses_intl: bool,
    pub native_intl: Option<super::Finding>,
    pub names: HashSet<(usize, usize)>,
    // Closing brackets of proven members and of arrays, which have no key.
    pub safe_brackets: HashSet<usize>,
    // Erasing a type can make a receiver look like a declaration or block.
    pub unproved_members: HashSet<usize>,
    // Ibex evaluates an asserted operand even in `typeof window!`.
    pub asserted_typeof: HashSet<usize>,
    // Erased spans in source order and whether they end a statement.
    types: Vec<(Span, bool)>,
}

impl Locals {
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

pub(crate) enum Scope {
    Module,
    Segment,
}

/// Conservative byte-level prefilter for `intl_usage`: every identifier or property
/// inspected by `intl_usage` contains one of these ASCII substrings unless escaped with `\`.
pub(crate) fn might_use_intl(src: &str) -> bool {
    src.contains("Intl")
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
    Some(analyze_typescript(src, &allocator))
}

pub(crate) fn analyze_typescript(src: &str, allocator: &Allocator) -> Locals {
    let mut parsed = Parser::new(allocator, src, SourceType::ts()).parse();
    build_locals(src, Scope::Module, &mut parsed)
}

// Origin segments can be incomplete JavaScript. Require a complete parse
// before exempting any reference or member site in the segment.
pub(crate) fn analyze(src: &str, scope: Scope) -> Locals {
    let mut allocator = Allocator::default();
    let mut parsed = Parser::new(&allocator, src, SourceType::mjs()).parse();
    if !parsed.diagnostics.is_empty() && matches!(scope, Scope::Module) {
        drop(parsed);
        allocator.reset();
        return analyze_typescript(src, &allocator);
    }
    build_locals(src, scope, &mut parsed)
}

fn build_locals(src: &str, scope: Scope, parsed: &mut ParserReturn<'_>) -> Locals {
    if !parsed.diagnostics.is_empty() {
        return Locals::default();
    }
    // An export can refer to a declaration outside this segment. Only
    // browser names need a binding proof within the segment itself.
    if matches!(scope, Scope::Segment) {
        for statement in &mut parsed.program.body {
            if let Statement::ExportNamedDeclaration(export) = statement {
                export
                    .specifiers
                    .retain(|spec| super::is_foreign_global(&spec.local.name()));
            }
        }
    }
    let built = SemanticBuilder::new()
        .with_build_nodes(true)
        .with_check_syntax_error(true)
        .build(&parsed.program);
    if !built.diagnostics.is_empty() {
        return Locals::default();
    }
    let mut locals = Locals::default();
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
                AstKind::TSTypeAnnotation(_)
                | AstKind::TSTypeParameterDeclaration(_)
                | AstKind::TSTypeParameterInstantiation(_) => (node.span(), false),
                AstKind::TSAsExpression(e) => suffix(e.expression.span()),
                AstKind::TSSatisfiesExpression(e) => suffix(e.expression.span()),
                AstKind::TSTypeAssertion(e) => {
                    (Span::new(e.span.start, e.expression.span().start), false)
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
                || (runtime_binding(&built.semantic, symbol) && !in_merged(&built.semantic, node))
        })
    };
    for node in nodes.iter() {
        let span = match node.kind() {
            // The complete bundle owns key proofs. Callers and writes
            // can be in a different origin from the member.
            AstKind::ComputedMemberExpression(member) if matches!(scope, Scope::Module) => {
                let known =
                    facts.get_or_insert_with(|| key_references(&built.semantic, typescript));
                if matches!(
                    classify(&member.expression, known, 0),
                    Some(Fact::Index | Fact::Name(_))
                ) && !(typescript && in_merged(&built.semantic, node.id()))
                {
                    locals.safe_brackets.insert(member.span.end as usize);
                } else if typescript {
                    locals.unproved_members.insert(member.span.end as usize);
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
                    AstKind::MethodDefinition(_) => id.span,
                    AstKind::ObjectProperty(p) if p.method => id.span,
                    _ => continue,
                }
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
            _ => continue,
        };
        locals
            .names
            .insert((span.start as usize, span.end as usize));
    }
    if matches!(scope, Scope::Module) && might_use_intl(src) {
        intl_usage(
            src,
            &built.semantic,
            facts.as_deref().unwrap_or_default(),
            &mut locals,
        );
    }
    locals
}

/// Whether a TypeScript declaration still binds its name once types are erased.
/// `declare`, types and overload signatures leave a read of the host global.
fn runtime_binding(semantic: &Semantic<'_>, symbol: SymbolId) -> bool {
    let scopes = semantic.scoping();
    let flags = scopes.symbol_flags(symbol);
    let first = semantic.nodes().kind(scopes.symbol_declaration(symbol));
    // A parameter property also emits a class field, whose name is not a local.
    if flags.is_ambient() || matches!(first, AstKind::FormalParameter(p) if p.has_modifier()) {
        return false;
    }
    let has_body = |kind| matches!(kind, AstKind::Function(f) if f.body.is_some());
    flags.intersects(SymbolFlags::Variable | SymbolFlags::Class)
        || has_body(first)
        || scopes
            .symbol_redeclarations(symbol)
            .iter()
            .any(|again| has_body(semantic.nodes().kind(again.declaration)))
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
    Manifest,
    Global,
    None,
}

fn intl_property(name: &str) -> IntlUse {
    match name {
        "Intl" => IntlUse::Global,
        "localeCompare" | "toLocaleLowerCase" | "toLocaleUpperCase" | "formatToParts"
        | "formatRangeToParts" => IntlUse::Manifest,
        _ => match FORMATTERS.iter().position(|&s| s == name) {
            Some(i) => IntlUse::Formatter(i as u8),
            None => IntlUse::None,
        },
    }
}

fn directly_called(semantic: &Semantic<'_>, mut id: NodeId) -> bool {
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
            _ => return false,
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
                    || reference
                        .symbol_id()
                        .is_some_and(|symbol| !scopes.symbol_flags(symbol).is_ambient())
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
                        let Some(Fact::Name(usage)) = classify(&m.expression, known, 0) else {
                            continue;
                        };
                        usage
                    } else {
                        continue;
                    };
                match usage {
                    IntlUse::Formatter(i) => {
                        locals.uses_intl = true;
                        if !directly_called(semantic, node.id()) {
                            continue;
                        }
                        FORMATTERS[i as usize].to_owned()
                    }
                    IntlUse::Global if !member.object().is_specific_id("globalThis") => continue,
                    IntlUse::Global | IntlUse::Manifest => {
                        locals.uses_intl = true;
                        continue;
                    }
                    IntlUse::None => continue,
                }
            }
        };
        let start = node.span().start as usize;
        locals.native_intl = Some(super::Finding {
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
            reason: super::INTL_UNAVAILABLE,
        });
        break;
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

// A private unary function has a closed set of inputs only when every
// reference calls it directly. Passing the function on loses the proof.
fn parameter_fact(semantic: &Semantic<'_>, decl: NodeId, known: &[Option<Fact>]) -> Option<Fact> {
    let nodes = semantic.nodes();
    let scopes = semantic.scoping();
    let params = nodes.parent_id(decl);
    let id = nodes.parent_id(params);
    let AstKind::Function(function) = nodes.kind(id) else {
        return None;
    };
    if !function.is_function_declaration()
        || function.params.items.len() != 1
        || !matches!(
            nodes.parent_kind(id),
            AstKind::Program(_) | AstKind::FunctionBody(_)
        )
    {
        return None;
    }
    let symbol = function.id.as_ref()?.symbol_id.get()?;
    if !scopes.symbol_redeclarations(symbol).is_empty() {
        return None;
    }
    let mut result: Option<Fact> = None;
    for r in scopes.get_resolved_references(symbol) {
        let AstKind::CallExpression(call) = nodes.parent_kind(r.node_id()) else {
            return None;
        };
        if call.callee.span() != nodes.get_node(r.node_id()).span() {
            return None;
        }
        let value = classify(call.arguments.first()?.as_expression()?, known, 0)?;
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

/// Check the complete emitted module, including code reached through imports.
/// A local function with the same name has no access to a host global.
pub fn check_actor_globals(src: &str) -> Result<(), String> {
    let arena = Allocator::default();
    let parsed = Parser::new(&arena, src, SourceType::mjs()).parse();
    let built = SemanticBuilder::new().build(&parsed.program);
    if !parsed.diagnostics.is_empty() || !built.diagnostics.is_empty() {
        return Err("Cannot resolve the dataActor bundle. Check app.ts and its imports.".into());
    }
    let globals = built.semantic.scoping().root_unresolved_references();
    for name in [
        "fetch",
        "WebSocket",
        "EventSource",
        "setTimeout",
        "setInterval",
        "clearTimeout",
        "clearInterval",
    ] {
        if globals.contains_key(name) {
            return Err(format!("dataActor cannot use the global `{name}`. Await a declared native operation instead."));
        }
    }
    Ok(())
}
