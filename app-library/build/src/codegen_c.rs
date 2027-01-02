//! C11 template generating `exact_types.h` from the language-neutral [`crate::ir::AppIr`]
//! (LLP 1279 D1, D4, D6; LLP 1279.000 D2).

#[path = "codegen_c_export.rs"]
mod export;

use crate::ir::{
    AppIr, DefaultVal, RecordIr, SourceParamKind, StringEnumIr, TaggedEnumIr, TypeRef,
};
use crate::rust_naming::{variant_in, variant_name};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

const C11_KEYWORDS: &[&str] = &[
    "auto",
    "break",
    "case",
    "char",
    "const",
    "continue",
    "default",
    "do",
    "double",
    "else",
    "enum",
    "extern",
    "float",
    "for",
    "goto",
    "if",
    "inline",
    "int",
    "long",
    "register",
    "restrict",
    "return",
    "short",
    "signed",
    "sizeof",
    "static",
    "struct",
    "switch",
    "typedef",
    "union",
    "unsigned",
    "void",
    "volatile",
    "while",
    "bool",
    "true",
    "false",
    "NULL",
    "EOF",
    "FILE",
    "size_t",
    "uint8_t",
    "uint16_t",
    "uint32_t",
    "uint64_t",
    "int32_t",
    "int64_t",
    "_Alignas",
    "_Alignof",
    "_Atomic",
    "_Bool",
    "_Complex",
    "_Generic",
    "_Imaginary",
    "_Noreturn",
    "_Static_assert",
    "_Thread_local",
];

pub(crate) fn c_ident(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    for (i, ch) in raw.chars().enumerate() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            if i == 0 && ch.is_ascii_digit() {
                out.push('_');
            }
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        out.push('_');
    }
    if C11_KEYWORDS.contains(&out.as_str()) {
        out.push('_');
    }
    out
}

pub(crate) fn c_type_name(raw: &str) -> String {
    c_ident(raw)
}

pub(super) fn source_export(source: &crate::ir::SourceIr) -> String {
    format!(
        "{{ {}, {} }}",
        c_str_lit(&source.name),
        c_str_lit(&source.stream_policy())
    )
}

pub(super) fn c_str_lit(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for b in s.bytes() {
        match b {
            b'"' => out.push_str("\\\""),
            b'\\' => out.push_str("\\\\"),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            b'\t' => out.push_str("\\t"),
            0x20..=0x7e => out.push(b as char),
            other => write!(out, "\\{other:03o}").unwrap(),
        }
    }
    out.push('"');
    out
}

pub(super) fn c_type_of(ty: &TypeRef) -> String {
    match ty {
        TypeRef::Number => "double".into(),
        TypeRef::Bool => "bool".into(),
        TypeRef::Unit => "exact_unit".into(),
        TypeRef::String | TypeRef::InlineStringEnum(_) => "exact_str".into(),
        TypeRef::StringEnum(n) | TypeRef::Record(n) | TypeRef::TaggedEnum(n) => c_type_name(n),
        TypeRef::Option(inner) => match inner.as_ref() {
            TypeRef::Number => "exact_f64_opt".into(),
            TypeRef::Bool => "exact_bool_opt".into(),
            TypeRef::String | TypeRef::InlineStringEnum(_) => "exact_str_opt".into(),
            other => format!("{}Opt", c_type_of(other)),
        },
        TypeRef::List(inner) => match inner.as_ref() {
            TypeRef::Number => "exact_f64_list".into(),
            TypeRef::Bool => "exact_bool_list".into(),
            TypeRef::String | TypeRef::InlineStringEnum(_) => "exact_str_list".into(),
            other => format!("{}List", c_type_of(other)),
        },
    }
}

pub(super) fn c_fn_prefix(ty: &TypeRef) -> String {
    match ty {
        TypeRef::Number => "exact_c_f64_".into(),
        TypeRef::Bool => "exact_c_bool_".into(),
        TypeRef::Unit => "exact_c_unit_".into(),
        TypeRef::String | TypeRef::InlineStringEnum(_) => "exact_c_str_".into(),
        _ => format!("{}_", c_type_of(ty)),
    }
}

