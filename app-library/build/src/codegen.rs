//! Rust template generating `exact_types/src/lib.rs` from the language-neutral [`crate::ir::AppIr`]
//! (LLP 1279 D1, D4, D6; LLP 1279.000 D2).

#[path = "codegen_export.rs"]
mod export;

use crate::direct::{AppDirectSurface, ExportDecl};
use crate::ir::{self, AppIr, DefaultVal, RecordIr, StringEnumIr, TaggedEnumIr, TypeRef};
use crate::rust_naming::{
    check_fields, check_source_methods, check_variants, field_name, type_name, variant_in,
    variant_name,
};
use exact_plan::Plan;
use exact_slab::ColKind;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::PathBuf;

/// A declared string-vocabulary enum (`enum Sort = *"featured" | "price-asc"`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StringEnumDecl {
    pub name: String,
    pub values: Vec<String>,
    pub default: Option<String>,
}

/// One variant of a declared payload-bearing tagged enum (`enum Draft = ...`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaggedVariantDecl {
    pub name: String,
    pub fields: Vec<String>,
}

/// A declared payload-bearing tagged enum (`enum Draft = Clean | Editing(...)`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaggedEnumDecl {
    pub name: String,
    pub variants: Vec<TaggedVariantDecl>,
}

/// Delivery promised by the installed module's declaration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderSource {
    Operation,
    Latest,
    Lossless(u32),
    Recent(u32),
}

impl ProviderSource {
    pub fn capacity(self) -> Option<u32> {
        match self {
            Self::Lossless(n) | Self::Recent(n) => Some(n),
            Self::Operation | Self::Latest => None,
        }
    }
}

/// Whole-Contract and per-host plans passed to `Package` so generated types hold every type
/// reachable on any host while dispatching only this host's active sources.
#[derive(Clone, Debug)]
pub struct ContractPlans {
    /// Exact command names granted to local/process.
    pub process_programs: Vec<String>,
    /// Test builds can replace a provider's sources without changing its declared interface.
    pub provider_entries: std::collections::BTreeMap<String, std::path::PathBuf>,
    pub app_id: String,
    pub screenshot_reads: String,
    /// Whole Contract compiled without host pruning.
    pub whole: Plan,
    /// Host-specific plan when platform conditions prune sources; `None` means `whole`.
    pub host: Option<Plan>,
    /// Declared string-vocabulary enums from the whole Contract.
    pub string_enums: Vec<StringEnumDecl>,
    /// Declared tagged variant enums from the whole Contract.
    pub tagged_enums: Vec<TaggedEnumDecl>,
    /// Operations whose signatures come from an installed module.
    pub provider_sources: BTreeMap<String, ProviderSource>,
    /// Native-module call record names excluded from authored shapes.
    pub call_records: BTreeSet<String>,
    /// Every `.contract` file loaded to produce `whole`.
    pub contract_files: Vec<PathBuf>,
    /// Delivery is selected by the app, including for providers in other folders.
    pub signed_updates: bool,
}

impl ContractPlans {
    /// Minimal `ContractPlans` around a single `Plan` (no extra enums or host split).
    pub fn from_plan(plan: Plan) -> Self {
        Self {
            whole: plan,
            process_programs: Vec::new(),
            provider_entries: Default::default(),
            app_id: String::new(),
            screenshot_reads: String::new(),
            host: None,
            string_enums: Vec::new(),
            tagged_enums: Vec::new(),
            provider_sources: Default::default(),
            call_records: BTreeSet::new(),
            contract_files: Vec::new(),
            signed_updates: false,
        }
    }

    pub fn dispatch_plan(&self) -> &Plan {
        self.host.as_ref().unwrap_or(&self.whole)
    }
}

/// Renders `exact_types/src/lib.rs` for `app` and `plans` without running Cargo, used both by
/// `Package` and by cache-key calculation on the web host.
pub fn types_source(app: &std::path::Path, plans: &ContractPlans) -> Result<String, String> {
    types_source_for(app, plans, "wasm32-unknown-unknown")
}

pub(crate) fn types_source_for(
    app: &std::path::Path,
    plans: &ContractPlans,
    target: &str,
) -> Result<String, String> {
    let rs_text = std::fs::read_to_string(app.join(crate::FILE))
        .map_err(|e| format!("{}: {e}", app.join(crate::FILE).display()))?;
    let decl =
        crate::direct::rust_exports(&rs_text, Some(app), target)?.for_entry(&app.join(crate::FILE));
    let direct_surface = crate::direct::inspect_for_build(app, &rs_text)?;
    render_types_crate(plans, &decl, &direct_surface)
}

/// Generates the full source of `exact_types/src/lib.rs` by building [`AppIr`] once and rendering
/// it through the Rust template.
pub(crate) fn render_types_crate(
    plans: &ContractPlans,
    decl: &ExportDecl,
    direct: &AppDirectSurface,
) -> Result<String, String> {
    let ir = ir::build(plans, decl, direct)?;
    render_rust(&ir)
}

