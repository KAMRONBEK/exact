//! Rust's side of the data seam, derived from the plan's types as
//! `typescript` derives TypeScript's (LLP 1054.000 R4): a data crate builds
//! its records from these structs, so a field's position is the compiler's,
//! not a comment's. Two same-typed fields swapped in a hand-written
//! `Value::record` pass the runner's shape check; a named field cannot swap.

pub(crate) use exact_library_build::rust_naming::{
    binding_name, check_fields, field_name, reach, rust_type, type_name,
};
use exact_plan::{Plan, TypeKind, TypesId};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::path::Path;

/// Compile the data seam's plan and its generated call-record names. The names
/// stay beside the plan: its module signatures do not distinguish authored
/// option types from generated platform-word records with the same spelling.
/// Like `contract rust`, this does not check GPU surface arguments.
pub fn compile_path_for_rust(
    path: &Path,
) -> Result<(Plan, BTreeSet<String>), Vec<crate::CompileError>> {
    compile_with(path, |_, _, _| {})
}

pub(crate) fn compile_with(
    path: &Path,
    loaded: impl FnOnce(&Path, &contract_syntax::File, &crate::sources::Sources),
) -> Result<(Plan, BTreeSet<String>), Vec<crate::CompileError>> {
    let src = crate::read_source(path)?;
    let app_root = crate::app_root(path)?;
    let (file, sources) = crate::sources::load(path, &src, &app_root)?;
    loaded(&app_root, &file, &sources);
    let call_records = file
        .modules
        .iter()
        .flat_map(crate::modules::records)
        .map(|shape| shape.name)
        .collect();
    let (plan, _) = crate::compile_loaded(
        path,
        &app_root,
        file,
        sources,
        contract_lower::CaptureSites::None,
        false,
        contract_lower::Profile::Web,
        None,
    )?;
    Ok((plan, call_records))
}

/// Crate providing `Value` for generated `ContractValue` impls (`LLP 1260.000`).
/// `exact_data_seam::Value` re-exports `exact_plan::Value`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueCrate {
    /// Emit `::exact_data_seam::Value`.
    DataSeam,
    /// Emit `::exact_plan::Value`.
    Plan,
}

impl ValueCrate {
    fn path(self) -> &'static str {
        match self {
            Self::DataSeam => "::exact_data_seam::Value",
            Self::Plan => "::exact_plan::Value",
        }
    }
}

/// Codegen options for [`rust_with_options`] (`LLP 1260.000`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RustOptions {
    /// Crate path for `Value` in generated `ContractValue` impls.
    pub value_crate: ValueCrate,
    /// Emit `ContractValue` + `From`/`TryFrom` conversions.
    pub emit_value: bool,
    /// Emit typed `Sources` trait and `dispatch_source` adapter.
    pub emit_sources: bool,
    /// Emit zero-dependency `ContractJson::write_json` impls.
    pub emit_json: bool,
}

impl Default for RustOptions {
    fn default() -> Self {
        Self {
            value_crate: ValueCrate::DataSeam,
            emit_value: true,
            emit_sources: false,
            emit_json: false,
        }
    }
}

/// Generate Rust structs for authored Contract shapes, data source signatures,
/// and the records their fields reach. Each has `From<&T> for Value` and
/// `TryFrom<&Value> for T` in the declared field order.
/// A build-time artifact: a data crate's `build.rs`
/// writes it into `OUT_DIR` and `include!`s it; it is never committed.
/// Pass the call-record names from [`compile_path_for_rust`], or an empty set
/// for a plan from [`crate::compile`], which cannot import native modules.
pub fn rust(plan: &Plan, call_records: &BTreeSet<String>) -> Result<String, String> {
    rust_with_options(plan, call_records, &RustOptions::default())
}

/// Generate zero-external-dependency Rust structs + `ContractJson::write_json` for game HUDs
/// (`LLP 1260.000`, `P9`). Requires neither `exact_plan` nor `serde`.
pub fn rust_json(plan: &Plan, call_records: &BTreeSet<String>) -> Result<String, String> {
    rust_with_options(
        plan,
        call_records,
        &RustOptions {
            value_crate: ValueCrate::Plan,
            emit_value: false,
            emit_sources: false,
            emit_json: true,
        },
    )
}

