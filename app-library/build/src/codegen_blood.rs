//! Generates `src/exact_types.blood`, `src/exact_entry.blood`, and `src/exact_blood_bridge.c`
//! from the language-neutral [`AppIr`] for Blood 0.0.28 app code (LLP 1279 D1, D4, D6).

#[path = "codegen_blood_c.rs"]
mod bridge_c;

use crate::codegen::ContractPlans;
use crate::codegen_schema_c::{render_schema_c, type_key};
use crate::direct::{AppDirectSurface, ExportDecl};
use crate::direct_blood::BloodHooks;
use crate::ir::{
    AppIr, DirectFnIr, DirectParamIr, DirectReturnIr, RecordIr, SourceIr, SourceParamKind,
    StringEnumIr, TableColIr, TableIr, TaggedEnumIr, TypeRef,
};
use exact_js_api::direct::ReturnScalar;
use exact_slab::ColKind;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

/// Generated Blood + C bridge sources for one `app.blood`.
pub(crate) struct GeneratedBlood {
    pub types_blood: String,
    pub entry_blood: String,
    pub bridge_c: String,
}

/// Generates `exact_types.blood`, `exact_entry.blood`, and `exact_blood_bridge.c` from `AppIr`.
pub(crate) fn generate_blood_files(
    plans: &ContractPlans,
    export: &ExportDecl,
    direct: &AppDirectSurface,
    hooks: &BloodHooks,
    pkgs_c: &str,
) -> Result<GeneratedBlood, String> {
    let ir = crate::ir::build(plans, export, direct)?;
    let schema = render_schema_c(&ir, "exact_bld");
    let types_blood = render_types_blood(&ir, &schema.type_ids);
    let entry_blood = render_entry_blood(&ir, export, hooks);
    let bridge_c = bridge_c::render_bridge_c(&ir, export, &schema.c_code, pkgs_c);
    Ok(GeneratedBlood {
        types_blood,
        entry_blood,
        bridge_c,
    })
}

