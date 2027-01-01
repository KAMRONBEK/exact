//! Derives of one shape share a factory, and one statement declares them all:
//! `var [d2,d4]=$dt0_2($df0,[2,"count",d1,4,"total",d3]);` (`derive_emit`). When a page loads views
//! by route, each entry goes where its readers are (LLP 1243.001 D4). `data_library::share` writes
//! every entry as a statement of its own, `data_arms::split` places the entries like any other
//! declaration, and `join` makes one statement of those that end up in one script. An entry adds
//! itself to `$D`, so a view can add its entries when it arrives.
use super::data_library::{Activation, Use};
use oxc_ast::ast;
use oxc_span::GetSpan;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

/// The entries by number, as a derive of a factory can read them.
const ENTRIES: &str = "$D";
const FACTORY: &str = "$df";
/// What a library holds only while its entries stand apart.
pub(super) const APART: &str = "var [d";

/// Where a table's text stands: from the names to the first row, and each row.
#[cfg_attr(test, derive(Debug, PartialEq))]
pub(super) struct Table {
    pub(super) head: Range<usize>,
    pub(super) rows: Vec<Range<usize>>,
}

impl Table {
    pub(super) fn ranges(&mut self) -> impl Iterator<Item = &mut Range<usize>> {
        std::iter::once(&mut self.head).chain(&mut self.rows)
    }
}

/// The functions that a script declares at its top, with their parameters.
pub(super) type Functions<'a> = BTreeMap<&'a str, Vec<&'a str>>;

pub(super) fn functions<'a>(body: &'a [ast::Statement<'a>]) -> Functions<'a> {
    let functions = body.iter().filter_map(|statement| {
        let ast::Statement::FunctionDeclaration(f) = statement else {
            return None;
        };
        Some((f.id.as_ref()?.name.as_str(), parameters(f).collect()))
    });
    functions.collect()
}

pub(super) fn parameters<'a>(f: &'a ast::Function<'a>) -> impl Iterator<Item = &'a str> {
    f.params.items.iter().map(|item| match &item.pattern {
        ast::BindingPattern::BindingIdentifier(id) => id.name.as_str(),
        _ => "",
    })
}

fn range(span: oxc_span::Span) -> Range<usize> {
    span.start as usize..span.end as usize
}

/// The helper, the factory and the rows of `$dt0_2($df0,[…])`.
fn call<'a>(
    declarator: &'a ast::VariableDeclarator<'a>,
) -> Option<(&'a str, &'a str, &'a ast::ArrayExpression<'a>)> {
    let Some(ast::Expression::CallExpression(call)) = &declarator.init else {
        return None;
    };
    match (&call.callee, call.arguments.as_slice()) {
        (
            ast::Expression::Identifier(helper),
            [ast::Argument::Identifier(factory), ast::Argument::ArrayExpression(rows)],
        ) if helper.name.starts_with("$dt") => Some((&helper.name, &factory.name, rows)),
        _ => None,
    }
}

/// The names a table declares, what must stand before it, and its text. Its rows may read only
/// functions, which are ready before any statement runs, so the table can move ahead of the code
/// around it.
pub(super) fn table(
    declaration: &ast::VariableDeclaration,
    functions: &Functions,
    source: &str,
) -> Option<(Vec<String>, BTreeSet<String>, Table)> {
    let [declarator] = declaration.declarations.as_slice() else {
        return None;
    };
    let ast::BindingPattern::ArrayPattern(pattern) = &declarator.id else {
        return None;
    };
    let (helper, factory, rows) = call(declarator)?;
    let names = pattern.elements.iter().map(|element| match element {
        Some(ast::BindingPattern::BindingIdentifier(id)) => Some(id.name.to_string()),
        _ => None,
    });
    let names: Vec<String> = names.collect::<Option<_>>()?;
    let ready = rows.elements.iter().all(|element| match element {
        ast::ArrayExpressionElement::Identifier(id) => functions.contains_key(id.name.as_str()),
        ast::ArrayExpressionElement::NumericLiteral(_)
        | ast::ArrayExpressionElement::StringLiteral(_) => true,
        _ => false,
    });
    let width = rows.elements.len().checked_div(names.len())?;
    if !ready || width == 0 || width * names.len() != rows.elements.len() {
        return None;
    }
    let entries = rows.elements.chunks(width);
    let numbered = entries
        .clone()
        .zip(&names)
        .all(|(row, name)| name.strip_prefix('d') == Some(&source[range(row[0].span())]));
    let rows_at = entries.map(|row| range(row[0].span()).start..range(row[width - 1].span()).end);
    numbered.then(|| {
        let needed = [ENTRIES, helper, factory].map(str::to_owned).into();
        let head = range(pattern.span()).end..range(rows.span()).start + 1;
        let rows = rows_at.collect();
        (names, needed, Table { head, rows })
    })
}

