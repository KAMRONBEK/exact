//! Typed Laser S (`exact_packages.lsr`) and Blood (`exact_packages.blood`) package bindings
//! generated from `modules/registry/declarations/*.json`, emitting code ONLY for used packages
//! (P9, P15).

use super::langs::{enum_variant_ident, parse_used};
use super::{c_snake, rust_mod_name, ParsedPackage, WireType};
use crate::rust_naming::{field_name, type_name};
use crate::{codegen_blood::bld_ident, codegen_laser::lsr_ident};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

// ============================================================================
// Laser S: exact_packages.lsr
// ============================================================================

fn lsr_pkg_ty(
    ty: &WireType,
    pkg_prefix: &str,
    dup_shapes: &BTreeSet<String>,
    pkg: &ParsedPackage,
) -> String {
    match ty {
        WireType::Unit => "u8".into(),
        WireType::Bool => "bool".into(),
        WireType::Number => "f64".into(),
        WireType::String | WireType::Bytes => "u8[+]".into(),
        WireType::Named(name) => {
            if pkg.enums.contains_key(name) {
                "u8[+]".into()
            } else if dup_shapes.contains(name) {
                format!("{pkg_prefix}_{}", type_name(name))
            } else {
                type_name(name)
            }
        }
        WireType::Option(inner) => format!(
            "PkgOpt_{}",
            lsr_pkg_suffix(inner, pkg_prefix, dup_shapes, pkg)
        ),
        WireType::List(inner) => format!("{}[+]", lsr_pkg_ty(inner, pkg_prefix, dup_shapes, pkg)),
    }
}

fn lsr_pkg_suffix(
    ty: &WireType,
    pkg_prefix: &str,
    dup_shapes: &BTreeSet<String>,
    pkg: &ParsedPackage,
) -> String {
    match ty {
        WireType::Unit => "Unit".into(),
        WireType::Bool => "Bool".into(),
        WireType::Number => "Num".into(),
        WireType::String | WireType::Bytes => "Str".into(),
        WireType::Named(name) => {
            if pkg.enums.contains_key(name) {
                "Str".into()
            } else if dup_shapes.contains(name) {
                format!("{pkg_prefix}_{}", type_name(name))
            } else {
                type_name(name)
            }
        }
        WireType::Option(inner) => {
            format!("Opt_{}", lsr_pkg_suffix(inner, pkg_prefix, dup_shapes, pkg))
        }
        WireType::List(inner) => format!(
            "List_{}",
            lsr_pkg_suffix(inner, pkg_prefix, dup_shapes, pkg)
        ),
    }
}

fn collect_lsr_pkg_opts(
    ty: &WireType,
    pkg_prefix: &str,
    dup_shapes: &BTreeSet<String>,
    pkg: &ParsedPackage,
    opts: &mut BTreeMap<String, String>,
) {
    match ty {
        WireType::Option(inner) => {
            collect_lsr_pkg_opts(inner, pkg_prefix, dup_shapes, pkg, opts);
            let name = format!(
                "PkgOpt_{}",
                lsr_pkg_suffix(inner, pkg_prefix, dup_shapes, pkg)
            );
            let val_ty = lsr_pkg_ty(inner, pkg_prefix, dup_shapes, pkg);
            opts.entry(name).or_insert(val_ty);
        }
        WireType::List(inner) => collect_lsr_pkg_opts(inner, pkg_prefix, dup_shapes, pkg, opts),
        _ => {}
    }
}