/// Renders `exact_types.h` from [`AppIr`].
pub fn render_c(ir: &AppIr) -> Result<String, String> {
    // Check C type-name collisions across records, tagged enums, and string enums.
    let mut seen_types: BTreeMap<String, &str> = BTreeMap::new();
    for rec in &ir.records {
        let cn = c_type_name(&rec.name);
        if let Some(prev) = seen_types.insert(cn.clone(), rec.name.as_str()) {
            return Err(format!(
                "shapes `{prev}` and `{}` both become C type `{cn}`",
                rec.name
            ));
        }
    }
    for te in &ir.tagged_enums {
        let cn = c_type_name(&te.name);
        if let Some(prev) = seen_types.insert(cn.clone(), te.name.as_str()) {
            return Err(format!(
                "shapes `{prev}` and `{}` both become C type `{cn}`",
                te.name
            ));
        }
    }
    for se in &ir.string_enums {
        let cn = c_type_name(&se.name);
        if let Some(prev) = seen_types.insert(cn.clone(), se.name.as_str()) {
            if prev != se.name {
                return Err(format!(
                    "types `{prev}` and `{}` both become C type `{cn}`",
                    se.name
                ));
            }
        }
    }

    // Collect every Option/List composite type referenced anywhere in the IR.
    let mut composites: Vec<TypeRef> = Vec::new();
    let mut seen_comp: BTreeSet<String> = BTreeSet::new();
    let mut visit = |ty: &TypeRef| collect_composites(ty, &mut seen_comp, &mut composites);
    for se in &ir.string_enums {
        if se.alias_of.is_none() {
            visit(&TypeRef::Option(Box::new(TypeRef::StringEnum(
                se.name.clone(),
            ))));
            visit(&TypeRef::List(Box::new(TypeRef::StringEnum(
                se.name.clone(),
            ))));
        }
    }
    for rec in &ir.records {
        visit(&TypeRef::Option(Box::new(TypeRef::Record(
            rec.name.clone(),
        ))));
        visit(&TypeRef::List(Box::new(TypeRef::Record(rec.name.clone()))));
        for f in &rec.fields {
            visit(&f.ty);
        }
    }
    for te in &ir.tagged_enums {
        visit(&TypeRef::Option(Box::new(TypeRef::TaggedEnum(
            te.name.clone(),
        ))));
        visit(&TypeRef::List(Box::new(TypeRef::TaggedEnum(
            te.name.clone(),
        ))));
        for v in &te.variants {
            for f in &v.fields {
                visit(&f.ty);
            }
        }
    }
    for src in &ir.sources {
        for p in &src.params {
            if let SourceParamKind::Value(ty) = &p.kind {
                visit(ty);
            }
        }
        if let Some(ret) = &src.ret {
            visit(ret);
        }
    }
    // Always include the three primitive opt/list codecs (types live in exact_slab.h).
    for prim in [
        TypeRef::Option(Box::new(TypeRef::Number)),
        TypeRef::Option(Box::new(TypeRef::Bool)),
        TypeRef::Option(Box::new(TypeRef::String)),
        TypeRef::List(Box::new(TypeRef::Number)),
        TypeRef::List(Box::new(TypeRef::Bool)),
        TypeRef::List(Box::new(TypeRef::String)),
    ] {
        visit(&prim);
    }

    let mut out = String::from(
        "/* @generated from app.contract; do not edit. */\n\
         #ifndef EXACT_TYPES_H\n\
         #define EXACT_TYPES_H\n\n\
         #include \"exact_app.h\"\n\n",
    );

    emit_primitive_codecs(&mut out);

    // 1. String enums (typedefs first so records/options can embed them).
    for se in &ir.string_enums {
        emit_string_enum_decl(&mut out, se);
    }

    // 2. Forward declarations of all record & tagged-enum structs so List<T> pointers compile.
    for rec in &ir.records {
        let cn = c_type_name(&rec.name);
        writeln!(out, "typedef struct {cn} {cn};").unwrap();
    }
    for te in &ir.tagged_enums {
        let cn = c_type_name(&te.name);
        writeln!(out, "typedef struct {cn} {cn};").unwrap();
    }
    out.push('\n');

    // Emit List typedefs before struct bodies (List<T> only holds a pointer `T *items`).
    for comp in &composites {
        if let TypeRef::List(inner) = comp {
            let tn = c_type_of(comp);
            if !is_builtin_composite(&tn) {
                writeln!(
                    out,
                    "typedef struct {{ {} *items; size_t len; }} {tn};",
                    c_type_of(inner)
                )
                .unwrap();
            }
        }
    }
    out.push('\n');

    // 3. Emit records, tagged enums, and Option<T> structs in topological value-dependency order.
    let ordered = topo_order_named_types(ir)?;
    let rec_map: BTreeMap<&str, &RecordIr> =
        ir.records.iter().map(|r| (r.name.as_str(), r)).collect();
    let te_map: BTreeMap<&str, &TaggedEnumIr> = ir
        .tagged_enums
        .iter()
        .map(|t| (t.name.as_str(), t))
        .collect();
    let mut emitted_opts: BTreeSet<String> = BTreeSet::new();
    // Emit Option<StringEnum> structs first.
    for comp in &composites {
        if let TypeRef::Option(inner) = comp {
            if matches!(
                inner.as_ref(),
                TypeRef::StringEnum(_) | TypeRef::Unit | TypeRef::List(_)
            ) {
                emit_opt_typedef(&mut out, comp, inner, &mut emitted_opts);
            }
        }
    }
    for name in &ordered {
        if let Some(&rec) = rec_map.get(name.as_str()) {
            emit_record_struct(&mut out, rec)?;
        } else if let Some(&te) = te_map.get(name.as_str()) {
            emit_tagged_enum_struct(&mut out, te)?;
        }
        // Emit Option<name> right after `name` is complete so later structs can hold it by value.
        let opt_ty = if rec_map.contains_key(name.as_str()) {
            TypeRef::Option(Box::new(TypeRef::Record(name.clone())))
        } else {
            TypeRef::Option(Box::new(TypeRef::TaggedEnum(name.clone())))
        };
        emit_opt_typedef(
            &mut out,
            &opt_ty,
            match &opt_ty {
                TypeRef::Option(i) => i,
                _ => unreachable!(),
            },
            &mut emitted_opts,
        );
    }
    // Emit any remaining nested Option<Option<...>> or List<...>-wrapped Option typedefs.
    for comp in &composites {
        if let TypeRef::Option(inner) = comp {
            emit_opt_typedef(&mut out, comp, inner, &mut emitted_opts);
        }
    }
    // Alias Opt/List typedefs for aliased string enums.
    for se in &ir.string_enums {
        if let Some(canon) = &se.alias_of {
            let cn = c_type_name(&se.name);
            let target = c_type_name(canon);
            writeln!(out, "typedef {target}Opt {cn}Opt;").unwrap();
            writeln!(out, "typedef {target}List {cn}List;").unwrap();
        }
    }
    out.push('\n');

    // 4. Forward declarations of all codec / free functions so mutually recursive types compile.
    for se in &ir.string_enums {
        if se.alias_of.is_none() {
            emit_codec_protos(&mut out, &c_type_name(&se.name));
        }
    }
    for rec in &ir.records {
        emit_codec_protos(&mut out, &c_type_name(&rec.name));
    }
    for te in &ir.tagged_enums {
        emit_codec_protos(&mut out, &c_type_name(&te.name));
    }
    for comp in &composites {
        emit_codec_protos(&mut out, &c_type_of(comp));
    }
    out.push('\n');

    // 5. Codec implementations: string enums, composites, records, tagged enums.
    for se in &ir.string_enums {
        emit_string_enum_impl(&mut out, se);
    }
    for rec in &ir.records {
        emit_record_impl(&mut out, rec);
    }
    for te in &ir.tagged_enums {
        emit_tagged_enum_impl(&mut out, te);
    }
    for comp in &composites {
        emit_composite_impl(&mut out, comp);
    }

    // 6. IBSL v1 table readers & builders for every flat record in `ir.tables`.
    for table in &ir.tables {
        let has_record = rec_map.contains_key(table.name.as_str());
        export::emit_table_api(&mut out, table, has_record);
    }

    // 7. Typed source answer helpers + EXACT_EXPORT / EXACT_EXPORT_DIRECT macros.
    export::emit_sources_and_exports(&mut out, ir)?;

    out.push_str("#endif /* EXACT_TYPES_H */\n");
    Ok(out)
}

fn is_builtin_composite(tn: &str) -> bool {
    matches!(
        tn,
        "exact_f64_opt"
            | "exact_bool_opt"
            | "exact_str_opt"
            | "exact_f64_list"
            | "exact_bool_list"
            | "exact_str_list"
    )
}

fn emit_opt_typedef(
    out: &mut String,
    comp: &TypeRef,
    inner: &TypeRef,
    emitted: &mut BTreeSet<String>,
) {
    let tn = c_type_of(comp);
    if is_builtin_composite(&tn) || !emitted.insert(tn.clone()) {
        return;
    }
    writeln!(
        out,
        "typedef struct {{ bool some; {} value; }} {tn};",
        c_type_of(inner)
    )
    .unwrap();
}

fn collect_composites(ty: &TypeRef, seen: &mut BTreeSet<String>, out: &mut Vec<TypeRef>) {
    match ty {
        TypeRef::Option(inner) | TypeRef::List(inner) => {
            collect_composites(inner, seen, out);
            let name = c_type_of(ty);
            if seen.insert(name) {
                out.push(ty.clone());
            }
        }
        _ => {}
    }
}

