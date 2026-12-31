//! Generates `exact_entry.aln` (native and Wasm32 variants) and the thin native
//! `exact_alien_bridge.c` from [`AppIr`] (LLP 1279 D1, D4, D6; LLP 1279.000 D2).

use crate::codegen_alien::{alien_str, pv_read_expr, pv_write_expr};
use crate::direct_alien::{alien_kebab, resolve_alien_fn_name, AlienHooks};
use crate::ir::{AppIr, DirectFnIr, DirectParamIr, DirectReturnIr, SourceIr, SourceParamKind};
use exact_js_api::direct::ReturnScalar;
use std::fmt::Write as _;

/// Renders `exact_entry.aln` for either native (`is_wasm = false`) or Wasm32 (`is_wasm = true`).
pub(crate) fn render_entry_aln(ir: &AppIr, hooks: &AlienHooks, is_wasm: bool) -> String {
    let mut out = String::from(
        ";; @generated Exact Alien entry module; do not edit.\n\
         (import exact_plat)\n\
         (import exact_pv)\n\
         (import exact_slab)\n\
         (import exact_app)\n\
         (import exact_turn)\n\
         (import exact_types)\n\
         (import exact_user_app :as user)\n\n",
    );

    // Emit one source dispatcher helper per active exported source.
    let active_sources: Vec<&SourceIr> = ir
        .sources
        .iter()
        .filter(|s| s.active && s.exported)
        .collect();

    let mut entry_helpers = String::new();
    let mut entry_body = String::new();
    let mut seq = 0usize;
    for (si, s) in active_sources.iter().enumerate() {
        let user_fn = resolve_alien_fn_name(&s.name, hooks);
        let _ = writeln!(
            entry_body,
            "(def- call-src-{si} ((__buf str) (__args-pos i64) (__views (list any))) -> any (!ffi !dyn)\n\
             \x20 (let ((__al (pv-r-list __buf __args-pos)))\n\
             \x20   (if (or (and (pairp __al) (eq (car __al) 'err)) (not (= (car __al) {})))\n\
             \x20     (cons 'err \"wrong argument count for {}\")",
            s.scalar_count, s.name
        );
        let mut ind = "      ".to_owned();
        let mut pos_expr = "(cdr __al)".to_owned();
        let mut call_args = Vec::with_capacity(s.params.len());
        let mut table_i = 0usize;
        let mut opens = 0usize;
        let mut temp_slab_vars = Vec::new();

        for (pi, p) in s.params.iter().enumerate() {
            match &p.kind {
                SourceParamKind::Value(ty) => {
                    let rv = format!("__a{pi}");
                    let rexpr =
                        pv_read_expr(ty, "__buf", &pos_expr, &mut entry_helpers, &mut seq, "");
                    let _ = writeln!(entry_body, "{ind}(let (({rv} {rexpr}))");
                    let _ = writeln!(
                        entry_body,
                        "{ind}  (if (and (pairp {rv}) (eq (car {rv}) 'err)) {rv}"
                    );
                    ind.push_str("    ");
                    pos_expr = format!("(cdr {rv})");
                    call_args.push(format!("(car {rv})"));
                    opens += 1;
                }
                SourceParamKind::Table { record, table } => {
                    let iv = format!("__iv{pi}");
                    let tv = format!("__tv{pi}");
                    let has_null = if table.has_null_mask { "t" } else { "nil" };
                    let _ = writeln!(
                        entry_body,
                        "{ind}(let (({iv} (nth-view __views {table_i})))\n\
                         {ind}  (if (null {iv})\n\
                         {ind}    (cons 'err \"missing table view for {}\")\n\
                         {ind}    (let (({tv} (slab-table-from-view (car {iv}) (car (cdr {iv})) (car (cdr (cdr {iv}))) {} {} {has_null})))\n\
                         {ind}      (if (null {tv})\n\
                         {ind}        (cons 'err \"invalid {record} table view\")",
                        s.name, table.schema_id, table.stride
                    );
                    ind.push_str("        ");
                    call_args.push(format!("(make-{record}Table {tv})"));
                    temp_slab_vars.push(tv);
                    table_i += 1;
                    opens += 2;
                }
            }
        }

        let tslabs_expr = if temp_slab_vars.is_empty() {
            "nil".to_owned()
        } else {
            let mut acc = "nil".to_owned();
            for tv in temp_slab_vars.iter().rev() {
                acc =
                    format!("(if (= (Table-kind {tv}) 4) (cons (Table-slab-h {tv}) {acc}) {acc})");
            }
            acc
        };

        let call_expr = if call_args.is_empty() {
            format!("(user/{user_fn})")
        } else {
            format!("(user/{user_fn} {})", call_args.join(" "))
        };

        if let Some(rtbl) = &s.ret_table {
            let rname = &rtbl.name;
            let _ = writeln!(
                entry_body,
                "{ind}(list (task-bind {call_expr} (lambda (__rt) (task-ok (if (null __rt) nil ({rname}Table-raw __rt))))) (lambda (__sb __v) __sb) t {tslabs_expr})"
            );
        } else if let Some(ret_ty) = &s.ret {
            let w_expr = pv_write_expr(ret_ty, "__sb", "__v", &mut entry_helpers, &mut seq, "");
            let _ = writeln!(
                entry_body,
                "{ind}(list {call_expr} (lambda (__sb __v) {w_expr}) nil {tslabs_expr})"
            );
        } else {
            let _ = writeln!(
                entry_body,
                "{ind}(list {call_expr} (lambda (__sb __v) (pv-w-unit __sb)) nil {tslabs_expr})"
            );
        }
        for _ in 0..opens {
            entry_body.push_str("))");
        }
        entry_body.push_str(")))\n\n");
    }
    out.push_str(&entry_helpers);
    out.push_str(&entry_body);

    // Helper extracting `(list handle ptr len)` from `InView` list by index.
    out.push_str(
        "(def- nth-view ((__vs (list any)) (__i i64)) -> any\n\
         \x20 (if (null __vs)\n\
         \x20   nil\n\
         \x20   (if (= __i 0)\n\
         \x20     (let ((__v (car __vs)))\n\
         \x20       (list (InView-handle __v) (InView-ptr __v) (InView-len __v)))\n\
         \x20     (nth-view (cdr __vs) (- __i 1)))))\n\n",
    );

    // Source dispatch table.
    out.push_str(
        "(def- exact-dispatch ((__app any) (__src str) (__buf str) (__args-pos i64) (__views (list any))) -> any (!ffi !dyn)\n\
         \x20 (let ((__u __app))\n\
         \x20   (cond\n",
    );
    for (si, s) in active_sources.iter().enumerate() {
        let _ = writeln!(
            out,
            "      ((equal __src {}) (call-src-{si} __buf __args-pos __views))",
            alien_str(&s.name)
        );
    }
    out.push_str("      (t (cons 'err (cat \"unknown source: \" __src))))))\n\n");

    // Platform main-thread handler lookup + native entry dispatcher.
    out.push_str("(def- exact-main-lookup ((__name str)) -> i64\n  (cond\n");
    for (mi, m) in hooks.main_handlers.iter().enumerate() {
        let _ = writeln!(out, "    ((equal __name {}) {mi})", alien_str(m));
    }
    out.push_str("    (t -1)))\n\n");

    if !is_wasm {
        out.push_str(
            "(def entry-main ((__idx i64) (__hptr int) (__aptr int) (__alen int) (__ctx int)) -> i64 (!ffi !dyn)\n",
        );
        if hooks.main_handlers.is_empty() {
            out.push_str(
                "  (let ((_ __idx) (__ __hptr) (___ __aptr) (____ __alen) (_____ __ctx)) -1))\n\n",
            );
        } else {
            out.push_str(
                "  (let* ((__p (rt-read-platform-handles __hptr))\n\
                 \x20        (__arg (if (or (= __aptr 0) (<= __alen 0)) \"\" (ffi-read-str __aptr __alen)))\n\
                 \x20        (__res (cond\n",
            );
            for (mi, m) in hooks.main_handlers.iter().enumerate() {
                let fn_sym = resolve_alien_fn_name(m, hooks);
                let _ = writeln!(
                    out,
                    "                 ((= __idx {mi}) (user/{fn_sym} __p __arg))"
                );
            }
            out.push_str(
                "                 (t (error \"unknown exact-main handler\")))))\n\
                 \x20   (plat-main-write-res __ctx __res)))\n\n",
            );
        }
    }

    // Lifecycle functions.
    let init_expr = if hooks.has_app_init {
        "(user/app-init)"
    } else {
        "nil"
    };
    let _ = writeln!(
        out,
        "(def entry-open ((__host int)) -> int (!ffi !dyn)\n\
         \x20 (rt-open __host {init_expr} exact-dispatch exact-main-lookup))\n\n\
         (def entry-turn ((__app int) (__ev int) (__wk int)) -> i64 (!ffi !dyn)\n\
         \x20 (rt-turn __app __ev __wk))\n\n\
         (def entry-release ((__app int)) -> i64 !ffi\n\
         \x20 (rt-release __app))\n\n\
         (def entry-close ((__app int)) -> i64 !ffi\n\
         \x20 (rt-close __app))\n"
    );

    // Direct function wrappers.
    for (fi, f) in ir.direct_functions.iter().enumerate() {
        emit_alien_direct_fn(&mut out, fi, f, hooks, is_wasm);
    }

    if is_wasm {
        // Wasm32 exports bytes builder + standard Exact Wasm32 C-ABI exports.
        let total_exports = active_sources.len() + ir.direct_functions.len();
        let _ = writeln!(
            out,
            "(def- build-exports-str () -> str\n\
             \x20 (let* ((__sb0 (pv-w-list (strbuf-new 128) {total_exports}))"
        );
        let mut cur = "__sb0".to_owned();
        let mut step = 1usize;
        for s in &active_sources {
            let next = format!("__sb{step}");
            step += 1;
            let _ = writeln!(
                out,
                "         ({next} (pv-w-str (pv-w-str (pv-w-num (pv-w-list {cur} 3) 1.0) {}) \"\"))",
                alien_str(&s.name)
            );
            cur = next;
        }
        for f in &ir.direct_functions {
            let next = format!("__sb{step}");
            step += 1;
            let _ = writeln!(
                out,
                "         ({next} (pv-w-str (pv-w-str (pv-w-num (pv-w-list {cur} 3) 2.0) {}) {}))",
                alien_str(&f.name),
                alien_str(&f.digest)
            );
            cur = next;
        }
        let _ = writeln!(
            out,
            "        )\n    (strbuf-to-str {cur})))\n\n\
             (def wasm-library () -> int !ffi\n\
             \x20 (rt-wasm-library (build-exports-str) {}))\n\
             (def wasm-reserve ((__need i64)) -> int !ffi\n\
             \x20 (rt-wasm-reserve __need))\n\
             (def wasm-alloc ((__n i64)) -> int !ffi\n\
             \x20 (rt-wasm-alloc __n))\n\
             (def wasm-free ((__p int) (__n i64)) -> i64 !ffi\n\
             \x20 (rt-wasm-free __p __n))\n\
             (def wasm-drop-view ((__h int)) -> i64 !ffi\n\
             \x20 (rt-wasm-drop-view __h))\n\n\
             (export-c \"exact_library\" wasm-library () -> c-ptr)\n\
             (export-c \"exact_reserve\" wasm-reserve ((need u32)) -> c-ptr)\n\
             (export-c \"exact_open\" entry-open ((host c-ptr)) -> c-ptr)\n\
             (export-c \"exact_turn\" entry-turn ((app c-ptr) (ev c-ptr) (wk c-ptr)) -> i32)\n\
             (export-c \"exact_release\" entry-release ((app c-ptr)) -> void)\n\
             (export-c \"exact_close\" entry-close ((app c-ptr)) -> void)\n\
             (export-c \"exact_alloc\" wasm-alloc ((n u32)) -> c-ptr)\n\
             (export-c \"exact_free\" wasm-free ((p c-ptr) (n u32)) -> void)\n\
             (export-c \"exact_drop_view\" wasm-drop-view ((h u64)) -> void)\n",
            ir.direct_functions.len()
        );
        for (fi, f) in ir.direct_functions.iter().enumerate() {
            let _ = writeln!(
                out,
                "(export-c \"exact_function_{}\" direct-fn-{fi} ((args c-ptr) (out c-ptr)) -> i32)",
                f.name
            );
        }
    } else {
        out.push_str(
            "(export-c \"exact_alien_entry_open\" entry-open ((host c-ptr)) -> c-ptr)\n\
             (export-c \"exact_alien_entry_turn\" entry-turn ((app c-ptr) (ev c-ptr) (wk c-ptr)) -> i32 :on-error -1)\n\
             (export-c \"exact_alien_entry_release\" entry-release ((app c-ptr)) -> void)\n\
             (export-c \"exact_alien_entry_close\" entry-close ((app c-ptr)) -> void)\n\
             (export-c \"exact_alien_entry_main\" entry-main ((idx i32) (handles c-ptr) (arg c-ptr) (len u64) (ctx c-ptr)) -> i32 :on-error -1)\n",
        );
        for (fi, f) in ir.direct_functions.iter().enumerate() {
            let _ = writeln!(
                out,
                "(export-c \"exact_alien_direct_{}\" direct-fn-{fi} ((args c-ptr) (out c-ptr)) -> i32 :on-error -1)",
                f.name
            );
        }
    }

    out
}