fn emit_lsr_read(
    out: &mut String,
    ty: &WireType,
    var: &str,
    pkg_prefix: &str,
    dup_shapes: &BTreeSet<String>,
    pkg: &ParsedPackage,
    tabs: &str,
    depth: usize,
) {
    match ty {
        WireType::Unit => {
            let _ = writeln!(out, "{tabs}try pv_r_unit(data, edit p)");
            let _ = writeln!(out, "{tabs}let {var}: u8 = 0");
        }
        WireType::Bool => {
            let _ = writeln!(out, "{tabs}let {var} = try pv_r_bool(data, edit p)");
        }
        WireType::Number => {
            let _ = writeln!(out, "{tabs}let {var} = try pv_r_f64(data, edit p)");
        }
        WireType::String => {
            let _ = writeln!(out, "{tabs}var {var} = try pv_r_str(data, edit p)");
        }
        WireType::Bytes => {
            let _ = writeln!(out, "{tabs}let {var}_s = try pv_r_str(data, edit p)");
            let _ = writeln!(out, "{tabs}var {var} = pkg_resolve_bytes(rep, {var}_s)");
        }
        WireType::Named(name) => {
            if pkg.enums.contains_key(name) {
                let _ = writeln!(out, "{tabs}var {var} = try pv_r_str(data, edit p)");
            } else {
                let sname = if dup_shapes.contains(name) {
                    format!("{pkg_prefix}_{}", type_name(name))
                } else {
                    type_name(name)
                };
                let _ = writeln!(
                    out,
                    "{tabs}var {var} = try {sname}_decode_pv(data, edit p, rep)"
                );
            }
        }
        WireType::Option(inner) => {
            let oname = format!(
                "PkgOpt_{}",
                lsr_pkg_suffix(inner, pkg_prefix, dup_shapes, pkg)
            );
            let _ = writeln!(out, "{tabs}var {var}: {oname} = {oname}.None");
            let _ = writeln!(out, "{tabs}if try pv_r_opt(data, edit p):");
            let iv = format!("iv_{depth}");
            emit_lsr_read(
                out,
                inner,
                &iv,
                pkg_prefix,
                dup_shapes,
                pkg,
                &format!("{tabs}\t"),
                depth + 1,
            );
            let move_expr = if lsr_is_copy(inner, pkg) {
                iv
            } else {
                format!("take(edit {iv})")
            };
            let _ = writeln!(out, "{tabs}\t{var} = {oname}.Some(v: {move_expr})");
        }
        WireType::List(inner) => {
            let it = lsr_pkg_ty(inner, pkg_prefix, dup_shapes, pkg);
            let nvar = format!("n_{depth}");
            let idx = format!("i_{depth}");
            let iv = format!("el_{depth}");
            let _ = writeln!(out, "{tabs}var {var}: {it}[+]");
            let _ = writeln!(out, "{tabs}let {nvar} = try pv_r_list(data, edit p)");
            let _ = writeln!(out, "{tabs}for {idx} in 0..<{nvar}:");
            emit_lsr_read(
                out,
                inner,
                &iv,
                pkg_prefix,
                dup_shapes,
                pkg,
                &format!("{tabs}\t"),
                depth + 1,
            );
            let move_expr = if lsr_is_copy(inner, pkg) {
                iv
            } else {
                format!("take(edit {iv})")
            };
            let _ = writeln!(out, "{tabs}\t{var}.add({move_expr})");
        }
    }
}

fn lsr_is_copy(ty: &WireType, pkg: &ParsedPackage) -> bool {
    match ty {
        WireType::Unit | WireType::Bool | WireType::Number => true,
        WireType::Option(inner) => lsr_is_copy(inner, pkg),
        WireType::Named(n) => {
            !pkg.enums.contains_key(n)
                && pkg
                    .shapes
                    .get(n)
                    .is_some_and(|fs| fs.iter().all(|f| lsr_is_copy(&f.ty, pkg)))
        }
        _ => false,
    }
}