/// Pure Rust template over the language-neutral [`AppIr`].
pub fn render_rust(ir: &AppIr) -> Result<String, String> {
    render_rust_entry(ir, crate::Language::Rust.entry_symbol())
}

pub(crate) fn render_rust_entry(ir: &AppIr, symbol: &str) -> Result<String, String> {
    check_source_methods(ir.sources.iter().filter(|s| s.exported).map(|s| s.method()))?;

    // Verify no distinct Contract shapes/enums collide on their Rust type identifier.
    let mut seen_names: BTreeMap<String, &str> = BTreeMap::new();
    for rec in &ir.records {
        let rname = type_name(&rec.name);
        if let Some(prev) = seen_names.insert(rname.clone(), rec.name.as_str()) {
            return Err(format!(
                "shapes `{prev}` and `{}` both become Rust `{rname}`",
                rec.name
            ));
        }
    }
    for te in &ir.tagged_enums {
        let rname = type_name(&te.name);
        if let Some(prev) = seen_names.insert(rname.clone(), te.name.as_str()) {
            return Err(format!(
                "shapes `{prev}` and `{}` both become Rust `{rname}`",
                te.name
            ));
        }
    }
    for se in &ir.string_enums {
        let rname = type_name(&se.name);
        if let Some(prev) = seen_names.insert(rname.clone(), se.name.as_str()) {
            if prev != se.name {
                return Err(format!(
                    "types `{prev}` and `{}` both become Rust `{rname}`",
                    se.name
                ));
            }
        }
    }
    let all_type_names: BTreeSet<String> = seen_names.keys().cloned().collect();

    let mut out = String::from(
        "// @generated from app.contract; do not edit.\n\
         #![allow(dead_code, unused_imports, unused_variables, clippy::all)]\n\n",
    );

    if let Some(programs) = &ir.process_programs {
        writeln!(out, "pub const PROCESS_PROGRAMS: &[&str] = &{programs:?};").unwrap();
    }
    if let Some(id) = &ir.app_id {
        writeln!(out, "pub const APP_ID: &str = {id:?};").unwrap();
    }
    if let Some(reads) = &ir.screenshot_reads {
        writeln!(out, "pub const SCREENSHOT_READS: &str = {reads:?};").unwrap();
    }
    // 1. Declared string enums and aliases.
    for se in &ir.string_enums {
        let rname = type_name(&se.name);
        if let Some(target) = &se.alias_of {
            writeln!(out, "pub type {rname} = {};\n", type_name(target)).unwrap();
        } else {
            emit_string_enum(&mut out, &rname, se);
        }
    }

    // 2. Records and tagged enums in deterministic Rust-name order.
    for te in &ir.tagged_enums {
        emit_tagged_enum(&mut out, te)?;
    }
    for rec in &ir.records {
        emit_record(&mut out, rec, &all_type_names)?;
    }

    // 3. Export & dispatch macros.
    export::emit_export_macros(&mut out, ir, symbol)?;

    Ok(out)
}

pub(super) fn rust_type_expr(ty: &TypeRef, prefix: &str) -> String {
    match ty {
        TypeRef::Number => "::core::primitive::f64".into(),
        TypeRef::Bool => "::core::primitive::bool".into(),
        TypeRef::Unit => "()".into(),
        TypeRef::String | TypeRef::InlineStringEnum(_) => "::std::string::String".into(),
        TypeRef::StringEnum(name) | TypeRef::Record(name) | TypeRef::TaggedEnum(name) => {
            format!("{prefix}{}", type_name(name))
        }
        TypeRef::Option(inner) => {
            format!("::core::option::Option<{}>", rust_type_expr(inner, prefix))
        }
        TypeRef::List(inner) => format!("::std::vec::Vec<{}>", rust_type_expr(inner, prefix)),
    }
}

pub(super) fn inline_enum_values(ty: &TypeRef) -> Option<(&[String], bool)> {
    match ty {
        TypeRef::InlineStringEnum(vals) => Some((vals.as_slice(), false)),
        TypeRef::Option(inner) => match inner.as_ref() {
            TypeRef::InlineStringEnum(vals) => Some((vals.as_slice(), true)),
            _ => None,
        },
        _ => None,
    }
}