fn topo_order_named_types(ir: &AppIr) -> Result<Vec<String>, String> {
    let mut deps: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for r in &ir.records {
        let mut d = BTreeSet::new();
        for f in &r.fields {
            collect_direct_value_deps(&f.ty, &mut d);
        }
        deps.insert(r.name.clone(), d);
    }
    for t in &ir.tagged_enums {
        let mut d = BTreeSet::new();
        for v in &t.variants {
            for f in &v.fields {
                collect_direct_value_deps(&f.ty, &mut d);
            }
        }
        deps.insert(t.name.clone(), d);
    }

    let mut visited = BTreeSet::new();
    let mut visiting = BTreeSet::new();
    let mut order = Vec::with_capacity(deps.len());
    let keys: Vec<String> = deps.keys().cloned().collect();
    for k in keys {
        topo_visit(&k, &deps, &mut visiting, &mut visited, &mut order)?;
    }
    Ok(order)
}

fn collect_direct_value_deps(ty: &TypeRef, out: &mut BTreeSet<String>) {
    match ty {
        TypeRef::Record(n) | TypeRef::TaggedEnum(n) => {
            out.insert(n.clone());
        }
        TypeRef::Option(inner) => collect_direct_value_deps(inner, out),
        // `List<T>` stores a pointer `T *items`, so it does not require `T` to be complete first.
        _ => {}
    }
}

fn topo_visit(
    name: &str,
    deps: &BTreeMap<String, BTreeSet<String>>,
    visiting: &mut BTreeSet<String>,
    visited: &mut BTreeSet<String>,
    order: &mut Vec<String>,
) -> Result<(), String> {
    if visited.contains(name) {
        return Ok(());
    }
    if !visiting.insert(name.to_owned()) {
        return Err(format!(
            "recursive by-value type cycle involving `{name}` cannot be laid out in C"
        ));
    }
    if let Some(ds) = deps.get(name) {
        for d in ds {
            if deps.contains_key(d) {
                topo_visit(d, deps, visiting, visited, order)?;
            }
        }
    }
    visiting.remove(name);
    visited.insert(name.to_owned());
    order.push(name.to_owned());
    Ok(())
}

fn emit_primitive_codecs(out: &mut String) {
    out.push_str(
        "/* --- Primitive Contract codecs --- */\n\
         static inline void exact_c_f64_free(double *v) { (void)v; }\n\
         static inline bool exact_c_f64_to_val(const double *v, exact_buf *w) { return exact_val_w_f64(w, *v); }\n\
         static inline bool exact_c_f64_from_val(exact_runtime *rt, exact_val_r *r, double *out) { (void)rt; return exact_val_r_f64(r, out); }\n\
         static inline bool exact_c_f64_to_json_w(const double *v, exact_buf *w, exact_json_err *err) { return exact_json_write_f64(w, *v, err); }\n\
         static inline bool exact_c_f64_from_json_r(exact_json_r *r, exact_json_path *p, double *out, exact_json_err *err) { return exact_json_r_f64(r, out, p, err); }\n\
         \n\
         static inline void exact_c_bool_free(bool *v) { (void)v; }\n\
         static inline bool exact_c_bool_to_val(const bool *v, exact_buf *w) { return exact_val_w_bool(w, *v); }\n\
         static inline bool exact_c_bool_from_val(exact_runtime *rt, exact_val_r *r, bool *out) { (void)rt; return exact_val_r_bool(r, out); }\n\
         static inline bool exact_c_bool_to_json_w(const bool *v, exact_buf *w, exact_json_err *err) { (void)err; return exact_json_write_bool(w, *v); }\n\
         static inline bool exact_c_bool_from_json_r(exact_json_r *r, exact_json_path *p, bool *out, exact_json_err *err) { return exact_json_r_bool(r, out, p, err); }\n\
         \n\
         static inline void exact_c_unit_free(exact_unit *v) { (void)v; }\n\
         static inline bool exact_c_unit_to_val(const exact_unit *v, exact_buf *w) { (void)v; return exact_val_w_unit(w); }\n\
         static inline bool exact_c_unit_from_val(exact_runtime *rt, exact_val_r *r, exact_unit *out) { (void)rt; out->unused_ = 0; return exact_val_r_unit(r); }\n\
         static inline bool exact_c_unit_to_json_w(const exact_unit *v, exact_buf *w, exact_json_err *err) { (void)v; (void)err; return exact_json_write_null(w); }\n\
         static inline bool exact_c_unit_from_json_r(exact_json_r *r, exact_json_path *p, exact_unit *out, exact_json_err *err) { out->unused_ = 0; return exact_json_r_null(r, p, err); }\n\
         \n\
         static inline void exact_c_str_free(exact_str *v) { exact_str_free(v); }\n\
         static inline bool exact_c_str_to_val(const exact_str *v, exact_buf *w) { return exact_val_w_str(w, *v); }\n\
         static inline bool exact_c_str_from_val(exact_runtime *rt, exact_val_r *r, exact_str *out) { (void)rt; return exact_val_r_str(r, out); }\n\
         static inline bool exact_c_str_to_json_w(const exact_str *v, exact_buf *w, exact_json_err *err) { (void)err; return exact_json_write_str(w, v->data, v->len); }\n\
         static inline bool exact_c_str_from_json_r(exact_json_r *r, exact_json_path *p, exact_str *out, exact_json_err *err) {\n\
             exact_buf b; exact_buf_init(&b);\n\
             if (!exact_json_r_string_buf(r, &b, p, err)) { exact_buf_free(&b); return false; }\n\
             if (!exact_buf_push(&b, 0)) { exact_buf_free(&b); return false; }\n\
             out->data = (const char *)b.data;\n\
             out->len = b.len - 1u;\n\
             return true;\n\
         }\n\n",
    );
}

fn emit_codec_protos(out: &mut String, tn: &str) {
    writeln!(
        out,
        "static inline void {tn}_free({tn} *v);\n\
         static inline bool {tn}_to_val(const {tn} *v, exact_buf *w);\n\
         static inline bool {tn}_from_val(exact_runtime *rt, exact_val_r *r, {tn} *out);\n\
         static inline bool {tn}_to_json_w(const {tn} *v, exact_buf *w, exact_json_err *err);\n\
         static inline bool {tn}_from_json_r(exact_json_r *r, exact_json_path *p, {tn} *out, exact_json_err *err);\n\
         static inline bool {tn}_to_json(const {tn} *v, exact_buf *out, exact_json_err *err);\n\
         static inline bool {tn}_from_json(const uint8_t *data, size_t len, {tn} *out, exact_json_err *err);\n\
         static inline bool {tn}_from_reply(const exact_http_reply *reply, {tn} *out, exact_json_err *err);"
    )
    .unwrap();
}