/// The derives that a statement reads through `$D`. A factory takes the number of such a derive in
/// one of its `$c` parameters, so no reference in the script names it.
pub(super) fn numbered(statement: &ast::Statement, functions: &Functions) -> Vec<String> {
    // The last arguments of a call or a row fill the last parameters of the factory.
    let read = |factory: &str, arguments: Vec<Option<&ast::NumericLiteral>>| -> Vec<String> {
        let parameters = functions.get(factory).map_or(&[][..], Vec::as_slice);
        let pairs = parameters.iter().rev().zip(arguments.iter().rev());
        pairs
            .filter(|(parameter, _)| parameter.starts_with("$c"))
            .filter_map(|(_, number)| Some(format!("d{}", number.as_ref()?.value)))
            .collect()
    };
    match statement {
        ast::Statement::FunctionDeclaration(f) => {
            let body = f.body.as_ref().map_or(&[][..], |body| &body.statements);
            let [ast::Statement::ReturnStatement(result)] = body else {
                return vec![];
            };
            let Some(ast::Expression::CallExpression(call)) = &result.argument else {
                return vec![];
            };
            let ast::Expression::Identifier(factory) = &call.callee else {
                return vec![];
            };
            if !factory.name.starts_with(FACTORY) {
                return vec![];
            }
            let arguments = call.arguments.iter().map(|argument| match argument {
                ast::Argument::NumericLiteral(number) => Some(&**number),
                _ => None,
            });
            read(&factory.name, arguments.collect())
        }
        ast::Statement::VariableDeclaration(d) => {
            let [declarator] = d.declarations.as_slice() else {
                return vec![];
            };
            let ast::BindingPattern::ArrayPattern(pattern) = &declarator.id else {
                return vec![];
            };
            let Some((_, factory, rows)) = call(declarator) else {
                return vec![];
            };
            let width = rows.elements.len() / pattern.elements.len().max(1);
            let rows = rows.elements.chunks(width.max(1)).flat_map(|row| {
                let arguments = row.iter().map(|element| match element {
                    ast::ArrayExpressionElement::NumericLiteral(number) => Some(&**number),
                    _ => None,
                });
                read(factory, arguments.collect())
            });
            rows.collect()
        }
        _ => vec![],
    }
}

/// Whether what a script keeps of its own leaves the entries free to move: no factory, no reader by
/// number, and no function that the row of a shared table names. `numbered` sees none of these in
/// the shared script. `references` are those of each statement.
pub(super) fn complete(
    script: &Activation,
    references: &[Vec<(&str, &Use)>],
    shared: &BTreeSet<String>,
) -> bool {
    let mut statements = script.statements.iter().zip(references);
    statements.all(|(s, uses)| {
        if !s.names.is_empty() && s.names.iter().all(|name| shared.contains(name)) {
            return s.table.is_none() || uses.iter().all(|(name, _)| shared.contains(*name));
        }
        s.numbered.is_empty() && !s.names.iter().any(|name| name.starts_with(FACTORY))
    })
}

/// One statement for the entries of each factory, by the place of the first one. Each text is a
/// table of one entry, as `share` writes it.
pub(super) fn join<'a>(
    entries: impl Iterator<Item = (usize, &'a str)>,
) -> Result<BTreeMap<usize, String>, String> {
    let mut tables = BTreeMap::<&str, (usize, Vec<&str>, Vec<&str>)>::new();
    for (at, text) in entries {
        let (name, head, row) = text
            .strip_prefix("var [")
            .and_then(|text| text.strip_suffix("]);"))
            .and_then(|text| text.split_once("]="))
            .and_then(|(name, call)| call.split_once(",[").map(|(head, row)| (name, head, row)))
            .ok_or("A derive's entry does not stand alone")?;
        let (_, names, rows) = tables.entry(head).or_insert((at, vec![], vec![]));
        names.push(name);
        rows.push(row);
    }
    let tables = tables.into_iter().map(|(head, (at, names, rows))| {
        let (names, rows) = (names.join(","), rows.join(","));
        (at, format!("var [{names}]={head},[{rows}]);"))
    });
    Ok(tables.collect())
}