/// Renders `exact_packages.lsr` for Laser S app code, emitting ONLY used packages (P9).
pub fn render_packages_laser(used: &BTreeSet<String>) -> Result<String, String> {
    let mut out = String::from(
        "// @generated from modules/registry/declarations; do not edit.\n\
         use exact_app\n\n",
    );
    let pkgs = parse_used(used)?;
    if pkgs.is_empty() {
        return Ok(out);
    }
    let mut shape_counts: BTreeMap<String, usize> = BTreeMap::new();
    for pkg in &pkgs {
        for name in pkg.shapes.keys() {
            *shape_counts.entry(name.clone()).or_default() += 1;
        }
    }
    let dup_shapes: BTreeSet<String> = shape_counts
        .into_iter()
        .filter_map(|(k, c)| (c > 1).then_some(k))
        .collect();

    // Emit records in topo order per package (and collect needed PkgOpt_* sums).
    let mut opts = BTreeMap::new();
    for pkg in &pkgs {
        let pfx = enum_variant_ident(&pkg.slug);
        for fields in pkg.shapes.values() {
            for f in fields {
                collect_lsr_pkg_opts(&f.ty, &pfx, &dup_shapes, pkg, &mut opts);
            }
        }
    }
    for (oname, val_ty) in &opts {
        let _ = writeln!(out, "sum {oname}:\n\tNone\n\tSome(v: {val_ty})\n");
    }

    for pkg in &pkgs {
        let prefix = rust_mod_name(&pkg.slug);
        let pfx = enum_variant_ident(&pkg.slug);
        for (sname, fields) in &pkg.shapes {
            let rname = if dup_shapes.contains(sname) {
                format!("{pfx}_{}", type_name(sname))
            } else {
                type_name(sname)
            };
            let _ = writeln!(out, "record {rname}:");
            if fields.is_empty() {
                out.push_str("\t_: u8\n\n");
            } else {
                for f in fields {
                    let fid = lsr_ident(&field_name(&f.wire_name));
                    let fty = lsr_pkg_ty(&f.ty, &pfx, &dup_shapes, pkg);
                    let _ = writeln!(out, "\t{fid}: {fty}");
                }
                out.push('\n');
            }
        }
        for (sname, fields) in &pkg.shapes {
            let rname = if dup_shapes.contains(sname) {
                format!("{pfx}_{}", type_name(sname))
            } else {
                type_name(sname)
            };
            let _ = writeln!(
                out,
                "fn {rname}_decode_pv(data: u8[], edit p: PvPos, rep: PkgReply) -> {rname} or ExactErr:\n\
                 \tlet n = try pv_r_rec(data, edit p)\n\
                 \tif n != {}: return ExactErr.Value",
                fields.len()
            );
            let mut field_inits = Vec::new();
            for (idx, f) in fields.iter().enumerate() {
                let fid = lsr_ident(&field_name(&f.wire_name));
                let var = format!("f_{idx}");
                emit_lsr_read(&mut out, &f.ty, &var, &pfx, &dup_shapes, pkg, "\t", idx * 4);
                let val_expr = if lsr_is_copy(&f.ty, pkg) {
                    var
                } else {
                    format!("take(edit {var})")
                };
                field_inits.push(format!("{fid}: {val_expr}"));
            }
            if field_inits.is_empty() {
                let _ = writeln!(out, "\treturn {rname}(_: 0)\n");
            } else {
                let _ = writeln!(out, "\treturn {rname}({})\n", field_inits.join(", "));
            }
            let _ = writeln!(
                out,
                "fn {rname}_decode(rep: PkgReply) -> {rname} or ExactErr:\n\
                 \tlet data = pkg_reply_value(rep)\n\
                 \tvar p = PvPos(at: 0)\n\
                 \treturn try {rname}_decode_pv(data, edit p, rep)\n"
            );
        }

        for op in &pkg.operations {
            let cname = c_snake(&op.wire_name);
            let sym = format!("exact_lsr_pkg_{prefix}_{cname}");
            if op.options.is_empty() {
                let _ = writeln!(
                    out,
                    "extern fn {sym}(call: u64, tag: u64, ctx: u64)\n\
                     fn pkg_{prefix}_{cname}(call: u64, tag: u64, ctx: u64):\n\
                     \t{sym}(call, tag, ctx)\n"
                );
            } else {
                let _ = writeln!(
                    out,
                    "extern fn {sym}(call: u64, args_pv: u8[], tag: u64, ctx: u64)\n\
                     fn pkg_{prefix}_{cname}(call: u64, args_pv: u8[], tag: u64, ctx: u64):\n\
                     \t{sym}(call, args_pv, tag, ctx)\n"
                );
            }
        }
        if pkg.package_id == "@exact/location" {
            out.push_str(
                "fn pkg_location_current(call: u64, tag: u64, ctx: u64):\n\
                 \tpkg_location_get_current_position(call, tag, ctx)\n\n",
            );
        }
        for st in &pkg.streams {
            let cname = c_snake(&st.wire_name);
            let sym = format!("exact_lsr_pkg_{prefix}_{cname}");
            let _ = writeln!(
                out,
                "extern fn {sym}(call: u64, args_pv: u8[], tag: u64, ctx: u64) -> u64\n\
                 fn pkg_{prefix}_{cname}(call: u64, args_pv: u8[], tag: u64, ctx: u64) -> u64:\n\
                 \treturn {sym}(call, args_pv, tag, ctx)\n"
            );
        }
    }
    Ok(out)
}

