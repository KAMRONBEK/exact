//! TypeScript declarations and `XD01` trailer assembly for `exact:app` and `exact:table`
//! (LLP 1279 D1, D4).

use exact_js_api::direct::{
    DirectFunction, DirectParam, DirectReturn, DirectTrailer, ReturnScalar, TableScalar,
    TableSchema,
};
use std::collections::BTreeSet;
use std::fmt::Write as _;

pub(crate) const APP_CAPABILITY: &str = "exact:app";
pub(crate) const TABLE_CAPABILITY: &str = "exact:table";

/// Bind module imports to the identifiers shared by the bytecode trailer and
/// WebAssembly. Change only imported names, preserving aliases and re-exports.
pub fn module_imports(source: &str) -> std::borrow::Cow<'_, str> {
    use oxc_ast::{
        ast::{Expression, ImportDeclarationSpecifier, Statement},
        AstKind,
    };
    use oxc_span::{GetSpan, SourceType};
    if !source.contains("exact:app/") {
        return source.into();
    }
    let arena = oxc_allocator::Allocator::default();
    let parsed = oxc_parser::Parser::new(&arena, source, SourceType::ts()).parse();
    let mut edits = Vec::new();
    let mut semantic = None;
    for stmt in &parsed.program.body {
        let mut names = Vec::new();
        let mut namespace = None;
        let spec = match stmt {
            Statement::ImportDeclaration(import) => {
                if !import.source.value.starts_with("exact:app/") {
                    continue;
                }
                for row in import.specifiers.iter().flatten() {
                    if let ImportDeclarationSpecifier::ImportSpecifier(item) = row {
                        names.push((item.imported.span(), item.imported.name(), item.local.span));
                    } else if let ImportDeclarationSpecifier::ImportNamespaceSpecifier(item) = row {
                        namespace = Some(item);
                    }
                }
                &import.source
            }
            Statement::ExportFromDeclaration(export) => {
                for item in &export.specifiers {
                    names.push((item.local.span(), item.local.name(), item.exported.span()));
                }
                &export.source
            }
            _ => continue,
        };
        let Some(package) = spec
            .value
            .as_str()
            .and_then(|s| s.strip_prefix("exact:app/"))
        else {
            continue;
        };
        let Some(("local" | "@exact", slug)) = package.split_once('/') else {
            continue;
        };
        if slug.is_empty()
            || !slug
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        {
            continue;
        }
        if let Some(item) = namespace {
            // Only references to this import count. A parameter can have the same name.
            let scope = semantic.get_or_insert_with(|| {
                oxc_semantic::SemanticBuilder::new()
                    .with_build_nodes(true)
                    .build(&parsed.program)
                    .semantic
            });
            let Some(id) = item.local.symbol_id.get() else {
                continue;
            };
            let mut bindings = std::collections::BTreeMap::new();
            for reference in scope.symbol_references(id) {
                let node = reference.node_id();
                let (span, name) = match scope.nodes().parent_kind(node) {
                    AstKind::StaticMemberExpression(m) => (m.span, m.property.name.as_str()),
                    AstKind::ComputedMemberExpression(m)
                        if m.object.span() == scope.nodes().kind(node).span() =>
                    {
                        let Expression::StringLiteral(key) = &m.expression else {
                            continue;
                        };
                        let Some(name) = key.value.as_str() else {
                            continue;
                        };
                        (m.span, name)
                    }
                    _ => continue,
                };
                let imported = exact_js_api::direct::module_function(package, name);
                let local = bindings.entry(imported).or_insert_with_key(|key| {
                    let mut alias = format!("__exact{}${key}", item.span.start);
                    while source.contains(&alias) {
                        alias.push('$');
                    }
                    alias
                });
                edits.push((span, local.clone()));
            }
            let imports = bindings
                .into_iter()
                .map(|(name, alias)| format!("{name} as {alias}"))
                .collect::<Vec<_>>();
            edits.push((item.span, format!("{{ {} }}", imports.join(", "))));
        }
        for (span, name, alias) in names {
            let mut binding = exact_js_api::direct::module_function(package, name.as_str());
            if span == alias {
                write!(binding, " as {}", span.source_text(source)).unwrap();
            }
            edits.push((span, binding));
        }
        edits.push((spec.span, "\"exact:app\"".to_owned()));
    }
    let mut output = source.to_owned();
    edits.sort_by_key(|(span, _)| span.start);
    for (span, value) in edits.into_iter().rev() {
        output.replace_range(span.start as usize..span.end as usize, &value);
    }
    output.into()
}