fn emit_alien_direct_fn(
    out: &mut String,
    fi: usize,
    f: &DirectFnIr,
    hooks: &AlienHooks,
    is_wasm: bool,
) {
    let user_fn = resolve_alien_fn_name(&f.name, hooks);
    let _ = writeln!(
        out,
        "(def direct-fn-{fi} ((__args int) (__out int)) -> i64 (!ffi !dyn)\n\
         \x20 (let ((__stride (plat-direct-arg-size)))"
    );
    let mut ind = "    ".to_owned();
    let mut call_args = Vec::with_capacity(f.params.len());
    let mut owned_tbl_vars: Vec<String> = Vec::new();
    let mut closes = 0usize;

    for (pi, p) in f.params.iter().enumerate() {
        let off = format!("(* {pi} __stride)");
        let pv = format!("__p{pi}");
        match p {
            DirectParamIr::Number => {
                let _ = writeln!(out, "{ind}(let (({pv} (ffi-read-f64 __args {off})))");
                ind.push_str("  ");
                call_args.push(pv);
                closes += 1;
            }
            DirectParamIr::Bool => {
                let _ = writeln!(
                    out,
                    "{ind}(let (({pv} (not (= (ffi-read-u8 __args {off}) 0))))"
                );
                ind.push_str("  ");
                call_args.push(pv);
                closes += 1;
            }
            DirectParamIr::String => {
                let rv = format!("__sr{pi}");
                let _ = writeln!(
                    out,
                    "{ind}(let (({rv} (rt-direct-read-str (plat-read-ptr __args {off}) (plat-read-usize __args (+ {off} (plat-direct-str-len-off))))))\n\
                     {ind}  (if (eq (car {rv}) 'err)\n\
                     {ind}    -4"
                );
                ind.push_str("    ");
                call_args.push(format!("(cdr {rv})"));
                closes += 2;
            }
            DirectParamIr::Table {
                record,
                schema_id,
                stride,
                has_null_mask,
                owned,
            } => {
                let has_null = if *has_null_mask { "t" } else { "nil" };
                if *owned {
                    let ctor_fn = if is_wasm {
                        "slab-table-from-direct"
                    } else {
                        "slab-table-from-preowned"
                    };
                    let _ = writeln!(
                        out,
                        "{ind}(let (({pv} ({ctor_fn} (ffi-read-u64 __args {off}) (plat-read-ptr __args (+ {off} 8)) (plat-read-usize __args (+ {off} 8 (plat-ptr-size))) {schema_id} {stride} {has_null})))\n\
                         {ind}  (if (null {pv})\n\
                         {ind}    -3"
                    );
                    ind.push_str("    ");
                    call_args.push(format!("(make-{record}Table {pv})"));
                    if is_wasm {
                        owned_tbl_vars.push(pv);
                    }
                    closes += 2;
                } else {
                    let _ = writeln!(
                        out,
                        "{ind}(let (({pv} (slab-open-ptr (plat-read-ptr __args (+ {off} 8)) (plat-read-usize __args (+ {off} 8 (plat-ptr-size))) {schema_id} {stride} {has_null})))\n\
                         {ind}  (if (null {pv})\n\
                         {ind}    -3"
                    );
                    ind.push_str("    ");
                    call_args.push(format!("({record}-rows-from-raw {pv})"));
                    closes += 2;
                }
            }
        }
    }

    let call_expr = if call_args.is_empty() {
        format!("(user/{user_fn})")
    } else {
        format!("(user/{user_fn} {})", call_args.join(" "))
    };

    let release_owned_except = |keep_handle: Option<&str>| -> String {
        if owned_tbl_vars.is_empty() {
            return String::new();
        }
        let mut s = String::new();
        for tv in &owned_tbl_vars {
            if let Some(kh) = keep_handle {
                let _ = write!(
                    s,
                    "(if (not (= (Table-slab-h {tv}) {kh})) (slab-table-release {tv}) 0) "
                );
            } else {
                let _ = write!(s, "(slab-table-release {tv}) ");
            }
        }
        s
    };

    let emit_write_ret = |val: &str| -> String {
        match &f.ret {
            DirectReturnIr::Number => format!(
                "(progn {}(ffi-write-f64 __out 0 {val}) 0)",
                release_owned_except(None)
            ),
            DirectReturnIr::Bool => format!(
                "(progn {}(ffi-write-u8 __out 0 (if {val} 1 0)) 0)",
                release_owned_except(None)
            ),
            DirectReturnIr::Record { name, layout } => {
                let mut writes = String::new();
                for (fname, kind, byte_off) in &layout.fields {
                    let kf = alien_kebab(fname);
                    match kind {
                        ReturnScalar::Number => {
                            let _ = write!(
                                writes,
                                "(ffi-write-f64 __out {byte_off} ({name}-{kf} {val})) "
                            );
                        }
                        ReturnScalar::Bool => {
                            let _ = write!(
                                writes,
                                "(ffi-write-u8 __out {byte_off} (if ({name}-{kf} {val}) 1 0)) "
                            );
                        }
                    }
                }
                format!("(progn {}{writes}0)", release_owned_except(None))
            }
            DirectReturnIr::Table { record, .. } => {
                let rel = release_owned_except(Some("__rsh"));
                format!(
                    "(let* ((__rt0 ({record}Table-raw {val}))\n\
                     \x20        (__rt (if (= (Table-kind __rt0) 1) __rt0 (slab-table-retain __rt0)))\n\
                     \x20        (__rsh (Table-slab-h __rt)))\n\
                     \x20   {rel}(ffi-write-u64 __out 0 __rsh)\n\
                     \x20   (plat-write-ptr __out 8 (Table-ptr __rt))\n\
                     \x20   (plat-write-usize __out (+ 8 (plat-ptr-size)) (Table-len __rt))\n\
                     \x20   0)"
                )
            }
            DirectReturnIr::Unit => format!("(progn {}0)", release_owned_except(None)),
            DirectReturnIr::String => format!(
                "(progn {}(rt-direct-write-str __out {val}))",
                release_owned_except(None)
            ),
        }
    };

    if f.fallible {
        let rel_err = release_owned_except(None);
        let _ = writeln!(
            out,
            "{ind}(match {call_expr}\n\
             {ind}  ((Ok __okv) {})\n\
             {ind}  ((Err __ec) (progn {rel_err}(if (= __ec 0) -2 __ec))))",
            emit_write_ret("__okv")
        );
    } else {
        let _ = writeln!(
            out,
            "{ind}(let ((__res {call_expr}))\n\
             {ind}  {})",
            emit_write_ret("__res")
        );
    }
    for _ in 0..closes {
        out.push(')');
    }
    out.push_str("))\n\n");
}

