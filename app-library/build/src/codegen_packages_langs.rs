//! Typed C++20 (`exact_packages.hpp`), Zig (`exact_packages.zig`), Laser S
//! (`exact_packages.lsr`), and Blood (`exact_packages.blood`) package bindings generated from
//! `modules/registry/declarations/*.json`, emitting code ONLY for used packages (P9, P15).
//! Every language routes calls and subscriptions through the single C `exact_package_call` /
//! `exact_package_subscribe` interface in `exact_services.h`.

use super::{
    c_snake, contract_only_option, parse_package, rust_mod_name, upper_camel_name, ParsedPackage,
    PkgField, WireType, PACKAGE_DECLARATIONS,
};
use crate::codegen_c::c_str_lit;
use crate::codegen_cpp::cpp_ident;
use crate::codegen_zig::zig_ident;
use crate::rust_naming::{field_name, type_name};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

pub(super) fn parse_used(used: &BTreeSet<String>) -> Result<Vec<ParsedPackage>, String> {
    let mut pkgs = Vec::new();
    for &(pkg_id, slug, text) in PACKAGE_DECLARATIONS {
        if used.contains(pkg_id) {
            pkgs.push(parse_package(pkg_id, slug, text)?);
        }
    }
    Ok(pkgs)
}

pub(super) fn enum_variant_ident(val: &str) -> String {
    let mut out = String::new();
    let mut cap = true;
    for ch in val.chars() {
        if ch.is_ascii_alphanumeric() {
            if cap {
                out.push(ch.to_ascii_uppercase());
                cap = false;
            } else {
                out.push(ch);
            }
        } else {
            cap = true;
        }
    }
    if out.is_empty() || out.as_bytes()[0].is_ascii_digit() {
        out.insert(0, 'V');
    }
    out
}

fn lower_camel(name: &str) -> String {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out = String::with_capacity(name.len());
    out.push(first.to_ascii_lowercase());
    out.push_str(chars.as_str());
    out
}

// ============================================================================
// C++20: exact_packages.hpp
// ============================================================================

fn cpp_pkg_ty_in(ty: &WireType, qual: Option<&str>) -> String {
    match ty {
        WireType::Unit => "exact::Unit".into(),
        WireType::Bool => "bool".into(),
        WireType::Number => "double".into(),
        WireType::String => "std::string".into(),
        WireType::Bytes => "std::vector<uint8_t>".into(),
        WireType::Named(name) => {
            let id = cpp_ident(&type_name(name));
            match qual {
                Some(ns) => format!("{ns}::{id}"),
                None => id,
            }
        }
        WireType::Option(inner) => format!("std::optional<{}>", cpp_pkg_ty_in(inner, qual)),
        WireType::List(inner) => format!("std::vector<{}>", cpp_pkg_ty_in(inner, qual)),
    }
}

fn cpp_pkg_ty(ty: &WireType) -> String {
    cpp_pkg_ty_in(ty, None)
}

/// Renders `exact_packages.hpp` for C++20 app code, emitting ONLY used packages (P9).
pub fn render_packages_cpp(used: &BTreeSet<String>) -> Result<String, String> {
    let mut out = String::from(
        "/* @generated from modules/registry/declarations; do not edit. */\n\
         #ifndef EXACT_PACKAGES_HPP\n\
         #define EXACT_PACKAGES_HPP\n\n\
         #include \"exact_app.hpp\"\n\
         #include \"exact_packages.h\"\n\n",
    );
    let pkgs = parse_used(used)?;
    for pkg in &pkgs {
        emit_cpp_package(&mut out, pkg);
    }
    out.push_str("#endif /* EXACT_PACKAGES_HPP */\n");
    Ok(out)
}

fn emit_cpp_shape_deps(
    out: &mut String,
    ty: &WireType,
    pkg: &ParsedPackage,
    emitted: &mut BTreeSet<String>,
    order: &mut Vec<String>,
) {
    match ty {
        WireType::Option(inner) | WireType::List(inner) => {
            emit_cpp_shape_deps(out, inner, pkg, emitted, order)
        }
        WireType::Named(name) => {
            if pkg.shapes.contains_key(name) {
                emit_cpp_shape_def(out, name, pkg, emitted, order);
            }
        }
        _ => {}
    }
}

fn emit_cpp_shape_def(
    out: &mut String,
    name: &str,
    pkg: &ParsedPackage,
    emitted: &mut BTreeSet<String>,
    order: &mut Vec<String>,
) {
    if !emitted.insert(name.to_owned()) {
        return;
    }
    let fields = &pkg.shapes[name];
    for f in fields {
        emit_cpp_shape_deps(out, &f.ty, pkg, emitted, order);
    }
    let sname = cpp_ident(&type_name(name));
    let _ = writeln!(out, "struct {sname} {{");
    for f in fields {
        let _ = writeln!(
            out,
            "    {} {}{{}};",
            cpp_pkg_ty(&f.ty),
            cpp_ident(&field_name(&f.wire_name))
        );
    }
    out.push_str("};\n");
    order.push(name.to_owned());
}