fn emit_string_enum(out: &mut String, rust_name: &str, decl: &StringEnumIr) {
    let variants: Vec<(String, &str)> = decl
        .values
        .iter()
        .map(|v| (variant_in(v, &decl.values), v.as_str()))
        .collect();
    let default_variant = variants
        .get(decl.default_index)
        .unwrap_or(&variants[0])
        .0
        .as_str();

    writeln!(
        out,
        "#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]\npub enum {rust_name} {{"
    )
    .unwrap();
    for (v, _) in &variants {
        writeln!(out, "    {v},").unwrap();
    }
    writeln!(out, "}}").unwrap();
    writeln!(
        out,
        "impl ::core::default::Default for {rust_name} {{\n    fn default() -> Self {{ Self::{default_variant} }}\n}}"
    )
    .unwrap();
    writeln!(out, "impl {rust_name} {{\n    pub const fn as_str(self) -> &'static ::core::primitive::str {{\n        match self {{").unwrap();
    for (v, raw) in &variants {
        writeln!(out, "            Self::{v} => {raw:?},").unwrap();
    }
    writeln!(out, "        }}\n    }}\n    pub fn from_str(s: &::core::primitive::str) -> ::core::option::Option<Self> {{\n        match s {{").unwrap();
    for (v, raw) in &variants {
        writeln!(
            out,
            "            {raw:?} => ::core::option::Option::Some(Self::{v}),"
        )
        .unwrap();
    }
    writeln!(
        out,
        "            _ => ::core::option::Option::None,\n        }}\n    }}\n}}"
    )
    .unwrap();
    writeln!(
        out,
        "impl ::exact_app::__private::ContractValue for {rust_name} {{\n    \
             fn to_value(&self) -> ::exact_app::__private::Value {{ ::exact_app::__private::Value::from(self.as_str()) }}\n    \
             fn from_value(value: &::exact_app::__private::Value) -> ::core::option::Option<Self> {{ value.text().and_then(Self::from_str) }}\n\
         }}\n\
         impl ::exact_app::json::Encode for {rust_name} {{\n    \
             fn encode(&self, out: &mut ::exact_app::json::Writer) -> ::core::result::Result<(), ::exact_app::json::Error> {{\n        \
                 out.write_str(self.as_str());\n        \
                 ::core::result::Result::Ok(())\n    \
             }}\n\
         }}\n\
         impl ::exact_app::json::Decode for {rust_name} {{\n    \
             fn decode(reader: &mut ::exact_app::json::Reader<'_>, path: &mut ::exact_app::json::Path) -> ::core::result::Result<Self, ::exact_app::json::Error> {{\n        \
                 let s = reader.read_string(path)?;\n        \
                 Self::from_str(&s).ok_or_else(|| path.error(::std::format!(\"unexpected value {{s:?}} for `{rust_name}`\")))\n    \
             }}\n\
         }}\n"
    )
    .unwrap();
}

fn zero_value_expr(ty: &TypeRef) -> String {
    match ty {
        TypeRef::Number => "::exact_app::__private::Value::Number(0.0)".into(),
        TypeRef::Bool => "::exact_app::__private::Value::Bool(false)".into(),
        TypeRef::Unit => "::exact_app::__private::Value::Unit".into(),
        TypeRef::Option(_) => {
            "::exact_app::__private::Value::Option(::core::option::Option::None)".into()
        }
        TypeRef::List(_) => "::exact_app::__private::Value::List(::std::vec::Vec::new())".into(),
        TypeRef::String => "::exact_app::__private::Value::from(\"\")".into(),
        TypeRef::InlineStringEnum(vals) => {
            let first = vals.first().map(String::as_str).unwrap_or("");
            format!("::exact_app::__private::Value::from({first:?})")
        }
        TypeRef::StringEnum(name) | TypeRef::Record(name) | TypeRef::TaggedEnum(name) => {
            let rty = type_name(name);
            format!("::exact_app::__private::ContractValue::to_value(&<{rty} as ::core::default::Default>::default())")
        }
    }
}