/// Encodes Exact's Plan Value `exports` blob statically in Rust for the native C bridge.
fn encode_exports_bytes(ir: &AppIr) -> Vec<u8> {
    fn w_list(b: &mut Vec<u8>, n: u32) {
        b.push(6);
        b.extend_from_slice(&n.to_le_bytes());
    }
    fn w_num(b: &mut Vec<u8>, x: f64) {
        b.push(0);
        b.extend_from_slice(&x.to_le_bytes());
    }
    fn w_str(b: &mut Vec<u8>, s: &str) {
        b.push(2);
        b.extend_from_slice(&(s.len() as u32).to_le_bytes());
        b.extend_from_slice(s.as_bytes());
    }

    let active_sources: Vec<&SourceIr> = ir
        .sources
        .iter()
        .filter(|s| s.active && s.exported)
        .collect();
    let total = (active_sources.len() + ir.direct_functions.len()) as u32;
    let mut b = Vec::new();
    w_list(&mut b, total);
    for s in active_sources {
        w_list(&mut b, 3);
        w_num(&mut b, 1.0);
        w_str(&mut b, &s.name);
        w_str(&mut b, "");
    }
    for f in &ir.direct_functions {
        w_list(&mut b, 3);
        w_num(&mut b, 2.0);
        w_str(&mut b, &f.name);
        w_str(&mut b, &f.digest);
    }
    b
}

