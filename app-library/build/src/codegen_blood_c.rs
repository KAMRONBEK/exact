//! Generates `src/exact_blood_bridge.c` linking `app.blood` with Exact's C11 ABI
//! (`exact_blood_bridge.h`) and shared schema JSON tables (LLP 1279 D1, D4, D6).

use super::bld_ident;
use crate::direct::ExportDecl;
use crate::ir::{AppIr, DirectFnIr, DirectParamIr, DirectReturnIr};
use std::fmt::Write as _;

fn c_str_lit(s: &str) -> String {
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

pub(super) fn render_bridge_c(
    ir: &AppIr,
    export: &ExportDecl,
    schema_c: &str,
    pkgs_c: &str,
) -> String {
    let has_sources = !export.sources.is_empty();
    let mut out = String::from(
        "/* Generated Exact C bridge for app.blood (LLP 1279 D1, D4, D6). Do not edit. */\n\
         #include \"exact_blood_bridge.h\"\n\n",
    );
    out.push_str(schema_c);
    out.push_str(
        "static const exact_sch_table *exact_bld_schema_ptr_(void) { return &exact_bld_schema_; }\n\n",
    );
    if !pkgs_c.is_empty() {
        out.push_str(pkgs_c);
        out.push('\n');
    }

    out.push_str(
        "#ifdef __wasm__\n\
         static bool exact_bld_ctors_ran_ = false;\n\
         #endif\n\
         static void exact_bld_ensure_thread_(void) {\n\
         #ifdef __wasm__\n\
         \x20   if (!exact_bld_ctors_ran_) {\n\
         \x20       exact_bld_ctors_ran_ = true;\n\
         \x20       if (__wasm_call_ctors) __wasm_call_ctors();\n\
         \x20   }\n\
         #else\n\
         \x20   static EXACT_BLD_TLS_ bool entered = false;\n\
         \x20   if (!entered) {\n\
         \x20       entered = true;\n\
         \x20       (void)exact_blood_thread_enter();\n\
         \x20   }\n\
         #endif\n\
         }\n\n",
    );

    if has_sources {
        out.push_str(
            "extern uint64_t exact_blood_entry_open(uint64_t rt_h);\n\
             extern void exact_blood_entry_close(uint64_t h);\n\
             extern bool exact_blood_entry_dispatch(\n\
             \x20   uint64_t box_h, uint64_t call_h,\n\
             \x20   const uint8_t *src, size_t n_src,\n\
             \x20   const uint8_t *data, size_t n_data,\n\
             \x20   const uint64_t *views, size_t n_views\n\
             );\n\
             extern void exact_blood_entry_http(\n\
             \x20   uint64_t box_h, uint64_t call_h, uint64_t tag, uint64_t ctx,\n\
             \x20   uint64_t rep_h, uint32_t status, bool ok\n\
             );\n\
             extern void exact_blood_entry_drop(uint64_t box_h, uint64_t tag, uint64_t ctx);\n\
             extern void exact_blood_entry_timer(uint64_t box_h, uint64_t call_h, uint64_t tid, uint64_t tag, uint64_t ctx);\n\
             extern void exact_blood_entry_life(uint64_t box_h, uint64_t rt_h, uint32_t kind, uint64_t task_id, uint64_t tag, uint64_t ctx);\n\
             extern void exact_blood_entry_service(uint64_t box_h, uint64_t call_h, uint64_t tag, uint64_t ctx, uint64_t rep_h, uint64_t task_id, uint64_t remaining_ms, bool ok, bool has_data, bool has_remaining_ms);\n\
             extern void exact_blood_entry_file_change(uint64_t box_h, uint64_t rt_h, uint64_t watch_id, uint32_t change_kind, const uint8_t *path, size_t n_path, uint64_t tag, uint64_t ctx);\n\
             extern void exact_blood_entry_http_stream(uint64_t box_h, uint64_t call_h, uint64_t req_id, uint32_t kind, uint32_t flags, uint64_t handle, uint64_t a, uint64_t b, uint64_t tag, uint64_t ctx);\n\
             extern void exact_blood_entry_transfer(uint64_t box_h, uint64_t call_h, uint64_t tag, uint64_t ctx, uint32_t kind, uint64_t handle, bool ok);\n\
             extern void exact_blood_entry_ws(uint64_t box_h, uint64_t rt_h, uint64_t sock_id, uint32_t kind, uint32_t code, uint64_t handle, uint64_t tag, uint64_t ctx);\n\
             extern void exact_blood_entry_package(uint64_t box_h, uint64_t rt_h, uint64_t call_h, uint64_t tag, uint64_t ctx, uint32_t ev_kind, uint64_t rep_h, bool ok);\n\
             extern uint64_t exact_blood_entry_on_main(uint32_t pk, uint64_t a, uint64_t b, uint64_t c, uint64_t d, uint64_t e, uint64_t f, uint64_t g, uint64_t h, uint64_t i, uint64_t j, uint64_t w, uint64_t v, uint64_t tag, uint64_t ctx);\n\
             extern void exact_blood_entry_platform(uint64_t box_h, uint64_t call_h, uint64_t tag, uint64_t ctx, uint64_t result, bool ok);\n\
             extern void exact_blood_entry_stream_demand(uint64_t box_h, uint64_t call_h, uint32_t credits, uint64_t tag, uint64_t ctx);\n\
             extern void exact_blood_entry_wake(uint64_t box_h, uint64_t rt_h, uint64_t tag, uint64_t ctx);\n\n\
             static void exact_bld_release_inputs_from_(exact_bld_app_box_ *box, size_t from) {\n\
             \x20   if (!box) return;\n\
             \x20   exact_bld_scope_ *prev = exact_bld_active_scope_;\n\
             \x20   exact_bld_active_scope_ = &box->scope;\n\
             \x20   for (size_t i = from; i < box->turn_inputs_len; i++) {\n\
             \x20       exact_bld_table_release(box->turn_inputs[i]);\n\
             \x20   }\n\
             \x20   box->turn_inputs_len = from;\n\
             \x20   exact_bld_active_scope_ = prev;\n\
             }\n\n\
             static void exact_bld_dispatch_http_(\n\
             \x20   exact_bld_app_box_ *box, uint64_t call_h, uint64_t tag, uint64_t ctx,\n\
             \x20   uint64_t rep_h, uint32_t status, bool ok\n\
             ) {\n\
             \x20   if (!box || box->box_handle == 0 || box->trapped) return;\n\
             \x20   exact_bld_scope_ *prev = exact_bld_active_scope_;\n\
             \x20   exact_bld_active_scope_ = &box->scope;\n\
             \x20   exact_blood_entry_http(box->box_handle, call_h, tag, ctx, rep_h, status, ok);\n\
             \x20   exact_bld_check_trap_(box);\n\
             \x20   exact_bld_active_scope_ = prev;\n\
             }\n\
             static void exact_bld_dispatch_drop_(exact_bld_app_box_ *box, uint64_t tag, uint64_t ctx) {\n\
             \x20   if (!box || box->box_handle == 0 || box->trapped) return;\n\
             \x20   exact_bld_scope_ *prev = exact_bld_active_scope_;\n\
             \x20   exact_bld_active_scope_ = &box->scope;\n\
             \x20   exact_blood_entry_drop(box->box_handle, tag, ctx);\n\
             \x20   exact_bld_check_trap_(box);\n\
             \x20   exact_bld_active_scope_ = prev;\n\
             }\n\
             static void exact_bld_dispatch_timer_(exact_bld_app_box_ *box, uint64_t call_h, uint64_t tid, uint64_t tag, uint64_t ctx) {\n\
             \x20   if (!box || box->box_handle == 0 || box->trapped) return;\n\
             \x20   exact_bld_scope_ *prev = exact_bld_active_scope_;\n\
             \x20   exact_bld_active_scope_ = &box->scope;\n\
             \x20   exact_blood_entry_timer(box->box_handle, call_h, tid, tag, ctx);\n\
             \x20   exact_bld_check_trap_(box);\n\
             \x20   exact_bld_active_scope_ = prev;\n\
             }\n\
             static void exact_bld_dispatch_life_(exact_bld_app_box_ *box, uint64_t rt_h, uint32_t kind, uint64_t task_id, uint64_t tag, uint64_t ctx) {\n\
             \x20   if (!box || box->box_handle == 0 || box->trapped) return;\n\
             \x20   exact_bld_scope_ *prev = exact_bld_active_scope_;\n\
             \x20   exact_bld_active_scope_ = &box->scope;\n\
             \x20   exact_blood_entry_life(box->box_handle, rt_h, kind, task_id, tag, ctx);\n\
             \x20   exact_bld_check_trap_(box);\n\
             \x20   exact_bld_active_scope_ = prev;\n\
             }\n\
             static void exact_bld_dispatch_service_(exact_bld_app_box_ *box, uint64_t call_h, uint64_t tag, uint64_t ctx, uint64_t rep_h, uint64_t task_id, uint64_t remaining_ms, bool ok, bool has_data, bool has_remaining_ms) {\n\
             \x20   if (!box || box->box_handle == 0 || box->trapped) return;\n\
             \x20   exact_bld_scope_ *prev = exact_bld_active_scope_;\n\
             \x20   exact_bld_active_scope_ = &box->scope;\n\
             \x20   exact_blood_entry_service(box->box_handle, call_h, tag, ctx, rep_h, task_id, remaining_ms, ok, has_data, has_remaining_ms);\n\
             \x20   exact_bld_check_trap_(box);\n\
             \x20   exact_bld_active_scope_ = prev;\n\
             }\n\
             static void exact_bld_dispatch_file_change_(exact_bld_app_box_ *box, uint64_t rt_h, uint64_t watch_id, uint32_t change_kind, const uint8_t *path, size_t n_path, uint64_t tag, uint64_t ctx) {\n\
             \x20   if (!box || box->box_handle == 0 || box->trapped) return;\n\
             \x20   exact_bld_scope_ *prev = exact_bld_active_scope_;\n\
             \x20   exact_bld_active_scope_ = &box->scope;\n\
             \x20   exact_blood_entry_file_change(box->box_handle, rt_h, watch_id, change_kind, path, n_path, tag, ctx);\n\
             \x20   exact_bld_check_trap_(box);\n\
             \x20   exact_bld_active_scope_ = prev;\n\
             }\n\
             static void exact_bld_dispatch_http_stream_(exact_bld_app_box_ *box, uint64_t call_h, uint64_t req_id, uint32_t kind, uint32_t flags, uint64_t handle, uint64_t a, uint64_t b, uint64_t tag, uint64_t ctx) {\n\
             \x20   if (!box || box->box_handle == 0 || box->trapped) return;\n\
             \x20   exact_bld_scope_ *prev = exact_bld_active_scope_;\n\
             \x20   exact_bld_active_scope_ = &box->scope;\n\
             \x20   exact_blood_entry_http_stream(box->box_handle, call_h, req_id, kind, flags, handle, a, b, tag, ctx);\n\
             \x20   exact_bld_check_trap_(box);\n\
             \x20   exact_bld_active_scope_ = prev;\n\
             }\n\
             static void exact_bld_dispatch_transfer_(exact_bld_app_box_ *box, uint64_t call_h, uint64_t tag, uint64_t ctx, uint32_t kind, uint64_t handle, bool ok) {\n\
             \x20   if (!box || box->box_handle == 0 || box->trapped) return;\n\
             \x20   exact_bld_scope_ *prev = exact_bld_active_scope_;\n\
             \x20   exact_bld_active_scope_ = &box->scope;\n\
             \x20   exact_blood_entry_transfer(box->box_handle, call_h, tag, ctx, kind, handle, ok);\n\
             \x20   exact_bld_check_trap_(box);\n\
             \x20   exact_bld_active_scope_ = prev;\n\
             }\n\
             static void exact_bld_dispatch_ws_(exact_bld_app_box_ *box, uint64_t rt_h, uint64_t sock_id, uint32_t kind, uint32_t code, uint64_t handle, uint64_t tag, uint64_t ctx) {\n\
             \x20   if (!box || box->box_handle == 0 || box->trapped) return;\n\
             \x20   exact_bld_scope_ *prev = exact_bld_active_scope_;\n\
             \x20   exact_bld_active_scope_ = &box->scope;\n\
             \x20   exact_blood_entry_ws(box->box_handle, rt_h, sock_id, kind, code, handle, tag, ctx);\n\
             \x20   exact_bld_check_trap_(box);\n\
             \x20   exact_bld_active_scope_ = prev;\n\
             }\n\
             static void exact_bld_dispatch_package_(exact_bld_app_box_ *box, uint64_t rt_h, uint64_t call_h, uint64_t tag, uint64_t ctx, uint32_t ev_kind, uint64_t rep_h, bool ok) {\n\
             \x20   if (!box || box->box_handle == 0 || box->trapped) return;\n\
             \x20   exact_bld_scope_ *prev = exact_bld_active_scope_;\n\
             \x20   exact_bld_active_scope_ = &box->scope;\n\
             \x20   exact_blood_entry_package(box->box_handle, rt_h, call_h, tag, ctx, ev_kind, rep_h, ok);\n\
             \x20   exact_bld_check_trap_(box);\n\
             \x20   exact_bld_active_scope_ = prev;\n\
             }\n\
             static uint64_t exact_bld_dispatch_on_main_(uint32_t pk, uint64_t a, uint64_t b, uint64_t c, uint64_t d, uint64_t e, uint64_t f, uint64_t g, uint64_t h, uint64_t i, uint64_t j, uint64_t w, uint64_t v, uint64_t tag, uint64_t ctx) {\n\
             \x20   exact_bld_ensure_thread_();\n\
             \x20   return exact_blood_entry_on_main(pk, a, b, c, d, e, f, g, h, i, j, w, v, tag, ctx);\n\
             }\n\
             static void exact_bld_dispatch_platform_(exact_bld_app_box_ *box, uint64_t call_h, uint64_t tag, uint64_t ctx, uint64_t result, bool ok) {\n\
             \x20   if (!box || box->box_handle == 0 || box->trapped) return;\n\
             \x20   exact_bld_scope_ *prev = exact_bld_active_scope_;\n\
             \x20   exact_bld_active_scope_ = &box->scope;\n\
             \x20   exact_blood_entry_platform(box->box_handle, call_h, tag, ctx, result, ok);\n\
             \x20   exact_bld_check_trap_(box);\n\
             \x20   exact_bld_active_scope_ = prev;\n\
             }\n\
             static void exact_bld_dispatch_stream_demand_(exact_bld_app_box_ *box, uint64_t call_h, uint32_t credits, uint64_t tag, uint64_t ctx) {\n\
             \x20   if (!box || box->box_handle == 0 || box->trapped) return;\n\
             \x20   exact_bld_scope_ *prev = exact_bld_active_scope_;\n\
             \x20   exact_bld_active_scope_ = &box->scope;\n\
             \x20   exact_blood_entry_stream_demand(box->box_handle, call_h, credits, tag, ctx);\n\
             \x20   exact_bld_check_trap_(box);\n\
             \x20   exact_bld_active_scope_ = prev;\n\
             }\n\
             static void exact_bld_dispatch_wake_(exact_bld_app_box_ *box, uint64_t rt_h, uint64_t tag, uint64_t ctx) {\n\
             \x20   if (!box || box->box_handle == 0 || box->trapped) return;\n\
             \x20   exact_bld_scope_ *prev = exact_bld_active_scope_;\n\
             \x20   exact_bld_active_scope_ = &box->scope;\n\
             \x20   exact_blood_entry_wake(box->box_handle, rt_h, tag, ctx);\n\
             \x20   exact_bld_check_trap_(box);\n\
             \x20   exact_bld_active_scope_ = prev;\n\
             }\n\n\
             static void exact_bld_app_open_(void *app, exact_runtime *rt) {\n\
             \x20   exact_bld_app_box_ *box = (exact_bld_app_box_ *)app;\n\
             \x20   exact_bld_scope_ *prev = exact_bld_active_scope_;\n\
             \x20   exact_bld_active_scope_ = &box->scope;\n\
             \x20   box->box_handle = exact_blood_entry_open((uint64_t)(uintptr_t)rt);\n\
             \x20   exact_bld_check_trap_(box);\n\
             \x20   exact_bld_active_scope_ = prev;\n\
             }\n\
             static void exact_bld_app_close_(void *app) {\n\
             \x20   exact_bld_app_box_ *box = (exact_bld_app_box_ *)app;\n\
             \x20   if (!box) return;\n\
             \x20   exact_bld_scope_ *prev = exact_bld_active_scope_;\n\
             \x20   exact_bld_active_scope_ = &box->scope;\n\
             \x20   if (box->box_handle != 0) {\n\
             \x20       exact_blood_entry_close(box->box_handle);\n\
             \x20       box->box_handle = 0;\n\
             \x20   }\n\
             \x20   exact_bld_release_inputs_from_(box, 0u);\n\
             \x20   free(box->turn_inputs);\n\
             \x20   box->turn_inputs = NULL;\n\
             \x20   box->turn_inputs_cap = 0u;\n\
             \x20   exact_bld_scope_destroy_(&box->scope);\n\
             \x20   exact_bld_active_scope_ = prev;\n\
             }\n\
             static bool exact_bld_dispatch_(\n\
             \x20   void *app, exact_call *call, exact_str source,\n\
             \x20   exact_val_r *args, const exact_view *views, size_t view_count\n\
             ) {\n\
             \x20   exact_bld_app_box_ *box = (exact_bld_app_box_ *)app;\n\
             \x20   if (!box || box->box_handle == 0 || box->trapped) return false;\n\
             \x20   exact_bld_scope_ *prev = exact_bld_active_scope_;\n\
             \x20   exact_bld_active_scope_ = &box->scope;\n\
             \x20   exact_runtime *rt = exact_call_runtime(call);\n\
             \x20   size_t saved = box->turn_inputs_len;\n\
             \x20   uint64_t *vhandles = view_count\n\
             \x20       ? (uint64_t *)exact_arena_alloc(rt, view_count * sizeof(uint64_t))\n\
             \x20       : NULL;\n\
             \x20   if (view_count > 0 && box->turn_inputs_len + view_count > box->turn_inputs_cap) {\n\
             \x20       size_t next = box->turn_inputs_cap ? box->turn_inputs_cap * 2u : 4u;\n\
             \x20       while (next < box->turn_inputs_len + view_count) next *= 2u;\n\
             \x20       box->turn_inputs = (uint64_t *)realloc(box->turn_inputs, next * sizeof(uint64_t));\n\
             \x20       if (!box->turn_inputs) abort();\n\
             \x20       box->turn_inputs_cap = next;\n\
             \x20   }\n\
             \x20   exact_bytes none = { NULL, 0u };\n\
             \x20   for (size_t i = 0; i < view_count; i++) {\n\
             \x20       uint64_t h = exact_bld_scope_alloc_table_(\n\
             \x20           &box->scope, exact_table_ref_from_view_(rt, views[i]), none);\n\
             \x20       vhandles[i] = h;\n\
             \x20       box->turn_inputs[box->turn_inputs_len++] = h;\n\
             \x20   }\n\
             \x20   bool ok = exact_blood_entry_dispatch(\n\
             \x20       box->box_handle,\n\
             \x20       (uint64_t)(uintptr_t)call,\n\
             \x20       (const uint8_t *)source.data, source.len,\n\
             \x20       args->data, args->len,\n\
             \x20       vhandles, view_count\n\
             \x20   );\n\
             \x20   exact_bld_check_trap_(box);\n\
             \x20   exact_bld_release_inputs_from_(box, saved);\n\
             \x20   exact_bld_active_scope_ = prev;\n\
             \x20   return ok;\n\
             }\n\n",
        );
    } else {
        out.push_str(
            "static void exact_bld_dispatch_http_(\n\
             \x20   exact_bld_app_box_ *a, uint64_t b, uint64_t c, uint64_t d, uint64_t e, uint32_t f, bool g\n\
             ) { (void)a; (void)b; (void)c; (void)d; (void)e; (void)f; (void)g; }\n\
             static void exact_bld_dispatch_drop_(exact_bld_app_box_ *a, uint64_t b, uint64_t c) {\n\
             \x20   (void)a; (void)b; (void)c;\n\
             }\n\
             static void exact_bld_dispatch_timer_(exact_bld_app_box_ *a, uint64_t b, uint64_t c, uint64_t d, uint64_t e) { (void)a; (void)b; (void)c; (void)d; (void)e; }\n\
             static void exact_bld_dispatch_life_(exact_bld_app_box_ *a, uint64_t b, uint32_t c, uint64_t d, uint64_t e, uint64_t f) { (void)a; (void)b; (void)c; (void)d; (void)e; (void)f; }\n\
             static void exact_bld_dispatch_service_(exact_bld_app_box_ *a, uint64_t b, uint64_t c, uint64_t d, uint64_t e, uint64_t f, uint64_t g, bool h, bool i, bool j) { (void)a; (void)b; (void)c; (void)d; (void)e; (void)f; (void)g; (void)h; (void)i; (void)j; }\n\
             static void exact_bld_dispatch_file_change_(exact_bld_app_box_ *a, uint64_t b, uint64_t c, uint32_t d, const uint8_t *e, size_t f, uint64_t g, uint64_t h) { (void)a; (void)b; (void)c; (void)d; (void)e; (void)f; (void)g; (void)h; }\n\
             static void exact_bld_dispatch_http_stream_(exact_bld_app_box_ *a, uint64_t b, uint64_t c, uint32_t d, uint32_t e, uint64_t f, uint64_t g, uint64_t h, uint64_t i, uint64_t j) { (void)a; (void)b; (void)c; (void)d; (void)e; (void)f; (void)g; (void)h; (void)i; (void)j; }\n\
             static void exact_bld_dispatch_transfer_(exact_bld_app_box_ *a, uint64_t b, uint64_t c, uint64_t d, uint32_t e, uint64_t f, bool g) { (void)a; (void)b; (void)c; (void)d; (void)e; (void)f; (void)g; }\n\
             static void exact_bld_dispatch_ws_(exact_bld_app_box_ *a, uint64_t b, uint64_t c, uint32_t d, uint32_t e, uint64_t f, uint64_t g, uint64_t h) { (void)a; (void)b; (void)c; (void)d; (void)e; (void)f; (void)g; (void)h; }\n\
             static void exact_bld_dispatch_package_(exact_bld_app_box_ *a, uint64_t b, uint64_t c, uint64_t d, uint64_t e, uint32_t f, uint64_t g, bool h) { (void)a; (void)b; (void)c; (void)d; (void)e; (void)f; (void)g; (void)h; }\n\
             static uint64_t exact_bld_dispatch_on_main_(uint32_t pk, uint64_t a, uint64_t b, uint64_t c, uint64_t d, uint64_t e, uint64_t f, uint64_t g, uint64_t h, uint64_t i, uint64_t j, uint64_t w, uint64_t v, uint64_t k, uint64_t l) { (void)a; (void)b; (void)c; (void)d; (void)e; (void)f; (void)g; (void)h; (void)i; (void)j; (void)w; (void)v; (void)k; (void)l; return (uint64_t)pk; }\n\
             static void exact_bld_dispatch_platform_(exact_bld_app_box_ *a, uint64_t b, uint64_t c, uint64_t d, uint64_t e, bool f) { (void)a; (void)b; (void)c; (void)d; (void)e; (void)f; }\n\
             static void exact_bld_dispatch_stream_demand_(exact_bld_app_box_ *a, uint64_t b, uint32_t c, uint64_t d, uint64_t e) { (void)a; (void)b; (void)c; (void)d; (void)e; }\n\
             static void exact_bld_dispatch_wake_(exact_bld_app_box_ *a, uint64_t b, uint64_t c, uint64_t d) { (void)a; (void)b; (void)c; (void)d; }\n\n",
        );
    }

    for f in &ir.direct_functions {
        emit_bridge_direct_c(&mut out, f);
    }

    let hooks_init = if has_sources {
        "{ sizeof(exact_bld_app_box_), exact_bld_app_open_, exact_bld_app_close_, exact_bld_dispatch_, NULL }"
    } else {
        "{ 0u, NULL, NULL, NULL, NULL }"
    };
    let scope_bind = if has_sources {
        "    exact_runtime *rt_ = (exact_runtime *)raw;\n\
         \x20   exact_bld_app_box_ *box_ = (rt_ && rt_->app) ? (exact_bld_app_box_ *)rt_->app : NULL;\n\
         \x20   exact_bld_scope_ *prev_sc_ = exact_bld_active_scope_;\n\
         \x20   if (box_) exact_bld_active_scope_ = &box_->scope;\n"
    } else {
        "    exact_bld_scope_ *prev_sc_ = exact_bld_active_scope_;\n"
    };
    let trap_check = if has_sources {
        "    box_ = (rt_ && rt_->app) ? (exact_bld_app_box_ *)rt_->app : NULL;\n\
         \x20   exact_bld_release_inputs_from_(box_, 0u);\n\
         \x20   exact_bld_active_scope_ = prev_sc_;\n\
         \x20   if (rc != 0) return rc;\n\
         \x20   if (box_ && box_->trapped) return 2;\n"
    } else {
        "    exact_bld_active_scope_ = prev_sc_;\n\
         \x20   if (rc != 0) return rc;\n"
    };
    let _ = writeln!(
        out,
        "static void *exact_bld_open_(const exact_host *host) {{\n\
         \x20   exact_bld_ensure_thread_();\n\
         \x20   exact_hooks_ h = {hooks_init};\n\
         \x20   return exact_rt_open_(host, h);\n\
         }}\n\
         static int32_t exact_bld_turn_(void *raw, const exact_batch *ev, exact_batch *w) {{\n\
         \x20   exact_bld_ensure_thread_();\n\
         {scope_bind}\
         \x20   int32_t rc = exact_rt_turn_(raw, ev, w);\n\
         {trap_check}\
         \x20   return 0;\n\
         }}\n\
         static void exact_bld_release_(void *raw) {{ exact_rt_release_(raw); }}\n\
         static void exact_bld_close_(void *raw) {{\n\
         \x20   exact_bld_ensure_thread_();\n\
         {scope_bind}\
         \x20   exact_rt_close_(raw);\n\
         \x20   exact_bld_active_scope_ = prev_sc_;\n\
         }}\n"
    );

    let n_src = export.sources.len();
    out.push_str("static const exact_source_export_ exact_bld_sources_[] = { ");
    for (i, s) in ir.sources.iter().filter(|s| s.exported).enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push_str(&crate::codegen_c::source_export(s));
    }
    if n_src == 0 {
        out.push_str("{ NULL, NULL }");
    }
    out.push_str(" };\n");

    let n_dir = ir.direct_functions.len();
    out.push_str("static const char *const exact_bld_fn_names_[] = { ");
    for (i, f) in ir.direct_functions.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push_str(&c_str_lit(&f.export));
    }
    if n_dir == 0 {
        out.push_str("NULL");
    }
    out.push_str(" };\n");

    out.push_str("static const char *const exact_bld_fn_digests_[] = { ");
    for (i, f) in ir.direct_functions.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push_str(&c_str_lit(&f.digest));
    }
    if n_dir == 0 {
        out.push_str("NULL");
    }
    out.push_str(" };\n");

    out.push_str("static const exact_direct_fn exact_bld_fn_ptrs_[] = { ");
    for (i, f) in ir.direct_functions.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        let _ = write!(out, "exact_bld_c_direct_{}", bld_ident(&f.name));
    }
    if n_dir == 0 {
        out.push_str("NULL");
    }
    out.push_str(" };\n\n");

    let _ = writeln!(
        out,
        "EXACT_EMIT_LIBRARY_NAMED_(\n\
         \x20   exact_bld_library_impl_,\n\
         \x20   exact_bld_open_, exact_bld_turn_, exact_bld_release_, exact_bld_close_,\n\
         \x20   exact_bld_sources_, {n_src}u,\n\
         \x20   exact_bld_fn_names_, exact_bld_fn_digests_, exact_bld_fn_ptrs_, {n_dir}u\n\
         );\n\n\
         uint64_t exact_bld_library_entry(uint64_t platform) {{\n\
         #ifdef __wasm__\n\
         \x20   (void)platform;\n\
         \x20   return (uint64_t)(uintptr_t)exact_wasm_library();\n\
         #else\n\
         \x20   return (uint64_t)(uintptr_t)exact_bld_library_impl_((const exact_platform *)(uintptr_t)platform);\n\
         #endif\n\
         }}\n"
    );

    out
}