fn emit_tagged_enum(out: &mut String, decl: &TaggedEnumIr) -> Result<(), String> {
    let rust_name = type_name(&decl.name);
    check_variants(&decl.name, decl.variants.iter().map(|v| v.name.as_str()))?;
    for v in &decl.variants {
        check_fields(
            &format!("{}.{}", decl.name, v.name),
            v.fields.iter().map(|f| f.name.as_str()),
        )?;
    }

    writeln!(
        out,
        "#[derive(Debug, Clone, PartialEq)]\npub enum {rust_name} {{"
    )
    .unwrap();
    for v in &decl.variants {
        let rv = variant_name(&v.name);
        if v.fields.is_empty() {
            writeln!(out, "    {rv},").unwrap();
        } else {
            writeln!(out, "    {rv} {{").unwrap();
            for f in &v.fields {
                writeln!(
                    out,
                    "        {}: {},",
                    field_name(&f.name),
                    rust_type_expr(&f.ty, "")
                )
                .unwrap();
            }
            writeln!(out, "    }},").unwrap();
        }
    }
    writeln!(out, "}}").unwrap();

    if let Some(first) = decl.variants.first() {
        write!(
            out,
            "impl ::core::default::Default for {rust_name} {{\n    fn default() -> Self {{ Self::{}",
            variant_name(&first.name)
        )
        .unwrap();
        if !first.fields.is_empty() {
            out.push_str(" { ");
            for f in &first.fields {
                write!(
                    out,
                    "{}: ::core::default::Default::default(), ",
                    field_name(&f.name)
                )
                .unwrap();
            }
            out.push('}');
        }
        writeln!(out, " }}\n}}").unwrap();
    }

    let total_fields = decl.plan_field_types.len();
    writeln!(
        out,
        "impl ::exact_app::__private::ContractValue for {rust_name} {{\n    fn to_value(&self) -> ::exact_app::__private::Value {{\n        match self {{"
    )
    .unwrap();
    for v in &decl.variants {
        let rv = variant_name(&v.name);
        let mut pat = format!("Self::{rv}");
        if !v.fields.is_empty() {
            pat.push_str(" { ");
            for f in &v.fields {
                write!(pat, "{}, ", field_name(&f.name)).unwrap();
            }
            pat.push('}');
        }
        let active: BTreeMap<usize, String> = v
            .fields
            .iter()
            .map(|f| (f.plan_index, field_name(&f.name)))
            .collect();
        writeln!(
            out,
            "            {pat} => ::exact_app::__private::Value::Record(::std::vec!["
        )
        .unwrap();
        writeln!(
            out,
            "                ::exact_app::__private::Value::from({:?}),",
            v.name
        )
        .unwrap();
        for (idx, fty) in decl.plan_field_types.iter().enumerate().skip(1) {
            if let Some(rfield) = active.get(&idx) {
                writeln!(
                    out,
                    "                ::exact_app::__private::ContractValue::to_value({rfield}),"
                )
                .unwrap();
            } else {
                writeln!(out, "                {},", zero_value_expr(fty)).unwrap();
            }
        }
        writeln!(out, "            ]),").unwrap();
    }
    writeln!(
        out,
        "        }}\n    }}\n    fn from_value(value: &::exact_app::__private::Value) -> ::core::option::Option<Self> {{\n        \
             let ::exact_app::__private::Value::Record(fields) = value else {{ return ::core::option::Option::None; }};\n        \
             if fields.len() != {total_fields} {{ return ::core::option::Option::None; }}\n        \
             match fields[0].text()? {{"
    )
    .unwrap();
    for v in &decl.variants {
        let rv = variant_name(&v.name);
        if v.fields.is_empty() {
            writeln!(
                out,
                "            {:?} => ::core::option::Option::Some(Self::{rv}),",
                v.name
            )
            .unwrap();
        } else {
            writeln!(
                out,
                "            {:?} => ::core::option::Option::Some(Self::{rv} {{",
                v.name
            )
            .unwrap();
            for f in &v.fields {
                emit_value_extract(
                    out,
                    &field_name(&f.name),
                    f.plan_index,
                    &f.ty,
                    "                ",
                );
            }
            writeln!(out, "            }}),").unwrap();
        }
    }
    writeln!(
        out,
        "            _ => ::core::option::Option::None,\n        }}\n    }}\n}}"
    )
    .unwrap();

    // JSON Encode: `{"$":"Variant",...}`.
    writeln!(
        out,
        "impl ::exact_app::json::Encode for {rust_name} {{\n    fn encode(&self, out: &mut ::exact_app::json::Writer) -> ::core::result::Result<(), ::exact_app::json::Error> {{\n        match self {{"
    )
    .unwrap();
    for v in &decl.variants {
        let rv = variant_name(&v.name);
        let tag_lit = serde_json::to_string(&v.name).unwrap();
        if v.fields.is_empty() {
            writeln!(
                out,
                "            Self::{rv} => {{ out.push_raw({:?}); ::core::result::Result::Ok(()) }}",
                format!("{{\"$\":{tag_lit}}}")
            )
            .unwrap();
        } else {
            let mut pat = format!("Self::{rv} {{ ");
            for f in &v.fields {
                write!(pat, "{}, ", field_name(&f.name)).unwrap();
            }
            pat.push('}');
            writeln!(out, "            {pat} => {{").unwrap();
            writeln!(
                out,
                "                out.push_raw({:?});",
                format!("{{\"$\":{tag_lit}")
            )
            .unwrap();
            for f in &v.fields {
                let key_lit = serde_json::to_string(&f.name).unwrap();
                writeln!(
                    out,
                    "                out.push_raw({:?});\n                ::exact_app::json::Encode::encode({}, out)?;",
                    format!(",{key_lit}:"),
                    field_name(&f.name)
                )
                .unwrap();
            }
            writeln!(
                out,
                "                out.push_byte(b'}}');\n                ::core::result::Result::Ok(())\n            }}"
            )
            .unwrap();
        }
    }
    writeln!(out, "        }}\n    }}\n}}").unwrap();

    // JSON Decode.
    writeln!(
        out,
        "impl ::exact_app::json::Decode for {rust_name} {{\n    \
             fn decode(reader: &mut ::exact_app::json::Reader<'_>, path: &mut ::exact_app::json::Path) -> ::core::result::Result<Self, ::exact_app::json::Error> {{\n        \
                 if reader.peek() == ::core::option::Option::Some(b'\"') {{\n            \
                     let tag = reader.read_string(path)?;\n            \
                     return match tag.as_str() {{"
    )
    .unwrap();
    for v in &decl.variants {
        if v.fields.is_empty() {
            writeln!(
                out,
                "                {:?} => ::core::result::Result::Ok(Self::{}),",
                v.name,
                variant_name(&v.name)
            )
            .unwrap();
        }
    }
    writeln!(
        out,
        "                _ => ::core::result::Result::Err(path.error(::std::format!(\"unexpected variant {{tag:?}} for `{rust_name}`\"))),\n            \
                     }};\n        \
                 }}\n        \
                 let tag = reader.peek_variant_tag(path)?;\n        \
                 match tag.as_str() {{"
    )
    .unwrap();
    for v in &decl.variants {
        let rv = variant_name(&v.name);
        if v.fields.is_empty() {
            writeln!(
                out,
                "            {:?} => {{\n                reader.object(path, |_, r, p| r.skip(p))?;\n                ::core::result::Result::Ok(Self::{rv})\n            }}",
                v.name
            )
            .unwrap();
        } else {
            writeln!(out, "            {:?} => {{", v.name).unwrap();
            for (idx, _) in v.fields.iter().enumerate() {
                writeln!(
                    out,
                    "                let mut __f_{idx} = ::core::option::Option::None;"
                )
                .unwrap();
            }
            writeln!(
                out,
                "                reader.object(path, |key, r, p| match key {{"
            )
            .unwrap();
            writeln!(out, "                    \"$\" => r.skip(p),").unwrap();
            for (idx, f) in v.fields.iter().enumerate() {
                let slot = format!("__f_{idx}");
                let rty = rust_type_expr(&f.ty, "");
                emit_json_field_arm(out, &f.name, &slot, &f.ty, &rty, "                    ");
            }
            writeln!(
                out,
                "                    _ => r.skip(p),\n                }})?;"
            )
            .unwrap();
            writeln!(
                out,
                "                ::core::result::Result::Ok(Self::{rv} {{"
            )
            .unwrap();
            for (idx, f) in v.fields.iter().enumerate() {
                let rf = field_name(&f.name);
                let slot = format!("__f_{idx}");
                let finish = if matches!(f.ty, TypeRef::Option(_)) {
                    format!("{slot}.unwrap_or(::core::option::Option::None)")
                } else {
                    format!("{slot}.ok_or_else(|| path.missing({:?}))?", f.name)
                };
                writeln!(out, "                    {rf}: {finish},").unwrap();
            }
            writeln!(out, "                }})\n            }}").unwrap();
        }
    }
    writeln!(
        out,
        "            _ => {{\n                path.push_static(\"$\");\n                let err = path.error(::std::format!(\"unexpected variant {{tag:?}} for `{rust_name}`\"));\n                path.pop();\n                ::core::result::Result::Err(err)\n            }}\n        }}\n    }}\n}}\n"
    )
    .unwrap();
    Ok(())
}