fn emit_cpp_package(out: &mut String, pkg: &ParsedPackage) {
    let mod_name = cpp_ident(&rust_mod_name(&pkg.slug));
    let _ = writeln!(out, "namespace exact::packages::{mod_name} {{");
    let _ = writeln!(
        out,
        "inline constexpr const char *PACKAGE_ID = {};",
        c_str_lit(&pkg.package_id)
    );

    for (ename, vals) in &pkg.enums {
        let cname = cpp_ident(&type_name(ename));
        let _ = writeln!(out, "enum class {cname} : uint32_t {{");
        let mut used_v = BTreeSet::new();
        let mut pairs = Vec::new();
        for (i, v) in vals.iter().enumerate() {
            let mut vn = cpp_ident(&enum_variant_ident(v));
            while !used_v.insert(vn.clone()) {
                vn.push('_');
            }
            let _ = writeln!(out, "    {vn} = {i}u,");
            pairs.push((vn, v.as_str()));
        }
        out.push_str("};\n");
        let _ = writeln!(
            out,
            "inline exact_str exact_pkg_enum_str_({cname} v) noexcept {{\n    switch (v) {{"
        );
        for (vn, wire) in &pairs {
            let _ = writeln!(
                out,
                "        case {cname}::{vn}: return exact_str_make_({}, {}u);",
                c_str_lit(wire),
                wire.len()
            );
        }
        out.push_str("    }\n    return exact_str_make_(\"\", 0u);\n}\n");
        let _ = writeln!(
            out,
            "inline std::string_view as_str({cname} v) noexcept {{\n\
             \x20   exact_str s = exact_pkg_enum_str_(v);\n\
             \x20   return {{ s.data, s.len }};\n\
             }}"
        );
        let _ = writeln!(
            out,
            "inline bool exact_pkg_enum_parse_(exact_str s, {cname} *out) noexcept {{"
        );
        for (vn, wire) in &pairs {
            let _ = writeln!(
                out,
                "    if (s.len == {}u && (s.len == 0 || memcmp(s.data, {}, {}u) == 0)) {{ *out = {cname}::{vn}; return true; }}",
                wire.len(),
                c_str_lit(wire),
                wire.len()
            );
        }
        out.push_str("    return false;\n}\n");
    }

    let mut emitted_shapes = BTreeSet::new();
    let mut shape_order = Vec::new();
    for name in pkg.shapes.keys() {
        emit_cpp_shape_def(out, name, pkg, &mut emitted_shapes, &mut shape_order);
    }
    let _ = writeln!(out, "}} /* namespace exact::packages::{mod_name} */\n");

    // Specialize exact::packages::detail::PkgCodec<T> in topo order.
    out.push_str("namespace exact::packages::detail {\n");
    for ename in pkg.enums.keys() {
        let qn = format!(
            "exact::packages::{mod_name}::{}",
            cpp_ident(&type_name(ename))
        );
        let _ = writeln!(
            out,
            "template <> struct PkgCodec<{qn}> {{\n\
             \x20   static bool write(exact_buf *w, std::vector<std::vector<uint8_t>> *, {qn} v) {{\n\
             \x20       return exact_val_w_str(w, exact::packages::{mod_name}::exact_pkg_enum_str_(v));\n\
             \x20   }}\n\
             \x20   static bool read(exact_runtime *, exact_val_r *r, const std::vector<std::vector<uint8_t>> &, {qn} *out) {{\n\
             \x20       exact_str s{{}};\n\
             \x20       return exact_val_r_str(r, &s) && exact::packages::{mod_name}::exact_pkg_enum_parse_(s, out);\n\
             \x20   }}\n\
             }};"
        );
    }
    let pkg_ns = format!("exact::packages::{mod_name}");
    for sname_raw in &shape_order {
        let fields = &pkg.shapes[sname_raw];
        let qn = format!("{pkg_ns}::{}", cpp_ident(&type_name(sname_raw)));
        let _ = writeln!(
            out,
            "template <> struct PkgCodec<{qn}> {{\n\
             \x20   static bool write(exact_buf *w, std::vector<std::vector<uint8_t>> *views, const {qn} &v) {{\n\
             \x20       (void)views; (void)v;\n\
             \x20       if (!exact_val_w_record(w, {}u)) return false;",
            fields.len()
        );
        for f in fields {
            let fn_id = cpp_ident(&field_name(&f.wire_name));
            let fty = cpp_pkg_ty_in(&f.ty, Some(&pkg_ns));
            let _ = writeln!(
                out,
                "        if (!PkgCodec<{fty}>::write(w, views, v.{fn_id})) return false;"
            );
        }
        let _ = writeln!(
            out,
            "        return true;\n\
             \x20   }}\n\
             \x20   static bool read(exact_runtime *rt, exact_val_r *r, const std::vector<std::vector<uint8_t>> &views, {qn} *out) {{\n\
             \x20       (void)rt; (void)views; (void)out;\n\
             \x20       uint32_t n = 0u;\n\
             \x20       if (!exact_val_r_record(r, &n) || n != {}u) return false;",
            fields.len()
        );
        for f in fields {
            let fn_id = cpp_ident(&field_name(&f.wire_name));
            let fty = cpp_pkg_ty_in(&f.ty, Some(&pkg_ns));
            let _ = writeln!(
                out,
                "        if (!PkgCodec<{fty}>::read(rt, r, views, &out->{fn_id})) return false;"
            );
        }
        out.push_str("        return true;\n    }\n};\n");
    }
    out.push_str("} /* namespace exact::packages::detail */\n\n");

    let _ = writeln!(out, "namespace exact::packages::{mod_name} {{");
    let c_prefix = rust_mod_name(&pkg.slug);
    for op in &pkg.operations {
        let fn_name = cpp_ident(&field_name(&op.wire_name));
        let cname = c_snake(&op.wire_name);
        let ret_ty = cpp_pkg_ty(&op.result);
        let visible_opts: Vec<&PkgField> = op
            .options
            .iter()
            .filter(|f| !contract_only_option(&pkg.package_id, &f.wire_name))
            .collect();
        if visible_opts.is_empty() {
            let _ = writeln!(out, "inline exact::Task<{ret_ty}> {fn_name}() {{");
            if op.options.is_empty() {
                let _ = writeln!(
                    out,
                    "    auto res = co_await exact::packages::detail::call_empty_c(&exact_pkg_{c_prefix}_{cname});"
                );
            } else {
                let _ = writeln!(
                    out,
                    "    exact_buf args; exact_buf_init(&args);\n\
                     \x20   exact_val_w_list(&args, 1u); exact_val_w_record(&args, {}u);",
                    op.options.len()
                );
                for _ in &op.options {
                    out.push_str("    exact_val_w_none(&args);\n");
                }
                let _ = writeln!(
                    out,
                    "    auto res = co_await exact::packages::detail::call_args_c(&exact_pkg_{c_prefix}_{cname}, std::move(args), {{}});"
                );
            }
            let _ = writeln!(
                out,
                "    {ret_ty} out{{}};\n\
                 \x20   exact_val_r r{{ res.value.data(), res.value.size(), 0u }};\n\
                 \x20   if (!exact::packages::detail::PkgCodec<{ret_ty}>::read(exact::detail::active_rt_slot(), &r, res.views, &out)) {{\n\
                 \x20       co_return exact::Error::code(\"E_PROTOCOL\", \"unexpected reply from {}.{}\");\n\
                 \x20   }}\n\
                 \x20   co_return out;\n\
                 }}",
                pkg.package_id, op.wire_name
            );
        } else {
            let opt_struct = cpp_ident(&format!("{}Options", upper_camel_name(&op.wire_name)));
            let _ = writeln!(out, "struct {opt_struct} {{");
            for f in &visible_opts {
                let _ = writeln!(
                    out,
                    "    {} {}{{}};",
                    cpp_pkg_ty(&f.ty),
                    cpp_ident(&field_name(&f.wire_name))
                );
            }
            out.push_str("};\n");
            let _ = writeln!(
                out,
                "inline exact::Task<{ret_ty}> {fn_name}(const {opt_struct} &options) {{\n\
                 \x20   exact_buf args; exact_buf_init(&args);\n\
                 \x20   std::vector<std::vector<uint8_t>> views;\n\
                 \x20   exact_val_w_list(&args, 1u);\n\
                 \x20   exact_val_w_record(&args, {}u);",
                op.options.len()
            );
            for f in &op.options {
                if contract_only_option(&pkg.package_id, &f.wire_name) {
                    out.push_str("    exact_val_w_none(&args);\n");
                } else {
                    let fid = cpp_ident(&field_name(&f.wire_name));
                    let fty = cpp_pkg_ty(&f.ty);
                    let _ = writeln!(
                        out,
                        "    exact::packages::detail::PkgCodec<{fty}>::write(&args, &views, options.{fid});"
                    );
                }
            }
            let _ = writeln!(
                out,
                "    auto res = co_await exact::packages::detail::call_args_c(&exact_pkg_{c_prefix}_{cname}, std::move(args), std::move(views));\n\
                 \x20   {ret_ty} out{{}};\n\
                 \x20   exact_val_r r{{ res.value.data(), res.value.size(), 0u }};\n\
                 \x20   if (!exact::packages::detail::PkgCodec<{ret_ty}>::read(exact::detail::active_rt_slot(), &r, res.views, &out)) {{\n\
                 \x20       co_return exact::Error::code(\"E_PROTOCOL\", \"unexpected reply from {}.{}\");\n\
                 \x20   }}\n\
                 \x20   co_return out;\n\
                 }}",
                pkg.package_id, op.wire_name
            );
        }
    }
    if pkg.package_id == "@exact/location" {
        out.push_str(
            "inline exact::Task<GeolocationResult> current() { return get_current_position(); }\n",
        );
    }
    for st in &pkg.streams {
        let fn_name = cpp_ident(&field_name(&st.wire_name));
        let cname = c_snake(&st.wire_name);
        let item_ty = cpp_pkg_ty(&st.item);
        if st.options.is_empty() {
            let _ = writeln!(
                out,
                "inline exact::packages::Subscription<{item_ty}> {fn_name}() {{\n\
                 \x20   exact_buf args; exact_buf_init(&args); exact_val_w_list(&args, 0u);\n\
                 \x20   return exact::packages::detail::subscribe_c<{item_ty}>(&exact_pkg_{c_prefix}_{cname}, std::move(args), {{}});\n\
                 }}"
            );
        } else {
            let opt_struct = cpp_ident(&format!("{}Options", upper_camel_name(&st.wire_name)));
            let _ = writeln!(out, "struct {opt_struct} {{");
            for f in &st.options {
                let _ = writeln!(
                    out,
                    "    {} {}{{}};",
                    cpp_pkg_ty(&f.ty),
                    cpp_ident(&field_name(&f.wire_name))
                );
            }
            out.push_str("};\n");
            let _ = writeln!(
                out,
                "inline exact::packages::Subscription<{item_ty}> {fn_name}(const {opt_struct} &options) {{\n\
                 \x20   exact_buf args; exact_buf_init(&args);\n\
                 \x20   std::vector<std::vector<uint8_t>> views;\n\
                 \x20   exact_val_w_list(&args, 1u); exact_val_w_record(&args, {}u);",
                st.options.len()
            );
            for f in &st.options {
                let fid = cpp_ident(&field_name(&f.wire_name));
                let fty = cpp_pkg_ty(&f.ty);
                let _ = writeln!(
                    out,
                    "    exact::packages::detail::PkgCodec<{fty}>::write(&args, &views, options.{fid});"
                );
            }
            let _ = writeln!(
                out,
                "    return exact::packages::detail::subscribe_c<{item_ty}>(&exact_pkg_{c_prefix}_{cname}, std::move(args), std::move(views));\n\
                 }}"
            );
        }
    }
    let _ = writeln!(out, "}} /* namespace exact::packages::{mod_name} */\n");
}