/// Generate Rust bindings according to `opts` (`LLP 1260.000`).
pub fn rust_with_options(
    plan: &Plan,
    call_records: &BTreeSet<String>,
    opts: &RustOptions,
) -> Result<String, String> {
    if opts.emit_sources && !opts.emit_value {
        return Err("emit_sources requires emit_value".into());
    }
    plan.redecode()
        .map_err(|e| format!("invalid plan: {e:?}"))?;
    // One struct per shape name; the plan may hold a shape more than once.
    let mut named = BTreeMap::new();
    for (i, row) in plan.types.iter().enumerate() {
        let name = plan.str(row.name);
        if row.kind == TypeKind::Record && binding_name(name) && !call_records.contains(name) {
            reach(plan, TypesId(i as u32), &mut named)?;
        }
    }
    let app_sources: Vec<_> = plan.app_sources().collect();
    for row in &app_sources {
        reach(plan, row.ty, &mut named)?;
        for param in row.params.iter() {
            reach(plan, plan.source_params[param.0 as usize].ty, &mut named)?;
        }
    }
    let emit_sources = opts.emit_sources && !app_sources.is_empty();
    let emit_bytes = emit_sources && opts.value_crate == ValueCrate::Plan;
    let mut reserved = Vec::new();
    if opts.emit_value {
        reserved.push("ContractValue");
    }
    if emit_sources {
        reserved.push("Sources");
        reserved.push("dispatch_source");
        if emit_bytes {
            reserved.extend(["SourceError", "dispatch_value", "dispatch_source_bytes"]);
        }
    }
    if opts.emit_json {
        reserved.push("ContractJson");
    }
    for &item in &reserved {
        if let Some(ty) = named.get(item) {
            let name = plan.str(plan.types[ty.0 as usize].name);
            return Err(format!(
                "shape `{name}` takes the name of the generated item `{item}`; rename the shape"
            ));
        }
    }
    let ty = |i: TypesId| -> Result<String, String> { rust_type(plan, i) };
    let v = opts.value_crate.path();
    let mut out = String::from(
        "// @generated by `contract rust` from Contract shapes; do not edit.\n\
         // Declaration order is the record's field order.\n",
    );
    if opts.emit_value {
        write!(
            out,
            "\n/// A value the data seam carries, with its conversion both ways.\n\
             pub trait ContractValue: ::core::marker::Sized {{\n    \
                 fn to_value(&self) -> {v};\n    \
                 fn from_value(value: &{v}) -> ::core::option::Option<Self>;\n\
             }}\n\
             impl ContractValue for ::core::primitive::f64 {{\n    \
                 fn to_value(&self) -> {v} {{ {v}::Number(*self) }}\n    \
                 fn from_value(value: &{v}) -> ::core::option::Option<Self> {{ value.as_number() }}\n\
             }}\n\
             impl ContractValue for ::core::primitive::bool {{\n    \
                 fn to_value(&self) -> {v} {{ {v}::Bool(*self) }}\n    \
                 fn from_value(value: &{v}) -> ::core::option::Option<Self> {{ value.as_bool() }}\n\
             }}\n\
             impl ContractValue for ::std::string::String {{\n    \
                 fn to_value(&self) -> {v} {{ {v}::str(self) }}\n    \
                 fn from_value(value: &{v}) -> ::core::option::Option<Self> {{ value.as_str().map(::std::string::ToString::to_string) }}\n\
             }}\n\
             impl ContractValue for () {{\n    \
                 fn to_value(&self) -> {v} {{ {v}::Unit }}\n    \
                 fn from_value(value: &{v}) -> ::core::option::Option<Self> {{ matches!(value, {v}::Unit).then_some(()) }}\n\
             }}\n\
             impl<T: ContractValue> ContractValue for ::core::option::Option<T> {{\n    \
                 fn to_value(&self) -> {v} {{\n        \
                     self.as_ref().map_or({v}::Option(None), |v| {v}::some(v.to_value()))\n    \
                 }}\n    \
                 fn from_value(value: &{v}) -> ::core::option::Option<Self> {{\n        \
                     match value {{\n            \
                         {v}::Option(None) => Some(None),\n            \
                         {v}::Option(Some(v)) => T::from_value(v).map(Some),\n            \
                         _ => None,\n        \
                     }}\n    \
                 }}\n\
             }}\n\
             impl<T: ContractValue> ContractValue for ::std::vec::Vec<T> {{\n    \
                 fn to_value(&self) -> {v} {{ {v}::list(self.iter().map(T::to_value).collect()) }}\n    \
                 fn from_value(value: &{v}) -> ::core::option::Option<Self> {{\n        \
                     match value {{\n            \
                         {v}::List(items) => items.iter().map(T::from_value).collect(),\n            \
                         _ => None,\n        \
                     }}\n    \
                 }}\n\
             }}\n"
        )
        .unwrap();
    }
    if opts.emit_json {
        emit_json_prelude(&mut out);
    }
    for (name, &i) in &named {
        let row = &plan.types[i.0 as usize];
        let shape = plan.str(row.name);
        let fields = &plan.fields
            [row.fields.start as usize..row.fields.start as usize + row.fields.len as usize];
        check_fields(shape, fields.iter().map(|f| plan.str(f.name)))?;
        writeln!(out, "\n/// Contract `shape {shape}`.").unwrap();
        writeln!(
            out,
            "#[derive(Debug, Clone, PartialEq, Default)]\npub struct {name} {{"
        )
        .unwrap();
        for f in fields {
            writeln!(
                out,
                "    pub {}: {},",
                field_name(plan.str(f.name)),
                ty(f.ty)?
            )
            .unwrap();
        }
        out.push_str("}\n");
        if opts.emit_value {
            writeln!(out, "impl ContractValue for {name} {{").unwrap();
            writeln!(
                out,
                "    fn to_value(&self) -> {v} {{\n        {v}::Record(["
            )
            .unwrap();
            for f in fields {
                writeln!(
                    out,
                    "            self.{}.to_value(),",
                    field_name(plan.str(f.name))
                )
                .unwrap();
            }
            out.push_str("        ].into())\n    }\n");
            writeln!(
                out,
                "    fn from_value(value: &{v}) -> ::core::option::Option<Self> {{"
            )
            .unwrap();
            writeln!(
                out,
                "        let {v}::Record(fields) = value else {{ return None }};\n        \
                 if fields.len() != {} {{ return None; }}",
                fields.len()
            )
            .unwrap();
            // A fallible struct initializer needs a cleanup path for each prefix
            // of initialized fields. Locals let Rust share those paths on wide records.
            for k in 0..fields.len() {
                writeln!(
                    out,
                    "        let field{k} = ContractValue::from_value(&fields[{k}])?;"
                )
                .unwrap();
            }
            out.push_str("        Some(Self {\n");
            for (k, f) in fields.iter().enumerate() {
                writeln!(
                    out,
                    "            {}: field{k},",
                    field_name(plan.str(f.name))
                )
                .unwrap();
            }
            out.push_str("        })\n    }\n}\n");
            writeln!(
                out,
                "impl ::core::convert::From<&{name}> for {v} {{\n    \
                     fn from(v: &{name}) -> Self {{ v.to_value() }}\n\
                 }}\n\
                 impl ::core::convert::TryFrom<&{v}> for {name} {{\n    \
                     type Error = &'static ::core::primitive::str;\n    \
                     fn try_from(v: &{v}) -> ::core::result::Result<Self, Self::Error> {{\n        \
                         Self::from_value(v).ok_or(\"not a {name}\")\n    \
                     }}\n\
                 }}"
            )
            .unwrap();
        }
        if emit_bytes {
            writeln!(
                out,
                "impl ::exact_plan::value::EncodeValue for {name} {{\n    \
                    fn write_value(&self, out: &mut ::std::vec::Vec<::core::primitive::u8>) {{\n        \
                        ::exact_plan::value::record_header({}, out);",
                fields.len()
            )
            .unwrap();
            for field in fields {
                writeln!(
                    out,
                    "        ::exact_plan::value::EncodeValue::write_value(&self.{}, out);",
                    field_name(plan.str(field.name))
                )
                .unwrap();
            }
            out.push_str("    }\n}\n");
        }
        if opts.emit_json {
            writeln!(out, "impl ContractJson for {name} {{").unwrap();
            out.push_str(
                "    fn write_json(&self, out: &mut impl ::core::fmt::Write) -> ::core::fmt::Result {\n        out.write_str(\"{\")?;\n",
            );
            for (k, f) in fields.iter().enumerate() {
                let raw = plan.str(f.name);
                let escaped = serde_json::to_string(raw).unwrap();
                let sep = if k == 0 { "" } else { "," };
                writeln!(
                    out,
                    "        out.write_str({:?})?;\n        ContractJson::write_json(&self.{}, out)?;",
                    format!("{sep}{escaped}:"),
                    field_name(raw)
                )
                .unwrap();
            }
            out.push_str("        out.write_str(\"}\")\n    }\n}\n");
        }
    }
    if emit_sources {
        emit_sources_trait(plan, &app_sources, v, emit_bytes, &mut out)?;
    }
    Ok(out)
}