/// Renders C11 wrappers calling generated `exact_packages.h` ONLY for packages in `used` (P9)
/// for inclusion inside `exact_laser_bridge.c`.
pub fn render_laser_packages_c(used: &BTreeSet<String>) -> Result<String, String> {
    let pkgs = parse_used(used)?;
    if pkgs.is_empty() {
        return Ok(String::new());
    }
    let mut out = String::from("#include \"exact_packages.h\"\n\n");
    for pkg in &pkgs {
        let prefix = rust_mod_name(&pkg.slug);
        for op in &pkg.operations {
            let cname = c_snake(&op.wire_name);
            if op.options.is_empty() {
                let _ = writeln!(
                    out,
                    "void exact_lsr_pkg_{prefix}_{cname}(uint64_t call_h, uint64_t tag, uint64_t ctx) {{\n\
                     \x20   exact_call *call = (exact_call *)(uintptr_t)call_h;\n\
                     \x20   if (!call) return;\n\
                     \x20   exact_lsr_cb_ *cb = (exact_lsr_cb_ *)calloc(1, sizeof(*cb));\n\
                     \x20   if (!cb) abort();\n\
                     \x20   cb->rt = exact_call_runtime(call); cb->tag = tag; cb->ctx = ctx;\n\
                     \x20   exact_pkg_{prefix}_{cname}(call, exact_lsr_on_pkg_reply_, exact_lsr_drop_cb_, cb);\n\
                     }}"
                );
            } else {
                let _ = writeln!(
                    out,
                    "void exact_lsr_pkg_{prefix}_{cname}(uint64_t call_h, const uint8_t *args, uint32_t n_args, uint64_t tag, uint64_t ctx) {{\n\
                     \x20   exact_call *call = (exact_call *)(uintptr_t)call_h;\n\
                     \x20   if (!call) return;\n\
                     \x20   exact_lsr_cb_ *cb = (exact_lsr_cb_ *)calloc(1, sizeof(*cb));\n\
                     \x20   if (!cb) abort();\n\
                     \x20   cb->rt = exact_call_runtime(call); cb->tag = tag; cb->ctx = ctx;\n\
                     \x20   exact_pkg_{prefix}_{cname}(call, args, n_args, NULL, 0u, exact_lsr_on_pkg_reply_, exact_lsr_drop_cb_, cb);\n\
                     }}"
                );
            }
        }
        for st in &pkg.streams {
            let cname = c_snake(&st.wire_name);
            let _ = writeln!(
                out,
                "uint64_t exact_lsr_pkg_{prefix}_{cname}(uint64_t call_h, const uint8_t *args, uint32_t n_args, uint64_t tag, uint64_t ctx) {{\n\
                 \x20   exact_call *call = (exact_call *)(uintptr_t)call_h;\n\
                 \x20   if (!call) return 0u;\n\
                 \x20   exact_lsr_cb_ *cb = (exact_lsr_cb_ *)calloc(1, sizeof(*cb));\n\
                 \x20   if (!cb) abort();\n\
                 \x20   cb->rt = exact_call_runtime(call); cb->tag = tag; cb->ctx = ctx;\n\
                 \x20   return exact_pkg_{prefix}_{cname}(call, args, n_args, NULL, 0u, exact_lsr_on_pkg_event_, exact_lsr_drop_cb_, cb);\n\
                 }}"
            );
        }
    }
    Ok(out)
}

// ============================================================================
// Blood 0.0.28: exact_packages.blood
// ============================================================================

fn bld_pkg_ty(
    ty: &WireType,
    pfx: &str,
    dup_shapes: &BTreeSet<String>,
    pkg: &ParsedPackage,
) -> String {
    match ty {
        WireType::Unit => "()".into(),
        WireType::Bool => "bool".into(),
        WireType::Number => "f64".into(),
        WireType::String => "str".into(),
        WireType::Bytes => "std.bytes.Bytes".into(),
        WireType::Named(name) => {
            if pkg.enums.contains_key(name) {
                "str".into()
            } else if dup_shapes.contains(name) {
                format!("{pfx}_{}", type_name(name))
            } else {
                type_name(name)
            }
        }
        WireType::Option(inner) => format!("Option<{}>", bld_pkg_ty(inner, pfx, dup_shapes, pkg)),
        WireType::List(inner) => format!("Vec<{}>", bld_pkg_ty(inner, pfx, dup_shapes, pkg)),
    }
}