// ============================================================================
// Zig 0.15.2: exact_packages.zig
// ============================================================================

fn zig_pkg_ty(ty: &WireType) -> String {
    match ty {
        WireType::Unit => "void".into(),
        WireType::Bool => "bool".into(),
        WireType::Number => "f64".into(),
        WireType::String => "[]const u8".into(),
        WireType::Bytes => "[]const u8".into(),
        WireType::Named(name) => zig_ident(&type_name(name)),
        WireType::Option(inner) => format!("?{}", zig_pkg_ty(inner)),
        WireType::List(inner) => format!("[]const {}", zig_pkg_ty(inner)),
    }
}

fn zig_default_val(ty: &WireType) -> String {
    match ty {
        WireType::Unit => "{}".into(),
        WireType::Bool => "false".into(),
        WireType::Number => "0.0".into(),
        WireType::String | WireType::Bytes => "\"\"".into(),
        WireType::Option(_) => "null".into(),
        WireType::List(_) => "&.{}".into(),
        WireType::Named(_) => ".{}".into(),
    }
}

fn emit_zig_write_val(
    out: &mut String,
    ty: &WireType,
    expr: &str,
    pkg: &ParsedPackage,
    indent: &str,
) {
    match ty {
        WireType::Unit => {
            let _ = writeln!(out, "{indent}try w.unitVal();");
        }
        WireType::Bool => {
            let _ = writeln!(out, "{indent}try w.boolVal({expr});");
        }
        WireType::Number => {
            let _ = writeln!(out, "{indent}try w.f64Val({expr});");
        }
        WireType::String => {
            let _ = writeln!(out, "{indent}try w.textVal({expr});");
        }
        WireType::Bytes => {
            let _ = writeln!(
                out,
                "{indent}try exact.packages.writeBytesRef(alloc, w, views, {expr});"
            );
        }
        WireType::Named(name) => {
            if pkg.enums.contains_key(name) {
                let _ = writeln!(out, "{indent}try w.textVal(({expr}).asStr());");
            } else {
                let _ = writeln!(out, "{indent}try ({expr}).encode(alloc, w, views);");
            }
        }
        WireType::Option(inner) => {
            let _ = writeln!(out, "{indent}if ({expr}) |opt_v| {{");
            let _ = writeln!(out, "{indent}    try w.someVal();");
            emit_zig_write_val(out, inner, "opt_v", pkg, &format!("{indent}    "));
            let _ = writeln!(out, "{indent}}} else {{");
            let _ = writeln!(out, "{indent}    try w.noneVal();");
            let _ = writeln!(out, "{indent}}}");
        }
        WireType::List(inner) => {
            let _ = writeln!(out, "{indent}try w.listHeader(@intCast(({expr}).len));");
            let _ = writeln!(out, "{indent}for ({expr}) |item_v| {{");
            emit_zig_write_val(out, inner, "item_v", pkg, &format!("{indent}    "));
            let _ = writeln!(out, "{indent}}}");
        }
    }
}