/// Direct functions and flat Contract tables available to `app.ts` during compilation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DirectSurface {
    pub tables: Vec<TableSchema>,
    pub functions: Vec<DirectFunction>,
}

impl DirectSurface {
    pub(crate) fn cache_fingerprint(&self) -> Vec<(String, String)> {
        let mut items = Vec::with_capacity(self.tables.len() + self.functions.len());
        for table in &self.tables {
            let mut sig = String::new();
            table.write_canonical(&mut sig);
            items.push((format!("T:{}", table.name), sig));
        }
        for func in &self.functions {
            items.push((format!("F:{}", func.name), func.digest()));
        }
        items
    }
}

/// Refuses any direct function imported by `app.ts` that `app.rs` does not offer and builds the
/// minimal `XD01` trailer containing only the needed tables and functions.
pub(crate) fn build_trailer(
    surface: &DirectSurface,
    imported_fns: &BTreeSet<String>,
    uses_table: bool,
) -> Result<DirectTrailer, String> {
    if uses_table && surface.functions.is_empty() {
        return Err(exact_js_api::direct::NO_DIRECT_TABLE_REFUSAL.to_owned());
    }
    let mut functions = Vec::with_capacity(imported_fns.len());
    for name in imported_fns {
        let Some(func) = surface.functions.iter().find(|f| f.name == *name) else {
            return Err(format!(
                "app.ts imports direct function `{name}`, which app.rs does not offer."
            ));
        };
        functions.push(func.clone());
    }
    let tables = if uses_table {
        surface.tables.clone()
    } else {
        let mut needed = Vec::new();
        let mut push_unique = |schema: &TableSchema| {
            if !needed
                .iter()
                .any(|existing: &TableSchema| existing.name == schema.name)
            {
                needed.push(schema.clone());
            }
        };
        for func in &functions {
            for param in &func.params {
                if let DirectParam::Table(schema) = param {
                    push_unique(schema);
                }
            }
            if let DirectReturn::Table(schema) = &func.ret {
                push_unique(schema);
            }
        }
        needed
    };
    Ok(DirectTrailer { tables, functions })
}

/// Render `exact-table.d.ts` declaring `Table<Row, Name>` and `table.<RecordName>(rows)`.
pub fn render_table_dts(tables: &[TableSchema]) -> String {
    let mut out = String::from(
        "declare module \"exact:table\" {\n\
         \x20 export interface Table<Row, Name extends string = string> {\n\
         \x20   readonly length: number;\n\
         \x20   get(index: number): Row;\n\
         \x20   readonly __exactTable?: Name;\n\
         \x20 }\n\
         \x20 export const table: {\n",
    );
    for schema in tables {
        let row_ty = ts_row_type(schema);
        let name = serde_json::to_string(&schema.name).unwrap();
        writeln!(
            out,
            "    readonly [{name}]: (rows: readonly ({row_ty})[]) => Table<{row_ty}, {name}>;"
        )
        .unwrap();
    }
    out.push_str("  };\n}\n");
    out
}

/// Render `exact-app.d.ts` declaring each direct function exported by `app.rs`.
pub fn render_app_dts(functions: &[DirectFunction]) -> String {
    let mut out = String::from("declare module \"exact:app\" {\n");
    for func in functions {
        write!(out, "  export function {}(", func.name).unwrap();
        for (i, param) in func.params.iter().enumerate() {
            if i != 0 {
                out.push_str(", ");
            }
            write!(out, "arg{i}: ").unwrap();
            match param {
                DirectParam::Table(schema) => {
                    let row_ty = ts_row_type(schema);
                    let name = serde_json::to_string(&schema.name).unwrap();
                    write!(out, "import(\"exact:table\").Table<{row_ty}, {name}>").unwrap();
                }
                DirectParam::Number => out.push_str("number"),
                DirectParam::Bool => out.push_str("boolean"),
                DirectParam::String => out.push_str("string"),
            }
        }
        out.push_str("): ");
        match &func.ret {
            DirectReturn::Number => out.push_str("number"),
            DirectReturn::Bool => out.push_str("boolean"),
            DirectReturn::Record { fields, .. } => {
                out.push_str("{ ");
                for field in fields {
                    let name = serde_json::to_string(&field.name).unwrap();
                    let ty = match field.kind {
                        ReturnScalar::Number => "number",
                        ReturnScalar::Bool => "boolean",
                    };
                    write!(out, "{name}: {ty}; ").unwrap();
                }
                out.push('}');
            }
            DirectReturn::Table(schema) => {
                let row_ty = ts_row_type(schema);
                let name = serde_json::to_string(&schema.name).unwrap();
                write!(out, "import(\"exact:table\").Table<{row_ty}, {name}>").unwrap();
            }
            DirectReturn::Unit => out.push_str("void"),
            DirectReturn::String => out.push_str("string"),
        }
        out.push_str(";\n");
    }
    out.push_str("}\n");
    out
}