fn emit_top_level_json_wrappers(out: &mut String, tn: &str) {
    writeln!(
        out,
        "static inline bool {tn}_to_json(const {tn} *v, exact_buf *out, exact_json_err *err) {{\n    \
             out->len = 0;\n    \
             return {tn}_to_json_w(v, out, err);\n\
         }}\n\
         static inline bool {tn}_from_json(const uint8_t *data, size_t len, {tn} *out, exact_json_err *err) {{\n    \
             exact_json_r r; exact_json_r_init(&r, data, len);\n    \
             exact_json_path p; exact_json_path_init(&p);\n    \
             if (!{tn}_from_json_r(&r, &p, out, err)) return false;\n    \
             if (!exact_json_r_end(&r, &p, err)) {{ {tn}_free(out); return false; }}\n    \
             return true;\n\
         }}\n\
         static inline bool {tn}_from_reply(const exact_http_reply *reply, {tn} *out, exact_json_err *err) {{\n    \
             if (!reply) return false;\n    \
             return {tn}_from_json(reply->body.data, reply->body.length, out, err);\n\
         }}\n"
    )
    .unwrap();
}

fn emit_string_enum_decl(out: &mut String, se: &StringEnumIr) {
    let cn = c_type_name(&se.name);
    if let Some(canon) = &se.alias_of {
        let target = c_type_name(canon);
        writeln!(out, "typedef {target} {cn};").unwrap();
        for v in &se.values {
            let vn = variant_in(v, &se.values);
            writeln!(out, "#define {cn}_{vn} {target}_{vn}").unwrap();
        }
        out.push('\n');
        return;
    }
    writeln!(out, "typedef enum {{").unwrap();
    for (i, v) in se.values.iter().enumerate() {
        writeln!(out, "    {cn}_{} = {i},", variant_in(v, &se.values)).unwrap();
    }
    writeln!(out, "}} {cn};\n").unwrap();
}

fn emit_string_enum_impl(out: &mut String, se: &StringEnumIr) {
    let cn = c_type_name(&se.name);
    if let Some(canon) = &se.alias_of {
        let target = c_type_name(canon);
        writeln!(
            out,
            "#define {cn}_default {target}_default\n\
             #define {cn}_as_str {target}_as_str\n\
             #define {cn}_from_str {target}_from_str\n\
             #define {cn}_free {target}_free\n\
             #define {cn}_to_val {target}_to_val\n\
             #define {cn}_from_val {target}_from_val\n\
             #define {cn}_to_json_w {target}_to_json_w\n\
             #define {cn}_from_json_r {target}_from_json_r\n\
             #define {cn}_to_json {target}_to_json\n\
             #define {cn}_from_json {target}_from_json\n\
             #define {cn}_from_reply {target}_from_reply\n"
        )
        .unwrap();
        return;
    }
    let def_v = variant_in(
        &se.values[se.default_index.min(se.values.len() - 1)],
        &se.values,
    );
    writeln!(
        out,
        "static inline {cn} {cn}_default(void) {{ return {cn}_{def_v}; }}\n\
         static inline void {cn}_free({cn} *v) {{ (void)v; }}\n\
         static inline exact_str {cn}_as_str({cn} v) {{\n    \
             switch (v) {{"
    )
    .unwrap();
    for v in &se.values {
        writeln!(
            out,
            "        case {cn}_{}: return exact_str_lit({});",
            variant_in(v, &se.values),
            c_str_lit(v)
        )
        .unwrap();
    }
    writeln!(
        out,
        "        default: return exact_str_lit({});\n    }}\n}}\n\
         static inline bool {cn}_from_str(exact_str s, {cn} *out) {{",
        c_str_lit(&se.values[se.default_index.min(se.values.len() - 1)])
    )
    .unwrap();
    for v in &se.values {
        writeln!(
            out,
            "    if (exact_str_eq(s, exact_str_lit({}))) {{ *out = {cn}_{}; return true; }}",
            c_str_lit(v),
            variant_in(v, &se.values)
        )
        .unwrap();
    }
    writeln!(
        out,
        "    return false;\n}}\n\
         static inline bool {cn}_to_val(const {cn} *v, exact_buf *w) {{\n    \
             return exact_val_w_str(w, {cn}_as_str(*v));\n\
         }}\n\
         static inline bool {cn}_from_val(exact_runtime *rt, exact_val_r *r, {cn} *out) {{\n    \
             (void)rt; exact_str s;\n    \
             return exact_val_r_str(r, &s) && {cn}_from_str(s, out);\n\
         }}\n\
         static inline bool {cn}_to_json_w(const {cn} *v, exact_buf *w, exact_json_err *err) {{\n    \
             (void)err; exact_str s = {cn}_as_str(*v);\n    \
             return exact_json_write_str(w, s.data, s.len);\n\
         }}\n\
         static inline bool {cn}_from_json_r(exact_json_r *r, exact_json_path *p, {cn} *out, exact_json_err *err) {{\n    \
             exact_buf b; exact_buf_init(&b);\n    \
             if (!exact_json_r_string_buf(r, &b, p, err)) {{ exact_buf_free(&b); return false; }}\n    \
             exact_str s = {{ (const char *)b.data, b.len }};\n    \
             bool ok = {cn}_from_str(s, out);\n    \
             exact_buf_free(&b);\n    \
             if (!ok) {{ exact_json_set_err(err, p, \"unexpected enum value for `{cn}`\"); return false; }}\n    \
             return true;\n\
         }}"
    )
    .unwrap();
    emit_top_level_json_wrappers(out, &cn);
}

fn emit_record_struct(out: &mut String, rec: &RecordIr) -> Result<(), String> {
    let cn = c_type_name(&rec.name);
    let mut seen = BTreeSet::new();
    writeln!(out, "struct {cn} {{").unwrap();
    if rec.fields.is_empty() {
        writeln!(out, "    uint8_t unused_;").unwrap();
    } else {
        for f in &rec.fields {
            let cf = c_ident(&f.name);
            if !seen.insert(cf.clone()) {
                return Err(format!(
                    "record `{}` has two fields that become C `{cf}`",
                    rec.name
                ));
            }
            writeln!(out, "    {} {cf};", c_type_of(&f.ty)).unwrap();
        }
    }
    writeln!(out, "}};").unwrap();
    if let Some(ref lay) = rec.direct_return {
        writeln!(
            out,
            "_Static_assert(sizeof({cn}) == {}u, \"{cn} size\");\n\
             _Static_assert(_Alignof({cn}) == {}u, \"{cn} align\");",
            lay.size, lay.align
        )
        .unwrap();
        for (fname, _, off) in &lay.fields {
            let cf = c_ident(fname);
            writeln!(
                out,
                "_Static_assert(offsetof({cn}, {cf}) == {off}u, \"{cn}.{cf} offset\");"
            )
            .unwrap();
        }
    }
    out.push('\n');
    Ok(())
}