fn emit_bld_read(
    out: &mut String,
    ty: &WireType,
    var: &str,
    pfx: &str,
    dup_shapes: &BTreeSet<String>,
    pkg: &ParsedPackage,
    indent: &str,
    depth: usize,
) {
    match ty {
        WireType::Unit => {
            let _ = writeln!(out, "{indent}exact.pv_r_unit(data, mut p)?");
            let _ = writeln!(out, "{indent}let {var} = ()");
        }
        WireType::Bool => {
            let _ = writeln!(out, "{indent}let {var} = exact.pv_r_bool(data, mut p)?");
        }
        WireType::Number => {
            let _ = writeln!(out, "{indent}let {var} = exact.pv_r_f64(data, mut p)?");
        }
        WireType::String => {
            let _ = writeln!(out, "{indent}let {var} = exact.pv_r_str(data, mut p)?");
        }
        WireType::Bytes => {
            let _ = writeln!(out, "{indent}let {var}_s = exact.pv_r_str(data, mut p)?");
            let _ = writeln!(
                out,
                "{indent}let {var} = exact.pkg_resolve_bytes(rep, {var}_s)"
            );
        }
        WireType::Named(name) => {
            if pkg.enums.contains_key(name) {
                let _ = writeln!(out, "{indent}let {var} = exact.pv_r_str(data, mut p)?");
            } else {
                let sname = if dup_shapes.contains(name) {
                    format!("{pfx}_{}", type_name(name))
                } else {
                    type_name(name)
                };
                let _ = writeln!(
                    out,
                    "{indent}let {var} = {sname}_decode_pv(data, mut p, rep)?"
                );
            }
        }
        WireType::Option(inner) => {
            let bty = bld_pkg_ty(inner, pfx, dup_shapes, pkg);
            let iv = format!("iv_{depth}");
            let _ = writeln!(
                out,
                "{indent}let {var}: Option<{bty}> = if exact.pv_r_opt(data, mut p)? {{"
            );
            emit_bld_read(
                out,
                inner,
                &iv,
                pfx,
                dup_shapes,
                pkg,
                &format!("{indent}    "),
                depth + 1,
            );
            let _ = writeln!(
                out,
                "{indent}    .Some({iv})\n{indent}}} else {{\n{indent}    .None\n{indent}}}"
            );
        }
        WireType::List(inner) => {
            let bty = bld_pkg_ty(inner, pfx, dup_shapes, pkg);
            let nvar = format!("n_{depth}");
            let idx = format!("i_{depth}");
            let iv = format!("el_{depth}");
            let _ = writeln!(out, "{indent}let {var}: Vec<{bty}> = []");
            let _ = writeln!(out, "{indent}let {nvar} = exact.pv_r_list(data, mut p)?");
            let _ = writeln!(out, "{indent}let {idx}: u32 = 0");
            let _ = writeln!(out, "{indent}while {idx} < {nvar} {{");
            emit_bld_read(
                out,
                inner,
                &iv,
                pfx,
                dup_shapes,
                pkg,
                &format!("{indent}    "),
                depth + 1,
            );
            let _ = writeln!(out, "{indent}    {var}.push({iv})");
            let _ = writeln!(out, "{indent}    {idx} = {idx} + 1");
            let _ = writeln!(out, "{indent}}}");
        }
    }
}

