//! C11 IBSL v1 tables, source dispatch, direct function trampolines, and export macros
//! (`EXACT_EXPORT`, `EXACT_EXPORT_APP`, `EXACT_EXPORT_DIRECT`) over [`crate::ir::AppIr`].

use super::{c_fn_prefix, c_ident, c_str_lit, c_type_name, c_type_of, inline_enum_values};
use crate::ir::{
    AppIr, DirectParamIr, DirectReturnIr, SourceIr, SourceParamKind, TableIr, TypeRef,
};
use exact_slab::ColKind;
use std::fmt::Write as _;

pub(super) fn emit_table_api(out: &mut String, table: &TableIr, has_record: bool) {
    let cn = c_type_name(&table.name);
    writeln!(
        out,
        "/* --- IBSL v1 table `{cn}` --- */\n\
         #define {cn}_SCHEMA_ID 0x{:016x}ULL\n\
         #define {cn}_ROW_STRIDE {}u\n\
         #define {cn}_HAS_NULL_MASK {}\n\
         typedef struct {{ const uint8_t *row; const uint8_t *pool; size_t pool_len; }} {cn}Row;\n\
         typedef struct {{ const uint8_t *rows; const uint8_t *pool; size_t pool_len; size_t len; }} {cn}Rows;\n\
         typedef struct {{ exact_table_ref_ ref; }} {cn}Table;\n\
         typedef struct {{ exact_slab_builder raw; }} {cn}Builder;",
        table.schema_id,
        table.stride,
        if table.has_null_mask { "true" } else { "false" }
    )
    .unwrap();

    for col in &table.columns {
        let cf = c_ident(&col.name);
        let off = col.offset;
        let idx = col.field_index;
        let (ret_ty, opt_ty, read_expr) = match col.kind {
            ColKind::F64 => (
                "double".to_owned(),
                "exact_f64_opt".to_owned(),
                format!("exact_slab_f64(r.row, {off}u)"),
            ),
            ColKind::Bool => (
                "bool".to_owned(),
                "exact_bool_opt".to_owned(),
                format!("exact_slab_bool(r.row, {off}u)"),
            ),
            ColKind::Str => match &col.string_enum {
                Some(en) => {
                    let cen = c_type_name(en);
                    (cen.clone(), format!("{cen}Opt"), String::new())
                }
                None => (
                    "exact_str".to_owned(),
                    "exact_str_opt".to_owned(),
                    format!("exact_slab_str(r.row, r.pool, r.pool_len, {off}u)"),
                ),
            },
            ColKind::I64 | ColKind::U32 | ColKind::Unit => unreachable!(),
        };
        if col.nullable {
            if let Some(en) = &col.string_enum {
                let cen = c_type_name(en);
                writeln!(
                    out,
                    "static inline {opt_ty} {cn}Row_{cf}({cn}Row r) {{\n    \
                         {opt_ty} o = {{ false, {cen}_default() }};\n    \
                         if (exact_slab_is_null(r.row, {idx}u)) return o;\n    \
                         o.some = true;\n    \
                         {cen}_from_str(exact_slab_str(r.row, r.pool, r.pool_len, {off}u), &o.value);\n    \
                         return o;\n}}"
                )
                .unwrap();
            } else {
                writeln!(
                    out,
                    "static inline {opt_ty} {cn}Row_{cf}({cn}Row r) {{\n    \
                         {opt_ty} o; memset(&o, 0, sizeof(o));\n    \
                         if (exact_slab_is_null(r.row, {idx}u)) return o;\n    \
                         o.some = true; o.value = {read_expr}; return o;\n}}"
                )
                .unwrap();
            }
        } else if let Some(en) = &col.string_enum {
            let cen = c_type_name(en);
            writeln!(
                out,
                "static inline {ret_ty} {cn}Row_{cf}({cn}Row r) {{\n    \
                     {cen} ev_ = {cen}_default();\n    \
                     {cen}_from_str(exact_slab_str(r.row, r.pool, r.pool_len, {off}u), &ev_);\n    \
                     return ev_;\n}}"
            )
            .unwrap();
        } else {
            writeln!(
                out,
                "static inline {ret_ty} {cn}Row_{cf}({cn}Row r) {{ return {read_expr}; }}"
            )
            .unwrap();
        }
    }

    if has_record {
        writeln!(
            out,
            "static inline {cn} {cn}Row_read({cn}Row r) {{\n    {cn} out; memset(&out, 0, sizeof(out));"
        )
        .unwrap();
        for col in &table.columns {
            let cf = c_ident(&col.name);
            writeln!(out, "    out.{cf} = {cn}Row_{cf}(r);").unwrap();
        }
        writeln!(out, "    return out;\n}}").unwrap();
    }

    writeln!(
        out,
        "static inline bool {cn}Rows_open(const uint8_t *bytes, size_t len, {cn}Rows *out) {{\n    \
             exact_slab_header h;\n    \
             if (!exact_slab_header_open(bytes, len, len, {cn}_SCHEMA_ID, {cn}_ROW_STRIDE, {cn}_HAS_NULL_MASK, &h)) return false;\n    \
             out->rows = bytes + h.rows_offset;\n    \
             out->pool = bytes + h.pool_offset;\n    \
             out->pool_len = h.pool_end - h.pool_offset;\n    \
             out->len = h.row_count;\n    \
             return true;\n\
         }}\n\
         static inline bool {cn}Rows_open_direct(const exact_view *v, {cn}Rows *out) {{\n    \
             if (!v) return false;\n    \
             return {cn}Rows_open(v->bytes.data, v->bytes.length, out);\n\
         }}\n\
         static inline size_t {cn}Rows_len({cn}Rows t) {{ return t.len; }}\n\
         static inline {cn}Row {cn}Rows_get({cn}Rows t, size_t i) {{\n    \
             if (i >= t.len) abort();\n    \
             {cn}Row r = {{ t.rows + i * {cn}_ROW_STRIDE, t.pool, t.pool_len }};\n    \
             return r;\n\
         }}\n\
         static inline bool {cn}Table_is_valid({cn}Table t) {{ return t.ref.owned != NULL || t.ref.held != NULL; }}\n\
         static inline {cn}Table {cn}Table_retain({cn}Table t) {{\n    \
             {cn}Table out = {{ exact_table_ref_retain_(t.ref) }};\n    \
             return out;\n\
         }}\n\
         static inline void {cn}Table_release({cn}Table *t) {{\n    \
             if (t) exact_table_ref_release_(&t->ref);\n\
         }}\n\
         static inline exact_bytes {cn}Table_bytes({cn}Table t) {{ return exact_table_ref_bytes_(t.ref); }}\n\
         static inline bool {cn}Table_open({cn}Table t, {cn}Rows *out) {{\n    \
             exact_bytes b = exact_table_ref_bytes_(t.ref);\n    \
             return {cn}Rows_open(b.data, b.length, out);\n\
         }}\n\
         static inline {cn}Rows {cn}Table_rows({cn}Table t) {{\n    \
             {cn}Rows r;\n    \
             if (!{cn}Table_open(t, &r)) memset(&r, 0, sizeof(r));\n    \
             return r;\n\
         }}\n\
         static inline size_t {cn}Table_len({cn}Table t) {{ return {cn}Table_rows(t).len; }}\n\
         static inline void {cn}Builder_init({cn}Builder *b, size_t cap) {{\n    \
             exact_slab_builder_init(&b->raw, {cn}_SCHEMA_ID, {cn}_ROW_STRIDE, {cn}_HAS_NULL_MASK, cap);\n\
         }}\n\
         static inline void {cn}Builder_free({cn}Builder *b) {{ exact_slab_builder_free(&b->raw); }}\n\
         static inline {cn}Table {cn}Builder_finish({cn}Builder *b) {{\n    \
             {cn}Table out = {{ exact_table_ref_from_owned_(exact_slab_buf_finish_(&b->raw)) }};\n    \
             return out;\n\
         }}"
    )
    .unwrap();

    if has_record {
        writeln!(
            out,
            "static inline bool {cn}Builder_push({cn}Builder *b, const {cn} *v) {{\n    \
                 uint8_t *row = exact_slab_builder_begin_row(&b->raw);\n    \
                 if (!row) return false;"
        )
        .unwrap();
        for col in &table.columns {
            let cf = c_ident(&col.name);
            let off = col.offset;
            let idx = col.field_index;
            let emit_write = |out: &mut String, val: &str, indent: &str| {
                match (
                col.kind,
                col.string_enum.as_deref(),
            ) {
                (ColKind::F64, _) => writeln!(
                    out,
                    "{indent}if (!exact_slab_builder_f64(row, {off}u, {val})) return false;"
                )
                .unwrap(),
                (ColKind::Bool, _) => {
                    writeln!(out, "{indent}exact_slab_builder_bool(row, {off}u, {val});").unwrap()
                }
                (ColKind::Str, Some(en)) => writeln!(
                    out,
                    "{indent}if (!exact_slab_builder_str(&b->raw, row, {off}u, {}_as_str({val}))) return false;",
                    c_type_name(en)
                )
                .unwrap(),
                (ColKind::Str, None) => writeln!(
                    out,
                    "{indent}if (!exact_slab_builder_str(&b->raw, row, {off}u, {val})) return false;"
                )
                .unwrap(),
                _ => unreachable!(),
            }
            };
            if col.nullable {
                writeln!(
                    out,
                    "    if (!v->{cf}.some) {{ exact_slab_builder_null(row, {idx}u); }} else {{"
                )
                .unwrap();
                emit_write(out, &format!("v->{cf}.value"), "        ");
                writeln!(out, "    }}").unwrap();
            } else {
                emit_write(out, &format!("v->{cf}"), "    ");
            }
        }
        writeln!(
            out,
            "    return true;\n}}\n\
             static inline {cn}Table {cn}Table_from_slice(const {cn} *items, size_t len) {{\n    \
                 {cn}Builder b;\n    \
                 {cn}Builder_init(&b, len);\n    \
                 for (size_t i = 0; i < len; i++) {{\n        \
                     if (!{cn}Builder_push(&b, &items[i])) {{ {cn}Builder_free(&b); {cn}Table empty = {{ {{ NULL, NULL }} }}; return empty; }}\n    \
                 }}\n    \
                 return {cn}Builder_finish(&b);\n\
             }}\n"
        )
        .unwrap();
    } else {
        out.push('\n');
    }
}