fn emit_default_expr(out: &mut String, dst: &str, ty: &TypeRef, def: &DefaultVal) {
    match def {
        DefaultVal::Bool(b) => {
            writeln!(out, "{dst} = {};", if *b { "true" } else { "false" }).unwrap()
        }
        DefaultVal::Number(n) => writeln!(out, "{dst} = {n:?};").unwrap(),
        DefaultVal::String(s) => writeln!(
            out,
            "{dst} = exact_str_dup(exact_str_lit({}));",
            c_str_lit(s)
        )
        .unwrap(),
        DefaultVal::StringEnum { enum_name, value } => writeln!(
            out,
            "(void){}_from_str(exact_str_lit({}), &{dst});",
            c_type_name(enum_name),
            c_str_lit(value)
        )
        .unwrap(),
        DefaultVal::EmptyList => {
            writeln!(out, "{dst}.items = NULL; {dst}.len = 0;").unwrap();
        }
        DefaultVal::None => {
            writeln!(out, "{dst}.some = false;").unwrap();
        }
        DefaultVal::Some(inner) => {
            writeln!(out, "{dst}.some = true;").unwrap();
            let inner_ty = match ty {
                TypeRef::Option(t) => t.as_ref(),
                other => other,
            };
            emit_default_expr(out, &format!("{dst}.value"), inner_ty, inner);
        }
    }
}

fn emit_inline_enum_check(
    out: &mut String,
    var: &str,
    vals: &[String],
    optional: bool,
    indent: &str,
) {
    let check_str = |expr: &str| {
        vals.iter()
            .map(|v| format!("exact_str_eq({expr}, exact_str_lit({}))", c_str_lit(v)))
            .collect::<Vec<_>>()
            .join(" || ")
    };
    if optional {
        writeln!(
            out,
            "{indent}if ({var}.some && !({})) return false;",
            check_str(&format!("{var}.value"))
        )
        .unwrap();
    } else {
        writeln!(out, "{indent}if (!({})) return false;", check_str(var)).unwrap();
    }
}

fn emit_record_impl(out: &mut String, rec: &RecordIr) {
    let cn = c_type_name(&rec.name);
    writeln!(
        out,
        "static inline void {cn}_free({cn} *v) {{\n    if (!v) return;"
    )
    .unwrap();
    for f in &rec.fields {
        let cf = c_ident(&f.name);
        writeln!(out, "    {}free(&v->{cf});", c_fn_prefix(&f.ty)).unwrap();
    }
    writeln!(out, "}}").unwrap();

    // to_val
    writeln!(
        out,
        "static inline bool {cn}_to_val(const {cn} *v, exact_buf *w) {{\n    \
             if (!exact_val_w_record(w, {}u)) return false;",
        rec.fields.len()
    )
    .unwrap();
    for f in &rec.fields {
        let cf = c_ident(&f.name);
        writeln!(
            out,
            "    if (!{}to_val(&v->{cf}, w)) return false;",
            c_fn_prefix(&f.ty)
        )
        .unwrap();
    }
    writeln!(out, "    return true;\n}}").unwrap();

    // from_val
    writeln!(
        out,
        "static inline bool {cn}_from_val(exact_runtime *rt, exact_val_r *r, {cn} *out) {{\n    \
             uint32_t n = 0;\n    \
             if (!exact_val_r_record(r, &n) || n != {}u) return false;\n    \
             memset(out, 0, sizeof(*out));",
        rec.fields.len()
    )
    .unwrap();
    for f in &rec.fields {
        let cf = c_ident(&f.name);
        writeln!(
            out,
            "    if (!{}from_val(rt, r, &out->{cf})) return false;",
            c_fn_prefix(&f.ty)
        )
        .unwrap();
        if let Some((vals, opt)) = inline_enum_values(&f.ty) {
            emit_inline_enum_check(out, &format!("out->{cf}"), vals, opt, "    ");
        }
    }
    writeln!(out, "    return true;\n}}").unwrap();

    // to_json_w
    writeln!(
        out,
        "static inline bool {cn}_to_json_w(const {cn} *v, exact_buf *w, exact_json_err *err) {{\n    \
             if (!exact_buf_push(w, '{{')) return false;"
    )
    .unwrap();
    for (i, f) in rec.fields.iter().enumerate() {
        let cf = c_ident(&f.name);
        let key_json = serde_json::to_string(&f.name).unwrap();
        let prefix = if i == 0 {
            format!("{key_json}:")
        } else {
            format!(",{key_json}:")
        };
        writeln!(
            out,
            "    if (!exact_buf_cstr(w, {}) || !{}to_json_w(&v->{cf}, w, err)) return false;",
            c_str_lit(&prefix),
            c_fn_prefix(&f.ty)
        )
        .unwrap();
    }
    writeln!(out, "    return exact_buf_push(w, '}}');\n}}").unwrap();

    // from_json_r
    writeln!(
        out,
        "static inline bool {cn}_from_json_r(exact_json_r *r, exact_json_path *p, {cn} *out, exact_json_err *err) {{\n    \
             memset(out, 0, sizeof(*out));"
    )
    .unwrap();
    for (i, _) in rec.fields.iter().enumerate() {
        writeln!(out, "    bool has_{i} = false;").unwrap();
    }
    writeln!(
        out,
        "    if (!exact_json_r_open(r, '{{', \"expected an object\", p, err)) return false;\n    \
             if (!exact_json_r_take(r, '}}')) {{\n        \
                 exact_buf k; exact_buf_init(&k);\n        \
                 for (;;) {{\n            \
                     if (!exact_json_r_string_buf(r, &k, p, err) || !exact_json_r_expect(r, ':', p, err)) {{\n                \
                         exact_buf_free(&k); {cn}_free(out); return false;\n            \
                     }}\n            \
                     exact_str ks = {{ (const char *)k.data, k.len }};\n            \
                     exact_json_path_push_key(p, ks.data, ks.len);\n            \
                     bool ok = true;"
    )
    .unwrap();
    for (i, f) in rec.fields.iter().enumerate() {
        let cf = c_ident(&f.name);
        let kw = if i == 0 { "if" } else { "else if" };
        writeln!(
            out,
            "            {kw} (exact_str_eq(ks, exact_str_lit({}))) {{\n                \
                 if (has_{i}) {{ {}free(&out->{cf}); memset(&out->{cf}, 0, sizeof(out->{cf})); }}\n                \
                 ok = {}from_json_r(r, p, &out->{cf}, err);\n                \
                 has_{i} = ok;",
            c_str_lit(&f.name),
            c_fn_prefix(&f.ty),
            c_fn_prefix(&f.ty)
        )
        .unwrap();
        if let Some((vals, opt)) = inline_enum_values(&f.ty) {
            let check = |expr: &str| {
                vals.iter()
                    .map(|v| format!("exact_str_eq({expr}, exact_str_lit({}))", c_str_lit(v)))
                    .collect::<Vec<_>>()
                    .join(" || ")
            };
            if opt {
                writeln!(
                    out,
                    "                if (ok && out->{cf}.some && !({})) {{ exact_json_set_err(err, p, \"unexpected enum value\"); ok = false; }}",
                    check(&format!("out->{cf}.value"))
                )
                .unwrap();
            } else {
                writeln!(
                    out,
                    "                if (ok && !({})) {{ exact_json_set_err(err, p, \"unexpected enum value\"); ok = false; }}",
                    check(&format!("out->{cf}"))
                )
                .unwrap();
            }
        }
        writeln!(out, "            }}").unwrap();
    }
    let else_kw = if rec.fields.is_empty() { "" } else { "else " };
    writeln!(
        out,
        "            {else_kw}{{\n                ok = exact_json_r_skip(r, p, err);\n            }}\n            \
                     exact_json_path_pop(p);\n            \
                     if (!ok) {{ exact_buf_free(&k); {cn}_free(out); return false; }}\n            \
                     if (exact_json_r_take(r, '}}')) {{ exact_buf_free(&k); break; }}\n            \
                     if (!exact_json_r_expect(r, ',', p, err)) {{ exact_buf_free(&k); {cn}_free(out); return false; }}\n        \
                 }}\n    \
             }}\n    \
             exact_json_r_close(r);"
    )
    .unwrap();

    for (i, f) in rec.fields.iter().enumerate() {
        let cf = c_ident(&f.name);
        if let Some(def) = &f.default {
            writeln!(out, "    if (!has_{i}) {{").unwrap();
            emit_default_expr(out, &format!("        out->{cf}"), &f.ty, def);
            writeln!(out, "    }}").unwrap();
        } else if matches!(f.ty, TypeRef::Option(_)) {
            writeln!(out, "    if (!has_{i}) {{ out->{cf}.some = false; }}").unwrap();
        } else {
            writeln!(
                out,
                "    if (!has_{i}) {{ exact_json_missing_err(err, p, {}); {cn}_free(out); return false; }}",
                c_str_lit(&f.name)
            )
            .unwrap();
        }
    }
    writeln!(out, "    return true;\n}}").unwrap();
    emit_top_level_json_wrappers(out, &cn);
}