pub(crate) fn bld_ident(name: &str) -> String {
    const KEYWORDS: &[&str] = &[
        "as",
        "assert",
        "break",
        "catch",
        "const",
        "continue",
        "defer",
        "else",
        "enum",
        "ensures",
        "errdefer",
        "extern",
        "fail",
        "fails",
        "false",
        "fn",
        "for",
        "from",
        "if",
        "impl",
        "in",
        "is",
        "let",
        "linear",
        "loop",
        "match",
        "move",
        "mut",
        "namespace",
        "needs",
        "priv",
        "provide",
        "pub",
        "requires",
        "region",
        "return",
        "self",
        "Self",
        "service",
        "shareable",
        "struct",
        "test",
        "trait",
        "true",
        "try",
        "type",
        "use",
        "view",
        "where",
        "while",
        "bool",
        "f32",
        "f64",
        "i8",
        "i16",
        "i32",
        "i64",
        "u8",
        "u16",
        "u32",
        "u64",
        "str",
        "Vec",
        "Option",
        "Result",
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

fn bld_str_lit(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for b in s.as_bytes() {
        match *b {
            b'"' => out.push_str("\\\""),
            b'\\' => out.push_str("\\\\"),
            b'$' => out.push_str("\\$"),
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

fn bld_enum_variant(val: &str) -> String {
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

fn bld_type(ty: &TypeRef, prefix: &str) -> String {
    match ty {
        TypeRef::Number => "f64".into(),
        TypeRef::Bool => "bool".into(),
        TypeRef::String | TypeRef::InlineStringEnum(_) => "str".into(),
        TypeRef::Unit => "()".into(),
        TypeRef::StringEnum(n) | TypeRef::Record(n) | TypeRef::TaggedEnum(n) => {
            format!("{prefix}{}", bld_ident(n))
        }
        TypeRef::Option(inner) => format!("Option<{}>", bld_type(inner, prefix)),
        TypeRef::List(inner) => format!("Vec<{}>", bld_type(inner, prefix)),
    }
}

fn is_copy_ty(ty: &TypeRef, ir: &AppIr) -> bool {
    match ty {
        TypeRef::Number | TypeRef::Bool | TypeRef::Unit | TypeRef::StringEnum(_) => true,
        TypeRef::String | TypeRef::InlineStringEnum(_) | TypeRef::List(_) => false,
        TypeRef::Option(inner) => is_copy_ty(inner, ir),
        TypeRef::Record(n) => ir
            .records
            .iter()
            .find(|r| &r.name == n)
            .is_some_and(|r| r.fields.iter().all(|f| is_copy_ty(&f.ty, ir))),
        TypeRef::TaggedEnum(n) => ir
            .tagged_enums
            .iter()
            .find(|t| &t.name == n)
            .is_some_and(|t| {
                t.variants
                    .iter()
                    .all(|v| v.fields.iter().all(|f| is_copy_ty(&f.ty, ir)))
            }),
    }
}

fn bld_move(ty: &TypeRef, var: &str, ir: &AppIr) -> String {
    if is_copy_ty(ty, ir) {
        var.to_owned()
    } else {
        format!("move {var}")
    }
}

fn render_types_blood(ir: &AppIr, type_ids: &BTreeMap<String, u32>) -> String {
    let mut out = String::from(
        "// Generated by Exact from app.contract (LLP 1279 D6). Do not edit.\n\
         namespace exact_types\n\n",
    );

    for e in &ir.string_enums {
        emit_string_enum(&mut out, e, ir);
    }
    for r in &ir.records {
        emit_record(&mut out, r, ir);
        emit_record_pv(&mut out, r, ir);
        if let Some(tbl) = &r.table {
            emit_record_table(&mut out, r, tbl);
        }
        emit_record_json(&mut out, r, type_ids);
    }
    for t in &ir.tagged_enums {
        emit_tagged(&mut out, t, ir);
        emit_tagged_pv(&mut out, t, ir);
        emit_tagged_json(&mut out, t, type_ids);
    }
    for s in ir.sources.iter().filter(|s| s.exported && s.active) {
        emit_source_answer(&mut out, s);
    }
    out
}

fn emit_string_enum(out: &mut String, e: &StringEnumIr, ir: &AppIr) {
    let ty = bld_ident(&e.name);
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
        let mut vn = bld_enum_variant(v);
        while !used.insert(vn.clone()) {
            vn.push('_');
        }
        variants.push((vn, v.as_str()));
    }
    let names: Vec<&str> = variants.iter().map(|(vn, _)| vn.as_str()).collect();
    let _ = writeln!(
        out,
        "@derive(Copy, Eq)\npub enum {ty} {{ {} }}\n",
        names.join(", ")
    );
    let _ = writeln!(out, "pub fn {ty}_wire(v: {ty}) -> str {{\n    match v {{");
    for (vn, wire) in &variants {
        let _ = writeln!(out, "        {ty}.{vn} => {},", bld_str_lit(wire));
    }
    out.push_str("    }\n}\n\n");

    let _ = writeln!(
        out,
        "pub fn {ty}_from_wire(s: str) -> {ty} fails {{ exact.Error }} {{"
    );
    for (vn, wire) in &variants {
        let _ = writeln!(
            out,
            "    if s == {} {{ return {ty}.{vn} }}",
            bld_str_lit(wire)
        );
    }
    let _ = writeln!(
        out,
        "    fail exact.error(\"E_VALUE\", \"unknown {ty}\")\n}}\n"
    );
}

fn emit_record(out: &mut String, r: &RecordIr, ir: &AppIr) {
    let ty = bld_ident(&r.name);
    if is_copy_ty(&TypeRef::Record(r.name.clone()), ir) {
        out.push_str("@derive(Copy)\n");
    }
    let _ = writeln!(out, "pub struct {ty} {{");
    if r.fields.is_empty() {
        out.push_str("    pub _unused: u8\n");
    } else {
        for f in &r.fields {
            let _ = writeln!(
                out,
                "    pub {}: {}",
                bld_ident(&f.name),
                bld_type(&f.ty, "")
            );
        }
    }
    out.push_str("}\n\n");
}

fn emit_tagged(out: &mut String, t: &TaggedEnumIr, ir: &AppIr) {
    let ty = bld_ident(&t.name);
    if is_copy_ty(&TypeRef::TaggedEnum(t.name.clone()), ir) {
        out.push_str("@derive(Copy)\n");
    }
    let _ = writeln!(out, "pub enum {ty} {{");
    for v in &t.variants {
        let vn = bld_ident(&v.name);
        if v.fields.is_empty() {
            let _ = writeln!(out, "    {vn},");
        } else {
            let fs: Vec<String> = v
                .fields
                .iter()
                .map(|f| format!("{}: {}", bld_ident(&f.name), bld_type(&f.ty, "")))
                .collect();
            let _ = writeln!(out, "    {vn} {{ {} }},", fs.join(", "));
        }
    }
    out.push_str("}\n\n");
}

fn emit_pv_write(out: &mut String, indent: &str, ty: &TypeRef, expr: &str, tmp: &mut usize) {
    match ty {
        TypeRef::Number => {
            let _ = writeln!(out, "{indent}exact.pv_w_f64(mut b, {expr})");
        }
        TypeRef::Bool => {
            let _ = writeln!(out, "{indent}exact.pv_w_bool(mut b, {expr})");
        }
        TypeRef::String | TypeRef::InlineStringEnum(_) => {
            let _ = writeln!(out, "{indent}exact.pv_w_str(mut b, {expr})");
        }
        TypeRef::Unit => {
            let _ = writeln!(out, "{indent}exact.pv_w_unit(mut b)");
        }
        TypeRef::StringEnum(en) => {
            let ety = bld_ident(en);
            let _ = writeln!(out, "{indent}exact.pv_w_str(mut b, {ety}_wire({expr}))");
        }
        TypeRef::Record(rn) => {
            let rty = bld_ident(rn);
            let _ = writeln!(out, "{indent}pv_w_{rty}({expr}, mut b)");
        }
        TypeRef::TaggedEnum(tn) => {
            let tty = bld_ident(tn);
            let _ = writeln!(out, "{indent}pv_w_{tty}({expr}, mut b)");
        }
        TypeRef::Option(inner) => {
            let v = format!("ov{}", *tmp);
            *tmp += 1;
            let _ = writeln!(
                out,
                "{indent}match {expr} {{\n\
                 {indent}    .None => exact.pv_w_none(mut b),\n\
                 {indent}    .Some({v}) => {{\n\
                 {indent}        exact.pv_w_some(mut b)"
            );
            emit_pv_write(out, &format!("{indent}        "), inner, &v, tmp);
            let _ = writeln!(out, "{indent}    }},\n{indent}}}");
        }
        TypeRef::List(inner) => {
            let idx = format!("li{}", *tmp);
            let n = format!("ln{}", *tmp);
            *tmp += 1;
            let _ = writeln!(
                out,
                "{indent}let {n} = {expr}.len()\n\
                 {indent}exact.pv_w_list(mut b, {n}.to_u32())\n\
                 {indent}let {idx}: u64 = 0\n\
                 {indent}while {idx} < {n} {{"
            );
            emit_pv_write(
                out,
                &format!("{indent}    "),
                inner,
                &format!("{expr}[{idx}]"),
                tmp,
            );
            let _ = writeln!(out, "{indent}    {idx} = {idx} + 1\n{indent}}}");
        }
    }
}

fn emit_pv_read(
    out: &mut String,
    indent: &str,
    ty: &TypeRef,
    var: &str,
    prefix: &str,
    ir: &AppIr,
    tmp: &mut usize,
) {
    match ty {
        TypeRef::Number => {
            let _ = writeln!(out, "{indent}let {var} = exact.pv_r_f64(data, mut p)?");
        }
        TypeRef::Bool => {
            let _ = writeln!(out, "{indent}let {var} = exact.pv_r_bool(data, mut p)?");
        }
        TypeRef::String | TypeRef::InlineStringEnum(_) => {
            let _ = writeln!(out, "{indent}let {var} = exact.pv_r_str(data, mut p)?");
        }
        TypeRef::Unit => {
            let _ = writeln!(
                out,
                "{indent}exact.pv_r_unit(data, mut p)?\n{indent}let {var}: () = ()"
            );
        }
        TypeRef::StringEnum(en) => {
            let ety = bld_ident(en);
            let s = format!("es{}", *tmp);
            *tmp += 1;
            let _ = writeln!(
                out,
                "{indent}let {s} = exact.pv_r_str(data, mut p)?\n\
                 {indent}let {var} = {prefix}{ety}_from_wire({s})?"
            );
        }
        TypeRef::Record(rn) => {
            let rty = bld_ident(rn);
            let _ = writeln!(out, "{indent}let {var} = {prefix}pv_r_{rty}(data, mut p)?");
        }
        TypeRef::TaggedEnum(tn) => {
            let tty = bld_ident(tn);
            let _ = writeln!(out, "{indent}let {var} = {prefix}pv_r_{tty}(data, mut p)?");
        }
        TypeRef::Option(inner) => {
            let has = format!("ho{}", *tmp);
            let iv = format!("iv{}", *tmp);
            *tmp += 1;
            let oty = bld_type(ty, prefix);
            let _ = writeln!(
                out,
                "{indent}let {has} = exact.pv_r_opt(data, mut p)?\n\
                 {indent}let {var}: {oty} = if {has} {{"
            );
            emit_pv_read(out, &format!("{indent}    "), inner, &iv, prefix, ir, tmp);
            let _ = writeln!(
                out,
                "{indent}    .Some({})\n\
                 {indent}}} else {{\n\
                 {indent}    .None\n\
                 {indent}}}",
                bld_move(inner, &iv, ir)
            );
        }
        TypeRef::List(inner) => {
            let n = format!("ln{}", *tmp);
            let idx = format!("li{}", *tmp);
            let iv = format!("lv{}", *tmp);
            *tmp += 1;
            let lty = bld_type(ty, prefix);
            let _ = writeln!(
                out,
                "{indent}let {n} = exact.pv_r_list(data, mut p)?\n\
                 {indent}let {var}: {lty} = []\n\
                 {indent}let {idx}: u32 = 0\n\
                 {indent}while {idx} < {n} {{"
            );
            emit_pv_read(out, &format!("{indent}    "), inner, &iv, prefix, ir, tmp);
            let _ = writeln!(
                out,
                "{indent}    {var}.push({})\n\
                 {indent}    {idx} = {idx} + 1\n\
                 {indent}}}",
                bld_move(inner, &iv, ir)
            );
        }
    }
}

fn emit_record_pv(out: &mut String, r: &RecordIr, ir: &AppIr) {
    let ty = bld_ident(&r.name);
    let mut tmp = 0;
    let _ = writeln!(
        out,
        "pub fn pv_w_{ty}(v: {ty}, mut b: std.bytes.Bytes) {{\n\
         \x20   exact.pv_w_rec(mut b, {})",
        r.fields.len()
    );
    for f in &r.fields {
        let fname = bld_ident(&f.name);
        emit_pv_write(out, "    ", &f.ty, &format!("v.{fname}"), &mut tmp);
    }
    out.push_str("}\n\n");

    let _ = writeln!(
        out,
        "pub fn pv_r_{ty}(data: [u8], mut p: exact.PvPos) -> {ty} fails {{ exact.Error }} {{\n\
         \x20   let n = exact.pv_r_rec(data, mut p)?\n\
         \x20   if n != {} {{ fail exact.error(\"E_VALUE\", \"bad {ty} record\") }}",
        r.fields.len()
    );
    let mut inits = Vec::with_capacity(r.fields.len());
    for f in &r.fields {
        let fname = bld_ident(&f.name);
        let v = format!("rf_{fname}");
        emit_pv_read(out, "    ", &f.ty, &v, "", ir, &mut tmp);
        inits.push(format!("{fname}: {}", bld_move(&f.ty, &v, ir)));
    }
    if inits.is_empty() {
        let _ = writeln!(out, "    {ty} {{ _unused: 0 }}\n}}\n");
    } else {
        let _ = writeln!(out, "    {ty} {{ {} }}\n}}\n", inits.join(", "));
    }
}

fn emit_tagged_pv(out: &mut String, t: &TaggedEnumIr, ir: &AppIr) {
    let ty = bld_ident(&t.name);
    let mut tmp = 0;
    let _ = writeln!(
        out,
        "pub fn pv_w_{ty}(v: {ty}, mut b: std.bytes.Bytes) {{\n\
         \x20   exact.pv_w_rec(mut b, {})\n\
         \x20   match v {{",
        t.plan_field_types.len()
    );
    for v in &t.variants {
        let vn = bld_ident(&v.name);
        if v.fields.is_empty() {
            let _ = writeln!(out, "        {ty}.{vn} => {{");
        } else {
            let pat: Vec<String> = v
                .fields
                .iter()
                .map(|f| {
                    let fnm = bld_ident(&f.name);
                    format!("{fnm}: p_{fnm}")
                })
                .collect();
            let _ = writeln!(out, "        {ty}.{vn} {{ {} }} => {{", pat.join(", "));
        }
        let _ = writeln!(
            out,
            "            exact.pv_w_str(mut b, {})",
            bld_str_lit(&v.name)
        );
        for slot in 1..t.plan_field_types.len() {
            if let Some(f) = v.fields.iter().find(|f| f.plan_index == slot) {
                out.push_str("            exact.pv_w_some(mut b)\n");
                emit_pv_write(
                    out,
                    "            ",
                    &f.ty,
                    &format!("p_{}", bld_ident(&f.name)),
                    &mut tmp,
                );
            } else {
                out.push_str("            exact.pv_w_none(mut b)\n");
            }
        }
        out.push_str("        },\n");
    }
    out.push_str("    }\n}\n\n");

    let _ = writeln!(
        out,
        "pub fn pv_r_{ty}(data: [u8], mut p: exact.PvPos) -> {ty} fails {{ exact.Error }} {{\n\
         \x20   let n = exact.pv_r_rec(data, mut p)?\n\
         \x20   if n != {} {{ fail exact.error(\"E_VALUE\", \"bad {ty} record\") }}\n\
         \x20   let tag = exact.pv_r_str(data, mut p)?",
        t.plan_field_types.len()
    );
    for v in &t.variants {
        let vn = bld_ident(&v.name);
        let _ = writeln!(out, "    if tag == {} {{", bld_str_lit(&v.name));
        if v.fields.is_empty() {
            for _ in 1..t.plan_field_types.len() {
                out.push_str("        exact.pv_r_skip(data, mut p, 0)?\n");
            }
            let _ = writeln!(out, "        return {ty}.{vn}");
        } else {
            let mut inits = Vec::with_capacity(v.fields.len());
            for slot in 1..t.plan_field_types.len() {
                if let Some(f) = v.fields.iter().find(|f| f.plan_index == slot) {
                    let fname = bld_ident(&f.name);
                    let fv = format!("vf_{fname}");
                    out.push_str(
                        "        if !exact.pv_r_opt(data, mut p)? { fail exact.error(\"E_VALUE\", \"missing field\") }\n",
                    );
                    emit_pv_read(out, "        ", &f.ty, &fv, "", ir, &mut tmp);
                    inits.push(format!("{fname}: {}", bld_move(&f.ty, &fv, ir)));
                } else {
                    out.push_str("        exact.pv_r_skip(data, mut p, 0)?\n");
                }
            }
            let _ = writeln!(out, "        return {ty}.{vn} {{ {} }}", inits.join(", "));
        }
        out.push_str("    }\n");
    }
    let _ = writeln!(
        out,
        "    fail exact.error(\"E_VALUE\", \"unknown {ty} variant\")\n}}\n"
    );
}

fn emit_record_table(out: &mut String, r: &RecordIr, tbl: &TableIr) {
    let ty = bld_ident(&r.name);
    let sid = format!("{:#018x}", tbl.schema_id);
    let stride = tbl.stride;
    let mask = if tbl.has_null_mask { "true" } else { "false" };

    let _ = writeln!(
        out,
        "pub const {ty}_SCHEMA_ID: u64 = {sid}\n\
         pub const {ty}_STRIDE: u32 = {stride}\n\n\
         @derive(Copy)\n\
         pub struct {ty}Rows {{\n\
         \x20   pub handle: u64\n\
         \x20   pub count: u32\n\
         }}\n\n\
         @derive(Copy)\n\
         pub struct {ty}Table {{\n\
         \x20   pub handle: u64\n\
         }}\n\n\
         pub fn {ty}Table_open(t: {ty}Table) -> {ty}Rows needs {{ exact.Host }} fails {{ exact.Error }} {{\n\
         \x20   let n = exact.Host.table_open(t.handle, {ty}_SCHEMA_ID, {ty}_STRIDE, {mask})\n\
         \x20   if n == 0xffffffff {{ fail exact.error(\"E_TABLE\", \"invalid {ty} table\") }}\n\
         \x20   {ty}Rows {{ handle: t.handle, count: n }}\n\
         }}\n\n\
         pub fn {ty}Table_len(t: {ty}Table) -> u32 needs {{ exact.Host }} {{\n\
         \x20   let n = exact.Host.table_open(t.handle, {ty}_SCHEMA_ID, {ty}_STRIDE, {mask})\n\
         \x20   if n == 0xffffffff {{ 0 }} else {{ n }}\n\
         }}\n\n\
         pub fn {ty}Table_retain(t: {ty}Table) -> {ty}Table needs {{ exact.Host }} {{\n\
         \x20   {ty}Table {{ handle: exact.Host.table_retain(t.handle) }}\n\
         }}\n\n\
         pub fn {ty}Table_release(t: {ty}Table) needs {{ exact.Host }} {{\n\
         \x20   exact.Host.table_release(t.handle)\n\
         }}\n\n\
         pub fn {ty}Table_bytes(t: {ty}Table) -> std.bytes.Bytes needs {{ exact.Host }} {{\n\
         \x20   exact.table_bytes(t.handle)\n\
         }}\n\n\
         pub fn {ty}Table_from_bytes(bytes: [u8]) -> {ty}Table needs {{ exact.Host }} fails {{ exact.Error }} {{\n\
         \x20   let h = exact.Host.table_from_bytes(bytes, {ty}_SCHEMA_ID, {ty}_STRIDE, {mask})\n\
         \x20   if h == 0 {{ fail exact.error(\"E_TABLE\", \"invalid {ty} table bytes\") }}\n\
         \x20   {ty}Table {{ handle: h }}\n\
         }}\n\n\
         pub fn {ty}Rows_len(rows: {ty}Rows) -> u32 {{ rows.count }}\n"
    );

    for col in &tbl.columns {
        emit_table_col_accessor(out, &ty, col);
    }

    // Tracked C-backed IBSL v1 table builder (zero-copy finish, any size on native).
    let _ = writeln!(
        out,
        "@derive(Copy)\n\
         pub struct {ty}Builder {{\n\
         \x20   pub handle: u64\n\
         }}\n\n\
         pub fn {ty}Builder_new() -> {ty}Builder needs {{ exact.Host }} {{\n\
         \x20   {ty}Builder {{ handle: exact.Host.builder_new({ty}_SCHEMA_ID, {ty}_STRIDE, {mask}) }}\n\
         }}\n\n\
         pub fn {ty}Builder_push(mut b: {ty}Builder, row: {ty}) needs {{ exact.Host }} fails {{ exact.Error }} {{\n\
         \x20   if !exact.Host.builder_begin_row(b.handle) {{ fail exact.error(\"E_TABLE\", \"table limit exceeded\") }}"
    );
    for (f, col) in r.fields.iter().zip(&tbl.columns) {
        let fname = bld_ident(&f.name);
        let off = col.offset;
        let fi = col.field_index;
        match (col.kind, col.nullable, &col.string_enum) {
            (ColKind::F64, false, _) => {
                let _ = writeln!(
                    out,
                    "    if !exact.Host.builder_put_f64(b.handle, {off}, row.{fname}) {{ fail exact.error(\"E_TABLE\", \"non-finite number\") }}"
                );
            }
            (ColKind::F64, true, _) => {
                let _ = writeln!(
                    out,
                    "    match row.{fname} {{\n\
                     \x20       .None => exact.Host.builder_set_null(b.handle, {fi}),\n\
                     \x20       .Some(v) => {{ if !exact.Host.builder_put_f64(b.handle, {off}, v) {{ fail exact.error(\"E_TABLE\", \"non-finite number\") }} }},\n\
                     \x20   }}"
                );
            }
            (ColKind::Bool, false, _) => {
                let _ = writeln!(
                    out,
                    "    exact.Host.builder_put_bool(b.handle, {off}, row.{fname})"
                );
            }
            (ColKind::Bool, true, _) => {
                let _ = writeln!(
                    out,
                    "    match row.{fname} {{\n\
                     \x20       .None => exact.Host.builder_set_null(b.handle, {fi}),\n\
                     \x20       .Some(v) => exact.Host.builder_put_bool(b.handle, {off}, v),\n\
                     \x20   }}"
                );
            }
            (ColKind::Str, false, None) => {
                let _ = writeln!(
                    out,
                    "    if !exact.builder_put_str(b.handle, {off}, row.{fname}) {{ fail exact.error(\"E_TABLE\", \"invalid string or table limit\") }}"
                );
            }
            (ColKind::Str, true, None) => {
                let _ = writeln!(
                    out,
                    "    match row.{fname} {{\n\
                     \x20       .None => exact.Host.builder_set_null(b.handle, {fi}),\n\
                     \x20       .Some(v) => {{ if !exact.builder_put_str(b.handle, {off}, v) {{ fail exact.error(\"E_TABLE\", \"invalid string or table limit\") }} }},\n\
                     \x20   }}"
                );
            }
            (ColKind::Str, false, Some(en)) => {
                let ety = bld_ident(en);
                let _ = writeln!(
                    out,
                    "    if !exact.builder_put_str(b.handle, {off}, {ety}_wire(row.{fname})) {{ fail exact.error(\"E_TABLE\", \"table limit exceeded\") }}"
                );
            }
            (ColKind::Str, true, Some(en)) => {
                let ety = bld_ident(en);
                let _ = writeln!(
                    out,
                    "    match row.{fname} {{\n\
                     \x20       .None => exact.Host.builder_set_null(b.handle, {fi}),\n\
                     \x20       .Some(v) => {{ if !exact.builder_put_str(b.handle, {off}, {ety}_wire(v)) {{ fail exact.error(\"E_TABLE\", \"table limit exceeded\") }} }},\n\
                     \x20   }}"
                );
            }
            _ => {}
        }
    }
    let _ = writeln!(
        out,
        "    exact.Host.builder_commit_row(b.handle)\n}}\n\n\
         pub fn {ty}Builder_finish(b: {ty}Builder) -> {ty}Table needs {{ exact.Host }} fails {{ exact.Error }} {{\n\
         \x20   let h = exact.Host.builder_finish(b.handle)\n\
         \x20   if h == 0 {{ fail exact.error(\"E_TABLE\", \"failed to finish {ty} table\") }}\n\
         \x20   {ty}Table {{ handle: h }}\n}}\n\n\
         pub fn {ty}Builder_free(b: {ty}Builder) needs {{ exact.Host }} {{\n\
         \x20   exact.Host.builder_free(b.handle)\n}}\n\n\
         pub fn {ty}Table_from_vec(items: Vec<{ty}>) -> {ty}Table needs {{ exact.Host }} fails {{ exact.Error }} {{\n\
         \x20   let b = {ty}Builder_new()\n\
         \x20   let n = items.len()\n\
         \x20   let i: u64 = 0\n\
         \x20   while i < n {{\n\
         \x20       {ty}Builder_push(mut b, items[i])?\n\
         \x20       i = i + 1\n\
         \x20   }}\n\
         \x20   {ty}Builder_finish(b)?\n}}\n"
    );
}

fn emit_table_col_accessor(out: &mut String, ty: &str, col: &TableColIr) {
    let fname = bld_ident(&col.name);
    let off = col.offset;
    let fi = col.field_index;
    match (col.kind, col.nullable, &col.string_enum) {
        (ColKind::F64, false, _) => {
            let _ = writeln!(
                out,
                "pub fn {ty}Rows_{fname}(rows: {ty}Rows, i: u32) -> f64 needs {{ exact.Host }} {{\n\
                 \x20   exact.Host.slab_f64(rows.handle, i, {ty}_STRIDE, {off})\n}}\n"
            );
        }
        (ColKind::F64, true, _) => {
            let _ = writeln!(
                out,
                "pub fn {ty}Rows_{fname}(rows: {ty}Rows, i: u32) -> Option<f64> needs {{ exact.Host }} {{\n\
                 \x20   if exact.Host.slab_is_null(rows.handle, i, {ty}_STRIDE, {fi}) {{ return .None }}\n\
                 \x20   .Some(exact.Host.slab_f64(rows.handle, i, {ty}_STRIDE, {off}))\n}}\n"
            );
        }
        (ColKind::Bool, false, _) => {
            let _ = writeln!(
                out,
                "pub fn {ty}Rows_{fname}(rows: {ty}Rows, i: u32) -> bool needs {{ exact.Host }} {{\n\
                 \x20   exact.Host.slab_bool(rows.handle, i, {ty}_STRIDE, {off})\n}}\n"
            );
        }
        (ColKind::Bool, true, _) => {
            let _ = writeln!(
                out,
                "pub fn {ty}Rows_{fname}(rows: {ty}Rows, i: u32) -> Option<bool> needs {{ exact.Host }} {{\n\
                 \x20   if exact.Host.slab_is_null(rows.handle, i, {ty}_STRIDE, {fi}) {{ return .None }}\n\
                 \x20   .Some(exact.Host.slab_bool(rows.handle, i, {ty}_STRIDE, {off}))\n}}\n"
            );
        }
        (ColKind::Str, false, None) => {
            let _ = writeln!(
                out,
                "pub fn {ty}Rows_{fname}(rows: {ty}Rows, i: u32) -> str needs {{ exact.Host }} {{\n\
                 \x20   exact.slab_str(rows.handle, i, {ty}_STRIDE, {off})\n}}\n"
            );
        }
        (ColKind::Str, true, None) => {
            let _ = writeln!(
                out,
                "pub fn {ty}Rows_{fname}(rows: {ty}Rows, i: u32) -> Option<str> needs {{ exact.Host }} {{\n\
                 \x20   if exact.Host.slab_is_null(rows.handle, i, {ty}_STRIDE, {fi}) {{ return .None }}\n\
                 \x20   .Some(exact.slab_str(rows.handle, i, {ty}_STRIDE, {off}))\n}}\n"
            );
        }
        (ColKind::Str, false, Some(en)) => {
            let ety = bld_ident(en);
            let _ = writeln!(
                out,
                "pub fn {ty}Rows_{fname}(rows: {ty}Rows, i: u32) -> {ety} needs {{ exact.Host }} fails {{ exact.Error }} {{\n\
                 \x20   {ety}_from_wire(exact.slab_str(rows.handle, i, {ty}_STRIDE, {off}))?\n}}\n"
            );
        }
        (ColKind::Str, true, Some(en)) => {
            let ety = bld_ident(en);
            let _ = writeln!(
                out,
                "pub fn {ty}Rows_{fname}(rows: {ty}Rows, i: u32) -> Option<{ety}> needs {{ exact.Host }} fails {{ exact.Error }} {{\n\
                 \x20   if exact.Host.slab_is_null(rows.handle, i, {ty}_STRIDE, {fi}) {{ return .None }}\n\
                 \x20   .Some({ety}_from_wire(exact.slab_str(rows.handle, i, {ty}_STRIDE, {off}))?)\n}}\n"
            );
        }
        _ => {}
    }
}

fn emit_record_json(out: &mut String, r: &RecordIr, type_ids: &BTreeMap<String, u32>) {
    let ty = bld_ident(&r.name);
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
        "pub fn {ty}_from_json(data: str) -> {ty} needs {{ exact.Host }} fails {{ exact.Error }} {{\n\
         \x20   let raw = std.bytes.of_str(data)\n\
         \x20   let pv = exact.json_decode_pv({rec_tid}, raw.view_of())?\n\
         \x20   let p = exact.PvPos {{ at: 0 }}\n\
         \x20   pv_r_{ty}(pv.view_of(), mut p)?\n\
         }}\n\n\
         pub fn {ty}_to_json(v: {ty}) -> str needs {{ exact.Host }} fails {{ exact.Error }} {{\n\
         \x20   let b = std.bytes.Bytes.new()\n\
         \x20   pv_w_{ty}(v, mut b)\n\
         \x20   exact.json_encode_pv({rec_tid}, b.view_of())?\n\
         }}\n\n\
         pub fn {ty}_list_from_json(data: str) -> Vec<{ty}> needs {{ exact.Host }} fails {{ exact.Error }} {{\n\
         \x20   let raw = std.bytes.of_str(data)\n\
         \x20   let pv = exact.json_decode_pv({list_tid}, raw.view_of())?\n\
         \x20   let p = exact.PvPos {{ at: 0 }}\n\
         \x20   let n = exact.pv_r_list(pv.view_of(), mut p)?\n\
         \x20   let items: Vec<{ty}> = []\n\
         \x20   let i: u32 = 0\n\
         \x20   while i < n {{\n\
         \x20       let item = pv_r_{ty}(pv.view_of(), mut p)?\n\
         \x20       items.push(move item)\n\
         \x20       i = i + 1\n\
         \x20   }}\n\
         \x20   items\n\
         }}\n\n\
         pub fn {ty}_list_to_json(items: Vec<{ty}>) -> str needs {{ exact.Host }} fails {{ exact.Error }} {{\n\
         \x20   let b = std.bytes.Bytes.new()\n\
         \x20   let n = items.len()\n\
         \x20   exact.pv_w_list(mut b, n.to_u32())\n\
         \x20   let i: u64 = 0\n\
         \x20   while i < n {{\n\
         \x20       pv_w_{ty}(items[i], mut b)\n\
         \x20       i = i + 1\n\
         \x20   }}\n\
         \x20   exact.json_encode_pv({list_tid}, b.view_of())?\n\
         }}\n"
    );
}

fn emit_tagged_json(out: &mut String, t: &TaggedEnumIr, type_ids: &BTreeMap<String, u32>) {
    let ty = bld_ident(&t.name);
    let tid = type_ids
        .get(&type_key(&TypeRef::TaggedEnum(t.name.clone())))
        .copied()
        .unwrap_or(0);
    let _ = writeln!(
        out,
        "pub fn {ty}_from_json(data: str) -> {ty} needs {{ exact.Host }} fails {{ exact.Error }} {{\n\
         \x20   let raw = std.bytes.of_str(data)\n\
         \x20   let pv = exact.json_decode_pv({tid}, raw.view_of())?\n\
         \x20   let p = exact.PvPos {{ at: 0 }}\n\
         \x20   pv_r_{ty}(pv.view_of(), mut p)?\n\
         }}\n\n\
         pub fn {ty}_to_json(v: {ty}) -> str needs {{ exact.Host }} fails {{ exact.Error }} {{\n\
         \x20   let b = std.bytes.Bytes.new()\n\
         \x20   pv_w_{ty}(v, mut b)\n\
         \x20   exact.json_encode_pv({tid}, b.view_of())?\n\
         }}\n"
    );
}

fn emit_source_answer(out: &mut String, s: &SourceIr) {
    let sname = bld_ident(s.method());
    if let Some(tbl) = &s.ret_table {
        let rty = bld_ident(&tbl.name);
        let _ = writeln!(
            out,
            "pub fn answer_{sname}(call: exact.Call, val: {rty}Table) needs {{ exact.Host }} {{\n\
             \x20   exact.Host.answer_table(call.raw, val.handle)\n}}\n"
        );
        return;
    }
    let ret = s.ret.as_ref().unwrap_or(&TypeRef::Unit);
    let mut tmp = 0;
    if matches!(ret, TypeRef::Unit) {
        let _ = writeln!(
            out,
            "pub fn answer_{sname}(call: exact.Call) needs {{ exact.Host }} {{\n\
             \x20   let b = std.bytes.Bytes.new()\n\
             \x20   exact.pv_w_unit(mut b)\n\
             \x20   exact.answer_raw(call, b.view_of())\n}}\n"
        );
    } else {
        let _ = writeln!(
            out,
            "pub fn answer_{sname}(call: exact.Call, val: {}) needs {{ exact.Host }} {{\n\
             \x20   let b = std.bytes.Bytes.new()",
            bld_type(ret, "")
        );
        emit_pv_write(out, "    ", ret, "val", &mut tmp);
        out.push_str("    exact.answer_raw(call, b.view_of())\n}\n\n");
    }
}

fn render_entry_blood(ir: &AppIr, export: &ExportDecl, hooks: &BloodHooks) -> String {
    let mut services = vec!["exact.Host".to_owned()];
    for svc in &hooks.extern_services {
        services.push(format!("app.{svc}"));
    }
    let provide_list = services.join(", ");
    let mut out = String::from(
        "// Generated Exact entry for app.blood (LLP 1279 D1, D6). Do not edit.\n\
         namespace exact_entry\n\n",
    );
    let has_sources = !export.sources.is_empty();
    out.push_str(
        "@export(\"exact_library_blood\")\n\
         pub fn exact_library_blood(platform: u64) -> u64 {\n\
         \x20   provide { exact.Host } { exact.Host.library_entry(platform) }\n\
         }\n\n",
    );
    if has_sources {
        let init_stmt = if hooks.has_app_init_rt {
            "        let inst = app.app_init(rt)"
        } else {
            "        let _ = rt\n        let inst = app.app_init()"
        };
        let _ = writeln!(
            out,
            "@export(\"exact_blood_entry_open\")\n\
             pub fn exact_blood_entry_open(rt: u64) -> u64 {{\n\
             \x20   provide {{ {provide_list} }} {{\n\
             {init_stmt}\n\
             \x20       match std.hot.try_box_new_shared(move inst) {{\n\
             \x20           .Ok(h) => h,\n\
             \x20           .Err(_) => 0,\n\
             \x20       }}\n\
             \x20   }}\n\
             }}\n\n\
             @export(\"exact_blood_entry_close\")\n\
             pub fn exact_blood_entry_close(h: u64) {{\n\
             \x20   if h != 0 {{ let _ = std.hot.try_box_drop<app.App>(h) }}\n\
             }}\n"
        );

        let mut tmp = 0;
        let _ = writeln!(
            out,
            "fn dispatch_inner(mut inst: app.App, call: exact.Call, source: str, data: [u8], views: [u64]) -> bool needs {{ {provide_list} }} {{"
        );
        for s in ir.sources.iter().filter(|s| s.exported && s.active) {
            let fn_name = bld_ident(s.method());
            let _ = writeln!(out, "    if source == {} {{", bld_str_lit(&s.name));
            let _ = writeln!(
                out,
                "        try {{\n\
                 \x20           let p = exact.PvPos {{ at: 0 }}\n\
                 \x20           let n_args = exact.pv_r_list(data, mut p)?\n\
                 \x20           if n_args != {} || views.len() != {} {{\n\
                 \x20               exact.fail(call, \"E_ARGUMENTS\", \"argument count mismatch\")\n\
                 \x20               return true\n\
                 \x20           }}",
                s.scalar_count, s.table_count
            );
            let mut table_i = 0usize;
            let mut call_args = vec!["mut inst".to_owned(), "call".to_owned()];
            for (idx, p) in s.params.iter().enumerate() {
                match &p.kind {
                    SourceParamKind::Value(ty) => {
                        let av = format!("a{idx}");
                        emit_pv_read(
                            &mut out,
                            "            ",
                            ty,
                            &av,
                            "exact_types.",
                            ir,
                            &mut tmp,
                        );
                        call_args.push(av);
                    }
                    SourceParamKind::Table { record, .. } => {
                        let rty = bld_ident(record);
                        let av = format!("a{idx}");
                        let _ = writeln!(
                            out,
                            "            let {av} = exact_types.{rty}Table {{ handle: views[{table_i}] }}"
                        );
                        table_i += 1;
                        call_args.push(av);
                    }
                }
            }
            let _ = writeln!(
                out,
                "            app.{fn_name}({})\n\
                 \x20       }} catch {{\n\
                 \x20           e => exact.fail(call, e.code, e.message),\n\
                 \x20       }}\n\
                 \x20       return true\n\
                 \x20   }}",
                call_args.join(", ")
            );
        }
        out.push_str("    false\n}\n\n");

        let _ = writeln!(
            out,
            "@export(\"exact_blood_entry_dispatch\")\n\
             pub fn exact_blood_entry_dispatch(box_h: u64, call_h: u64, source: [u8], data: [u8], views: [u64]) -> bool {{\n\
             \x20   provide {{ {provide_list} }} {{\n\
             \x20       let s = try {{ std.text.from_utf8_slice(source)? }} catch {{ _ => return false }}\n\
             \x20       match std.hot.try_with_box_mut<app.App, bool>(box_h, |mut inst: app.App| {{\n\
             \x20           dispatch_inner(mut inst, exact.Call {{ raw: call_h }}, s, data, views)\n\
             \x20       }}) {{\n\
             \x20           .Some(handled) => handled,\n\
             \x20           .None => false,\n\
             \x20       }}\n\
             \x20   }}\n\
             }}\n\n\
             @export(\"exact_blood_entry_http\")\n\
             pub fn exact_blood_entry_http(box_h: u64, call_h: u64, tag: u64, ctx: u64, rep_h: u64, status: u32, ok: bool) {{\n\
             \x20   provide {{ {provide_list} }} {{"
        );
        if hooks.has_on_http {
            out.push_str(
                "        let _ = std.hot.try_with_box_mut<app.App, ()>(box_h, |mut inst: app.App| {\n\
                 \x20           app.on_http(mut inst, exact.Call { raw: call_h }, tag, ctx, exact.HttpReply { raw: rep_h, status: status, ok: ok })\n\
                 \x20       })\n",
            );
        } else {
            out.push_str("        let _ = (box_h, call_h, tag, ctx, rep_h, status, ok)\n");
        }
        let _ = writeln!(
            out,
            "    }}\n}}\n\n\
             @export(\"exact_blood_entry_drop\")\n\
             pub fn exact_blood_entry_drop(box_h: u64, tag: u64, ctx: u64) {{\n\
             \x20   provide {{ {provide_list} }} {{"
        );
        if hooks.has_on_drop {
            out.push_str(
                "        let _ = std.hot.try_with_box_mut<app.App, ()>(box_h, |mut inst: app.App| {\n\
                 \x20           app.on_drop(mut inst, tag, ctx)\n\
                 \x20       })\n",
            );
        } else {
            out.push_str("        let _ = (box_h, tag, ctx)\n");
        }
        out.push_str("    }\n}\n\n");

        // Optional service / timer / life / streaming / transfer / ws / package / platform hooks.
        let _ = writeln!(
            out,
            "@export(\"exact_blood_entry_timer\")\n\
             pub fn exact_blood_entry_timer(box_h: u64, call_h: u64, tid: u64, tag: u64, ctx: u64) {{\n\
             \x20   provide {{ {provide_list} }} {{"
        );
        if hooks.has_on_timer {
            out.push_str(
                "        let _ = std.hot.try_with_box_mut<app.App, ()>(box_h, |mut inst: app.App| {\n\
                 \x20           app.on_timer(mut inst, exact.Call { raw: call_h }, tid, tag, ctx)\n\
                 \x20       })\n",
            );
        } else {
            out.push_str("        let _ = (box_h, call_h, tid, tag, ctx)\n");
        }
        let _ = writeln!(
            out,
            "    }}\n}}\n\n\
             @export(\"exact_blood_entry_life\")\n\
             pub fn exact_blood_entry_life(box_h: u64, rt_h: u64, kind: u32, task_id: u64, tag: u64, ctx: u64) {{\n\
             \x20   provide {{ {provide_list} }} {{"
        );
        if hooks.has_on_life {
            out.push_str(
                "        let _ = std.hot.try_with_box_mut<app.App, ()>(box_h, |mut inst: app.App| {\n\
                 \x20           app.on_life(mut inst, rt_h, kind, task_id, tag, ctx)\n\
                 \x20       })\n",
            );
        } else {
            out.push_str("        let _ = (box_h, rt_h, kind, task_id, tag, ctx)\n");
        }
        let _ = writeln!(
            out,
            "    }}\n}}\n\n\
             @export(\"exact_blood_entry_service\")\n\
             pub fn exact_blood_entry_service(box_h: u64, call_h: u64, tag: u64, ctx: u64, rep_h: u64, task_id: u64, remaining_ms: u64, ok: bool, has_data: bool, has_remaining_ms: bool) {{\n\
             \x20   provide {{ {provide_list} }} {{"
        );
        if hooks.has_on_service {
            out.push_str(
                "        let _ = std.hot.try_with_box_mut<app.App, ()>(box_h, |mut inst: app.App| {\n\
                 \x20           app.on_service(mut inst, exact.Call { raw: call_h }, tag, ctx, exact.SvcReply { raw: rep_h, task_id: task_id, remaining_ms: remaining_ms, ok: ok, has_data: has_data, has_remaining_ms: has_remaining_ms })\n\
                 \x20       })\n",
            );
        } else {
            out.push_str("        let _ = (box_h, call_h, tag, ctx, rep_h, task_id, remaining_ms, ok, has_data, has_remaining_ms)\n");
        }
        let _ = writeln!(
            out,
            "    }}\n}}\n\n\
             @export(\"exact_blood_entry_http_stream\")\n\
             pub fn exact_blood_entry_http_stream(box_h: u64, call_h: u64, req_id: u64, kind: u32, flags: u32, handle: u64, a: u64, b: u64, tag: u64, ctx: u64) {{\n\
             \x20   provide {{ {provide_list} }} {{"
        );
        if hooks.has_on_http_stream {
            out.push_str(
                "        let _ = std.hot.try_with_box_mut<app.App, ()>(box_h, |mut inst: app.App| {\n\
                 \x20           app.on_http_stream(mut inst, exact.Call { raw: call_h }, req_id, exact.HttpStreamEvent { raw: handle, a: a, b: b, kind: kind, flags: flags }, tag, ctx)\n\
                 \x20       })\n",
            );
        } else {
            out.push_str(
                "        let _ = (box_h, call_h, req_id, kind, flags, handle, a, b, tag, ctx)\n",
            );
        }
        let _ = writeln!(
            out,
            "    }}\n}}\n\n\
             @export(\"exact_blood_entry_transfer\")\n\
             pub fn exact_blood_entry_transfer(box_h: u64, call_h: u64, tag: u64, ctx: u64, kind: u32, handle: u64, ok: bool) {{\n\
             \x20   provide {{ {provide_list} }} {{"
        );
        if hooks.has_on_transfer {
            out.push_str(
                "        let _ = std.hot.try_with_box_mut<app.App, ()>(box_h, |mut inst: app.App| {\n\
                 \x20           app.on_transfer(mut inst, exact.Call { raw: call_h }, tag, ctx, exact.TransferEvent { raw: handle, kind: kind, ok: ok })\n\
                 \x20       })\n",
            );
        } else {
            out.push_str("        let _ = (box_h, call_h, tag, ctx, kind, handle, ok)\n");
        }
        let _ = writeln!(
            out,
            "    }}\n}}\n\n\
             @export(\"exact_blood_entry_ws\")\n\
             pub fn exact_blood_entry_ws(box_h: u64, rt_h: u64, sock_id: u64, kind: u32, code: u32, handle: u64, tag: u64, ctx: u64) {{\n\
             \x20   provide {{ {provide_list} }} {{"
        );
        if hooks.has_on_ws {
            out.push_str(
                "        let _ = std.hot.try_with_box_mut<app.App, ()>(box_h, |mut inst: app.App| {\n\
                 \x20           app.on_ws(mut inst, rt_h, sock_id, exact.WsEvent { raw: handle, kind: kind, code: code }, tag, ctx)\n\
                 \x20       })\n",
            );
        } else {
            out.push_str("        let _ = (box_h, rt_h, sock_id, kind, code, handle, tag, ctx)\n");
        }
        let _ = writeln!(
            out,
            "    }}\n}}\n\n\
             @export(\"exact_blood_entry_package\")\n\
             pub fn exact_blood_entry_package(box_h: u64, rt_h: u64, call_h: u64, tag: u64, ctx: u64, ev_kind: u32, rep_h: u64, ok: bool) {{\n\
             \x20   provide {{ {provide_list} }} {{"
        );
        if hooks.has_on_package {
            out.push_str(
                "        let _ = std.hot.try_with_box_mut<app.App, ()>(box_h, |mut inst: app.App| {\n\
                 \x20           app.on_package(mut inst, exact.Call { raw: call_h }, tag, ctx, exact.PkgReply { raw: rep_h, rt: rt_h, event_kind: ev_kind, ok: ok })\n\
                 \x20       })\n",
            );
        } else {
            out.push_str("        let _ = (box_h, rt_h, call_h, tag, ctx, ev_kind, rep_h, ok)\n");
        }
        let _ = writeln!(
            out,
            "    }}\n}}\n\n\
             @export(\"exact_blood_entry_file_change\")\n\
             pub fn exact_blood_entry_file_change(box_h: u64, rt_h: u64, watch_id: u64, change_kind: u32, path_bytes: [u8], tag: u64, ctx: u64) {{\n\
             \x20   provide {{ {provide_list} }} {{"
        );
        if hooks.has_on_file_change {
            out.push_str(
                "        let p = try { std.text.from_utf8_slice(path_bytes)? } catch { _ => \"\" }\n\
                 \x20       let _ = std.hot.try_with_box_mut<app.App, ()>(box_h, |mut inst: app.App| {\n\
                 \x20           app.on_file_change(mut inst, rt_h, watch_id, change_kind, p, tag, ctx)\n\
                 \x20       })\n",
            );
        } else {
            out.push_str(
                "        let _ = (box_h, rt_h, watch_id, change_kind, path_bytes, tag, ctx)\n",
            );
        }
        let _ = writeln!(
            out,
            "    }}\n}}\n\n\
             @export(\"exact_blood_entry_on_main\")\n\
             pub fn exact_blood_entry_on_main(\n\
             \x20   platform_kind: u32, android_application: u64, android_activity: u64,\n\
             \x20   java_vm: u64, class_loader: u64, ios_window_scene: u64, ios_window: u64,\n\
             \x20   ios_view_controller: u64, macos_window: u64, windows_hwnd: u64,\n\
             \x20   linux_gtk_window: u64, watchos_application: u64, watchos_device: u64, tag: u64, ctx: u64\n\
             ) -> u64 {{\n\
             \x20   provide {{ {provide_list} }} {{"
        );
        if hooks.has_on_main {
            out.push_str(
                "        app.on_main(exact.PlatformHandles {\n\
                 \x20           platform_kind: platform_kind,\n\
                 \x20           android_application: android_application,\n\
                 \x20           android_activity: android_activity,\n\
                 \x20           java_vm: java_vm,\n\
                 \x20           class_loader: class_loader,\n\
                 \x20           ios_window_scene: ios_window_scene,\n\
                 \x20           ios_window: ios_window,\n\
                 \x20           ios_view_controller: ios_view_controller,\n\
                 \x20           macos_window: macos_window,\n\
                 \x20           windows_hwnd: windows_hwnd,\n\
                 \x20           linux_gtk_window: linux_gtk_window,\n\
                 \x20           watchos_application: watchos_application,\n\
                 \x20           watchos_device: watchos_device,\n\
                 \x20       }, tag, ctx)\n",
            );
        } else {
            out.push_str(
                "        let _ = (android_application, android_activity, java_vm, class_loader, ios_window_scene, ios_window, ios_view_controller, macos_window, windows_hwnd, linux_gtk_window, watchos_application, watchos_device, tag, ctx)\n\
                 \x20       platform_kind.to_u64()\n",
            );
        }
        let _ = writeln!(
            out,
            "    }}\n}}\n\n\
             @export(\"exact_blood_entry_platform\")\n\
             pub fn exact_blood_entry_platform(box_h: u64, call_h: u64, tag: u64, ctx: u64, result: u64, ok: bool) {{\n\
             \x20   provide {{ {provide_list} }} {{"
        );
        if hooks.has_on_platform {
            out.push_str(
                "        let _ = std.hot.try_with_box_mut<app.App, ()>(box_h, |mut inst: app.App| {\n\
                 \x20           app.on_platform(mut inst, exact.Call { raw: call_h }, tag, ctx, result, ok)\n\
                 \x20       })\n",
            );
        } else {
            out.push_str("        let _ = (box_h, call_h, tag, ctx, result, ok)\n");
        }
        let _ = writeln!(
            out,
            "    }}\n}}\n\n\
             @export(\"exact_blood_entry_stream_demand\")\n\
             pub fn exact_blood_entry_stream_demand(box_h: u64, call_h: u64, credits: u32, tag: u64, ctx: u64) {{\n\
             \x20   provide {{ {provide_list} }} {{"
        );
        if hooks.has_on_stream_demand {
            out.push_str(
                "        let _ = std.hot.try_with_box_mut<app.App, ()>(box_h, |mut inst: app.App| {\n\
                 \x20           app.on_stream_demand(mut inst, exact.Call { raw: call_h }, credits, tag, ctx)\n\
                 \x20       })\n",
            );
        } else {
            out.push_str("        let _ = (box_h, call_h, credits, tag, ctx)\n");
        }
        let _ = writeln!(
            out,
            "    }}\n}}\n\n\
             @export(\"exact_blood_entry_wake\")\n\
             pub fn exact_blood_entry_wake(box_h: u64, rt_h: u64, tag: u64, ctx: u64) {{\n\
             \x20   provide {{ {provide_list} }} {{"
        );
        if hooks.has_on_wake {
            out.push_str(
                "        let _ = std.hot.try_with_box_mut<app.App, ()>(box_h, |mut inst: app.App| {\n\
                 \x20           app.on_wake(mut inst, rt_h, tag, ctx)\n\
                 \x20       })\n",
            );
        } else {
            out.push_str("        let _ = (box_h, rt_h, tag, ctx)\n");
        }
        out.push_str("    }\n}\n\n");
    }

    for f in &ir.direct_functions {
        emit_blood_direct_export(&mut out, f, &provide_list);
    }

    out
}

fn emit_blood_direct_export(out: &mut String, f: &DirectFnIr, provide_list: &str) {
    let fname = bld_ident(&f.name);
    let mut params = Vec::new();
    let mut prep = String::new();
    let mut args = Vec::new();
    for (i, p) in f.params.iter().enumerate() {
        match p {
            DirectParamIr::Number => {
                params.push(format!("p{i}: f64"));
                args.push(format!("p{i}"));
            }
            DirectParamIr::Bool => {
                params.push(format!("p{i}: bool"));
                args.push(format!("p{i}"));
            }
            DirectParamIr::String if f.decoder() => {
                params.push(format!("p{i}: [u8]"));
                args.push(format!("p{i}"));
            }
            DirectParamIr::String => {
                params.push(format!("p{i}: [u8]"));
                let _ = writeln!(
                    prep,
                    "        let s{i} = try {{ std.text.from_utf8_slice(p{i})? }} catch {{ _ => return -4 }}"
                );
                args.push(format!("s{i}"));
            }
            DirectParamIr::Table { record, owned, .. } => {
                let rty = bld_ident(record);
                params.push(format!("p{i}_h: u64"));
                if *owned {
                    args.push(format!("exact_types.{rty}Table {{ handle: p{i}_h }}"));
                } else {
                    params.push(format!("p{i}_n: u32"));
                    args.push(format!(
                        "exact_types.{rty}Rows {{ handle: p{i}_h, count: p{i}_n }}"
                    ));
                }
            }
        }
    }
    params.push("mut out_bytes: [u8]".into());

    let _ = writeln!(
        out,
        "@export(\"exact_blood_entry_direct_{fname}\")\n\
         pub fn exact_blood_entry_direct_{fname}({}) -> i32 {{\n\
         \x20   provide {{ {provide_list} }} {{",
        params.join(", ")
    );
    out.push_str(&prep);
    if matches!(f.ret, DirectReturnIr::Unit) {
        if f.fallible {
            let _ = writeln!(
                out,
                "        try {{ app.{fname}({})? }} catch {{ _ => return -2 }}\n        0\n    }}\n}}\n",
                args.join(", ")
            );
        } else {
            let _ = writeln!(
                out,
                "        app.{fname}({})\n        0\n    }}\n}}\n",
                args.join(", ")
            );
        }
        return;
    }
    if f.fallible {
        let _ = writeln!(
            out,
            "        let res = try {{ app.{fname}({})? }} catch {{ _ => return -2 }}",
            args.join(", ")
        );
    } else {
        let _ = writeln!(out, "        let res = app.{fname}({})", args.join(", "));
    }
    match &f.ret {
        DirectReturnIr::Unit => unreachable!(),
        DirectReturnIr::String if f.decoder() => {
            out.push_str("        exact.direct_ret_bytes(res)\n    }\n}\n\n");
        }
        DirectReturnIr::String => {
            out.push_str("        exact.direct_ret_str(res)\n    }\n}\n\n");
        }
        DirectReturnIr::Number => {
            out.push_str(
                "        if !std.f64.is_finite(res) { return -2 }\n\
                 \x20       let b = std.f64.to_bits(res)\n\
                 \x20       let k: u64 = 0\n\
                 \x20       while k < 8 {\n\
                 \x20           out_bytes[k] = ((b >> (k * 8)) & 255).to_u8()\n\
                 \x20           k = k + 1\n\
                 \x20       }\n\
                 \x20       0\n\
                 \x20   }\n}\n\n",
            );
        }
        DirectReturnIr::Bool => {
            out.push_str(
                "        out_bytes[0] = if res { 1 } else { 0 }\n\
                 \x20       0\n\
                 \x20   }\n}\n\n",
            );
        }
        DirectReturnIr::Table { .. } => {
            out.push_str(
                "        let h = res.handle\n\
                 \x20       let k: u64 = 0\n\
                 \x20       while k < 8 {\n\
                 \x20           out_bytes[k] = ((h >> (k * 8)) & 255).to_u8()\n\
                 \x20           k = k + 1\n\
                 \x20       }\n\
                 \x20       0\n\
                 \x20   }\n}\n\n",
            );
        }
        DirectReturnIr::Record { layout, .. } => {
            let _ = writeln!(
                out,
                "        let z: u64 = 0\n\
                 \x20       while z < {} {{\n\
                 \x20           out_bytes[z] = 0\n\
                 \x20           z = z + 1\n\
                 \x20       }}",
                layout.size
            );
            for (field_name, kind, off) in &layout.fields {
                let fl = bld_ident(field_name);
                match kind {
                    ReturnScalar::Number => {
                        let _ = writeln!(
                            out,
                            "        if !std.f64.is_finite(res.{fl}) {{ return -2 }}\n\
                             \x20       let b_{fl} = std.f64.to_bits(res.{fl})\n\
                             \x20       let k_{fl}: u64 = 0\n\
                             \x20       while k_{fl} < 8 {{\n\
                             \x20           out_bytes[{off} + k_{fl}] = ((b_{fl} >> (k_{fl} * 8)) & 255).to_u8()\n\
                             \x20           k_{fl} = k_{fl} + 1\n\
                             \x20       }}"
                        );
                    }
                    ReturnScalar::Bool => {
                        let _ = writeln!(
                            out,
                            "        out_bytes[{off}] = if res.{fl} {{ 1 }} else {{ 0 }}"
                        );
                    }
                }
            }
            out.push_str("        0\n    }\n}\n\n");
        }
    }
}