fn emit_json_prelude(out: &mut String) {
    out.push_str(
        "\n/// Write-only zero-dependency JSON encoder for Contract HUD records (`LLP 1260.000`).\n\
         /// On `Err` (e.g. non-finite `f64`), callers must discard the partially written buffer.\n\
         pub trait ContractJson {\n    \
             fn write_json(&self, out: &mut impl ::core::fmt::Write) -> ::core::fmt::Result;\n\
         }\n\
         fn write_json_str(s: &::core::primitive::str, out: &mut impl ::core::fmt::Write) -> ::core::fmt::Result {\n    \
             out.write_str(\"\\\"\")?;\n    \
             for ch in s.chars() {\n        \
                 match ch {\n            \
                     '\"' => out.write_str(\"\\\\\\\"\")?,\n            \
                     '\\\\' => out.write_str(\"\\\\\\\\\")?,\n            \
                     '\\x08' => out.write_str(\"\\\\b\")?,\n            \
                     '\\x0c' => out.write_str(\"\\\\f\")?,\n            \
                     '\\n' => out.write_str(\"\\\\n\")?,\n            \
                     '\\r' => out.write_str(\"\\\\r\")?,\n            \
                     '\\t' => out.write_str(\"\\\\t\")?,\n            \
                     c if (c as ::core::primitive::u32) < 0x20 => {\n                \
                         ::core::write!(out, \"\\\\u{:04x}\", c as ::core::primitive::u32)?;\n            \
                     }\n            \
                     '\\u{2028}' => out.write_str(\"\\\\u2028\")?,\n            \
                     '\\u{2029}' => out.write_str(\"\\\\u2029\")?,\n            \
                     c => out.write_char(c)?,\n        \
                 }\n    \
             }\n    \
             out.write_str(\"\\\"\")\n\
         }\n\
         impl ContractJson for ::core::primitive::f64 {\n    \
             fn write_json(&self, out: &mut impl ::core::fmt::Write) -> ::core::fmt::Result {\n        \
                 if !self.is_finite() { return ::core::result::Result::Err(::core::fmt::Error); }\n        \
                 ::core::write!(out, \"{}\", self)\n    \
             }\n\
         }\n\
         impl ContractJson for ::core::primitive::bool {\n    \
             fn write_json(&self, out: &mut impl ::core::fmt::Write) -> ::core::fmt::Result {\n        \
                 out.write_str(if *self { \"true\" } else { \"false\" })\n    \
             }\n\
         }\n\
         impl ContractJson for ::core::primitive::str {\n    \
             fn write_json(&self, out: &mut impl ::core::fmt::Write) -> ::core::fmt::Result {\n        \
                 write_json_str(self, out)\n    \
             }\n\
         }\n\
         impl ContractJson for ::std::string::String {\n    \
             fn write_json(&self, out: &mut impl ::core::fmt::Write) -> ::core::fmt::Result {\n        \
                 write_json_str(self.as_str(), out)\n    \
             }\n\
         }\n\
         impl ContractJson for () {\n    \
             fn write_json(&self, out: &mut impl ::core::fmt::Write) -> ::core::fmt::Result {\n        \
                 out.write_str(\"null\")\n    \
             }\n\
         }\n\
         impl<T: ContractJson> ContractJson for ::core::option::Option<T> {\n    \
             fn write_json(&self, out: &mut impl ::core::fmt::Write) -> ::core::fmt::Result {\n        \
                 match self {\n            \
                     Some(v) => v.write_json(out),\n            \
                     None => out.write_str(\"null\"),\n        \
                 }\n    \
             }\n\
         }\n\
         impl<T: ContractJson> ContractJson for ::std::vec::Vec<T> {\n    \
             fn write_json(&self, out: &mut impl ::core::fmt::Write) -> ::core::fmt::Result {\n        \
                 out.write_str(\"[\")?;\n        \
                 for (i, item) in self.iter().enumerate() {\n            \
                     if i != 0 { out.write_str(\",\")?; }\n            \
                     item.write_json(out)?;\n        \
                 }\n        \
                 out.write_str(\"]\")\n    \
             }\n\
         }\n",
    );
}