/// Renders `exact_packages.blood` for Blood app code, emitting ONLY used packages (P9).
pub fn render_packages_blood(used: &BTreeSet<String>) -> Result<String, String> {
    let mut out = String::from(
        "// @generated from modules/registry/declarations; do not edit.\n\
         namespace exact_packages\n\n",
    );
    let pkgs = parse_used(used)?;
    if pkgs.is_empty() {
        return Ok(out);
    }
    let mut shape_counts: BTreeMap<String, usize> = BTreeMap::new();
    for pkg in &pkgs {
        for name in pkg.shapes.keys() {
            *shape_counts.entry(name.clone()).or_default() += 1;
        }
    }
    let dup_shapes: BTreeSet<String> = shape_counts
        .into_iter()
        .filter_map(|(k, c)| (c > 1).then_some(k))
        .collect();

    for pkg in &pkgs {
        let prefix = rust_mod_name(&pkg.slug);
        let pfx = enum_variant_ident(&pkg.slug);
        for (sname, fields) in &pkg.shapes {
            let rname = if dup_shapes.contains(sname) {
                format!("{pfx}_{}", type_name(sname))
            } else {
                type_name(sname)
            };
            let _ = writeln!(out, "pub struct {rname} {{");
            if fields.is_empty() {
                out.push_str("    pub _unit: u8\n");
            } else {
                for f in fields {
                    let fid = bld_ident(&field_name(&f.wire_name));
                    let fty = bld_pkg_ty(&f.ty, &pfx, &dup_shapes, pkg);
                    let _ = writeln!(out, "    pub {fid}: {fty}");
                }
            }
            out.push_str("}\n\n");
        }
        for (sname, fields) in &pkg.shapes {
            let rname = if dup_shapes.contains(sname) {
                format!("{pfx}_{}", type_name(sname))
            } else {
                type_name(sname)
            };
            let _ = writeln!(
                out,
                "pub fn {rname}_decode_pv(data: [u8], mut p: exact.PvPos, rep: exact.PkgReply) -> {rname} needs {{ exact.Host }} fails {{ exact.Error }} {{\n\
                 \x20   let _ = rep\n\
                 \x20   let n = exact.pv_r_rec(data, mut p)?\n\
                 \x20   if n != {} {{ fail exact.error(\"E_VALUE\", \"record length mismatch\") }}",
                fields.len()
            );
            let mut inits = Vec::new();
            for (idx, f) in fields.iter().enumerate() {
                let fid = bld_ident(&field_name(&f.wire_name));
                let var = format!("f_{idx}");
                emit_bld_read(
                    &mut out,
                    &f.ty,
                    &var,
                    &pfx,
                    &dup_shapes,
                    pkg,
                    "    ",
                    idx * 4,
                );
                inits.push(format!("{fid}: {var}"));
            }
            if inits.is_empty() {
                let _ = writeln!(out, "    {rname} {{ _unit: 0 }}\n}}\n");
            } else {
                let _ = writeln!(out, "    {rname} {{ {} }}\n}}\n", inits.join(", "));
            }
            let _ = writeln!(
                out,
                "pub fn {rname}_decode(rep: exact.PkgReply) -> {rname} needs {{ exact.Host }} fails {{ exact.Error }} {{\n\
                 \x20   let data = exact.pkg_reply_value(rep)\n\
                 \x20   let p = exact.PvPos {{ at: 0 }}\n\
                 \x20   {rname}_decode_pv(data.view_of(), mut p, rep)?\n\
                 }}\n"
            );
        }
        for op in &pkg.operations {
            let cname = c_snake(&op.wire_name);
            if op.options.is_empty() {
                let _ = writeln!(
                    out,
                    "pub fn {prefix}_{cname}(call: exact.Call, tag: u64, ctx: u64) needs {{ exact.Host }} {{\n\
                     \x20   exact.Host.pkg_{prefix}_{cname}(call.raw, tag, ctx)\n\
                     }}\n"
                );
            } else {
                let _ = writeln!(
                    out,
                    "pub fn {prefix}_{cname}(call: exact.Call, args_pv: [u8], tag: u64, ctx: u64) needs {{ exact.Host }} {{\n\
                     \x20   exact.Host.pkg_{prefix}_{cname}(call.raw, args_pv, tag, ctx)\n\
                     }}\n"
                );
            }
        }
        if pkg.package_id == "@exact/location" {
            out.push_str(
                "pub fn location_current(call: exact.Call, tag: u64, ctx: u64) needs { exact.Host } {\n\
                 \x20   location_get_current_position(call, tag, ctx)\n\
                 }\n\n",
            );
        }
        for st in &pkg.streams {
            let cname = c_snake(&st.wire_name);
            let _ = writeln!(
                out,
                "pub fn {prefix}_{cname}(call: exact.Call, args_pv: [u8], tag: u64, ctx: u64) -> u64 needs {{ exact.Host }} {{\n\
                 \x20   exact.Host.pkg_{prefix}_{cname}(call.raw, args_pv, tag, ctx)\n\
                 }}\n"
            );
        }
    }
    Ok(out)
}