fn emit_zig_read_val(
    out: &mut String,
    ty: &WireType,
    target: &str,
    pkg: &ParsedPackage,
    indent: &str,
    depth: usize,
) {
    match ty {
        WireType::Unit => {
            let _ = writeln!(out, "{indent}try r.readUnit();");
            let _ = writeln!(out, "{indent}{target} = {{}};");
        }
        WireType::Bool => {
            let _ = writeln!(out, "{indent}{target} = try r.readBool();");
        }
        WireType::Number => {
            let _ = writeln!(out, "{indent}{target} = try r.readF64();");
        }
        WireType::String => {
            let _ = writeln!(out, "{indent}{target} = try r.readText();");
        }
        WireType::Bytes => {
            let _ = writeln!(
                out,
                "{indent}{target} = try exact.packages.readBytesRef(rt, alloc, r, views);"
            );
        }
        WireType::Named(name) => {
            let zt = zig_ident(&type_name(name));
            if pkg.enums.contains_key(name) {
                let _ = writeln!(
                    out,
                    "{indent}{target} = {zt}.parse(try r.readText()) orelse return error.InvalidValue;"
                );
            } else {
                let _ = writeln!(
                    out,
                    "{indent}{target} = try {zt}.decode(rt, alloc, r, views);"
                );
            }
        }
        WireType::Option(inner) => {
            let inner_ty = zig_pkg_ty(inner);
            let tmp = format!("opt_v_{depth}");
            let _ = writeln!(out, "{indent}if (try r.readOptTag()) {{");
            let _ = writeln!(out, "{indent}    var {tmp}: {inner_ty} = undefined;");
            emit_zig_read_val(out, inner, &tmp, pkg, &format!("{indent}    "), depth + 1);
            let _ = writeln!(out, "{indent}    {target} = {tmp};");
            let _ = writeln!(out, "{indent}}} else {{");
            let _ = writeln!(out, "{indent}    {target} = null;");
            let _ = writeln!(out, "{indent}}}");
        }
        WireType::List(inner) => {
            let inner_ty = zig_pkg_ty(inner);
            let nvar = format!("n_{depth}");
            let arr = format!("arr_{depth}");
            let idx = format!("i_{depth}");
            let _ = writeln!(out, "{indent}{{");
            let _ = writeln!(out, "{indent}    const {nvar} = try r.readListLen();");
            let _ = writeln!(
                out,
                "{indent}    const {arr} = try alloc.alloc({inner_ty}, {nvar});"
            );
            let _ = writeln!(out, "{indent}    for (0..{nvar}) |{idx}| {{");
            emit_zig_read_val(
                out,
                inner,
                &format!("{arr}[{idx}]"),
                pkg,
                &format!("{indent}        "),
                depth + 1,
            );
            let _ = writeln!(out, "{indent}    }}");
            let _ = writeln!(out, "{indent}    {target} = {arr};");
            let _ = writeln!(out, "{indent}}}");
        }
    }
}

