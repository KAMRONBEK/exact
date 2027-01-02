//! Generates `exact_types.lsr`, `exact_entry.lsr`, and `exact_laser_bridge.c` from the
//! language-neutral [`AppIr`] for Laser S app code (LLP 1279 D1, D4, D6).

#[path = "codegen_laser_c.rs"]
mod bridge_c;

use crate::codegen::ContractPlans;
use crate::codegen_schema_c::{render_schema_c, type_key};
use crate::direct::{AppDirectSurface, ExportDecl};
use crate::direct_laser::LaserHooks;
use crate::ir::{
    AppIr, DirectFnIr, DirectParamIr, DirectReturnIr, RecordIr, SourceIr, SourceParamKind,
    StringEnumIr, TableColIr, TableIr, TaggedEnumIr, TypeRef,
};
use exact_js_api::direct::ReturnScalar;
use exact_slab::ColKind;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

/// Generated Laser S + C bridge files for one `app.lsr`.
pub(crate) struct GeneratedLaser {
    pub types_lsr: String,
    pub entry_lsr: String,
    pub bridge_c: String,
}

/// Generates `exact_types.lsr`, `exact_entry.lsr`, and `exact_laser_bridge.c` from `AppIr`.
pub(crate) fn generate_laser_files(
    plans: &ContractPlans,
    export: &ExportDecl,
    direct: &AppDirectSurface,
    hooks: LaserHooks,
    pkgs_c: &str,
) -> Result<GeneratedLaser, String> {
    let ir = crate::ir::build(plans, export, direct)?;
    let schema = render_schema_c(&ir, "exact_lsr");
    let types_lsr = render_types_lsr(&ir, &schema.type_ids);
    let entry_lsr = render_entry_lsr(&ir, export, hooks);
    let bridge_c = bridge_c::render_bridge_c(&ir, export, hooks, &schema.c_code, pkgs_c);
    Ok(GeneratedLaser {
        types_lsr,
        entry_lsr,
        bridge_c,
    })
}

pub(crate) fn lsr_ident(name: &str) -> String {
    const KEYWORDS: &[&str] = &[
        "and", "as", "assert", "break", "const", "continue", "each", "edit", "else", "extern",
        "false", "fast", "fn", "for", "gives", "if", "in", "inline", "keep", "law", "let", "match",
        "needs", "not", "note", "open", "or", "pass", "pub", "read", "record", "return", "shared",
        "ships", "sum", "true", "try", "unset", "use", "var", "wait", "while", "with", "u8", "u16",
        "u32", "u64", "i8", "i16", "i32", "i64", "f32", "f64", "bool", "str", "copy", "take",
        "bits", "of_bits", "whole", "floor", "ceil", "trunc", "abs", "min", "max",
    ];
    let mut s = String::with_capacity(name.len());
    for (i, ch) in name.chars().enumerate() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            if i == 0 && ch.is_ascii_digit() {
                s.push('_');
            }
            s.push(ch);
        } else {
            s.push('_');
        }
    }
    if s.is_empty() || KEYWORDS.contains(&s.as_str()) {
        format!("f_{s}")
    } else {
        s
    }
}

fn lsr_str_lit(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for b in s.as_bytes() {
        match *b {
            b'"' => out.push_str("\\\""),
            b'\\' => out.push_str("\\\\"),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            b'\t' => out.push_str("\\t"),
            0x20..=0x7e => out.push(*b as char),
            other => {
                let _ = write!(out, "\\x{other:02x}");
            }
        }
    }
    out.push('"');
    out
}

fn lsr_enum_variant(val: &str) -> String {
    let mut out = String::new();
    let mut upper = true;
    for ch in val.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(if upper {
                ch.to_ascii_uppercase()
            } else {
                ch.to_ascii_lowercase()
            });
            upper = false;
        } else {
            upper = true;
        }
    }
    if out.is_empty() || out.as_bytes()[0].is_ascii_digit() {
        out.insert(0, 'V');
    }
    out
}

fn lsr_opt_name(inner: &TypeRef) -> String {
    match inner {
        TypeRef::Number => "OptNum".into(),
        TypeRef::Bool => "OptBool".into(),
        TypeRef::String | TypeRef::InlineStringEnum(_) => "OptStr".into(),
        TypeRef::Unit => "OptUnit".into(),
        TypeRef::StringEnum(n) | TypeRef::Record(n) | TypeRef::TaggedEnum(n) => {
            format!("Opt_{}", lsr_ident(n))
        }
        TypeRef::List(el) => format!("OptList_{}", lsr_type_suffix(el)),
        TypeRef::Option(el) => format!("OptOpt_{}", lsr_type_suffix(el)),
    }
}

fn lsr_type_suffix(ty: &TypeRef) -> String {
    match ty {
        TypeRef::Number => "Num".into(),
        TypeRef::Bool => "Bool".into(),
        TypeRef::String | TypeRef::InlineStringEnum(_) => "Str".into(),
        TypeRef::Unit => "Unit".into(),
        TypeRef::StringEnum(n) | TypeRef::Record(n) | TypeRef::TaggedEnum(n) => lsr_ident(n),
        TypeRef::Option(inner) => lsr_opt_name(inner),
        TypeRef::List(inner) => format!("List_{}", lsr_type_suffix(inner)),
    }
}

fn lsr_type_owned(ty: &TypeRef) -> String {
    match ty {
        TypeRef::Number => "f64".into(),
        TypeRef::Bool => "bool".into(),
        TypeRef::String | TypeRef::InlineStringEnum(_) => "u8[+]".into(),
        TypeRef::Unit => "u8".into(),
        TypeRef::StringEnum(n) | TypeRef::Record(n) | TypeRef::TaggedEnum(n) => lsr_ident(n),
        TypeRef::Option(inner) => lsr_opt_name(inner),
        TypeRef::List(inner) => format!("{}[+]", lsr_type_owned(inner)),
    }
}

fn lsr_type_param(ty: &TypeRef) -> String {
    match ty {
        TypeRef::String | TypeRef::InlineStringEnum(_) => "u8[]".into(),
        TypeRef::List(inner) => format!("{}[]", lsr_type_owned(inner)),
        other => lsr_type_owned(other),
    }
}

fn collect_options(ty: &TypeRef, seen: &mut BTreeMap<String, TypeRef>) {
    match ty {
        TypeRef::Option(inner) => {
            collect_options(inner, seen);
            let name = lsr_opt_name(inner);
            seen.entry(name).or_insert_with(|| (**inner).clone());
        }
        TypeRef::List(inner) => collect_options(inner, seen),
        _ => {}
    }
}