pub(super) fn emit_sources_and_exports(out: &mut String, ir: &AppIr) -> Result<(), String> {
    for src in &ir.sources {
        if !src.active {
            continue;
        }
        let csrc = c_ident(src.method());
        let ret = src.ret.as_ref().expect("active source ret");
        if let Some(tbl) = &src.ret_table {
            let cn = c_type_name(&tbl.name);
            writeln!(
                out,
                "static inline void exact_answer_{csrc}(exact_call *call, {cn}Table value) {{\n    \
                     exact_answer_table_(call, value.ref);\n}}"
            )
            .unwrap();
        } else if matches!(ret, TypeRef::Unit) {
            writeln!(
                out,
                "static inline void exact_answer_{csrc}(exact_call *call) {{\n    \
                     exact_buf w; exact_buf_init(&w);\n    \
                     exact_val_w_unit(&w);\n    \
                     exact_answer_encoded_(call, w.data, w.len);\n    \
                     exact_buf_free(&w);\n}}"
            )
            .unwrap();
        } else {
            let rty = c_type_of(ret);
            let rp = c_fn_prefix(ret);
            writeln!(
                out,
                "static inline void exact_answer_{csrc}(exact_call *call, {rty} value) {{\n    \
                     exact_buf w; exact_buf_init(&w);\n    \
                     if (!{rp}to_val(&value, &w)) {{ exact_buf_free(&w); exact_fail(call, \"E_ENCODE\", \"failed to encode answer\"); return; }}\n    \
                     exact_answer_encoded_(call, w.data, w.len);\n    \
                     exact_buf_free(&w);\n}}"
            )
            .unwrap();
        }
    }
    out.push('\n');

    let exported_sources: Vec<&SourceIr> = ir.sources.iter().filter(|s| s.exported).collect();
    let has_sources = !exported_sources.is_empty();
    let has_direct = !ir.direct_functions.is_empty();

    if has_sources {
        writeln!(
            out,
            "static const exact_source_export_ exact_c_exported_sources_[] = {{"
        )
        .unwrap();
        for src in &exported_sources {
            writeln!(out, "    {},", crate::codegen_c::source_export(src)).unwrap();
        }
        writeln!(out, "}};").unwrap();
    }
    if has_direct {
        writeln!(out, "static const char *const exact_c_direct_names_[] = {{").unwrap();
        for f in &ir.direct_functions {
            writeln!(out, "    {},", c_str_lit(&f.export)).unwrap();
        }
        writeln!(
            out,
            "}};\nstatic const char *const exact_c_direct_digests_[] = {{"
        )
        .unwrap();
        for f in &ir.direct_functions {
            writeln!(out, "    {},", c_str_lit(&f.digest)).unwrap();
        }
        writeln!(out, "}};").unwrap();
        if has_sources {
            writeln!(
                out,
                "static const exact_direct_fn *exact_c_get_direct_fns_(void);"
            )
            .unwrap();
        }
    }
    out.push('\n');

    if has_direct {
        emit_direct_macro(out, ir, has_sources);
    }
    if has_sources {
        emit_source_export_macro(
            out,
            &exported_sources,
            has_direct,
            ir.direct_functions.len(),
        );
    }
    Ok(())
}