fn emit_sources_trait(
    plan: &Plan,
    sources: &[&exact_plan::SourcesRow],
    v: &str,
    emit_bytes: bool,
    out: &mut String,
) -> Result<(), String> {
    check_fields("Sources", sources.iter().map(|s| plan.str(s.name)))?;
    out.push_str("\n/// Typed dispatch interface for app-owned Contract sources (`LLP 1260.000`).\npub trait Sources {\n");
    for row in sources {
        let mname = field_name(plan.str(row.name));
        let ret = rust_type(plan, row.ty)?;
        write!(out, "    fn {mname}(&mut self").unwrap();
        for (idx, param) in row.params.iter().enumerate() {
            let pty = rust_type(plan, plan.source_params[param.0 as usize].ty)?;
            write!(out, ", arg{idx}: {pty}").unwrap();
        }
        writeln!(
            out,
            ") -> ::core::result::Result<{ret}, ::std::string::String>;"
        )
        .unwrap();
    }
    out.push_str("}\n");
    if emit_bytes {
        out.push_str(
            r#"
#[derive(Debug, PartialEq)]
pub enum SourceError {
    UnknownSource(::std::string::String),
    BadArguments(::std::string::String),
    Unavailable(::std::string::String),
}

pub fn dispatch_source<S: Sources>(
    sources: &mut S,
    name: &::core::primitive::str,
    args: &[::exact_plan::Value],
) -> ::core::result::Result<::exact_plan::Value, ::std::string::String> {
    dispatch_value(sources, name, args).map_err(|error| match error {
        SourceError::UnknownSource(s) => ::std::format!("unknown source `{s}`"),
        SourceError::BadArguments(s) | SourceError::Unavailable(s) => s,
    })
}
"#,
        );
    }
    emit_dispatch(plan, sources, v, emit_bytes, false, out)?;
    if emit_bytes {
        emit_dispatch(plan, sources, v, true, true, out)?;
    }
    Ok(())
}