fn render_types_lsr(ir: &AppIr, type_ids: &BTreeMap<String, u32>) -> String {
    let mut out = String::from(
        "// Generated by Exact from app.contract (LLP 1279 D6). Do not edit.\nuse exact_app\n\n",
    );

    // 1. String enums (resolve aliases by generating matching sum + conversion).
    for e in &ir.string_enums {
        emit_string_enum(&mut out, e, ir);
    }

    // 2. Collect every `Option<T>` sum needed anywhere in records, tagged enums, or sources.
    let mut opts: BTreeMap<String, TypeRef> = BTreeMap::new();
    for r in &ir.records {
        for f in &r.fields {
            collect_options(&f.ty, &mut opts);
        }
    }
    for t in &ir.tagged_enums {
        for v in &t.variants {
            for f in &v.fields {
                collect_options(&f.ty, &mut opts);
            }
        }
    }
    for s in &ir.sources {
        if let Some(ret) = &s.ret {
            collect_options(ret, &mut opts);
        }
        for p in &s.params {
            if let SourceParamKind::Value(ty) = &p.kind {
                collect_options(ty, &mut opts);
            }
        }
    }

    // Emit primitive / enum options before records; record / tagged options after records.
    for (name, inner) in &opts {
        if matches!(
            inner,
            TypeRef::Number
                | TypeRef::Bool
                | TypeRef::String
                | TypeRef::InlineStringEnum(_)
                | TypeRef::Unit
                | TypeRef::StringEnum(_)
        ) {
            let _ = writeln!(
                out,
                "sum {name}: None, Some(v: {})\n",
                lsr_type_owned(inner)
            );
        }
    }

    // 3. Records (and their IBSL v1 Rows/Table/Builder helpers).
    for r in &ir.records {
        emit_record_decl(&mut out, r);
    }
    for t in &ir.tagged_enums {
        emit_tagged_decl(&mut out, t);
    }
    for (name, inner) in &opts {
        if !matches!(
            inner,
            TypeRef::Number
                | TypeRef::Bool
                | TypeRef::String
                | TypeRef::InlineStringEnum(_)
                | TypeRef::Unit
                | TypeRef::StringEnum(_)
        ) {
            let _ = writeln!(
                out,
                "sum {name}: None, Some(v: {})\n",
                lsr_type_owned(inner)
            );
        }
    }

    // 4. Plan Value encode/decode functions for every record & tagged enum.
    for r in &ir.records {
        emit_record_pv(&mut out, r, ir);
        if let Some(tbl) = &r.table {
            emit_record_table(&mut out, r, tbl);
        }
        emit_record_json(&mut out, r, type_ids);
    }
    for t in &ir.tagged_enums {
        emit_tagged_pv(&mut out, t, ir);
        emit_tagged_json(&mut out, t, type_ids);
    }

    // 5. Typed `answer_<source>` helpers for every exported active source.
    for s in ir.sources.iter().filter(|s| s.exported && s.active) {
        emit_source_answer(&mut out, s);
    }

    out
}

fn emit_string_enum(out: &mut String, e: &StringEnumIr, ir: &AppIr) {
    let ty = lsr_ident(&e.name);
    let vals: &[String] = if let Some(target) = &e.alias_of {
        ir.string_enums
            .iter()
            .find(|x| &x.name == target)
            .map_or(&e.values, |x| &x.values)
    } else {
        &e.values
    };
    let mut used = BTreeSet::new();
    let mut variants = Vec::with_capacity(vals.len());
    for v in vals {
        let mut vn = lsr_enum_variant(v);
        while !used.insert(vn.clone()) {
            vn.push('_');
        }
        variants.push((vn, v.as_str()));
    }
    let names: Vec<&str> = variants.iter().map(|(vn, _)| vn.as_str()).collect();
    let _ = writeln!(out, "sum {ty}: {}\n", names.join(", "));
    let _ = writeln!(out, "fn {ty}_wire(v: {ty}) -> u8[+]:\n\tmatch v:");
    for (vn, wire) in &variants {
        let _ = writeln!(out, "\t\t{vn}: return str({})", lsr_str_lit(wire));
    }
    let _ = writeln!(out, "\nfn {ty}_from_wire(s: u8[]) -> {ty} or ExactErr:");
    for (vn, wire) in &variants {
        let _ = writeln!(out, "\tif s == {}: return {ty}.{vn}", lsr_str_lit(wire));
    }
    let _ = writeln!(out, "\treturn ExactErr.Value\n");
}

fn emit_record_decl(out: &mut String, r: &RecordIr) {
    let ty = lsr_ident(&r.name);
    let _ = writeln!(out, "record {ty}:");
    if r.fields.is_empty() {
        out.push_str("\t_unused: u8\n");
    } else {
        for f in &r.fields {
            let _ = writeln!(out, "\t{}: {}", lsr_ident(&f.name), lsr_type_owned(&f.ty));
        }
    }
    out.push('\n');
}

fn emit_tagged_decl(out: &mut String, t: &TaggedEnumIr) {
    let ty = lsr_ident(&t.name);
    let _ = writeln!(out, "sum {ty}:");
    for v in &t.variants {
        let vn = lsr_ident(&v.name);
        if v.fields.is_empty() {
            let _ = writeln!(out, "\t{vn}");
        } else {
            let fields: Vec<String> = v
                .fields
                .iter()
                .map(|f| format!("{}: {}", lsr_ident(&f.name), lsr_type_owned(&f.ty)))
                .collect();
            let _ = writeln!(out, "\t{vn}({})", fields.join(", "));
        }
    }
    out.push('\n');
}

fn emit_pv_write_expr(out: &mut String, indent: &str, ty: &TypeRef, expr: &str, tmp: &mut usize) {
    match ty {
        TypeRef::Number => {
            let _ = writeln!(out, "{indent}pv_w_f64(edit b, {expr})");
        }
        TypeRef::Bool => {
            let _ = writeln!(out, "{indent}pv_w_bool(edit b, {expr})");
        }
        TypeRef::String | TypeRef::InlineStringEnum(_) => {
            let _ = writeln!(out, "{indent}pv_w_str(edit b, {expr})");
        }
        TypeRef::Unit => {
            let _ = writeln!(out, "{indent}pv_w_unit(edit b)");
        }
        TypeRef::StringEnum(en) => {
            let ety = lsr_ident(en);
            let _ = writeln!(out, "{indent}pv_w_str(edit b, {ety}_wire({expr}))");
        }
        TypeRef::Record(rn) => {
            let rty = lsr_ident(rn);
            let _ = writeln!(out, "{indent}pv_w_{rty}({expr}, edit b)");
        }
        TypeRef::TaggedEnum(tn) => {
            let tty = lsr_ident(tn);
            let _ = writeln!(out, "{indent}pv_w_{tty}({expr}, edit b)");
        }
        TypeRef::Option(inner) => {
            let v = format!("ov{}", *tmp);
            *tmp += 1;
            let _ = writeln!(out, "{indent}match {expr}:");
            let _ = writeln!(out, "{indent}\tNone: pv_w_none(edit b)");
            let _ = writeln!(out, "{indent}\tSome({v}):");
            let _ = writeln!(out, "{indent}\t\tpv_w_some(edit b)");
            emit_pv_write_expr(out, &format!("{indent}\t\t"), inner, &v, tmp);
        }
        TypeRef::List(inner) => {
            let item = format!("it{}", *tmp);
            *tmp += 1;
            let _ = writeln!(out, "{indent}pv_w_list(edit b, {expr}.len)");
            let _ = writeln!(out, "{indent}for {item} in {expr}:");
            emit_pv_write_expr(out, &format!("{indent}\t"), inner, &item, tmp);
        }
    }
}