fn emit_bridge_direct_c(out: &mut String, f: &DirectFnIr) {
    let fname = bld_ident(&f.name);
    let ret_table = match &f.ret {
        DirectReturnIr::Table {
            schema_id,
            stride,
            has_null_mask,
            ..
        } => Some((*schema_id, *stride, *has_null_mask)),
        _ => None,
    };
    let is_unit = matches!(f.ret, DirectReturnIr::Unit);
    let is_string = matches!(f.ret, DirectReturnIr::String);
    let out_size: usize = match &f.ret {
        DirectReturnIr::Unit | DirectReturnIr::String => 1,
        DirectReturnIr::Number => 8,
        DirectReturnIr::Bool => 1,
        DirectReturnIr::Record { layout, .. } => layout.size,
        DirectReturnIr::Table { .. } => 8,
    };

    let mut extern_params = Vec::new();
    for (i, p) in f.params.iter().enumerate() {
        match p {
            DirectParamIr::Number => extern_params.push(format!("double p{i}")),
            DirectParamIr::Bool => extern_params.push(format!("bool p{i}")),
            DirectParamIr::String => {
                extern_params.push(format!("const uint8_t *p{i}"));
                extern_params.push(format!("size_t n{i}"));
            }
            DirectParamIr::Table { owned, .. } => {
                extern_params.push(format!("uint64_t p{i}_h"));
                if !*owned {
                    extern_params.push(format!("uint32_t p{i}_n"));
                }
            }
        }
    }
    extern_params.push("uint8_t *out_bytes".into());
    extern_params.push("size_t out_len".into());
    let _ = writeln!(
        out,
        "extern int32_t exact_blood_entry_direct_{fname}({});",
        extern_params.join(", ")
    );

    let _ = writeln!(
        out,
        "#ifdef __wasm__\n\
         __attribute__((export_name(\"exact_function_{}\")))\n\
         #endif\n\
         int32_t exact_bld_c_direct_{fname}(const exact_direct_arg *args, void *out) {{",
        f.name
    );
    if is_unit {
        out.push_str("    (void)out;\n");
    } else {
        out.push_str("    if (!out) return EXACT_ERR_INVALID;\n");
    }
    out.push_str("    exact_bld_ensure_thread_();\n");
    if f.params.is_empty() {
        out.push_str("    (void)args;\n");
    } else {
        out.push_str("    if (!args) return EXACT_ERR_INVALID;\n");
    }
    out.push_str(
        "    exact_bld_scope_ direct_scope_;\n\
         \x20   memset(&direct_scope_, 0, sizeof(direct_scope_));\n\
         \x20   exact_bld_scope_ *prev_sc_ = exact_bld_active_scope_;\n\
         \x20   exact_bld_active_scope_ = &direct_scope_;\n",
    );

    let mut call_args = Vec::new();
    for (i, p) in f.params.iter().enumerate() {
        match p {
            DirectParamIr::Number => {
                let _ = writeln!(
                    out,
                    "    double a{i} = args[{i}].number;\n\
                     \x20   if (!exact_is_finite_(a{i})) {{ exact_bld_scope_destroy_(&direct_scope_); exact_bld_active_scope_ = prev_sc_; return EXACT_ERR_INVALID; }}"
                );
                call_args.push(format!("a{i}"));
            }
            DirectParamIr::Bool => {
                let _ = writeln!(out, "    bool a{i} = args[{i}].boolean != 0;");
                call_args.push(format!("a{i}"));
            }
            DirectParamIr::String if f.decoder() => {
                call_args.push(format!("args[{i}].bytes.data"));
                call_args.push(format!("args[{i}].bytes.length"));
            }
            DirectParamIr::String => {
                let _ = writeln!(
                    out,
                    "    exact_bytes b{i} = args[{i}].bytes;\n\
                     \x20   if ((b{i}.length > 0 && !b{i}.data) || !exact_utf8_valid_(b{i}.data, b{i}.length)) {{\n\
                     \x20       exact_bld_scope_destroy_(&direct_scope_); exact_bld_active_scope_ = prev_sc_; return EXACT_ERR_UTF8;\n\
                     \x20   }}"
                );
                call_args.push(format!("b{i}.data"));
                call_args.push(format!("b{i}.length"));
            }
            DirectParamIr::Table {
                schema_id,
                stride,
                has_null_mask,
                owned,
                ..
            } => {
                let mask = if *has_null_mask { "true" } else { "false" };
                if *owned {
                    let _ = writeln!(
                        out,
                        "    exact_slab_buf_ *buf{i} = exact_slab_buf_from_direct_(&args[{i}].view, {schema_id:#018x}ULL, {stride}u, {mask});\n\
                         \x20   if (!buf{i}) {{ exact_bld_scope_destroy_(&direct_scope_); exact_bld_active_scope_ = prev_sc_; return EXACT_ERR_TABLE; }}\n\
                         \x20   exact_bytes none{i} = {{ NULL, 0u }};\n\
                         \x20   uint64_t h{i} = exact_bld_scope_alloc_table_(&direct_scope_, exact_table_ref_from_owned_(buf{i}), none{i});"
                    );
                    call_args.push(format!("h{i}"));
                } else {
                    let _ = writeln!(
                        out,
                        "    exact_table_ref_ empty_ref{i} = {{ NULL, NULL }};\n\
                         \x20   uint64_t h{i} = exact_bld_scope_alloc_table_(&direct_scope_, empty_ref{i}, args[{i}].view.bytes);\n\
                         \x20   uint32_t n{i} = exact_bld_table_open(h{i}, {schema_id:#018x}ULL, {stride}u, {mask});\n\
                         \x20   if (n{i} == 0xffffffffu) {{ exact_bld_scope_destroy_(&direct_scope_); exact_bld_active_scope_ = prev_sc_; return EXACT_ERR_TABLE; }}"
                    );
                    call_args.push(format!("h{i}"));
                    call_args.push(format!("n{i}"));
                }
            }
        }
    }
    if ret_table.is_some() {
        out.push_str("    uint8_t handle_buf_[8] = {0};\n");
        call_args.push("handle_buf_".into());
        call_args.push("8u".into());
    } else if is_unit || is_string {
        out.push_str("    uint8_t scratch_buf_[1] = {0};\n");
        call_args.push("scratch_buf_".into());
        call_args.push("1u".into());
    } else {
        call_args.push("(uint8_t *)out".into());
        call_args.push(format!("{out_size}u"));
    }

    let post_ret = if let Some((sid, stride, mask)) = ret_table {
        let mask_str = if mask { "true" } else { "false" };
        format!(
            "    if (rc == 0) {{\n\
             \x20       uint64_t ret_h_ = 0u;\n\
             \x20       memcpy(&ret_h_, handle_buf_, 8u);\n\
             \x20       rc = exact_bld_table_take_direct_view_(&direct_scope_, ret_h_, {sid:#018x}ULL, {stride}u, {mask_str}, (exact_view *)out);\n\
             \x20   }}\n"
        )
    } else if is_string {
        "    if (rc == 0) {\n\
         \x20       memcpy(out, &direct_scope_.direct_ret_view, sizeof(exact_view));\n\
         \x20       direct_scope_.direct_ret_view.handle = 0u;\n\
         \x20   }\n"
            .to_owned()
    } else {
        String::new()
    };

    let _ = writeln!(
        out,
        "    int32_t rc = exact_blood_entry_direct_{fname}({});\n\
         #ifndef __wasm__\n\
         \x20   if (exact_blood_last_trap_code() != 0) rc = EXACT_ERR_PANIC;\n\
         #endif\n\
         {post_ret}\
         \x20   exact_bld_scope_destroy_(&direct_scope_);\n\
         \x20   exact_bld_active_scope_ = prev_sc_;\n\
         \x20   return rc;\n\
         }}\n",
        call_args.join(", ")
    );
}