fn emit_dispatch(
    plan: &Plan,
    sources: &[&exact_plan::SourcesRow],
    v: &str,
    typed: bool,
    bytes: bool,
    out: &mut String,
) -> Result<(), String> {
    let (function, result, convert) = if bytes {
        (
            "dispatch_source_bytes",
            "::std::vec::Vec<::core::primitive::u8>",
            "::exact_plan::value::EncodeValue::value_bytes",
        )
    } else {
        (
            if typed {
                "dispatch_value"
            } else {
                "dispatch_source"
            },
            v,
            "ContractValue::to_value",
        )
    };
    let (error, bad, failed, unknown) = if typed {
        (
            "SourceError",
            "SourceError::BadArguments",
            ".map_err(SourceError::Unavailable)",
            "SourceError::UnknownSource(other.into())",
        )
    } else {
        (
            "::std::string::String",
            "::core::convert::identity",
            "",
            "::std::format!(\"unknown source `{other}`\")",
        )
    };
    writeln!(
        out,
        "pub fn {function}<S: Sources>(\n    \
             sources: &mut S,\n    \
             name: &::core::primitive::str,\n    \
             args: &[{v}],\n\
         ) -> ::core::result::Result<{result}, {error}> {{\n    \
             match name {{"
    )
    .unwrap();
    for row in sources {
        let raw = plan.str(row.name);
        let mname = field_name(raw);
        let arity = row.params.len as usize;
        writeln!(out, "        {raw:?} => {{").unwrap();
        writeln!(
            out,
            "            if args.len() != {arity} {{\n                \
                 return ::core::result::Result::Err({bad}(::std::format!(\"source `{raw}` expects {arity} args, got {{}}\", args.len())));\n            \
             }}"
        )
        .unwrap();
        for (idx, param) in row.params.iter().enumerate() {
            let pty = rust_type(plan, plan.source_params[param.0 as usize].ty)?;
            writeln!(
                out,
                "            let arg{idx}: {pty} = ContractValue::from_value(&args[{idx}])\n                \
                 .ok_or_else(|| {bad}(::std::string::String::from(\"source `{raw}` arg {idx} type mismatch\")))?;"
            )
            .unwrap();
        }
        write!(out, "            let answer = sources.{mname}(").unwrap();
        for idx in 0..arity {
            if idx != 0 {
                out.push_str(", ");
            }
            write!(out, "arg{idx}").unwrap();
        }
        writeln!(
            out,
            "){failed}?;\n            ::core::result::Result::Ok({convert}(&answer))\n        }}"
        )
        .unwrap();
    }
    writeln!(
        out,
        "        other => ::core::result::Result::Err({unknown}),\n    }}\n}}"
    )
    .unwrap();
    Ok(())
}