fn lsr_owns_list_inner<'a>(ty: &'a TypeRef, ir: &'a AppIr, seen: &mut BTreeSet<&'a str>) -> bool {
    match ty {
        TypeRef::Number | TypeRef::Bool | TypeRef::Unit | TypeRef::StringEnum(_) => false,
        TypeRef::String | TypeRef::InlineStringEnum(_) | TypeRef::List(_) => true,
        TypeRef::Option(inner) => lsr_owns_list_inner(inner, ir, seen),
        TypeRef::Record(name) => {
            if !seen.insert(name.as_str()) {
                return false;
            }
            ir.records
                .iter()
                .find(|r| r.name == *name)
                .is_some_and(|r| {
                    r.fields
                        .iter()
                        .any(|f| lsr_owns_list_inner(&f.ty, ir, seen))
                })
        }
        TypeRef::TaggedEnum(name) => {
            if !seen.insert(name.as_str()) {
                return false;
            }
            ir.tagged_enums
                .iter()
                .find(|t| t.name == *name)
                .is_some_and(|t| {
                    t.variants
                        .iter()
                        .flat_map(|v| &v.fields)
                        .any(|f| lsr_owns_list_inner(&f.ty, ir, seen))
                })
        }
    }
}

fn lsr_owns_list(ty: &TypeRef, ir: &AppIr) -> bool {
    lsr_owns_list_inner(ty, ir, &mut BTreeSet::new())
}

fn lsr_move_expr(ty: &TypeRef, ir: &AppIr, var: &str) -> String {
    if lsr_owns_list(ty, ir) {
        format!("take(edit {var})")
    } else {
        var.to_owned()
    }
}

fn emit_pv_read_stmt(
    out: &mut String,
    indent: &str,
    ty: &TypeRef,
    ir: &AppIr,
    var: &str,
    tmp: &mut usize,
) {
    match ty {
        TypeRef::Number => {
            let _ = writeln!(out, "{indent}let {var} = try pv_r_f64(data, edit p)");
        }
        TypeRef::Bool => {
            let _ = writeln!(out, "{indent}let {var} = try pv_r_bool(data, edit p)");
        }
        TypeRef::String | TypeRef::InlineStringEnum(_) => {
            let _ = writeln!(out, "{indent}var {var} = try pv_r_str(data, edit p)");
        }
        TypeRef::Unit => {
            let _ = writeln!(
                out,
                "{indent}try pv_r_unit(data, edit p)\n{indent}let {var}: u8 = 0"
            );
        }
        TypeRef::StringEnum(en) => {
            let ety = lsr_ident(en);
            let s = format!("es{}", *tmp);
            *tmp += 1;
            let _ = writeln!(
                out,
                "{indent}let {s} = try pv_r_str(data, edit p)\n{indent}let {var} = try {ety}_from_wire({s})"
            );
        }
        TypeRef::Record(rn) => {
            let rty = lsr_ident(rn);
            let kw = if lsr_owns_list(ty, ir) { "var" } else { "let" };
            let _ = writeln!(out, "{indent}{kw} {var} = try pv_r_{rty}(data, edit p)");
        }
        TypeRef::TaggedEnum(tn) => {
            let tty = lsr_ident(tn);
            let kw = if lsr_owns_list(ty, ir) { "var" } else { "let" };
            let _ = writeln!(out, "{indent}{kw} {var} = try pv_r_{tty}(data, edit p)");
        }
        TypeRef::Option(inner) => {
            let opt = lsr_opt_name(inner);
            let has = format!("ho{}", *tmp);
            let iv = format!("iv{}", *tmp);
            *tmp += 1;
            let _ = writeln!(
                out,
                "{indent}let {has} = try pv_r_opt(data, edit p)\n\
                 {indent}var {var}: {opt} = {opt}.None\n\
                 {indent}if {has}:"
            );
            emit_pv_read_stmt(out, &format!("{indent}\t"), inner, ir, &iv, tmp);
            let _ = writeln!(
                out,
                "{indent}\t{var} = {opt}.Some(v: {})",
                lsr_move_expr(inner, ir, &iv)
            );
        }
        TypeRef::List(inner) => {
            let n = format!("ln{}", *tmp);
            let idx = format!("li{}", *tmp);
            let iv = format!("lv{}", *tmp);
            *tmp += 1;
            let _ = writeln!(
                out,
                "{indent}let {n} = try pv_r_list(data, edit p)\n\
                 {indent}var {var}: {}\n\
                 {indent}for {idx} in 0..<{n}:",
                lsr_type_owned(ty)
            );
            emit_pv_read_stmt(out, &format!("{indent}\t"), inner, ir, &iv, tmp);
            let _ = writeln!(
                out,
                "{indent}\t{var}.add({})",
                lsr_move_expr(inner, ir, &iv)
            );
        }
    }
}

fn emit_record_pv(out: &mut String, r: &RecordIr, ir: &AppIr) {
    let ty = lsr_ident(&r.name);
    let mut tmp = 0;
    let _ = writeln!(
        out,
        "fn pv_w_{ty}(v: {ty}, edit b: u8[+]):\n\tpv_w_rec(edit b, {})",
        r.fields.len()
    );
    for f in &r.fields {
        let fname = lsr_ident(&f.name);
        emit_pv_write_expr(out, "\t", &f.ty, &format!("v.{fname}"), &mut tmp);
    }
    let _ = writeln!(
        out,
        "\nfn pv_r_{ty}(data: u8[], edit p: PvPos) -> {ty} or ExactErr:\n\
         \tlet n = try pv_r_rec(data, edit p)\n\
         \tif n != {}: return ExactErr.Value",
        r.fields.len()
    );
    let mut args = Vec::with_capacity(r.fields.len());
    for f in &r.fields {
        let fname = lsr_ident(&f.name);
        let v = format!("rf_{fname}");
        emit_pv_read_stmt(out, "\t", &f.ty, ir, &v, &mut tmp);
        args.push(format!("{fname}: {}", lsr_move_expr(&f.ty, ir, &v)));
    }
    if args.is_empty() {
        let _ = writeln!(out, "\treturn {ty}()\n");
    } else {
        let _ = writeln!(out, "\treturn {ty}({})\n", args.join(", "));
    }
}