fn emit_direct_macro(out: &mut String, ir: &AppIr, paired_with_sources: bool) {
    let mut body = String::new();
    for f in &ir.direct_functions {
        let cf = c_ident(&f.name);
        let ret_ty = match &f.ret {
            DirectReturnIr::Unit => "void".to_owned(),
            DirectReturnIr::Number => "double".to_owned(),
            DirectReturnIr::Bool => "bool".to_owned(),
            DirectReturnIr::String if f.decoder() => "exact_bytes".to_owned(),
            DirectReturnIr::String => "exact_str".to_owned(),
            DirectReturnIr::Record { name, .. } => c_type_name(name),
            DirectReturnIr::Table { record, .. } => format!("{}Table", c_type_name(record)),
        };
        let mut sig_params = Vec::new();
        let mut reads = String::new();
        let mut cleanups = String::new();
        let mut call_args = Vec::new();
        for (i, p) in f.params.iter().enumerate() {
            call_args.push(format!("a{i}"));
            match p {
                DirectParamIr::Table {
                    record,
                    schema_id,
                    stride,
                    has_null_mask,
                    owned,
                } => {
                    let cn = c_type_name(record);
                    if *owned {
                        let mask = if *has_null_mask { "true" } else { "false" };
                        sig_params.push(format!("{cn}Table"));
                        writeln!(
                            reads,
                            "        exact_slab_buf_ *buf{i}_ = exact_slab_buf_from_direct_(&args[{i}].view, {schema_id:#018x}ULL, {stride}u, {mask}); \\\n        \
                             if (!buf{i}_) {{ {cleanups}return EXACT_ERR_TABLE; }} \\\n        \
                             {cn}Table a{i} = {{ exact_table_ref_from_owned_(buf{i}_) }}; \\"
                        )
                        .unwrap();
                        write!(cleanups, "exact_table_ref_release_(&a{i}.ref); ").unwrap();
                    } else {
                        sig_params.push(format!("{cn}Rows"));
                        writeln!(
                            reads,
                            "        {cn}Rows a{i}; if (!{cn}Rows_open_direct(&args[{i}].view, &a{i})) {{ {cleanups}return EXACT_ERR_TABLE; }} \\"
                        )
                        .unwrap();
                    }
                }
                DirectParamIr::Number => {
                    sig_params.push("double".into());
                    writeln!(reads, "        double a{i} = args[{i}].number; \\").unwrap();
                }
                DirectParamIr::Bool => {
                    sig_params.push("bool".into());
                    writeln!(reads, "        bool a{i} = args[{i}].boolean != 0; \\").unwrap();
                }
                DirectParamIr::String if f.decoder() => {
                    sig_params.push("exact_bytes".into());
                    writeln!(reads, "        exact_bytes a{i} = args[{i}].bytes; \\").unwrap();
                }
                DirectParamIr::String => {
                    sig_params.push("exact_str".into());
                    writeln!(
                        reads,
                        "        exact_str a{i}; if (!exact_direct_read_str(&args[{i}].bytes, &a{i})) {{ {cleanups}return EXACT_ERR_UTF8; }} \\"
                    )
                    .unwrap();
                }
            }
        }
        let write_out = match &f.ret {
            DirectReturnIr::Unit => format!("{cleanups}return 0; \\"),
            DirectReturnIr::String if f.decoder() => format!(
                "exact_view view_; if (!exact_bytes_into_direct_view_(result_, &view_)) return EXACT_ERR_INVALID; {cleanups}memcpy(out, &view_, sizeof(view_)); return 0; \\"
            ),
            DirectReturnIr::String => format!(
                "exact_view view_; \\\n        \
                 if (!exact_str_into_direct_view_(result_, &view_)) {{ {cleanups}return EXACT_ERR_UTF8; }} \\\n        \
                 {cleanups}memcpy(out, &view_, sizeof(view_)); return 0; \\"
            ),
            DirectReturnIr::Table {
                schema_id,
                stride,
                has_null_mask,
                ..
            } => {
                let mask = if *has_null_mask { "true" } else { "false" };
                format!(
                    "exact_view view_; \\\n        \
                     if (!exact_table_ref_into_direct_view_(&result_.ref, {schema_id:#018x}ULL, {stride}u, {mask}, &view_)) {{ {cleanups}return EXACT_ERR_TABLE; }} \\\n        \
                     {cleanups}memcpy(out, &view_, sizeof(view_)); return 0; \\"
                )
            }
            _ => format!("{cleanups}memcpy(out, &result_, sizeof(result_)); return 0; \\"),
        };
        let is_unit = matches!(f.ret, DirectReturnIr::Unit);
        let null_check = if is_unit {
            if f.params.is_empty() {
                "false"
            } else {
                "!args"
            }
        } else if f.params.is_empty() {
            "!out"
        } else {
            "!args || !out"
        };
        let (fn_sig, call_block) = if is_unit && f.fallible {
            let ps = if sig_params.is_empty() {
                "void".to_owned()
            } else {
                sig_params.join(", ")
            };
            (
                format!("int32_t (*const exact_check_direct_{cf}_)({ps}) = {cf};"),
                format!(
                    "        int32_t rc_ = exact_check_direct_{cf}_({}); \\\n        \
                     {cleanups}return rc_; \\",
                    call_args.join(", ")
                ),
            )
        } else if is_unit {
            let ps = if sig_params.is_empty() {
                "void".to_owned()
            } else {
                sig_params.join(", ")
            };
            (
                format!("void (*const exact_check_direct_{cf}_)({ps}) = {cf};"),
                format!(
                    "        exact_check_direct_{cf}_({}); \\\n        \
                     {cleanups}return 0; \\",
                    call_args.join(", ")
                ),
            )
        } else if f.fallible {
            let mut ps = sig_params.clone();
            ps.push(format!("{ret_ty} *"));
            let mut ca = call_args.clone();
            ca.push("&result_".into());
            (
                format!(
                    "int32_t (*const exact_check_direct_{cf}_)({}) = {cf};",
                    ps.join(", ")
                ),
                format!(
                    "        {ret_ty} result_; memset(&result_, 0, sizeof(result_)); \\\n        \
                     int32_t rc_ = exact_check_direct_{cf}_({}); \\\n        \
                     if (rc_ != 0) {{ {cleanups}return rc_; }} \\\n        \
                     {write_out}",
                    ca.join(", ")
                ),
            )
        } else {
            let ps = if sig_params.is_empty() {
                "void".to_owned()
            } else {
                sig_params.join(", ")
            };
            (
                format!("{ret_ty} (*const exact_check_direct_{cf}_)({ps}) = {cf};"),
                format!(
                    "        {ret_ty} result_ = exact_check_direct_{cf}_({}); \\\n        \
                     {write_out}",
                    call_args.join(", ")
                ),
            )
        };
        writeln!(
            body,
            "    static int32_t exact_direct_wrap_{cf}_(const exact_direct_arg *args, void *out) {{ \\\n        \
                 {fn_sig} \\\n        \
                 (void)args; (void)out; if ({null_check}) return EXACT_ERR_INVALID; \\\n        \
                 {reads}\
                 {call_block}\n    \
             }} \\"
        )
        .unwrap();
        writeln!(
            body,
            "    EXACT_WASM_DIRECT_EXPORT_({cf}, exact_direct_wrap_{cf}_) \\"
        )
        .unwrap();
    }

    let ptrs = ir
        .direct_functions
        .iter()
        .map(|f| format!("exact_direct_wrap_{}_", c_ident(&f.name)))
        .collect::<Vec<_>>()
        .join(", ");

    out.push_str(
        "#ifdef __wasm__\n\
         #define EXACT_WASM_DIRECT_EXPORT_(NAME, FN) \\\n    \
             __attribute__((export_name(\"exact_function_\" #NAME))) \\\n    \
             int32_t exact_function_##NAME(const exact_direct_arg *args, void *out) { return FN(args, out); }\n\
         #else\n\
         #define EXACT_WASM_DIRECT_EXPORT_(NAME, FN)\n\
         #endif\n",
    );

    if paired_with_sources {
        writeln!(
            out,
            "#define EXACT_EXPORT_DIRECT(...) \\\n\
             {body}\
                 static const exact_direct_fn exact_c_direct_fns_arr_[] = {{ {ptrs} }}; \\\n    \
                 static const exact_direct_fn *exact_c_get_direct_fns_(void) {{ return exact_c_direct_fns_arr_; }} \\\n    \
                 extern int exact_app_direct_end_(void)\n"
        )
        .unwrap();
    } else {
        writeln!(
            out,
            "#define EXACT_EXPORT_DIRECT(...) \\\n\
             {body}\
                 static const exact_direct_fn exact_c_direct_fns_arr_[] = {{ {ptrs} }}; \\\n    \
                 static void *exact_c_open_(const exact_host *host) {{ \\\n        \
                     exact_hooks_ h_ = {{ 0, NULL, NULL, NULL, NULL }}; \\\n        \
                     return exact_rt_open_(host, h_); \\\n    \
                 }} \\\n    \
                 EXACT_EMIT_LIBRARY_C_(exact_c_open_, exact_rt_turn_, exact_rt_release_, exact_rt_close_, \\\n        \
                     NULL, 0u, exact_c_direct_names_, exact_c_direct_digests_, exact_c_direct_fns_arr_, {}u)\n",
            ir.direct_functions.len()
        )
        .unwrap();
    }
}