/// Compiles the whole Contract and optional host-selected plan needed to generate `exact_types`
/// for `app.rs` (`LLP 1279.000` D2). When `host_plan` is supplied and the Contract has no
/// platform-conditioned arms pruned for `target`, reuses `host_plan` directly without recompiling.
pub fn app_code_plans(
    app: &Path,
    host_plan: Option<&Plan>,
    target: Option<&str>,
) -> Result<exact_library_build::ContractPlans, String> {
    let path = app.join("app.contract");
    let format_errs = |errs: Vec<crate::CompileError>| {
        errs.into_iter()
            .map(|e| e.to_string())
            .collect::<Vec<_>>()
            .join("\n")
    };
    let src = crate::read_source(&path).map_err(|e| e.to_string())?;
    let app_root = crate::app_root(&path).map_err(format_errs)?;
    let watch_target = target == Some("watchos");
    let mut cx = crate::cx::CompileCx::empty();
    // `app.contract` is the main app; platform-conditioned `by platform` imports do not target
    // `watchos`, whose entry is `watch.contract`.
    cx.page_target = (!watch_target).then(|| target.map(str::to_owned)).flatten();
    let (file, mut sources) =
        crate::sources::load_in(&mut cx, &path, &src, &app_root).map_err(format_errs)?;
    let mut contract_files = sources.paths().to_vec();
    let call_records = file
        .modules
        .iter()
        .flat_map(crate::modules::records)
        .map(|shape| shape.name)
        .collect();
    let string_enums = file
        .names
        .vnext()
        .map(|v| {
            v.enum_vocabs
                .iter()
                .map(|(name, vocab)| exact_library_build::StringEnumDecl {
                    name: name.clone(),
                    values: vocab.values.clone(),
                    default: vocab.default.clone(),
                })
                .collect()
        })
        .unwrap_or_default();
    let tagged_enums = file
        .enums
        .iter()
        .map(|decl| exact_library_build::TaggedEnumDecl {
            name: decl.name.clone(),
            variants: decl
                .variants
                .iter()
                .map(|v| exact_library_build::TaggedVariantDecl {
                    name: v.name.clone(),
                    fields: v.fields.iter().map(|f| f.name.clone()).collect(),
                })
                .collect(),
        })
        .collect();
    let manifest = sources.manifest.clone();
    let mut whole_sources = sources.clone();
    whole_sources.selected = None;
    whole_sources.allow_web_options = true;
    // The provider must compile even when an app calls only one of its methods.
    let whole_file = || {
        let mut all = file.clone();
        for member in &mut all.modules {
            member.imported |= member.compiled_provider;
        }
        all
    };
    let has_selection =
        sources.selected.is_some() || file.modules.iter().any(|m| m.compiled_provider);
    let (mut whole, mut host) = if watch_target {
        let whole = crate::lowered::compile_loaded_plan(
            &path,
            &app_root,
            whole_file(),
            whole_sources.clone(),
            None,
            true,
        )
        .map_err(format_errs)?;
        let host = match host_plan {
            Some(plan) => Some(plan.clone()),
            None => match manifest.as_ref().and_then(|m| m.watch().ok().flatten()) {
                Some(entry) => Some(crate::watch::compile_watch(app, &entry).map_err(format_errs)?),
                None => None,
            },
        };
        (whole, host)
    } else if !has_selection {
        let whole = match host_plan {
            Some(plan) => plan.clone(),
            None => crate::lowered::compile_loaded_plan(
                &path,
                &app_root,
                file.clone(),
                whole_sources.clone(),
                None,
                true,
            )
            .map_err(format_errs)?,
        };
        (whole, None)
    } else {
        let whole = crate::lowered::compile_loaded_plan(
            &path,
            &app_root,
            whole_file(),
            whole_sources.clone(),
            None,
            true,
        )
        .map_err(format_errs)?;
        let host = match host_plan {
            Some(plan) => plan.clone(),
            None => {
                sources.allow_web_options = target == Some("web");
                crate::lowered::compile_loaded_plan(
                    &path,
                    &app_root,
                    file.clone(),
                    sources,
                    target,
                    true,
                )
                .map_err(format_errs)?
            }
        };
        (whole, Some(host))
    };

    if let Some(manifest) = manifest.as_ref() {
        // Include any watch-only sources and types in `whole` so `app.rs` compiles one type set
        // across phone, watch, desktop and web.
        if let Ok(Some(watch_entry)) = manifest.watch() {
            let watch_path = app.join(&watch_entry.source);
            if watch_path.is_file() && !contract_files.contains(&watch_path) {
                contract_files.push(watch_path);
            }
            if watch_target {
                if let Some(wp) = host.as_ref() {
                    whole = crate::snapshot::merge_app_sources(whole, wp, None, true)?;
                }
            } else if let Ok(wp) = crate::watch::compile_watch(app, &watch_entry) {
                whole = crate::snapshot::merge_app_sources(whole, &wp, None, true)?;
            }
        }
        // Include widget refresh sources (keeping `app.contract`'s authored record names when
        // already declared there) and ensure the host dispatch plan covers its target's widgets.
        if manifest.json["widgets"].get(0).is_some() {
            let widgets =
                crate::snapshot::compile_loaded_widgets(app, &file, &whole_sources, manifest)?;
            for (widget, entry) in &widgets {
                let Some(refresh_id) = entry.plan.snapshot_refresh else {
                    continue;
                };
                let refresh_name = entry.plan.str(entry.plan.source(refresh_id).name);
                let has_source = whole
                    .sources
                    .iter()
                    .any(|s| whole.str(s.name) == refresh_name);
                if has_source || !crate::snapshot::names_value(&whole, entry) {
                    whole = crate::snapshot::merge_app_sources(
                        whole,
                        &entry.plan,
                        Some(&[refresh_name]),
                        false,
                    )?;
                }
                let widget_for_target = match target {
                    Some("watchos") => !widget.watch_families.is_empty(),
                    Some("ios") => !widget.families.is_empty(),
                    Some("macos") => widget.families.iter().any(|f| f.starts_with("system")),
                    _ => false,
                };
                if widget_for_target
                    && whole
                        .sources
                        .iter()
                        .any(|s| whole.str(s.name) == refresh_name)
                {
                    if let Some(host_plan) = host.take() {
                        host = Some(crate::snapshot::merge_app_sources(
                            host_plan,
                            &whole,
                            Some(&[refresh_name]),
                            false,
                        )?);
                    }
                }
            }
        }
    }

    // An export in another library must not satisfy this package's declaration.
    for (package, root) in exact_library_build::provider_roots_for(
        &app_root,
        exact_library_build::Host::for_target(target),
    ) {
        let exports =
            exact_library_build::sources(&root, exact_library_build::Host::for_target(target))?;
        for member in file.modules.iter().filter(|m| m.package == package) {
            if whole
                .app_sources()
                .any(|row| whole.str(row.name) == member.name)
                && !exports.contains(&member.declared)
            {
                return Err(format!(
                    "The provider for `{package}` must export `{}` beside its module.contract.",
                    member.declared
                ));
            }
        }
        let schema = if package == exact_module_schema::local::login_item::PACKAGE_ID {
            exact_module_schema::local::login_item::schema()
        } else {
            exact_module_schema::local::interface(&app_root, &package)?
        };
        for export in exports {
            if !schema.operations.iter().any(|op| op.name == export)
                && !schema.streams.iter().any(|stream| stream.name == export)
            {
                return Err(format!("The provider for `{package}` exports `{export}`. Declare it in module.contract or remove it from the export list."));
            }
        }
    }

    let grants = manifest
        .as_ref()
        .map(|m| exact_library_build::grants(&m.json))
        .transpose()?
        .unwrap_or_default();
    let screenshot_reads = grants
        .lines()
        .filter(|g| g.starts_with("fs.read "))
        .collect::<Vec<_>>()
        .join("\n");
    if file
        .modules
        .iter()
        .any(|m| m.compiled_provider && m.name == "local/screenshots.saveScreenshot")
    {
        if !grants.lines().any(|g| g == "fs.write screenshots:/") {
            return Err(
                "Add `fs.write screenshots:/` to app.json grants to use saveScreenshot.".into(),
            );
        }
        if screenshot_reads.is_empty() {
            return Err("Grant saveScreenshot its source in app.json, such as `fs.read app:/data/shot.png`.".into());
        }
    }
    Ok(exact_library_build::ContractPlans {
        provider_entries: Default::default(),
        app_id: manifest.as_ref().map(|m| m.id.clone()).unwrap_or_default(),
        screenshot_reads,
        process_programs: manifest
            .as_ref()
            .into_iter()
            .flat_map(|m| exact_module_schema::local::programs(&m.json))
            .map(str::to_owned)
            .collect(),
        whole,
        host,
        string_enums,
        tagged_enums,
        provider_sources: file
            .modules
            .iter()
            .filter(|m| m.compiled_provider)
            .map(|m| {
                use exact_library_build::codegen::ProviderSource;
                use exact_module_schema::StreamContract;
                let descriptor: serde_json::Value =
                    serde_json::from_str(&m.substitute).map_err(|e| format!("{}: {e}", m.name))?;
                let source = match descriptor.get("stream") {
                    None => ProviderSource::Operation,
                    Some(stream) => match serde_json::from_value(stream.clone())
                        .map_err(|e| format!("{}: {e}", m.name))?
                    {
                        StreamContract::Lossless { capacity } => ProviderSource::Lossless(capacity),
                        StreamContract::LossTolerant { capacity } => {
                            ProviderSource::Recent(capacity)
                        }
                        StreamContract::LatestValue { .. } => ProviderSource::Latest,
                        StreamContract::Event { .. } => {
                            return Err(format!("{} requires a host event handler", m.name))
                        }
                    },
                };
                Ok((m.name.clone(), source))
            })
            .collect::<Result<_, String>>()?,
        call_records,
        contract_files,
        signed_updates: crate::delivery_file(app).is_file(),
    })
}