/// Renders the `extern service Host` method declarations injected into `pkg/src/exact.blood` ONLY
/// for packages in `used` (P9), so Blood app functions need only `needs { exact.Host }`.
pub fn render_blood_package_host_methods(used: &BTreeSet<String>) -> Result<String, String> {
    let pkgs = parse_used(used)?;
    let mut out = String::new();
    for pkg in &pkgs {
        let prefix = rust_mod_name(&pkg.slug);
        for op in &pkg.operations {
            let cname = c_snake(&op.wire_name);
            let sym = format!("exact_bld_pkg_{prefix}_{cname}");
            if op.options.is_empty() {
                let _ = writeln!(
                    out,
                    "    fn pkg_{prefix}_{cname}(call: u64, tag: u64, ctx: u64) = \"{sym}\""
                );
            } else {
                let _ = writeln!(
                    out,
                    "    fn pkg_{prefix}_{cname}(call: u64, args_pv: [u8], tag: u64, ctx: u64) = \"{sym}\""
                );
            }
        }
        for st in &pkg.streams {
            let cname = c_snake(&st.wire_name);
            let sym = format!("exact_bld_pkg_{prefix}_{cname}");
            let _ = writeln!(
                out,
                "    fn pkg_{prefix}_{cname}(call: u64, args_pv: [u8], tag: u64, ctx: u64) -> u64 = \"{sym}\""
            );
        }
    }
    Ok(out)
}

/// Renders C11 wrappers calling generated `exact_packages.h` ONLY for packages in `used` (P9)
/// for inclusion inside `src/exact_blood_bridge.c`.
pub fn render_blood_packages_c(used: &BTreeSet<String>) -> Result<String, String> {
    let pkgs = parse_used(used)?;
    if pkgs.is_empty() {
        return Ok(String::new());
    }
    let mut out = String::from("#include \"exact_packages.h\"\n\n");
    for pkg in &pkgs {
        let prefix = rust_mod_name(&pkg.slug);
        for op in &pkg.operations {
            let cname = c_snake(&op.wire_name);
            if op.options.is_empty() {
                let _ = writeln!(
                    out,
                    "void exact_bld_pkg_{prefix}_{cname}(uint64_t call_h, uint64_t tag, uint64_t ctx) {{\n\
                     \x20   exact_call *call = (exact_call *)(uintptr_t)call_h;\n\
                     \x20   if (!call) return;\n\
                     \x20   exact_bld_cb_ *cb = (exact_bld_cb_ *)calloc(1, sizeof(*cb));\n\
                     \x20   if (!cb) abort();\n\
                     \x20   cb->rt = exact_call_runtime(call); cb->tag = tag; cb->ctx = ctx;\n\
                     \x20   exact_pkg_{prefix}_{cname}(call, exact_bld_on_pkg_reply_, exact_bld_drop_cb_, cb);\n\
                     }}"
                );
            } else {
                let _ = writeln!(
                    out,
                    "void exact_bld_pkg_{prefix}_{cname}(uint64_t call_h, const uint8_t *args, size_t n_args, uint64_t tag, uint64_t ctx) {{\n\
                     \x20   exact_call *call = (exact_call *)(uintptr_t)call_h;\n\
                     \x20   if (!call) return;\n\
                     \x20   exact_bld_cb_ *cb = (exact_bld_cb_ *)calloc(1, sizeof(*cb));\n\
                     \x20   if (!cb) abort();\n\
                     \x20   cb->rt = exact_call_runtime(call); cb->tag = tag; cb->ctx = ctx;\n\
                     \x20   exact_pkg_{prefix}_{cname}(call, args, n_args, NULL, 0u, exact_bld_on_pkg_reply_, exact_bld_drop_cb_, cb);\n\
                     }}"
                );
            }
        }
        for st in &pkg.streams {
            let cname = c_snake(&st.wire_name);
            let _ = writeln!(
                out,
                "uint64_t exact_bld_pkg_{prefix}_{cname}(uint64_t call_h, const uint8_t *args, size_t n_args, uint64_t tag, uint64_t ctx) {{\n\
                 \x20   exact_call *call = (exact_call *)(uintptr_t)call_h;\n\
                 \x20   if (!call) return 0u;\n\
                 \x20   exact_bld_cb_ *cb = (exact_bld_cb_ *)calloc(1, sizeof(*cb));\n\
                 \x20   if (!cb) abort();\n\
                 \x20   cb->rt = exact_call_runtime(call); cb->tag = tag; cb->ctx = ctx;\n\
                 \x20   return exact_pkg_{prefix}_{cname}(call, args, n_args, NULL, 0u, exact_bld_on_pkg_event_, exact_bld_drop_cb_, cb);\n\
                 }}"
            );
        }
    }
    Ok(out)
}