fn emit_source_export_macro(
    out: &mut String,
    exported_sources: &[&SourceIr],
    has_direct: bool,
    direct_count: usize,
) {
    let mut arms = String::new();
    for src in exported_sources {
        let csrc = c_ident(src.method());
        if !src.active {
            writeln!(arms, "        (void){csrc}; \\").unwrap();
            continue;
        }
        let mut sig_params = vec!["APP_TY *".to_owned(), "exact_call *".to_owned()];
        let mut decodes = String::new();
        let mut releases = String::new();
        let mut call_args = vec!["(APP_TY *)raw_app_".to_owned(), "call_".to_owned()];
        let mut tidx = 0usize;
        for p in &src.params {
            let idx = p.index;
            call_args.push(format!("a{idx}_"));
            match &p.kind {
                SourceParamKind::Table { record, .. } => {
                    let cn = c_type_name(record);
                    sig_params.push(format!("{cn}Table"));
                    writeln!(
                        decodes,
                        "            {cn}Table a{idx}_ = {{ exact_table_ref_from_view_(call_->rt, views_[{tidx}u]) }}; \\"
                    )
                    .unwrap();
                    write!(releases, "exact_table_ref_release_(&a{idx}_.ref); ").unwrap();
                    tidx += 1;
                }
                SourceParamKind::Value(ty) => {
                    let ct = c_type_of(ty);
                    let cp = c_fn_prefix(ty);
                    sig_params.push(ct.clone());
                    writeln!(
                        decodes,
                        "            {ct} a{idx}_; memset(&a{idx}_, 0, sizeof(a{idx}_)); \\\n            \
                         if (!{cp}from_val(call_->rt, args_, &a{idx}_)) {{ {releases}exact_fail(call_, \"E_ARGS\", \"wrong argument type for `{}`\"); return true; }} \\",
                        src.name
                    )
                    .unwrap();
                    if let Some((vals, opt)) = inline_enum_values(ty) {
                        let check = |expr: &str| {
                            vals.iter()
                                .map(|v| {
                                    format!("exact_str_eq({expr}, exact_str_lit({}))", c_str_lit(v))
                                })
                                .collect::<Vec<_>>()
                                .join(" || ")
                        };
                        let cond = if opt {
                            format!("a{idx}_.some && !({})", check(&format!("a{idx}_.value")))
                        } else {
                            format!("!({})", check(&format!("a{idx}_")))
                        };
                        writeln!(
                            decodes,
                            "            if ({cond}) {{ {releases}exact_fail(call_, \"E_ARGS\", \"bad enum argument for `{}`\"); return true; }} \\",
                            src.name
                        )
                        .unwrap();
                    }
                }
            }
        }
        writeln!(
            arms,
            "        if (exact_str_eq(src_, exact_str_lit({}))) {{ \\\n            \
                 void (*const fn_check_)({}) = {csrc}; \\\n            \
                 uint32_t argc_ = 0; \\\n            \
                 if (!exact_val_r_list(args_, &argc_) || argc_ != {}u || view_count_ != {}u) {{ \\\n                \
                     exact_fail(call_, \"E_ARGS\", \"wrong argument count for `{}`\"); return true; \\\n            \
                 }} \\\n            \
                 {decodes}\
                 fn_check_({}); \\\n            \
                 {releases}return true; \\\n        \
             }} \\",
            c_str_lit(&src.name),
            sig_params.join(", "),
            src.scalar_count,
            src.table_count,
            src.name,
            call_args.join(", ")
        )
        .unwrap();
    }

    let (fn_names, fn_digests, fn_ptrs, fn_count) = if has_direct {
        (
            "exact_c_direct_names_",
            "exact_c_direct_digests_",
            "exact_c_get_direct_fns_()",
            direct_count,
        )
    } else {
        ("NULL", "NULL", "NULL", 0)
    };

    writeln!(
        out,
        "#define EXACT_EXPORT_APP(APP_TY, OPEN_FN, CLOSE_FN, ...) \\\n    \
             static void exact_c_app_open_(void *p_, exact_runtime *rt_) {{ \\\n        \
                 void (*const fn_)(APP_TY *, exact_runtime *) = (OPEN_FN); \\\n        \
                 if (fn_) fn_((APP_TY *)p_, rt_); \\\n    \
             }} \\\n    \
             static void exact_c_app_close_(void *p_) {{ \\\n        \
                 void (*const fn_)(APP_TY *) = (CLOSE_FN); \\\n        \
                 if (fn_) fn_((APP_TY *)p_); \\\n    \
             }} \\\n    \
             static bool exact_c_dispatch_(void *raw_app_, exact_call *call_, exact_str src_, exact_val_r *args_, const exact_view *views_, size_t view_count_) {{ \\\n        \
                 (void)raw_app_; (void)call_; (void)src_; (void)args_; (void)views_; (void)view_count_; \\\n        \
                 {arms}\
                 return false; \\\n    \
             }} \\\n    \
             static void *exact_c_open_(const exact_host *host_) {{ \\\n        \
                 exact_hooks_ h_ = {{ sizeof(APP_TY), exact_c_app_open_, exact_c_app_close_, exact_c_dispatch_, NULL }}; \\\n        \
                 return exact_rt_open_(host_, h_); \\\n    \
             }} \\\n    \
             EXACT_EMIT_LIBRARY_C_(exact_c_open_, exact_rt_turn_, exact_rt_release_, exact_rt_close_, \\\n        \
                 exact_c_exported_sources_, {}u, {fn_names}, {fn_digests}, {fn_ptrs}, {fn_count}u)\n\
         #define EXACT_EXPORT(APP_TY, ...) EXACT_EXPORT_APP(APP_TY, NULL, NULL, __VA_ARGS__)\n",
        exported_sources.len()
    )
    .unwrap();
}