fn emit_record(
    out: &mut String,
    rec: &RecordIr,
    all_type_names: &BTreeSet<String>,
) -> Result<(), String> {
    let rust_name = type_name(&rec.name);
    check_fields(&rec.name, rec.fields.iter().map(|f| f.name.as_str()))?;
    let fields: Vec<(&str, String, &TypeRef, String, Option<&DefaultVal>)> = rec
        .fields
        .iter()
        .map(|f| {
            (
                f.name.as_str(),
                field_name(&f.name),
                &f.ty,
                rust_type_expr(&f.ty, ""),
                f.default.as_ref(),
            )
        })
        .collect();

    if let Some(ref c) = rec.direct_return {
        writeln!(
            out,
            "#[repr(C)]\n#[derive(Debug, Clone, Copy, PartialEq, Default)]\npub struct {rust_name} {{"
        )
        .unwrap();
        for (_, rf, _, rty, _) in &fields {
            writeln!(out, "    pub {rf}: {rty},").unwrap();
        }
        writeln!(out, "}}").unwrap();
        writeln!(
            out,
            "const _: () = {{\n    assert!(::core::mem::size_of::<{rust_name}>() == {});\n    assert!(::core::mem::align_of::<{rust_name}>() == {});",
            c.size, c.align
        )
        .unwrap();
        for ((_, rf, _, _, _), (_, _, off)) in fields.iter().zip(&c.fields) {
            writeln!(
                out,
                "    assert!(::core::mem::offset_of!({rust_name}, {rf}) == {off});"
            )
            .unwrap();
        }
        writeln!(out, "}};").unwrap();
    } else {
        writeln!(
            out,
            "#[derive(Debug, Clone, PartialEq, Default)]\npub struct {rust_name} {{"
        )
        .unwrap();
        for (_, rf, _, rty, _) in &fields {
            writeln!(out, "    pub {rf}: {rty},").unwrap();
        }
        writeln!(out, "}}").unwrap();
    }

    // Flat-record table support: `{Name}Row<'a>`, `unsafe impl Row`, and `impl WriteRow`.
    if let Some(ref table) = rec.table {
        let row_name = format!("{rust_name}Row");
        if all_type_names.contains(&row_name) {
            return Err(format!(
                "shape `{row_name}` collides with generated table row type `{row_name}` for `{}`; rename one in app.contract.",
                rec.name
            ));
        }
        writeln!(
            out,
            "#[derive(Clone, Copy)]\npub struct {row_name}<'a> {{ bytes: &'a [::core::primitive::u8], pool: &'a [::core::primitive::u8] }}\nimpl<'a> {row_name}<'a> {{"
        )
        .unwrap();
        for col in &table.columns {
            let rf = field_name(&col.name);
            let off = col.offset;
            let (ret_ty, read_expr) = match col.kind {
                ColKind::F64 => (
                    "::core::primitive::f64".to_owned(),
                    format!("::exact_app::slab::read_f64(self.bytes, {off})"),
                ),
                ColKind::Bool => (
                    "::core::primitive::bool".to_owned(),
                    format!("::exact_app::slab::read_bool(self.bytes, {off})"),
                ),
                ColKind::Str => match &col.string_enum {
                    Some(en) => {
                        let ren = type_name(en);
                        (
                            ren.clone(),
                            format!(
                                "{ren}::from_str(unsafe {{ ::exact_app::slab::read_str(self.bytes, self.pool, {off}) }}).unwrap_or_default()"
                            ),
                        )
                    }
                    None => (
                        "&'a ::core::primitive::str".to_owned(),
                        format!(
                            "unsafe {{ ::exact_app::slab::read_str(self.bytes, self.pool, {off}) }}"
                        ),
                    ),
                },
                ColKind::I64 | ColKind::U32 | ColKind::Unit => unreachable!(),
            };
            if col.nullable {
                writeln!(
                    out,
                    "    #[inline] pub fn {rf}(&self) -> ::core::option::Option<{ret_ty}> {{ if ::exact_app::slab::is_null(self.bytes, {}) {{ ::core::option::Option::None }} else {{ ::core::option::Option::Some({read_expr}) }} }}",
                    col.field_index
                )
                .unwrap();
            } else {
                writeln!(
                    out,
                    "    #[inline] pub fn {rf}(&self) -> {ret_ty} {{ {read_expr} }}"
                )
                .unwrap();
            }
        }
        writeln!(out, "}}").unwrap();

        writeln!(
            out,
            "unsafe impl ::exact_app::slab::Row for {rust_name} {{\n    \
                 const NAME: &'static ::core::primitive::str = {:?};\n    \
                 const SCHEMA_ID: ::core::primitive::u64 = 0x{:016x};\n    \
                 const ROW_STRIDE: ::core::primitive::usize = {};\n    \
                 const HAS_NULL_MASK: ::core::primitive::bool = {};\n    \
                 type Ref<'a> = {row_name}<'a>;\n    \
                 #[inline] unsafe fn row<'a>(bytes: &'a [::core::primitive::u8], pool: &'a [::core::primitive::u8]) -> Self::Ref<'a> {{ {row_name} {{ bytes, pool }} }}\n    \
                 fn to_owned(row: Self::Ref<'_>) -> Self {{\n        Self {{",
            rec.name, table.schema_id, table.stride, table.has_null_mask
        )
        .unwrap();
        for col in &table.columns {
            let rf = field_name(&col.name);
            let owned_expr = match (col.kind, col.nullable, col.string_enum.as_deref()) {
                (ColKind::Str, false, None) => {
                    format!("::std::borrow::ToOwned::to_owned(row.{rf}())")
                }
                (ColKind::Str, true, None) => {
                    format!("row.{rf}().map(::std::borrow::ToOwned::to_owned)")
                }
                _ => format!("row.{rf}()"),
            };
            writeln!(out, "            {rf}: {owned_expr},").unwrap();
        }
        writeln!(out, "        }}\n    }}").unwrap();
        writeln!(
            out,
            "    fn str_bytes(&self) -> ::core::primitive::usize {{"
        )
        .unwrap();
        let mut str_terms = Vec::new();
        for col in &table.columns {
            if col.kind != ColKind::Str {
                continue;
            }
            let rf = field_name(&col.name);
            let term = match (col.nullable, col.string_enum.is_some()) {
                (false, false) => format!("self.{rf}.len()"),
                (false, true) => format!("self.{rf}.as_str().len()"),
                (true, false) => format!("self.{rf}.as_deref().map_or(0, str::len)"),
                (true, true) => format!("self.{rf}.map_or(0, |v| v.as_str().len())"),
            };
            str_terms.push(term);
        }
        if str_terms.is_empty() {
            writeln!(out, "        0").unwrap();
        } else {
            writeln!(out, "        {}", str_terms.join(" + ")).unwrap();
        }
        writeln!(
            out,
            "    }}\n    fn write_row<S: ::exact_app::slab::RowSink>(&self, sink: &mut S) -> ::core::result::Result<(), &'static ::core::primitive::str> {{"
        )
        .unwrap();
        for col in &table.columns {
            let rf = field_name(&col.name);
            let off = col.offset;
            let idx = col.field_index;
            match (col.kind, col.nullable) {
                (ColKind::F64, false) => {
                    writeln!(out, "        sink.write_f64({off}, self.{rf})?;").unwrap();
                }
                (ColKind::F64, true) => {
                    writeln!(
                        out,
                        "        match self.{rf} {{ ::core::option::Option::Some(v) => sink.write_f64({off}, v)?, ::core::option::Option::None => sink.write_null({idx}) }}"
                    )
                    .unwrap();
                }
                (ColKind::Bool, false) => {
                    writeln!(out, "        sink.write_bool({off}, self.{rf});").unwrap();
                }
                (ColKind::Bool, true) => {
                    writeln!(
                        out,
                        "        match self.{rf} {{ ::core::option::Option::Some(v) => sink.write_bool({off}, v), ::core::option::Option::None => sink.write_null({idx}) }}"
                    )
                    .unwrap();
                }
                (ColKind::Str, false) => {
                    writeln!(out, "        sink.write_str({off}, self.{rf}.as_str())?;").unwrap();
                }
                (ColKind::Str, true) => {
                    if col.string_enum.is_some() {
                        writeln!(
                            out,
                            "        match self.{rf} {{ ::core::option::Option::Some(v) => sink.write_str({off}, v.as_str())?, ::core::option::Option::None => sink.write_null({idx}) }}"
                        )
                        .unwrap();
                    } else {
                        writeln!(
                            out,
                            "        match self.{rf}.as_deref() {{ ::core::option::Option::Some(v) => sink.write_str({off}, v)?, ::core::option::Option::None => sink.write_null({idx}) }}"
                        )
                        .unwrap();
                    }
                }
                (ColKind::I64 | ColKind::U32 | ColKind::Unit, _) => {
                    unreachable!("non-app flat column kind filtered by flat_record_layout")
                }
            }
        }
        writeln!(out, "        ::core::result::Result::Ok(())\n    }}\n}}").unwrap();
    }

    // ContractValue impl.
    writeln!(
        out,
        "impl ::exact_app::__private::ContractValue for {rust_name} {{\n    fn to_value(&self) -> ::exact_app::__private::Value {{\n        ::exact_app::__private::Value::Record(::std::vec!["
    )
    .unwrap();
    for (_, rf, _, _, _) in &fields {
        writeln!(
            out,
            "            ::exact_app::__private::ContractValue::to_value(&self.{rf}),"
        )
        .unwrap();
    }
    writeln!(
        out,
        "        ])\n    }}\n    fn from_value(value: &::exact_app::__private::Value) -> ::core::option::Option<Self> {{\n        \
             let ::exact_app::__private::Value::Record(fields) = value else {{ return ::core::option::Option::None; }};\n        \
             if fields.len() != {} {{ return ::core::option::Option::None; }}\n        \
             ::core::option::Option::Some(Self {{",
        fields.len()
    )
    .unwrap();
    for (idx, (_, rf, fty, _, _)) in fields.iter().enumerate() {
        emit_value_extract(out, rf, idx, fty, "            ");
    }
    writeln!(out, "        }})\n    }}\n}}").unwrap();

    // JSON Encode impl.
    writeln!(
        out,
        "impl ::exact_app::json::Encode for {rust_name} {{\n    fn encode(&self, out: &mut ::exact_app::json::Writer) -> ::core::result::Result<(), ::exact_app::json::Error> {{\n        out.push_byte(b'{{');"
    )
    .unwrap();
    for (idx, (raw, rf, _, _, _)) in fields.iter().enumerate() {
        let escaped = serde_json::to_string(raw).unwrap();
        let sep = if idx == 0 { "" } else { "," };
        writeln!(
            out,
            "        out.push_raw({:?});\n        ::exact_app::json::Encode::encode(&self.{rf}, out)?;",
            format!("{sep}{escaped}:")
        )
        .unwrap();
    }
    writeln!(
        out,
        "        out.push_byte(b'}}');\n        ::core::result::Result::Ok(())\n    }}\n}}"
    )
    .unwrap();

    // JSON Decode impl.
    writeln!(
        out,
        "impl ::exact_app::json::Decode for {rust_name} {{\n    fn decode(reader: &mut ::exact_app::json::Reader<'_>, path: &mut ::exact_app::json::Path) -> ::core::result::Result<Self, ::exact_app::json::Error> {{"
    )
    .unwrap();
    for idx in 0..fields.len() {
        writeln!(
            out,
            "        let mut __f_{idx} = ::core::option::Option::None;"
        )
        .unwrap();
    }
    writeln!(out, "        reader.object(path, |key, r, p| match key {{").unwrap();
    for (idx, (raw, _, fty, rty, _)) in fields.iter().enumerate() {
        let slot = format!("__f_{idx}");
        emit_json_field_arm(out, raw, &slot, fty, rty, "            ");
    }
    writeln!(out, "            _ => r.skip(p),\n        }})?;").unwrap();
    writeln!(out, "        ::core::result::Result::Ok(Self {{").unwrap();
    for (idx, (raw, rf, fty, _, def)) in fields.iter().enumerate() {
        let slot = format!("__f_{idx}");
        let finish = if let Some(d) = def {
            format!("{slot}.unwrap_or_else(|| {})", default_expr(d))
        } else if matches!(fty, TypeRef::Option(_)) {
            format!("{slot}.unwrap_or(::core::option::Option::None)")
        } else {
            format!("{slot}.ok_or_else(|| path.missing({raw:?}))?")
        };
        writeln!(out, "            {rf}: {finish},").unwrap();
    }
    writeln!(out, "        }})\n    }}\n}}\n").unwrap();
    Ok(())
}