fn emit_tagged_pv(out: &mut String, t: &TaggedEnumIr, ir: &AppIr) {
    let ty = lsr_ident(&t.name);
    let mut tmp = 0;
    let _ = writeln!(
        out,
        "fn pv_w_{ty}(v: {ty}, edit b: u8[+]):\n\tpv_w_rec(edit b, {})\n\tmatch v:",
        t.plan_field_types.len()
    );
    for v in &t.variants {
        let vn = lsr_ident(&v.name);
        if v.fields.is_empty() {
            let _ = writeln!(out, "\t\t{vn}:");
        } else {
            let bindings: Vec<String> = v
                .fields
                .iter()
                .map(|f| format!("p_{}", lsr_ident(&f.name)))
                .collect();
            let _ = writeln!(out, "\t\t{vn}({}):", bindings.join(", "));
        }
        let _ = writeln!(out, "\t\t\tpv_w_str(edit b, {})", lsr_str_lit(&v.name));
        for slot in 1..t.plan_field_types.len() {
            if let Some(f) = v.fields.iter().find(|f| f.plan_index == slot) {
                out.push_str("\t\t\tpv_w_some(edit b)\n");
                emit_pv_write_expr(
                    out,
                    "\t\t\t",
                    &f.ty,
                    &format!("p_{}", lsr_ident(&f.name)),
                    &mut tmp,
                );
            } else {
                out.push_str("\t\t\tpv_w_none(edit b)\n");
            }
        }
    }
    let _ = writeln!(
        out,
        "\nfn pv_r_{ty}(data: u8[], edit p: PvPos) -> {ty} or ExactErr:\n\
         \tlet n = try pv_r_rec(data, edit p)\n\
         \tif n != {}: return ExactErr.Value\n\
         \tlet tag = try pv_r_str(data, edit p)",
        t.plan_field_types.len()
    );
    for v in &t.variants {
        let vn = lsr_ident(&v.name);
        let _ = writeln!(out, "\tif tag == {}:", lsr_str_lit(&v.name));
        if v.fields.is_empty() {
            for _ in 1..t.plan_field_types.len() {
                out.push_str("\t\ttry pv_r_skip(data, edit p, 0)\n");
            }
            let _ = writeln!(out, "\t\treturn {ty}.{vn}");
        } else {
            let mut inits = Vec::with_capacity(v.fields.len());
            for slot in 1..t.plan_field_types.len() {
                if let Some(f) = v.fields.iter().find(|f| f.plan_index == slot) {
                    let fname = lsr_ident(&f.name);
                    let fv = format!("vf_{fname}");
                    out.push_str("\t\tif not try pv_r_opt(data, edit p): return ExactErr.Value\n");
                    emit_pv_read_stmt(out, "\t\t", &f.ty, ir, &fv, &mut tmp);
                    inits.push(format!("{fname}: {}", lsr_move_expr(&f.ty, ir, &fv)));
                } else {
                    out.push_str("\t\ttry pv_r_skip(data, edit p, 0)\n");
                }
            }
            let _ = writeln!(out, "\t\treturn {ty}.{vn}({})", inits.join(", "));
        }
    }
    let _ = writeln!(out, "\treturn ExactErr.Value\n");
}

fn emit_record_table(out: &mut String, r: &RecordIr, tbl: &TableIr) {
    let ty = lsr_ident(&r.name);
    let sid = format!("{:#018x}", tbl.schema_id);
    let stride = tbl.stride;
    let mask = if tbl.has_null_mask { "true" } else { "false" };

    let _ = writeln!(
        out,
        "const {ty}_SCHEMA_ID: u64 = {sid}\n\
         const {ty}_STRIDE: u32 = {stride}\n\n\
         record {ty}Rows:\n\
         \thandle: u64\n\
         \tcount: u32\n\
         \t_: u8[4]\n\n\
         record {ty}Table:\n\
         \thandle: u64\n\n\
         fn {ty}Table_open(t: {ty}Table) -> {ty}Rows or ExactErr:\n\
         \tlet n = exact_lsr_table_open(t.handle, {ty}_SCHEMA_ID, {ty}_STRIDE, {mask})\n\
         \tif n == 0xffffffff: return ExactErr.Table\n\
         \treturn {ty}Rows(handle: t.handle, count: n)\n\n\
         fn {ty}Table_len(t: {ty}Table) -> u32:\n\
         \tlet n = exact_lsr_table_open(t.handle, {ty}_SCHEMA_ID, {ty}_STRIDE, {mask})\n\
         \treturn 0 if n == 0xffffffff else n\n\n\
         fn {ty}Table_retain(t: {ty}Table) -> {ty}Table:\n\
         \treturn {ty}Table(handle: exact_lsr_table_retain(t.handle))\n\n\
         fn {ty}Table_release(t: {ty}Table):\n\
         \texact_lsr_table_release(t.handle)\n\n\
         fn {ty}Table_bytes(t: {ty}Table) -> u8[+]:\n\
         \treturn table_bytes(t.handle)\n\n\
         fn {ty}Table_from_bytes(bytes: u8[]) -> {ty}Table or ExactErr:\n\
         \tlet h = exact_lsr_table_from_bytes(bytes, {ty}_SCHEMA_ID, {ty}_STRIDE, {mask})\n\
         \tif h == 0: return ExactErr.Table\n\
         \treturn {ty}Table(handle: h)\n\n\
         fn {ty}Rows_len(rows: {ty}Rows) -> u32:\n\
         \treturn rows.count\n"
    );

    for col in &tbl.columns {
        emit_table_col_accessor(out, &ty, col);
    }

    // Tracked C-backed IBSL v1 table builder for this record (zero-copy finish, any size on native).
    let _ = writeln!(
        out,
        "record {ty}Builder:\n\
         \thandle: u64\n\n\
         fn {ty}Builder_new() -> {ty}Builder:\n\
         \treturn {ty}Builder(handle: exact_lsr_builder_new({ty}_SCHEMA_ID, {ty}_STRIDE, {mask}))\n\n\
         fn {ty}Builder_push(edit b: {ty}Builder, row: {ty}) or ExactErr:\n\
         \tif not exact_lsr_builder_begin_row(b.handle): return ExactErr.Table"
    );
    for (f, col) in r.fields.iter().zip(&tbl.columns) {
        let fname = lsr_ident(&f.name);
        let off = col.offset;
        let fi = col.field_index;
        match (col.kind, col.nullable, &col.string_enum) {
            (ColKind::F64, false, _) => {
                let _ = writeln!(
                    out,
                    "\tif not exact_lsr_builder_put_f64(b.handle, {off}, row.{fname}): return ExactErr.Table"
                );
            }
            (ColKind::F64, true, _) => {
                let _ = writeln!(
                    out,
                    "\tmatch row.{fname}:\n\
                     \t\tNone: exact_lsr_builder_set_null(b.handle, {fi})\n\
                     \t\tSome(v):\n\
                     \t\t\tif not exact_lsr_builder_put_f64(b.handle, {off}, v): return ExactErr.Table"
                );
            }
            (ColKind::Bool, false, _) => {
                let _ = writeln!(
                    out,
                    "\texact_lsr_builder_put_bool(b.handle, {off}, row.{fname})"
                );
            }
            (ColKind::Bool, true, _) => {
                let _ = writeln!(
                    out,
                    "\tmatch row.{fname}:\n\
                     \t\tNone: exact_lsr_builder_set_null(b.handle, {fi})\n\
                     \t\tSome(v): exact_lsr_builder_put_bool(b.handle, {off}, v)"
                );
            }
            (ColKind::Str, false, None) => {
                let _ = writeln!(
                    out,
                    "\tif not exact_lsr_builder_put_str(b.handle, {off}, row.{fname}): return ExactErr.Table"
                );
            }
            (ColKind::Str, true, None) => {
                let _ = writeln!(
                    out,
                    "\tmatch row.{fname}:\n\
                     \t\tNone: exact_lsr_builder_set_null(b.handle, {fi})\n\
                     \t\tSome(v):\n\
                     \t\t\tif not exact_lsr_builder_put_str(b.handle, {off}, v): return ExactErr.Table"
                );
            }
            (ColKind::Str, false, Some(en)) => {
                let ety = lsr_ident(en);
                let _ = writeln!(
                    out,
                    "\tif not exact_lsr_builder_put_str(b.handle, {off}, {ety}_wire(row.{fname})): return ExactErr.Table"
                );
            }
            (ColKind::Str, true, Some(en)) => {
                let ety = lsr_ident(en);
                let _ = writeln!(
                    out,
                    "\tmatch row.{fname}:\n\
                     \t\tNone: exact_lsr_builder_set_null(b.handle, {fi})\n\
                     \t\tSome(v):\n\
                     \t\t\tif not exact_lsr_builder_put_str(b.handle, {off}, {ety}_wire(v)): return ExactErr.Table"
                );
            }
            _ => {}
        }
    }
    let _ = writeln!(
        out,
        "\texact_lsr_builder_commit_row(b.handle)\n\n\
         fn {ty}Builder_finish(b: {ty}Builder) -> {ty}Table or ExactErr:\n\
         \tlet h = exact_lsr_builder_finish(b.handle)\n\
         \tif h == 0: return ExactErr.Table\n\
         \treturn {ty}Table(handle: h)\n\n\
         fn {ty}Builder_free(b: {ty}Builder):\n\
         \texact_lsr_builder_free(b.handle)\n\n\
         fn {ty}Table_from_list(items: {ty}[]) -> {ty}Table or ExactErr:\n\
         \tvar b = {ty}Builder_new()\n\
         \tfor item in items:\n\
         \t\ttry {ty}Builder_push(edit b, item)\n\
         \treturn try {ty}Builder_finish(b)\n"
    );
}