/// Renders `exact_zig_pkgs.c` exposing extern wrappers around generated `exact_packages.h` ONLY
/// for the packages in `used` (P9).
pub fn render_zig_packages_c(used: &BTreeSet<String>) -> Result<String, String> {
    let mut out = String::from(
        "/* @generated from modules/registry/declarations; do not edit. */\n\
         #if defined(__wasm__)\n\
         #define EXACT_WASM_EXTERNAL_ALLOC_ 1\n\
         #include <stddef.h>\n\
         #include <stdint.h>\n\
         extern void *exact_zig_wasm_alloc(size_t size, size_t align);\n\
         extern void exact_zig_wasm_free(void *ptr, size_t size);\n\
         #endif\n\
         #include \"exact_packages.h\"\n\n",
    );
    let pkgs = parse_used(used)?;
    for pkg in &pkgs {
        let prefix = rust_mod_name(&pkg.slug);
        for op in &pkg.operations {
            let cname = c_snake(&op.wire_name);
            if op.options.is_empty() {
                let _ = writeln!(
                    out,
                    "void exact_zig_pkg_{prefix}_{cname}(exact_call *call, exact_pkg_cb cb, exact_drop_cb dr, void *ud) {{\n\
                     \x20   exact_pkg_{prefix}_{cname}(call, cb, dr, ud);\n\
                     }}"
                );
            } else {
                let _ = writeln!(
                    out,
                    "void exact_zig_pkg_{prefix}_{cname}(\n\
                     \x20   exact_call *call, const uint8_t *args, size_t args_len,\n\
                     \x20   const exact_bytes *views, size_t vcount,\n\
                     \x20   exact_pkg_cb cb, exact_drop_cb dr, void *ud\n\
                     ) {{\n\
                     \x20   exact_pkg_{prefix}_{cname}(call, args, args_len, views, vcount, cb, dr, ud);\n\
                     }}"
                );
            }
        }
        for st in &pkg.streams {
            let cname = c_snake(&st.wire_name);
            let _ = writeln!(
                out,
                "uint64_t exact_zig_pkg_{prefix}_{cname}(\n\
                 \x20   exact_call *call, const uint8_t *args, size_t args_len,\n\
                 \x20   const exact_bytes *views, size_t vcount,\n\
                 \x20   exact_pkg_event_cb cb, exact_drop_cb dr, void *ud\n\
                 ) {{\n\
                 \x20   return exact_pkg_{prefix}_{cname}(call, args, args_len, views, vcount, cb, dr, ud);\n\
                 }}"
            );
        }
    }
    Ok(out)
}