fn emit_value_extract(out: &mut String, rfield: &str, idx: usize, fty: &TypeRef, indent: &str) {
    if let Some((allowed, optional)) = inline_enum_values(fty) {
        if optional {
            writeln!(
                out,
                "{indent}{rfield}: {{ let v: ::core::option::Option<::std::string::String> = ::exact_app::__private::ContractValue::from_value(&fields[{idx}])?; if let ::core::option::Option::Some(ref s) = v {{ if !{allowed:?}.contains(&s.as_str()) {{ return ::core::option::Option::None; }} }} v }},"
            )
            .unwrap();
        } else {
            writeln!(
                out,
                "{indent}{rfield}: {{ let s: ::std::string::String = ::exact_app::__private::ContractValue::from_value(&fields[{idx}])?; if !{allowed:?}.contains(&s.as_str()) {{ return ::core::option::Option::None; }} s }},"
            )
            .unwrap();
        }
    } else {
        writeln!(
            out,
            "{indent}{rfield}: ::exact_app::__private::ContractValue::from_value(&fields[{idx}])?,"
        )
        .unwrap();
    }
}

fn emit_json_field_arm(
    out: &mut String,
    raw_key: &str,
    rfield: &str,
    fty: &TypeRef,
    rty: &str,
    indent: &str,
) {
    if let Some((allowed, optional)) = inline_enum_values(fty) {
        if optional {
            writeln!(
                out,
                "{indent}{raw_key:?} => {{ p.push_static({raw_key:?}); let v = <::core::option::Option<::std::string::String> as ::exact_app::json::Decode>::decode(r, p); let v = match v {{ ::core::result::Result::Ok(::core::option::Option::Some(s)) => match p.check_member(&s, &{allowed:?}) {{ ::core::result::Result::Ok(()) => ::core::result::Result::Ok(::core::option::Option::Some(s)), ::core::result::Result::Err(e) => ::core::result::Result::Err(e) }}, other => other }}; p.pop(); {rfield} = ::core::option::Option::Some(v?); ::core::result::Result::Ok(()) }}"
            )
            .unwrap();
        } else {
            writeln!(
                out,
                "{indent}{raw_key:?} => {{ p.push_static({raw_key:?}); let v = <::std::string::String as ::exact_app::json::Decode>::decode(r, p); let v = match v {{ ::core::result::Result::Ok(s) => match p.check_member(&s, &{allowed:?}) {{ ::core::result::Result::Ok(()) => ::core::result::Result::Ok(s), ::core::result::Result::Err(e) => ::core::result::Result::Err(e) }}, err => err }}; p.pop(); {rfield} = ::core::option::Option::Some(v?); ::core::result::Result::Ok(()) }}"
            )
            .unwrap();
        }
    } else {
        writeln!(
            out,
            "{indent}{raw_key:?} => {{ {rfield} = ::core::option::Option::Some(r.field::<{rty}>(p, {raw_key:?})?); ::core::result::Result::Ok(()) }}"
        )
        .unwrap();
    }
}

fn default_expr(val: &DefaultVal) -> String {
    match val {
        DefaultVal::Bool(b) => b.to_string(),
        DefaultVal::Number(n) => format!("{n:?}_f64"),
        DefaultVal::String(s) => format!("::std::string::String::from({s:?})"),
        DefaultVal::StringEnum { enum_name, value } => {
            format!(
                "{}::from_str({value:?}).unwrap_or_default()",
                type_name(enum_name)
            )
        }
        DefaultVal::EmptyList => "::std::vec::Vec::new()".into(),
        DefaultVal::None => "::core::option::Option::None".into(),
        DefaultVal::Some(inner) => format!("::core::option::Option::Some({})", default_expr(inner)),
    }
}