fn emit_table_col_accessor(out: &mut String, ty: &str, col: &TableColIr) {
    let fname = lsr_ident(&col.name);
    let off = col.offset;
    let fi = col.field_index;
    match (col.kind, col.nullable, &col.string_enum) {
        (ColKind::F64, false, _) => {
            let _ = writeln!(
                out,
                "fn {ty}Rows_{fname}(rows: {ty}Rows, i: u32) -> f64:\n\
                 \treturn exact_lsr_slab_f64(rows.handle, i, {ty}_STRIDE, {off})\n"
            );
        }
        (ColKind::F64, true, _) => {
            let _ = writeln!(
                out,
                "fn {ty}Rows_{fname}(rows: {ty}Rows, i: u32) -> OptNum:\n\
                 \tif exact_lsr_slab_is_null(rows.handle, i, {ty}_STRIDE, {fi}): return OptNum.None\n\
                 \treturn OptNum.Some(v: exact_lsr_slab_f64(rows.handle, i, {ty}_STRIDE, {off}))\n"
            );
        }
        (ColKind::Bool, false, _) => {
            let _ = writeln!(
                out,
                "fn {ty}Rows_{fname}(rows: {ty}Rows, i: u32) -> bool:\n\
                 \treturn exact_lsr_slab_bool(rows.handle, i, {ty}_STRIDE, {off})\n"
            );
        }
        (ColKind::Bool, true, _) => {
            let _ = writeln!(
                out,
                "fn {ty}Rows_{fname}(rows: {ty}Rows, i: u32) -> OptBool:\n\
                 \tif exact_lsr_slab_is_null(rows.handle, i, {ty}_STRIDE, {fi}): return OptBool.None\n\
                 \treturn OptBool.Some(v: exact_lsr_slab_bool(rows.handle, i, {ty}_STRIDE, {off}))\n"
            );
        }
        (ColKind::Str, false, None) => {
            let _ = writeln!(
                out,
                "fn {ty}Rows_{fname}(rows: {ty}Rows, i: u32) -> u8[+]:\n\
                 \treturn slab_str(rows.handle, i, {ty}_STRIDE, {off})\n"
            );
        }
        (ColKind::Str, true, None) => {
            let _ = writeln!(
                out,
                "fn {ty}Rows_{fname}(rows: {ty}Rows, i: u32) -> OptStr:\n\
                 \tif exact_lsr_slab_is_null(rows.handle, i, {ty}_STRIDE, {fi}): return OptStr.None\n\
                 \treturn OptStr.Some(v: slab_str(rows.handle, i, {ty}_STRIDE, {off}))\n"
            );
        }
        (ColKind::Str, false, Some(en)) => {
            let ety = lsr_ident(en);
            let _ = writeln!(
                out,
                "fn {ty}Rows_{fname}(rows: {ty}Rows, i: u32) -> {ety} or ExactErr:\n\
                 \treturn {ety}_from_wire(slab_str(rows.handle, i, {ty}_STRIDE, {off}))\n"
            );
        }
        (ColKind::Str, true, Some(en)) => {
            let ety = lsr_ident(en);
            let opt = format!("Opt_{ety}");
            let _ = writeln!(
                out,
                "fn {ty}Rows_{fname}(rows: {ty}Rows, i: u32) -> {opt} or ExactErr:\n\
                 \tif exact_lsr_slab_is_null(rows.handle, i, {ty}_STRIDE, {fi}): return {opt}.None\n\
                 \tlet v = try {ety}_from_wire(slab_str(rows.handle, i, {ty}_STRIDE, {off}))\n\
                 \treturn {opt}.Some(v:)\n"
            );
        }
        _ => {}
    }
}

fn emit_record_json(out: &mut String, r: &RecordIr, type_ids: &BTreeMap<String, u32>) {
    let ty = lsr_ident(&r.name);
    let rec_tid = type_ids
        .get(&type_key(&TypeRef::Record(r.name.clone())))
        .copied()
        .unwrap_or(0);
    let list_tid = type_ids
        .get(&type_key(&TypeRef::List(Box::new(TypeRef::Record(
            r.name.clone(),
        )))))
        .copied()
        .unwrap_or(0);
    let _ = writeln!(
        out,
        "fn {ty}_from_json(data: u8[]) -> {ty} or ExactErr:\n\
         \tlet pv = try json_decode_pv({rec_tid}, data)\n\
         \tvar p = PvPos(at: 0)\n\
         \treturn pv_r_{ty}(pv, edit p)\n\n\
         fn {ty}_to_json(v: {ty}) -> u8[+] or ExactErr:\n\
         \tvar pv: u8[+]\n\
         \tpv_w_{ty}(v, edit pv)\n\
         \treturn json_encode_pv({rec_tid}, pv)\n\n\
         fn {ty}_list_from_json(data: u8[]) -> {ty}[+] or ExactErr:\n\
         \tlet pv = try json_decode_pv({list_tid}, data)\n\
         \tvar p = PvPos(at: 0)\n\
         \tlet n = try pv_r_list(pv, edit p)\n\
         \tvar items: {ty}[+]\n\
         \tfor i in 0..<n:\n\
         \t\titems.add(try pv_r_{ty}(pv, edit p))\n\
         \treturn items\n\n\
         fn {ty}_list_to_json(items: {ty}[]) -> u8[+] or ExactErr:\n\
         \tvar pv: u8[+]\n\
         \tpv_w_list(edit pv, items.len)\n\
         \tfor item in items:\n\
         \t\tpv_w_{ty}(item, edit pv)\n\
         \treturn json_encode_pv({list_tid}, pv)\n"
    );
}