/// Renders the thin native C11 bridge `exact_alien_bridge.c` exporting `exact_library_alien`.
pub(crate) fn render_bridge_c(ir: &AppIr) -> String {
    let exports_bytes = encode_exports_bytes(ir);
    let mut out = String::from(
        "/* @generated Exact Alien native C11 bridge; do not edit. */\n\
         #include \"exact_alien_bridge.h\"\n\n",
    );

    for f in &ir.direct_functions {
        let n = &f.name;
        let owned_indices: Vec<usize> = f
            .params
            .iter()
            .enumerate()
            .filter_map(|(i, p)| match p {
                DirectParamIr::Table { owned: true, .. } => Some(i),
                _ => None,
            })
            .collect();
        let returns_table = matches!(f.ret, DirectReturnIr::Table { .. });
        let _ = writeln!(
            out,
            "extern int32_t exact_alien_direct_{n}(const exact_direct_arg *args, void *out);"
        );
        if owned_indices.is_empty() {
            let _ = writeln!(
                out,
                "static int32_t exact_alien_fn_{n}_(const exact_direct_arg *args, void *out) {{\n\
                 \x20   if (exact_alien_alien_lib_init() != 0) return EXACT_ALIEN_ERR_PANIC;\n\
                 \x20   int32_t rc = exact_alien_direct_{n}(args, out);\n\
                 \x20   if (rc == 0 && exact_alien_alien_last_error() != NULL) return EXACT_ALIEN_ERR_PANIC;\n\
                 \x20   return rc;\n\
                 }}\n"
            );
        } else {
            let argc = f.params.len();
            let ownc = owned_indices.len();
            let _ = writeln!(
                out,
                "static int32_t exact_alien_fn_{n}_(const exact_direct_arg *args, void *out) {{\n\
                 \x20   if (exact_alien_alien_lib_init() != 0) return EXACT_ALIEN_ERR_PANIC;\n\
                 \x20   exact_direct_arg local_args[{argc}];\n\
                 \x20   memcpy(local_args, args, sizeof(local_args));\n\
                 \x20   uint64_t owned[{ownc}] = {{0}};"
            );
            for (k, &pi) in owned_indices.iter().enumerate() {
                let _ = writeln!(
                    out,
                    "    if (exact_alien_prepare_owned_view_(&args[{pi}].view, &local_args[{pi}].view, &owned[{k}]) != 0) {{\n\
                     \x20       for (size_t j = 0; j < {k}u; j++) exact_alien_slab_release(owned[j]);\n\
                     \x20       return EXACT_ALIEN_ERR_PANIC;\n\
                     \x20   }}"
                );
            }
            let _ = writeln!(
                out,
                "    int32_t rc = exact_alien_direct_{n}(local_args, out);\n\
                 \x20   bool ok = (rc == 0 && exact_alien_alien_last_error() == NULL);"
            );
            if returns_table {
                let _ = writeln!(
                    out,
                    "    uint64_t ret_h = ok ? ((const exact_view *)out)->handle : 0u;\n\
                     \x20   bool transferred = false;\n\
                     \x20   for (size_t j = 0; j < {ownc}u; j++) {{\n\
                     \x20       if (owned[j] != 0u) {{\n\
                     \x20           if (!transferred && owned[j] == ret_h) {{\n\
                     \x20               transferred = true;\n\
                     \x20           }} else {{\n\
                     \x20               exact_alien_slab_release(owned[j]);\n\
                     \x20           }}\n\
                     \x20       }}\n\
                     \x20   }}"
                );
            } else {
                let _ = writeln!(
                    out,
                    "    for (size_t j = 0; j < {ownc}u; j++) exact_alien_slab_release(owned[j]);"
                );
            }
            let _ = writeln!(
                out,
                "    if (!ok) return rc != 0 ? rc : EXACT_ALIEN_ERR_PANIC;\n\
                 \x20   return 0;\n\
                 }}\n"
            );
        }
    }

    out.push_str("static const uint8_t exact_alien_exports_bytes_[] = {");
    for (i, byte) in exports_bytes.iter().enumerate() {
        if i % 16 == 0 {
            out.push_str("\n    ");
        }
        let _ = write!(out, "{byte}, ");
    }
    out.push_str("0\n};\n\n");

    if ir.direct_functions.is_empty() {
        out.push_str("static const exact_direct_fn *const exact_alien_direct_ptrs_ = NULL;\n");
    } else {
        out.push_str("static const exact_direct_fn exact_alien_direct_ptrs_[] = {\n");
        for f in &ir.direct_functions {
            let _ = writeln!(out, "    exact_alien_fn_{}_,", f.name);
        }
        out.push_str("};\n");
    }

    let _ = writeln!(
        out,
        "\nstatic const exact_library exact_alien_library_ = {{\n\
         \x20   EXACT_LIBRARY_VERSION,\n\
         \x20   sizeof(exact_library),\n\
         \x20   {{ exact_alien_exports_bytes_, {}u }},\n\
         \x20   (const void *const *)exact_alien_direct_ptrs_,\n\
         \x20   {}u,\n\
         \x20   exact_alien_open_,\n\
         \x20   exact_alien_turn_,\n\
         \x20   exact_alien_release_,\n\
         \x20   exact_alien_close_,\n\
         \x20   exact_alien_drop_view_,\n\
         }};\n\n\
         __attribute__((visibility(\"default\"))) const exact_library *exact_library_alien(const exact_platform *platform) {{\n\
         \x20   (void)platform;\n\
         \x20   (void)exact_alien_alien_lib_init();\n\
         \x20   return &exact_alien_library_;\n\
         }}\n",
        exports_bytes.len(),
        ir.direct_functions.len()
    );

    out
}