#[cfg(test)]
mod app_code_plans_tests {
    use super::app_code_plans;
    use std::fs;
    use std::path::PathBuf;

    struct TempDir(PathBuf);
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn merges_watch_and_widget_refresh_sources_preserving_authored_record_names() {
        let dir = TempDir(std::env::temp_dir().join(format!(
            "exact-contract-app-code-plans-{}",
            std::process::id()
        )));
        let _ = fs::remove_dir_all(&dir.0);
        fs::create_dir_all(&dir.0).unwrap();
        let app = dir.0.as_path();
        fs::write(
            app.join("app.json"),
            r#"{
                "app": {"id": "org.example.cal", "name": "Cal"},
                "watch": {"component": "WatchCal", "source": "watch.contract"},
                "widgets": [
                    {
                        "kind": "next-trains",
                        "title": "Next Trains",
                        "families": ["systemSmall"],
                        "watchFamilies": ["accessoryRectangular"],
                        "component": "NextTrains",
                        "props": "NextTrainsProps",
                        "refresh": "nextTrains",
                        "preview": {"station": "MV"}
                    },
                    {
                        "kind": "standalone",
                        "title": "Standalone",
                        "families": ["systemSmall"],
                        "component": "NextTrains",
                        "props": "NextTrainsProps",
                        "refresh": "onlyWidget",
                        "preview": {"station": "MV"}
                    }
                ]
            }"#,
        )
        .unwrap();
        fs::write(
            app.join("deck.contract"),
            "component Deck:\n  view:\n    text \"web\"\n",
        )
        .unwrap();
        fs::write(
            app.join("deck.ios.contract"),
            "component Deck:\n  view:\n    text \"ios\"\n",
        )
        .unwrap();
        fs::write(
            app.join("app.contract"),
            r#"use Deck from "./deck.contract" by platform
type NextTrainsProps = { station: string }
type NextTrainsEntry = { date: number, props: NextTrainsProps }
component App:
  resource timeline = nextTrains(0) as shape NextTrainsEntry[]
  view:
    column:
      Deck()
      text `${timeline.length}`
component NextTrains(station: string):
  view:
    text station
"#,
        )
        .unwrap();
        fs::write(
            app.join("watch.contract"),
            r#"type WatchRow = { label: string }
component WatchCal:
  resource row = watchOnly() as shape WatchRow
  view:
    text row.label
"#,
        )
        .unwrap();