fn emit_tagged_json(out: &mut String, t: &TaggedEnumIr, type_ids: &BTreeMap<String, u32>) {
    let ty = lsr_ident(&t.name);
    let tid = type_ids
        .get(&type_key(&TypeRef::TaggedEnum(t.name.clone())))
        .copied()
        .unwrap_or(0);
    let _ = writeln!(
        out,
        "fn {ty}_from_json(data: u8[]) -> {ty} or ExactErr:\n\
         \tlet pv = try json_decode_pv({tid}, data)\n\
         \tvar p = PvPos(at: 0)\n\
         \treturn pv_r_{ty}(pv, edit p)\n\n\
         fn {ty}_to_json(v: {ty}) -> u8[+] or ExactErr:\n\
         \tvar pv: u8[+]\n\
         \tpv_w_{ty}(v, edit pv)\n\
         \treturn json_encode_pv({tid}, pv)\n"
    );
}

fn emit_source_answer(out: &mut String, s: &SourceIr) {
    let sname = lsr_ident(s.method());
    if let Some(tbl) = &s.ret_table {
        let rty = lsr_ident(&tbl.name);
        let _ = writeln!(
            out,
            "fn answer_{sname}(call: u64, val: {rty}Table):\n\
             \texact_lsr_answer_table(call, val.handle)\n"
        );
        return;
    }
    let mut tmp = 0;
    let ret = s.ret.as_ref().unwrap_or(&TypeRef::Unit);
    if matches!(ret, TypeRef::Unit) {
        let _ = writeln!(
            out,
            "fn answer_{sname}(call: u64):\n\
             \tvar b: u8[+]\n\
             \tpv_w_unit(edit b)\n\
             \texact_lsr_answer_raw(call, b)\n"
        );
    } else {
        let _ = writeln!(
            out,
            "fn answer_{sname}(call: u64, val: {}):\n\
             \tvar b: u8[+]",
            lsr_type_param(ret)
        );
        emit_pv_write_expr(out, "\t", ret, "val", &mut tmp);
        out.push_str("\texact_lsr_answer_raw(call, b)\n\n");
    }
}