fn emit_tagged_enum_struct(out: &mut String, te: &TaggedEnumIr) -> Result<(), String> {
    let cn = c_type_name(&te.name);
    writeln!(out, "typedef enum {{").unwrap();
    for (i, v) in te.variants.iter().enumerate() {
        writeln!(out, "    {cn}_{} = {i},", variant_name(&v.name)).unwrap();
    }
    writeln!(out, "}} {cn}Tag;").unwrap();

    let has_payload = te.variants.iter().any(|v| !v.fields.is_empty());
    writeln!(out, "struct {cn} {{\n    {cn}Tag tag;").unwrap();
    if has_payload {
        writeln!(out, "    union {{").unwrap();
        for v in &te.variants {
            if v.fields.is_empty() {
                continue;
            }
            writeln!(out, "        struct {{").unwrap();
            let mut seen = BTreeSet::new();
            for f in &v.fields {
                let cf = c_ident(&f.name);
                if !seen.insert(cf.clone()) {
                    return Err(format!(
                        "enum `{}.{}` has two fields that become C `{cf}`",
                        te.name, v.name
                    ));
                }
                writeln!(out, "            {} {cf};", c_type_of(&f.ty)).unwrap();
            }
            writeln!(out, "        }} {};", variant_name(&v.name)).unwrap();
        }
        writeln!(out, "    }} as;").unwrap();
    }
    writeln!(out, "}};\n").unwrap();
    Ok(())
}

fn emit_zero_val_write(out: &mut String, ty: &TypeRef, indent: &str) {
    match ty {
        TypeRef::Number => {
            writeln!(out, "{indent}if (!exact_val_w_f64(w, 0.0)) return false;").unwrap()
        }
        TypeRef::Bool => writeln!(
            out,
            "{indent}if (!exact_val_w_bool(w, false)) return false;"
        )
        .unwrap(),
        TypeRef::Unit => writeln!(out, "{indent}if (!exact_val_w_unit(w)) return false;").unwrap(),
        TypeRef::Option(_) => {
            writeln!(out, "{indent}if (!exact_val_w_none(w)) return false;").unwrap()
        }
        TypeRef::List(_) => {
            writeln!(out, "{indent}if (!exact_val_w_list(w, 0u)) return false;").unwrap()
        }
        TypeRef::String => {
            writeln!(out, "{indent}if (!exact_val_w_cstr(w, \"\")) return false;").unwrap()
        }
        TypeRef::InlineStringEnum(vals) => {
            let first = vals.first().map(String::as_str).unwrap_or("");
            writeln!(
                out,
                "{indent}if (!exact_val_w_cstr(w, {})) return false;",
                c_str_lit(first)
            )
            .unwrap();
        }
        TypeRef::StringEnum(n) => {
            let cn = c_type_name(n);
            writeln!(
                out,
                "{indent}{{ {cn} z_ = {cn}_default(); if (!{cn}_to_val(&z_, w)) return false; }}"
            )
            .unwrap();
        }
        TypeRef::Record(n) | TypeRef::TaggedEnum(n) => {
            let cn = c_type_name(n);
            writeln!(out, "{indent}{{ {cn} z_; memset(&z_, 0, sizeof(z_)); if (!{cn}_to_val(&z_, w)) return false; }}").unwrap();
        }
    }
}