fn ts_row_type(schema: &TableSchema) -> String {
    let mut out = String::from("{ ");
    for col in &schema.columns {
        let name = serde_json::to_string(&col.name).unwrap();
        let base = if !col.variants.is_empty() {
            col.variants
                .iter()
                .map(|v| serde_json::to_string(v).unwrap())
                .collect::<Vec<_>>()
                .join(" | ")
        } else {
            match col.kind {
                TableScalar::F64 => "number".into(),
                TableScalar::Bool => "boolean".into(),
                TableScalar::Str => "string".into(),
                _ => "never".into(),
            }
        };
        if col.nullable {
            write!(out, "{name}: {base} | null; ").unwrap();
        } else {
            write!(out, "{name}: {base}; ").unwrap();
        }
    }
    out.push('}');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{calls, PublicEnv};
    use exact_js_admit::secrets::Reservations;
    use exact_js_api::direct::{ReturnField, TableColumn};
    use exact_js_api::StatelessGrants;

    fn col(name: &str, kind: TableScalar) -> TableColumn {
        TableColumn {
            name: name.into(),
            kind,
            nullable: false,
            variants: Vec::new(),
        }
    }

    fn sample_surface() -> DirectSurface {
        let order = TableSchema {
            name: "Order".into(),
            columns: vec![
                col("price", TableScalar::F64),
                col("active", TableScalar::Bool),
                col("name", TableScalar::Str),
            ],
        };
        let other = TableSchema {
            name: "Other".into(),
            columns: vec![col("x", TableScalar::F64)],
        };
        DirectSurface {
            tables: vec![order.clone(), other],
            functions: vec![DirectFunction {
                name: "best".into(),
                params: vec![DirectParam::Table(order), DirectParam::Number],
                ret: DirectReturn::Record {
                    name: "Best".into(),
                    fields: vec![
                        ReturnField {
                            name: "total".into(),
                            kind: ReturnScalar::Number,
                        },
                        ReturnField {
                            name: "active".into(),
                            kind: ReturnScalar::Number,
                        },
                    ],
                },
            }],
        }
    }

    fn temp_app(name: &str, app_ts: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("exact-ts-direct-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("app.ts"), app_ts).unwrap();
        dir
    }

    fn compile(
        dir: &std::path::Path,
        surface: Option<&DirectSurface>,
    ) -> Result<Vec<u8>, crate::BuildError> {
        calls::compile_app_with_direct(
            dir,
            "export interface TypeScriptSources { score(): number; }\n",
            &["score".to_owned()],
            false,
            &PublicEnv::default(),
            &[],
            &Reservations::default(),
            surface,
        )
    }

    #[test]
    fn direct_imports_bind_the_same_name_from_two_modules() {
        let dir = temp_app(
            "modules",
            r#"import { score as hand } from "exact:app/local/hand";
import { score as deck } from "exact:app/local/deck";
export function score(): number { return hand() + deck(); }
"#,
        );
        let surface = DirectSurface {
            tables: vec![],
            functions: ["$local$deck$score", "$local$hand$score"]
                .map(|name| DirectFunction {
                    name: name.into(),
                    params: vec![],
                    ret: DirectReturn::Number,
                })
                .to_vec(),
        };
        let ibc = compile(&dir, Some(&surface)).unwrap();
        let payload = exact_js_api::CompiledModule::payload(&ibc).unwrap();
        let pos = payload.windows(4).rposition(|w| w == b"XD01").unwrap();
        let grants = StatelessGrants::decode(&payload[pos..]).unwrap();
        let trailer = DirectTrailer::decode(&grants.direct).unwrap();
        assert_eq!(trailer.functions, surface.functions);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn builds_direct_app_and_table_with_xd01_trailer() {
        let dir = temp_app(
            "valid",
            r#"import { best } from "exact:app";
import { table } from "exact:table";

export function score(): number {
    const orders = table.Order([
        { price: 12, active: true, name: "a" },
    ]);
    return best(orders, 10).total;
}
"#,
        );
        let surface = sample_surface();
        let ibc = compile(&dir, Some(&surface)).unwrap();
        let payload = exact_js_api::CompiledModule::payload(&ibc).expect("valid sealed payload");
        let pos = payload
            .windows(4)
            .rposition(|w| w == b"XD01")
            .expect("XD01 section in app.ibc");
        let trailer = StatelessGrants::decode(&payload[pos..]).expect("valid XD01 trailer");
        let decoded = DirectTrailer::decode(&trailer.direct).expect("decoded DirectTrailer");
        assert_eq!(decoded.functions.len(), 1);
        assert_eq!(decoded.functions[0].name, "best");
        assert_eq!(decoded.functions[0].digest(), surface.functions[0].digest());
        assert!(decoded.tables.iter().any(|t| t.name == "Order"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuses_missing_direct_function_with_one_sentence() {
        let dir = temp_app(
            "missing",
            r#"import { ghost } from "exact:app";
export function score(): number {
    return ghost();
}
"#,
        );
        let err = compile(&dir, Some(&sample_surface())).unwrap_err();
        assert!(
            err.message.contains("ghost") && err.message.contains("does not offer"),
            "unexpected error: {}",
            err.message
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuses_type_error_in_app_ts_on_author_line() {
        let dir = temp_app(
            "type-error",
            r#"import { best } from "exact:app";
import { table } from "exact:table";

export function score(): number {
    const orders = table.Order([{ price: 12, active: true, name: "a" }]);
    return best(orders, "not-a-number").total;
}
"#,
        );
        let err = compile(&dir, Some(&sample_surface())).unwrap_err();
        assert!(
            err.location
                .as_ref()
                .is_some_and(|loc| loc.file.ends_with("app.ts") && loc.line == 6)
                || (err.message.contains("app.ts") && err.message.contains("(6,")),
            "expected author line 6 in app.ts: {err:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuses_wrong_table_schema_in_app_ts() {
        let dir = temp_app(
            "wrong-table",
            r#"import { best } from "exact:app";
import { table } from "exact:table";

export function score(): number {
    const other = table.Other([{ x: 1 }]);
    return best(other, 10).total;
}
"#,
        );
        let err = compile(&dir, Some(&sample_surface())).unwrap_err();
        assert!(
            err.location
                .as_ref()
                .is_some_and(|loc| loc.file.ends_with("app.ts") && loc.line == 6)
                || (err.message.contains("app.ts") && err.message.contains("(6,")),
            "expected author line 6 in app.ts: {err:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuses_wildcard_import_from_exact_app() {
        let dir = temp_app(
            "wildcard",
            r#"import * as app from "exact:app";
export function score(): number {
    return app ? 1 : 0;
}
"#,
        );
        let err = compile(&dir, Some(&sample_surface())).unwrap_err();
        assert!(
            err.message.contains("by name"),
            "unexpected error: {}",
            err.message
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn plain_app_without_direct_emits_zero_xd01_bytes() {
        let dir = temp_app(
            "plain",
            r#"export function score(): number {
    return 42;
}
"#,
        );
        let ibc = compile(&dir, Some(&sample_surface())).unwrap();
        assert!(
            !ibc.windows(4).any(|w| w == b"XD01"),
            "plain app must emit no XD01 trailer"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuses_exact_table_without_direct_functions() {
        let mut surface = sample_surface();
        surface.functions.clear();
        let err = build_trailer(&surface, &BTreeSet::new(), true).unwrap_err();
        assert_eq!(err, exact_js_api::direct::NO_DIRECT_TABLE_REFUSAL);
    }
}