fn render_entry_lsr(ir: &AppIr, export: &ExportDecl, hooks: LaserHooks) -> String {
    let mut out = String::from(
        "// Generated Exact entry for app.lsr (LLP 1279 D1, D6). Do not edit.\n\
         use exact_app\n\
         use exact_types\n\
         use app\n\n",
    );
    let has_sources = !export.sources.is_empty();
    if has_sources {
        out.push_str("record ExactAppBox:\n\tapp: App\n\t_keep: u8[+]\n\n");
        if hooks.has_app_init {
            if hooks.has_app_init_rt {
                out.push_str(
                    "pub fn exact_laser_init(edit box: ExactAppBox, rt: u64):\n\tapp_init(edit box.app, rt)\n\n",
                );
            } else {
                out.push_str(
                    "pub fn exact_laser_init(edit box: ExactAppBox, rt: u64):\n\tapp_init(edit box.app)\n\n",
                );
            }
        }
        out.push_str(
            "pub fn exact_laser_dispatch(edit box: ExactAppBox, call: u64, source: u8[], data: u8[], views: u64[]) -> bool:\n",
        );
        let mut tmp = 0;
        let active_sources: Vec<&SourceIr> = ir
            .sources
            .iter()
            .filter(|s| s.exported && s.active)
            .collect();
        for s in &active_sources {
            let fn_name = lsr_ident(s.method());
            let _ = writeln!(out, "\tif source == {}:", lsr_str_lit(&s.name));
            let _ = writeln!(
                out,
                "\t\tvar p = PvPos(at: 0)\n\
                 \t\tlet n_args = pv_r_list(data, edit p) else:\n\
                 \t\t\texact_fail(call, \"E_ARGUMENTS\", \"bad args\")\n\
                 \t\t\treturn true\n\
                 \t\tif n_args != {} or views.len != {}:\n\
                 \t\t\texact_fail(call, \"E_ARGUMENTS\", \"argument count mismatch\")\n\
                 \t\t\treturn true",
                s.scalar_count, s.table_count
            );
            let mut table_i = 0usize;
            let mut call_args = vec!["edit box.app".to_owned(), "call".to_owned()];
            for (idx, p) in s.params.iter().enumerate() {
                match &p.kind {
                    SourceParamKind::Value(ty) => {
                        let av = format!("a{idx}");
                        emit_pv_read_or_fail(&mut out, "\t\t", ty, ir, &av, &mut tmp);
                        call_args.push(av);
                    }
                    SourceParamKind::Table { record, .. } => {
                        let rty = lsr_ident(record);
                        let av = format!("a{idx}");
                        let _ =
                            writeln!(out, "\t\tlet {av} = {rty}Table(handle: views[{table_i}])");
                        table_i += 1;
                        call_args.push(av);
                    }
                }
            }
            let _ = writeln!(
                out,
                "\t\t{fn_name}({})\n\t\treturn true",
                call_args.join(", ")
            );
        }
        out.push_str("\treturn false\n\n");

        out.push_str(
            "pub fn exact_laser_http(edit box: ExactAppBox, call: u64, tag: u64, ctx: u64, rep_h: u64, status: u32, ok: bool):\n",
        );
        if hooks.has_on_http {
            out.push_str(
                "\ton_http(edit box.app, call, tag, ctx, HttpReply(handle: rep_h, status:, ok:))\n\n",
            );
        } else {
            out.push_str("\tpass\n\n");
        }

        out.push_str("pub fn exact_laser_drop(edit box: ExactAppBox, tag: u64, ctx: u64):\n");
        if hooks.has_on_drop {
            out.push_str("\ton_drop(edit box.app, tag, ctx)\n\n");
        } else {
            out.push_str("\tpass\n\n");
        }

        out.push_str("pub fn exact_laser_timer(edit box: ExactAppBox, call: u64, tid: u64, tag: u64, ctx: u64):\n");
        if hooks.has_on_timer {
            out.push_str("\ton_timer(edit box.app, call, tid, tag, ctx)\n\n");
        } else {
            out.push_str("\tpass\n\n");
        }

        out.push_str("pub fn exact_laser_life(edit box: ExactAppBox, rt: u64, kind: u32, task_id: u64, tag: u64, ctx: u64):\n");
        if hooks.has_on_life {
            out.push_str("\ton_life(edit box.app, rt, kind, task_id, tag, ctx)\n\n");
        } else {
            out.push_str("\tpass\n\n");
        }

        out.push_str("pub fn exact_laser_service(edit box: ExactAppBox, call: u64, tag: u64, ctx: u64, rep_h: u64, task_id: u64, remaining_ms: u64, ok: bool, has_data: bool, has_remaining_ms: bool):\n");
        if hooks.has_on_service {
            out.push_str("\ton_service(edit box.app, call, tag, ctx, SvcReply(handle: rep_h, task_id:, remaining_ms:, ok:, has_data:, has_remaining_ms:))\n\n");
        } else {
            out.push_str("\tpass\n\n");
        }

        out.push_str("pub fn exact_laser_http_stream(edit box: ExactAppBox, call: u64, req_id: u64, kind: u32, flags: u32, handle: u64, a: u64, b: u64, tag: u64, ctx: u64):\n");
        if hooks.has_on_http_stream {
            out.push_str("\ton_http_stream(edit box.app, call, req_id, HttpStreamEvent(handle:, a:, b:, kind:, flags:), tag, ctx)\n\n");
        } else {
            out.push_str("\tpass\n\n");
        }

        out.push_str("pub fn exact_laser_transfer(edit box: ExactAppBox, call: u64, tag: u64, ctx: u64, kind: u32, handle: u64, ok: bool):\n");
        if hooks.has_on_transfer {
            out.push_str("\ton_transfer(edit box.app, call, tag, ctx, TransferEvent(handle:, kind:, ok:))\n\n");
        } else {
            out.push_str("\tpass\n\n");
        }

        out.push_str("pub fn exact_laser_ws(edit box: ExactAppBox, rt: u64, sock_id: u64, kind: u32, code: u32, handle: u64, tag: u64, ctx: u64):\n");
        if hooks.has_on_ws {
            out.push_str(
                "\ton_ws(edit box.app, rt, sock_id, WsEvent(handle:, kind:, code:), tag, ctx)\n\n",
            );
        } else {
            out.push_str("\tpass\n\n");
        }

        out.push_str("pub fn exact_laser_package(edit box: ExactAppBox, rt: u64, call: u64, tag: u64, ctx: u64, ev_kind: u32, rep_h: u64, ok: bool):\n");
        if hooks.has_on_package {
            out.push_str("\ton_package(edit box.app, call, tag, ctx, PkgReply(handle: rep_h, rt:, event_kind: ev_kind, ok:))\n\n");
        } else {
            out.push_str("\tpass\n\n");
        }

        out.push_str("pub fn exact_laser_file_change(edit box: ExactAppBox, rt: u64, watch_id: u64, change_kind: u32, path: u8[], tag: u64, ctx: u64):\n");
        if hooks.has_on_file_change {
            out.push_str(
                "\ton_file_change(edit box.app, rt, watch_id, change_kind, path, tag, ctx)\n\n",
            );
        } else {
            out.push_str("\tpass\n\n");
        }

        out.push_str("pub fn exact_laser_on_main(pk: u32, a_app: u64, a_act: u64, jvm: u64, cl: u64, i_scene: u64, i_win: u64, i_vc: u64, m_win: u64, w_hwnd: u64, l_gtk: u64, w_app: u64, w_device: u64, tag: u64, ctx: u64) -> u64:\n");
        if hooks.has_on_main {
            out.push_str(
                "\tlet h = PlatformHandles(android_application: a_app, android_activity: a_act, java_vm: jvm, class_loader: cl, ios_window_scene: i_scene, ios_window: i_win, ios_view_controller: i_vc, macos_window: m_win, windows_hwnd: w_hwnd, linux_gtk_window: l_gtk, watchos_application: w_app, watchos_device: w_device, platform_kind: pk)\n\
                 \treturn on_main(h, tag, ctx)\n\n",
            );
        } else {
            out.push_str("\treturn u64(pk)\n\n");
        }

        out.push_str("pub fn exact_laser_platform(edit box: ExactAppBox, call: u64, tag: u64, ctx: u64, result: u64, ok: bool):\n");
        if hooks.has_on_platform {
            out.push_str("\ton_platform(edit box.app, call, tag, ctx, result, ok)\n\n");
        } else {
            out.push_str("\tpass\n\n");
        }

        out.push_str("pub fn exact_laser_stream_demand(edit box: ExactAppBox, call: u64, credits: u32, tag: u64, ctx: u64):\n");
        if hooks.has_on_stream_demand {
            out.push_str("\ton_stream_demand(edit box.app, call, credits, tag, ctx)\n\n");
        } else {
            out.push_str("\tpass\n\n");
        }

        out.push_str(
            "pub fn exact_laser_wake(edit box: ExactAppBox, rt: u64, tag: u64, ctx: u64):\n",
        );
        if hooks.has_on_wake {
            out.push_str("\ton_wake(edit box.app, rt, tag, ctx)\n\n");
        } else {
            out.push_str("\tpass\n\n");
        }
    } else {
        out.push_str("record ExactAppBox:\n\t_keep: u8[+]\n\n");
        out.push_str("pub fn exact_laser_noop(edit box: ExactAppBox):\n\tpass\n\n");
    }

    // Direct function entry doors (C ABI friendly: scalars + u8[] + view handle + out buffer).
    for f in &ir.direct_functions {
        emit_direct_door(&mut out, f);
    }

    out
}