        let watch = app_code_plans(app, None, Some("watchos")).unwrap();
        assert!(watch
            .contract_files
            .iter()
            .any(|p| p.ends_with("watch.contract")));
        let whole_sources: Vec<_> = watch
            .whole
            .sources
            .iter()
            .map(|s| watch.whole.str(s.name))
            .collect();
        assert!(whole_sources.contains(&"nextTrains"), "{whole_sources:?}");
        assert!(whole_sources.contains(&"watchOnly"), "{whole_sources:?}");
        assert!(whole_sources.contains(&"onlyWidget"), "{whole_sources:?}");
        let whole_types: Vec<_> = watch
            .whole
            .types
            .iter()
            .map(|t| watch.whole.str(t.name))
            .collect();
        assert!(whole_types.contains(&"NextTrainsEntry"), "{whole_types:?}");
        assert!(whole_types.contains(&"WatchRow"), "{whole_types:?}");

        let host = watch.host.as_ref().expect("watchos host plan");
        let host_sources: Vec<_> = host.sources.iter().map(|s| host.str(s.name)).collect();
        assert!(host_sources.contains(&"watchOnly"), "{host_sources:?}");
        assert!(host_sources.contains(&"nextTrains"), "{host_sources:?}");
        assert!(
            !host_sources.contains(&"onlyWidget"),
            "iOS-only widget refresh should not enter watchos dispatch: {host_sources:?}"
        );

        let ios = app_code_plans(app, None, Some("ios")).unwrap();
        let ios_host = ios.host.as_ref().unwrap_or(&ios.whole);
        let ios_sources: Vec<_> = ios_host
            .sources
            .iter()
            .map(|s| ios_host.str(s.name))
            .collect();
        assert!(ios_sources.contains(&"nextTrains"), "{ios_sources:?}");
        assert!(ios_sources.contains(&"onlyWidget"), "{ios_sources:?}");
    }
}