fn emit_tagged_enum_impl(out: &mut String, te: &TaggedEnumIr) {
    let cn = c_type_name(&te.name);
    // free
    writeln!(
        out,
        "static inline void {cn}_free({cn} *v) {{\n    if (!v) return;\n    switch (v->tag) {{"
    )
    .unwrap();
    for v in &te.variants {
        let vn = variant_name(&v.name);
        writeln!(out, "        case {cn}_{vn}:").unwrap();
        for f in &v.fields {
            let cf = c_ident(&f.name);
            writeln!(
                out,
                "            {}free(&v->as.{vn}.{cf});",
                c_fn_prefix(&f.ty)
            )
            .unwrap();
        }
        writeln!(out, "            break;").unwrap();
    }
    writeln!(out, "        default: break;\n    }}\n}}").unwrap();

    // to_val
    let total_fields = te.plan_field_types.len();
    writeln!(
        out,
        "static inline bool {cn}_to_val(const {cn} *v, exact_buf *w) {{\n    \
             if (!exact_val_w_record(w, {total_fields}u)) return false;\n    \
             switch (v->tag) {{"
    )
    .unwrap();
    for v in &te.variants {
        let vn = variant_name(&v.name);
        let active: BTreeMap<usize, (&str, &TypeRef)> = v
            .fields
            .iter()
            .map(|f| (f.plan_index, (f.name.as_str(), &f.ty)))
            .collect();
        writeln!(
            out,
            "        case {cn}_{vn}:\n            if (!exact_val_w_str(w, exact_str_lit({}))) return false;",
            c_str_lit(&v.name)
        )
        .unwrap();
        for (idx, fty) in te.plan_field_types.iter().enumerate().skip(1) {
            if let Some(&(fname, active_ty)) = active.get(&idx) {
                writeln!(
                    out,
                    "            if (!{}to_val(&v->as.{vn}.{}, w)) return false;",
                    c_fn_prefix(active_ty),
                    c_ident(fname)
                )
                .unwrap();
            } else {
                emit_zero_val_write(out, fty, "            ");
            }
        }
        writeln!(out, "            return true;").unwrap();
    }
    writeln!(out, "        default: return false;\n    }}\n}}").unwrap();

    // from_val
    writeln!(
        out,
        "static inline bool {cn}_from_val(exact_runtime *rt, exact_val_r *r, {cn} *out) {{\n    \
             uint32_t n = 0; exact_str tag;\n    \
             if (!exact_val_r_record(r, &n) || n != {total_fields}u || !exact_val_r_str(r, &tag)) return false;\n    \
             memset(out, 0, sizeof(*out));"
    )
    .unwrap();
    for (vi, v) in te.variants.iter().enumerate() {
        let vn = variant_name(&v.name);
        let active: BTreeMap<usize, (&str, &TypeRef)> = v
            .fields
            .iter()
            .map(|f| (f.plan_index, (f.name.as_str(), &f.ty)))
            .collect();
        let kw = if vi == 0 { "if" } else { "else if" };
        writeln!(
            out,
            "    {kw} (exact_str_eq(tag, exact_str_lit({}))) {{\n        out->tag = {cn}_{vn};",
            c_str_lit(&v.name)
        )
        .unwrap();
        for idx in 1..total_fields {
            if let Some(&(fname, fty)) = active.get(&idx) {
                let cf = c_ident(fname);
                writeln!(
                    out,
                    "        if (!{}from_val(rt, r, &out->as.{vn}.{cf})) return false;",
                    c_fn_prefix(fty)
                )
                .unwrap();
            } else {
                writeln!(out, "        if (!exact_val_r_skip(r)) return false;").unwrap();
            }
        }
        writeln!(out, "        return true;\n    }}").unwrap();
    }
    writeln!(out, "    return false;\n}}").unwrap();

    // to_json_w
    writeln!(
        out,
        "static inline bool {cn}_to_json_w(const {cn} *v, exact_buf *w, exact_json_err *err) {{\n    \
             switch (v->tag) {{"
    )
    .unwrap();
    for v in &te.variants {
        let vn = variant_name(&v.name);
        let tag_lit = serde_json::to_string(&v.name).unwrap();
        if v.fields.is_empty() {
            writeln!(
                out,
                "        case {cn}_{vn}: return exact_buf_cstr(w, {});",
                c_str_lit(&format!("{{\"$\":{tag_lit}}}"))
            )
            .unwrap();
        } else {
            writeln!(
                out,
                "        case {cn}_{vn}:\n            if (!exact_buf_cstr(w, {})) return false;",
                c_str_lit(&format!("{{\"$\":{tag_lit}"))
            )
            .unwrap();
            for f in &v.fields {
                let cf = c_ident(&f.name);
                let key_lit = serde_json::to_string(&f.name).unwrap();
                writeln!(
                    out,
                    "            if (!exact_buf_cstr(w, {}) || !{}to_json_w(&v->as.{vn}.{cf}, w, err)) return false;",
                    c_str_lit(&format!(",{key_lit}:")),
                    c_fn_prefix(&f.ty)
                )
                .unwrap();
            }
            writeln!(out, "            return exact_buf_push(w, '}}');").unwrap();
        }
    }
    writeln!(out, "        default: return false;\n    }}\n}}").unwrap();

    // from_json_r
    writeln!(
        out,
        "static inline bool {cn}_from_json_r(exact_json_r *r, exact_json_path *p, {cn} *out, exact_json_err *err) {{\n    \
             memset(out, 0, sizeof(*out));\n    \
             if (exact_json_r_peek(r) == '\"') {{\n        \
                 exact_buf t; exact_buf_init(&t);\n        \
                 if (!exact_json_r_string_buf(r, &t, p, err)) {{ exact_buf_free(&t); return false; }}\n        \
                 exact_str ts = {{ (const char *)t.data, t.len }};"
    )
    .unwrap();
    for v in &te.variants {
        if v.fields.is_empty() {
            writeln!(
                out,
                "        if (exact_str_eq(ts, exact_str_lit({}))) {{ out->tag = {cn}_{}; exact_buf_free(&t); return true; }}",
                c_str_lit(&v.name),
                variant_name(&v.name)
            )
            .unwrap();
        }
    }
    writeln!(
        out,
        "        exact_buf_free(&t);\n        \
             exact_json_set_err(err, p, \"unexpected variant for `{cn}`\");\n        \
             return false;\n    \
         }}\n    \
         exact_buf tag_b; exact_buf_init(&tag_b);\n    \
         if (!exact_json_r_peek_tag(r, &tag_b, p, err)) {{ exact_buf_free(&tag_b); return false; }}\n    \
         exact_str tag = {{ (const char *)tag_b.data, tag_b.len }};"
    )
    .unwrap();
    for (vi, v) in te.variants.iter().enumerate() {
        let vn = variant_name(&v.name);
        let kw = if vi == 0 { "if" } else { "else if" };
        writeln!(
            out,
            "    {kw} (exact_str_eq(tag, exact_str_lit({}))) {{\n        exact_buf_free(&tag_b);\n        out->tag = {cn}_{vn};",
            c_str_lit(&v.name)
        )
        .unwrap();
        for (fi, _) in v.fields.iter().enumerate() {
            writeln!(out, "        bool has_{fi} = false;").unwrap();
        }
        writeln!(
            out,
            "        if (!exact_json_r_open(r, '{{', \"expected an object\", p, err)) return false;\n        \
                 if (!exact_json_r_take(r, '}}')) {{\n            \
                     exact_buf k; exact_buf_init(&k);\n            \
                     for (;;) {{\n                \
                         if (!exact_json_r_string_buf(r, &k, p, err) || !exact_json_r_expect(r, ':', p, err)) {{\n                    \
                             exact_buf_free(&k); {cn}_free(out); return false;\n                \
                         }}\n                \
                         exact_str ks = {{ (const char *)k.data, k.len }};\n                \
                         exact_json_path_push_key(p, ks.data, ks.len);\n                \
                         bool ok = true;"
        )
        .unwrap();
        writeln!(
            out,
            "                if (exact_str_eq(ks, exact_str_lit(\"$\"))) {{ ok = exact_json_r_skip(r, p, err); }}"
        )
        .unwrap();
        for (fi, f) in v.fields.iter().enumerate() {
            let cf = c_ident(&f.name);
            writeln!(
                out,
                "                else if (exact_str_eq(ks, exact_str_lit({}))) {{\n                    \
                     if (has_{fi}) {{ {}free(&out->as.{vn}.{cf}); memset(&out->as.{vn}.{cf}, 0, sizeof(out->as.{vn}.{cf})); }}\n                    \
                     ok = {}from_json_r(r, p, &out->as.{vn}.{cf}, err);\n                    \
                     has_{fi} = ok;\n                }}",
                c_str_lit(&f.name),
                c_fn_prefix(&f.ty),
                c_fn_prefix(&f.ty)
            )
            .unwrap();
        }
        writeln!(
            out,
            "                else {{ ok = exact_json_r_skip(r, p, err); }}\n                \
                         exact_json_path_pop(p);\n                \
                         if (!ok) {{ exact_buf_free(&k); {cn}_free(out); return false; }}\n                \
                         if (exact_json_r_take(r, '}}')) {{ exact_buf_free(&k); break; }}\n                \
                         if (!exact_json_r_expect(r, ',', p, err)) {{ exact_buf_free(&k); {cn}_free(out); return false; }}\n            \
                     }}\n        \
                 }}\n        \
                 exact_json_r_close(r);"
        )
        .unwrap();
        for (fi, f) in v.fields.iter().enumerate() {
            let cf = c_ident(&f.name);
            if matches!(f.ty, TypeRef::Option(_)) {
                writeln!(
                    out,
                    "        if (!has_{fi}) {{ out->as.{vn}.{cf}.some = false; }}"
                )
                .unwrap();
            } else {
                writeln!(
                    out,
                    "        if (!has_{fi}) {{ exact_json_missing_err(err, p, {}); {cn}_free(out); return false; }}",
                    c_str_lit(&f.name)
                )
                .unwrap();
            }
        }
        writeln!(out, "        return true;\n    }}").unwrap();
    }
    writeln!(
        out,
        "    exact_buf_free(&tag_b);\n    \
             exact_json_path_push_key(p, \"$\", 1u);\n    \
             exact_json_set_err(err, p, \"unexpected variant for `{cn}`\");\n    \
             exact_json_path_pop(p);\n    \
             return false;\n}}"
    )
    .unwrap();
    emit_top_level_json_wrappers(out, &cn);
}