fn emit_pv_read_or_fail(
    out: &mut String,
    indent: &str,
    ty: &TypeRef,
    ir: &AppIr,
    var: &str,
    tmp: &mut usize,
) {
    // Wrap fallible read in a helper match so `exact_laser_dispatch` stays infallible (`-> bool`).
    match ty {
        TypeRef::Number => {
            let _ = writeln!(
                out,
                "{indent}let {var} = pv_r_f64(data, edit p) else:\n\
                 {indent}\texact_fail(call, \"E_ARGUMENTS\", \"invalid number\")\n\
                 {indent}\treturn true"
            );
        }
        TypeRef::Bool => {
            let _ = writeln!(
                out,
                "{indent}let {var} = pv_r_bool(data, edit p) else:\n\
                 {indent}\texact_fail(call, \"E_ARGUMENTS\", \"invalid bool\")\n\
                 {indent}\treturn true"
            );
        }
        TypeRef::String | TypeRef::InlineStringEnum(_) => {
            let _ = writeln!(
                out,
                "{indent}var {var} = pv_r_str(data, edit p) else:\n\
                 {indent}\texact_fail(call, \"E_ARGUMENTS\", \"invalid string\")\n\
                 {indent}\treturn true"
            );
        }
        TypeRef::Unit => {
            let _ = writeln!(
                out,
                "{indent}pv_r_unit(data, edit p) else:\n\
                 {indent}\texact_fail(call, \"E_ARGUMENTS\", \"invalid unit\")\n\
                 {indent}\treturn true\n\
                 {indent}let {var}: u8 = 0"
            );
        }
        TypeRef::StringEnum(en) => {
            let ety = lsr_ident(en);
            let s = format!("es{}", *tmp);
            *tmp += 1;
            let _ = writeln!(
                out,
                "{indent}let {s} = pv_r_str(data, edit p) else:\n\
                 {indent}\texact_fail(call, \"E_ARGUMENTS\", \"invalid enum\")\n\
                 {indent}\treturn true\n\
                 {indent}let {var} = {ety}_from_wire({s}) else:\n\
                 {indent}\texact_fail(call, \"E_ARGUMENTS\", \"unknown enum\")\n\
                 {indent}\treturn true"
            );
        }
        TypeRef::Record(rn) => {
            let rty = lsr_ident(rn);
            let kw = if lsr_owns_list(ty, ir) { "var" } else { "let" };
            let _ = writeln!(
                out,
                "{indent}{kw} {var} = pv_r_{rty}(data, edit p) else:\n\
                 {indent}\texact_fail(call, \"E_ARGUMENTS\", \"invalid {rty}\")\n\
                 {indent}\treturn true"
            );
        }
        TypeRef::TaggedEnum(tn) => {
            let tty = lsr_ident(tn);
            let kw = if lsr_owns_list(ty, ir) { "var" } else { "let" };
            let _ = writeln!(
                out,
                "{indent}{kw} {var} = pv_r_{tty}(data, edit p) else:\n\
                 {indent}\texact_fail(call, \"E_ARGUMENTS\", \"invalid {tty}\")\n\
                 {indent}\treturn true"
            );
        }
        TypeRef::Option(inner) => {
            let opt = lsr_opt_name(inner);
            let has = format!("ho{}", *tmp);
            let iv = format!("iv{}", *tmp);
            *tmp += 1;
            let _ = writeln!(
                out,
                "{indent}let {has} = pv_r_opt(data, edit p) else:\n\
                 {indent}\texact_fail(call, \"E_ARGUMENTS\", \"invalid option\")\n\
                 {indent}\treturn true\n\
                 {indent}var {var}: {opt} = {opt}.None\n\
                 {indent}if {has}:"
            );
            emit_pv_read_or_fail(out, &format!("{indent}\t"), inner, ir, &iv, tmp);
            let _ = writeln!(
                out,
                "{indent}\t{var} = {opt}.Some(v: {})",
                lsr_move_expr(inner, ir, &iv)
            );
        }
        TypeRef::List(inner) => {
            let n = format!("ln{}", *tmp);
            let idx = format!("li{}", *tmp);
            let iv = format!("lv{}", *tmp);
            *tmp += 1;
            let _ = writeln!(
                out,
                "{indent}let {n} = pv_r_list(data, edit p) else:\n\
                 {indent}\texact_fail(call, \"E_ARGUMENTS\", \"invalid list\")\n\
                 {indent}\treturn true\n\
                 {indent}var {var}: {}\n\
                 {indent}for {idx} in 0..<{n}:",
                lsr_type_owned(ty)
            );
            emit_pv_read_or_fail(out, &format!("{indent}\t"), inner, ir, &iv, tmp);
            let _ = writeln!(
                out,
                "{indent}\t{var}.add({})",
                lsr_move_expr(inner, ir, &iv)
            );
        }
    }
}

fn emit_direct_door(out: &mut String, f: &DirectFnIr) {
    let fname = lsr_ident(&f.name);
    let mut door_params = Vec::new();
    let mut call_args = Vec::new();
    for (i, p) in f.params.iter().enumerate() {
        match p {
            DirectParamIr::Number => {
                door_params.push(format!("p{i}: f64"));
                call_args.push(format!("p{i}"));
            }
            DirectParamIr::Bool => {
                door_params.push(format!("p{i}: bool"));
                call_args.push(format!("p{i}"));
            }
            DirectParamIr::String => {
                door_params.push(format!("p{i}: u8[]"));
                call_args.push(format!("p{i}"));
            }
            DirectParamIr::Table { record, owned, .. } => {
                let rty = lsr_ident(record);
                door_params.push(format!("p{i}_h: u64"));
                if *owned {
                    call_args.push(format!("{rty}Table(handle: p{i}_h)"));
                } else {
                    door_params.push(format!("p{i}_n: u32"));
                    call_args.push(format!("{rty}Rows(handle: p{i}_h, count: p{i}_n)"));
                }
            }
        }
    }
    door_params.push("edit out_bytes: u8[]".into());
    let _ = writeln!(
        out,
        "pub fn exact_laser_direct_{fname}({}) -> i32:",
        door_params.join(", ")
    );
    if matches!(f.ret, DirectReturnIr::Unit) {
        if f.fallible {
            let _ = writeln!(out, "\t{fname}({}) else: return -4", call_args.join(", "));
        } else {
            let _ = writeln!(out, "\t{fname}({})", call_args.join(", "));
        }
        out.push_str("\treturn 0\n\n");
        return;
    }
    if f.fallible {
        let _ = writeln!(
            out,
            "\tlet res = {fname}({}) else: return -4",
            call_args.join(", ")
        );
    } else {
        let _ = writeln!(out, "\tlet res = {fname}({})", call_args.join(", "));
    }
    match &f.ret {
        DirectReturnIr::Unit => unreachable!(),
        DirectReturnIr::String if f.decoder() => {
            out.push_str("\treturn exact_lsr_direct_ret_bytes(res)\n\n");
        }
        DirectReturnIr::String => {
            out.push_str("\treturn exact_lsr_direct_ret_str(res)\n\n");
        }
        DirectReturnIr::Number => {
            out.push_str(
                "\tif not is_finite(res): return -4\n\
                 \tlet b = bits(res)\n\
                 \tfor k in 0..<8: out_bytes[k] = u8((b >> (k * 8)) & 255)\n\
                 \treturn 0\n\n",
            );
        }
        DirectReturnIr::Bool => {
            out.push_str("\tout_bytes[0] = 1 if res else 0\n\treturn 0\n\n");
        }
        DirectReturnIr::Record { layout, .. } => {
            let _ = writeln!(out, "\tfor k in 0..<{}: out_bytes[k] = 0", layout.size);
            for (field_name, kind, off) in &layout.fields {
                let fl = lsr_ident(field_name);
                match kind {
                    ReturnScalar::Number => {
                        let _ = writeln!(
                            out,
                            "\tif not is_finite(res.{fl}): return -4\n\
                             \tlet b_{fl} = bits(res.{fl})\n\
                             \tfor k in 0..<8: out_bytes[{off} + k] = u8((b_{fl} >> (k * 8)) & 255)"
                        );
                    }
                    ReturnScalar::Bool => {
                        let _ = writeln!(out, "\tout_bytes[{off}] = 1 if res.{fl} else 0");
                    }
                }
            }
            out.push_str("\treturn 0\n\n");
        }
        DirectReturnIr::Table { .. } => {
            out.push_str(
                "\tlet h = res.handle\n\
                 \tfor k in 0..<8: out_bytes[k] = u8((h >> (k * 8)) & 255)\n\
                 \treturn 0\n\n",
            );
        }
    }
}