/// Renders `exact_packages.zig` for Zig app code, emitting ONLY used packages (P9).
pub fn render_packages_zig(used: &BTreeSet<String>) -> Result<String, String> {
    let mut out = String::from(
        "//! @generated from modules/registry/declarations; do not edit.\n\
         const std = @import(\"std\");\n\
         const exact = @import(\"exact_app\");\n\n\
         comptime {\n\
         \x20   _ = .{ std, exact };\n\
         }\n\n",
    );
    let pkgs = parse_used(used)?;
    for pkg in &pkgs {
        emit_zig_package(&mut out, pkg);
    }
    Ok(out)
}

fn emit_zig_package(out: &mut String, pkg: &ParsedPackage) {
    let prefix = rust_mod_name(&pkg.slug);
    let mod_name = zig_ident(&prefix);
    let _ = writeln!(out, "pub const {mod_name} = struct {{");
    let _ = writeln!(out, "    pub const PACKAGE_ID = {:?};", pkg.package_id);

    for (ename, vals) in &pkg.enums {
        let zname = zig_ident(&type_name(ename));
        let _ = writeln!(out, "    pub const {zname} = enum(u32) {{");
        let mut used_v = BTreeSet::new();
        let mut pairs = Vec::new();
        for v in vals {
            let mut vn = zig_ident(&lower_camel(&enum_variant_ident(v)));
            while !used_v.insert(vn.clone()) {
                vn.push('_');
            }
            let _ = writeln!(out, "        {vn},");
            pairs.push((vn, v.as_str()));
        }
        out.push_str("        pub fn asStr(self: @This()) []const u8 {\n            return switch (self) {\n");
        for (vn, wire) in &pairs {
            let _ = writeln!(out, "                .{vn} => {wire:?},");
        }
        out.push_str("            };\n        }\n        pub fn parse(s: []const u8) ?@This() {\n");
        for (vn, wire) in &pairs {
            let _ = writeln!(
                out,
                "            if (std.mem.eql(u8, s, {wire:?})) return .{vn};"
            );
        }
        out.push_str("            return null;\n        }\n    };\n");
    }

    for (sname, fields) in &pkg.shapes {
        let zname = zig_ident(&type_name(sname));
        let _ = writeln!(out, "    pub const {zname} = struct {{");
        for f in fields {
            let zf = zig_ident(&field_name(&f.wire_name));
            let zt = zig_pkg_ty(&f.ty);
            let def = match &f.ty {
                WireType::Named(n) if pkg.enums.contains_key(n) => {
                    let first = pkg.enums[n]
                        .first()
                        .map(|v| zig_ident(&lower_camel(&enum_variant_ident(v))))
                        .unwrap_or_else(|| "unknown".into());
                    format!(".{first}")
                }
                other => zig_default_val(other),
            };
            let _ = writeln!(out, "        {zf}: {zt} = {def},");
        }
        out.push_str(
            "        pub fn encode(self: @This(), alloc: std.mem.Allocator, w: *exact.slab.ValWriter, views: *std.ArrayList([]const u8)) !void {\n\
             \x20           _ = .{ self, alloc, views };\n",
        );
        let _ = writeln!(out, "            try w.recordHeader({});", fields.len());
        for f in fields {
            let zf = zig_ident(&field_name(&f.wire_name));
            emit_zig_write_val(out, &f.ty, &format!("self.{zf}"), pkg, "            ");
        }
        out.push_str(
            "        }\n\
             \x20       pub fn decode(rt: *exact.Runtime, alloc: std.mem.Allocator, r: *exact.slab.ValReader, views: []const []const u8) !@This() {\n\
             \x20           _ = .{ rt, alloc, views };\n",
        );
        let _ = writeln!(
            out,
            "            if (try r.readRecordLen() != {}) return error.InvalidValue;\n            var out: @This() = .{{}};",
            fields.len()
        );
        for f in fields {
            let zf = zig_ident(&field_name(&f.wire_name));
            emit_zig_read_val(out, &f.ty, &format!("out.{zf}"), pkg, "            ", 0);
        }
        out.push_str(
            "            return out;\n\
             \x20       }\n\
             \x20       pub fn decodeReply(rt: *exact.Runtime, alloc: std.mem.Allocator, rep: exact.PkgReply) !@This() {\n\
             \x20           var r = exact.slab.ValReader{ .data = rep.value };\n\
             \x20           return decode(rt, alloc, &r, rep.views);\n\
             \x20       }\n\
             \x20   };\n",
        );
    }

    for op in &pkg.operations {
        let fn_name = zig_ident(&lower_camel(&op.wire_name));
        let cname = c_snake(&op.wire_name);
        let c_sym = format!("exact_zig_pkg_{prefix}_{cname}");
        let visible_opts: Vec<&PkgField> = op
            .options
            .iter()
            .filter(|f| !contract_only_option(&pkg.package_id, &f.wire_name))
            .collect();
        if op.options.is_empty() {
            let _ = writeln!(
                out,
                "    extern fn {c_sym}(*exact.Call, exact.services.CPkgCb, ?exact.CDropCb, ?*anyopaque) callconv(.c) void;"
            );
        } else {
            let _ = writeln!(
                out,
                "    extern fn {c_sym}(*exact.Call, ?[*]const u8, usize, ?[*]const exact.Bytes, usize, exact.services.CPkgCb, ?exact.CDropCb, ?*anyopaque) callconv(.c) void;"
            );
        }
        if visible_opts.is_empty() {
            let _ = writeln!(
                out,
                "    pub fn {fn_name}(call: *exact.Call, ctx: ?*anyopaque, on_reply: exact.PkgCb, on_drop: ?exact.DropCb) void {{"
            );
            if op.options.is_empty() {
                let _ = writeln!(
                    out,
                    "        exact.packages.callEmptyC(call, &{c_sym}, ctx, on_reply, on_drop);"
                );
            } else {
                let _ = writeln!(
                    out,
                    "        const alloc = call.turnAllocator();\n\
                     \x20       var buf: std.ArrayList(u8) = .empty;\n\
                     \x20       var w = exact.slab.ValWriter{{ .buf = &buf, .alloc = alloc }};\n\
                     \x20       w.listHeader(1) catch return;\n\
                     \x20       w.recordHeader({}) catch return;",
                    op.options.len()
                );
                for _ in &op.options {
                    out.push_str("        w.noneVal() catch return;\n");
                }
                let _ = writeln!(
                    out,
                    "        exact.packages.callArgsC(call, &{c_sym}, buf.items, &.{{}}, ctx, on_reply, on_drop);"
                );
            }
            out.push_str("    }\n");
        } else {
            let opt_name = zig_ident(&format!("{}Options", upper_camel_name(&op.wire_name)));
            let _ = writeln!(out, "    pub const {opt_name} = struct {{");
            for f in &visible_opts {
                let zf = zig_ident(&field_name(&f.wire_name));
                let zt = zig_pkg_ty(&f.ty);
                let def = match &f.ty {
                    WireType::Named(n) if pkg.enums.contains_key(n) => {
                        let first = pkg.enums[n]
                            .first()
                            .map(|v| zig_ident(&lower_camel(&enum_variant_ident(v))))
                            .unwrap_or_else(|| "unknown".into());
                        format!(".{first}")
                    }
                    other => zig_default_val(other),
                };
                let _ = writeln!(out, "        {zf}: {zt} = {def},");
            }
            out.push_str("    };\n");
            let _ = writeln!(
                out,
                "    pub fn {fn_name}(call: *exact.Call, options: {opt_name}, ctx: ?*anyopaque, on_reply: exact.PkgCb, on_drop: ?exact.DropCb) void {{\n\
                 \x20       const a = call.turnAllocator();\n\
                 \x20       var buf: std.ArrayList(u8) = .empty;\n\
                 \x20       var wr = exact.slab.ValWriter{{ .buf = &buf, .alloc = a }};\n\
                 \x20       var vs: std.ArrayList([]const u8) = .empty;\n\
                 \x20       (struct {{\n\
                 \x20           fn enc(alloc: std.mem.Allocator, w: *exact.slab.ValWriter, views: *std.ArrayList([]const u8), opt: {opt_name}) !void {{\n\
                 \x20               _ = .{{ alloc, w, views, opt }};\n\
                 \x20               try w.listHeader(1);\n\
                 \x20               try w.recordHeader({});",
                op.options.len()
            );
            for f in &op.options {
                if contract_only_option(&pkg.package_id, &f.wire_name) {
                    out.push_str("                try w.noneVal();\n");
                } else {
                    let zf = zig_ident(&field_name(&f.wire_name));
                    emit_zig_write_val(out, &f.ty, &format!("opt.{zf}"), pkg, "                ");
                }
            }
            let _ = writeln!(
                out,
                "            }}\n\
                 \x20       }}).enc(a, &wr, &vs, options) catch {{\n\
                 \x20           call.fail(\"E_ENCODE\", \"failed to encode package options\");\n\
                 \x20           return;\n\
                 \x20       }};\n\
                 \x20       exact.packages.callArgsC(call, &{c_sym}, buf.items, vs.items, ctx, on_reply, on_drop);\n\
                 \x20   }}"
            );
        }
    }
    if pkg.package_id == "@exact/location" {
        out.push_str(
            "    pub fn current(call: *exact.Call, ctx: ?*anyopaque, on_reply: exact.PkgCb, on_drop: ?exact.DropCb) void {\n\
             \x20       getCurrentPosition(call, ctx, on_reply, on_drop);\n\
             \x20   }\n",
        );
    }
    for st in &pkg.streams {
        let fn_name = zig_ident(&lower_camel(&st.wire_name));
        let cname = c_snake(&st.wire_name);
        let c_sym = format!("exact_zig_pkg_{prefix}_{cname}");
        let _ = writeln!(
            out,
            "    extern fn {c_sym}(*exact.Call, ?[*]const u8, usize, ?[*]const exact.Bytes, usize, exact.services.CPkgEventCb, ?exact.CDropCb, ?*anyopaque) callconv(.c) u64;\n\
             \x20   pub fn {fn_name}(call: *exact.Call, ctx: ?*anyopaque, on_event: exact.PkgEventCb, on_drop: ?exact.DropCb) u64 {{\n\
             \x20       return exact.packages.subscribeC(call, &{c_sym}, &.{{}}, &.{{}}, ctx, on_event, on_drop);\n\
             \x20   }}"
        );
    }
    out.push_str("};\n\n");
}