fn emit_composite_impl(out: &mut String, comp: &TypeRef) {
    let tn = c_type_of(comp);
    match comp {
        TypeRef::Option(inner) => {
            let ip = c_fn_prefix(inner);
            writeln!(
                out,
                "static inline void {tn}_free({tn} *v) {{ if (v && v->some) {{ {ip}free(&v->value); v->some = false; }} }}\n\
                 static inline bool {tn}_to_val(const {tn} *v, exact_buf *w) {{\n    \
                     if (!v->some) return exact_val_w_none(w);\n    \
                     return exact_val_w_some(w) && {ip}to_val(&v->value, w);\n\
                 }}\n\
                 static inline bool {tn}_from_val(exact_runtime *rt, exact_val_r *r, {tn} *out) {{\n    \
                     if (!exact_val_r_opt_tag(r, &out->some)) return false;\n    \
                     if (!out->some) {{ memset(&out->value, 0, sizeof(out->value)); return true; }}\n    \
                     return {ip}from_val(rt, r, &out->value);\n\
                 }}\n\
                 static inline bool {tn}_to_json_w(const {tn} *v, exact_buf *w, exact_json_err *err) {{\n    \
                     if (!v->some) return exact_json_write_null(w);\n    \
                     return {ip}to_json_w(&v->value, w, err);\n\
                 }}\n\
                 static inline bool {tn}_from_json_r(exact_json_r *r, exact_json_path *p, {tn} *out, exact_json_err *err) {{\n    \
                     if (exact_json_r_peek(r) == 'n') {{\n        \
                         if (!exact_json_r_null(r, p, err)) return false;\n        \
                         out->some = false; memset(&out->value, 0, sizeof(out->value)); return true;\n    \
                     }}\n    \
                     out->some = true;\n    \
                     if (!{ip}from_json_r(r, p, &out->value, err)) {{ out->some = false; return false; }}\n    \
                     return true;\n\
                 }}"
            )
            .unwrap();
            emit_top_level_json_wrappers(out, &tn);
        }
        TypeRef::List(inner) => {
            let it = c_type_of(inner);
            let ip = c_fn_prefix(inner);
            writeln!(
                out,
                "static inline void {tn}_free({tn} *v) {{\n    \
                     if (!v) return;\n    \
                     for (size_t i = 0; i < v->len; i++) {ip}free(&v->items[i]);\n    \
                     free(v->items); v->items = NULL; v->len = 0;\n\
                 }}\n\
                 static inline bool {tn}_to_val(const {tn} *v, exact_buf *w) {{\n    \
                     if (!exact_val_w_list(w, (uint32_t)v->len)) return false;\n    \
                     for (size_t i = 0; i < v->len; i++) {{\n        \
                         if (!{ip}to_val(&v->items[i], w)) return false;\n    \
                     }}\n    \
                     return true;\n\
                 }}\n\
                 static inline bool {tn}_from_val(exact_runtime *rt, exact_val_r *r, {tn} *out) {{\n    \
                     uint32_t n = 0;\n    \
                     if (!exact_val_r_list(r, &n)) return false;\n    \
                     out->len = (size_t)n;\n    \
                     out->items = n ? ({it} *)exact_arena_alloc(rt, (size_t)n * sizeof({it})) : NULL;\n    \
                     for (uint32_t i = 0; i < n; i++) {{\n        \
                         if (!{ip}from_val(rt, r, &out->items[i])) return false;\n    \
                     }}\n    \
                     return true;\n\
                 }}\n\
                 static inline bool {tn}_to_json_w(const {tn} *v, exact_buf *w, exact_json_err *err) {{\n    \
                     if (!exact_buf_push(w, '[')) return false;\n    \
                     for (size_t i = 0; i < v->len; i++) {{\n        \
                         if (i && !exact_buf_push(w, ',')) return false;\n        \
                         if (!{ip}to_json_w(&v->items[i], w, err)) return false;\n    \
                     }}\n    \
                     return exact_buf_push(w, ']');\n\
                 }}\n\
                 static inline bool {tn}_from_json_r(exact_json_r *r, exact_json_path *p, {tn} *out, exact_json_err *err) {{\n    \
                     out->items = NULL; out->len = 0;\n    \
                     if (!exact_json_r_open(r, '[', \"expected an array\", p, err)) return false;\n    \
                     if (exact_json_r_take(r, ']')) {{ exact_json_r_close(r); return true; }}\n    \
                     size_t cap = 0;\n    \
                     for (;;) {{\n        \
                         if (out->len == cap) {{\n            \
                             size_t nc = cap ? cap * 2u : 8u;\n            \
                             {it} *grown = ({it} *)realloc(out->items, nc * sizeof({it}));\n            \
                             if (!grown) {{ {tn}_free(out); return false; }}\n            \
                             out->items = grown; cap = nc;\n        \
                         }}\n        \
                         exact_json_path_push_index(p, out->len);\n        \
                         bool ok = {ip}from_json_r(r, p, &out->items[out->len], err);\n        \
                         exact_json_path_pop(p);\n        \
                         if (!ok) {{ {tn}_free(out); return false; }}\n        \
                         out->len++;\n        \
                         if (exact_json_r_take(r, ']')) break;\n        \
                         if (!exact_json_r_expect(r, ',', p, err)) {{ {tn}_free(out); return false; }}\n    \
                     }}\n    \
                     exact_json_r_close(r);\n    \
                     return true;\n\
                 }}"
            )
            .unwrap();
            emit_top_level_json_wrappers(out, &tn);
        }
        _ => {}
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