pub(super) fn scan_cpp_exact_packages(code: &str, out: &mut BTreeMap<String, BTreeSet<String>>) {
    scan_package_modules(code, "packages::", "::", out);
    if code.contains("using namespace exact::packages;") {
        scan_package_modules(code, "", "::", out);
    }
}

pub(super) fn scan_zig_exact_packages(code: &str, out: &mut BTreeMap<String, BTreeSet<String>>) {
    scan_package_modules(code, "exact_packages.", ".", out);
}

/// Finds `<root><package>` and the member after `separator`.
fn scan_package_modules(
    code: &str,
    root: &str,
    separator: &str,
    out: &mut BTreeMap<String, BTreeSet<String>>,
) {
    for (at, _) in code.match_indices(root) {
        if at > 0 && super::is_ident_char(code.as_bytes()[at - 1]) {
            continue;
        }
        let Some((module, next)) = super::read_ident(code, at + root.len()) else {
            continue;
        };
        let Some(package) = super::package_for_ident(module) else {
            continue;
        };
        let member = code[next..].trim_start().strip_prefix(separator);
        if root.is_empty() && member.is_none() {
            continue;
        }
        let used = out.entry(package.to_owned()).or_default();
        match member.and_then(|rest| super::read_ident(rest, 0)) {
            Some((member, _)) => {
                used.extend(super::map_snake_member_to_declared(
                    package,
                    &c_snake(member),
                ));
            }
            // The code gives the module a name of its own, so any member may follow.
            None => {
                used.insert(super::WHOLE_PACKAGE.to_owned());
            }
        }
    }
}

pub(super) fn scan_prefixed_packages(
    code: &str,
    needle: &str,
    out: &mut BTreeMap<String, BTreeSet<String>>,
) {
    let mut pos = 0;
    while let Some(rel) = code[pos..].find(needle) {
        let hit = pos + rel;
        if hit > 0 && super::is_ident_char(code.as_bytes()[hit - 1]) {
            pos = hit + needle.len();
            continue;
        }
        let after = hit + needle.len();
        if let Some((full, _)) = super::read_ident(code, after) {
            let mut best: Option<(&'static str, &str)> = None;
            for &(pkg, slug, _) in PACKAGE_DECLARATIONS {
                let prefix = rust_mod_name(slug);
                if let Some(rem) = full.strip_prefix(&prefix) {
                    if let Some(member) = rem.strip_prefix('_') {
                        if best.is_none_or(|(_, b_rem)| member.len() < b_rem.len()) {
                            best = Some((pkg, member));
                        }
                    }
                }
            }
            if let Some((pkg, member)) = best {
                let set = out.entry(pkg.to_owned()).or_default();
                if let Some(decl) = super::map_snake_member_to_declared(pkg, member) {
                    set.insert(decl);
                }
            }
        }
        pos = after;
    }
}
