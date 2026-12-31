//! Nominal IBSL v1 zero-copy table (`<Record>Rows`, `<Record>Table`, `<Record>Builder`)
//! code generation for Exact Alien (`exact_types.aln`) (LLP 1279 D1, D4, D6).

use crate::direct_alien::alien_kebab;
use crate::ir::{RecordIr, StringEnumIr, TableIr};
use exact_slab::ColKind;
use std::collections::BTreeMap;
use std::fmt::Write as _;

pub(crate) fn emit_table(
    out: &mut String,
    add_exp: &mut impl FnMut(String),
    tbl: &TableIr,
    rec: Option<&RecordIr>,
    se_map: &BTreeMap<&str, &StringEnumIr>,
) {
    let n = &tbl.name;
    let has_null = if tbl.has_null_mask { "t" } else { "nil" };
    for sym in [
        format!("{n}Rows"),
        format!("make-{n}Rows"),
        format!("{n}Rows-rows-ptr"),
        format!("{n}Rows-pool-ptr"),
        format!("{n}Rows-pool-len"),
        format!("{n}Rows-row-count"),
        format!("{n}Rows-raw"),
        format!("{n}-rows-from-raw"),
        format!("{n}Table"),
        format!("make-{n}Table"),
        format!("{n}Table-raw"),
        format!("{n}Builder"),
        format!("make-{n}Builder"),
        format!("{n}Builder-raw"),
        format!("{n}-table-open"),
        format!("{n}-table-len"),
        format!("{n}-table-retain"),
        format!("{n}-table-release"),
        format!("{n}-table-keep"),
        format!("{n}-table-release-task"),
        format!("{n}-stream-send"),
        format!("{n}-rows-len"),
        format!("{n}-builder-new"),
        format!("{n}-builder-push-cols"),
        format!("{n}-builder-finish"),
    ] {
        add_exp(sym);
    }

    let _ = writeln!(
        out,
        "  (struct {n}Rows\n\
         \x20   (rows-ptr int)\n\
         \x20   (pool-ptr int)\n\
         \x20   (pool-len i64)\n\
         \x20   (row-count i64)\n\
         \x20   (raw Rows))\n\
         \x20 (struct {n}Table (raw Table))\n\
         \x20 (struct {n}Builder (raw SlabBuilder))\n\
         \x20 (def {n}-rows-from-raw ((__raw Rows)) -> {n}Rows\n\
         \x20   (make-{n}Rows (Rows-rows-ptr __raw) (Rows-pool-ptr __raw) (Rows-pool-len __raw) (Rows-row-count __raw) __raw))\n\
         \x20 (def {n}-table-open ((__t {n}Table)) -> {n}Rows\n\
         \x20   (let ((__raw (slab-table-open ({n}Table-raw __t))))\n\
         \x20     (make-{n}Rows (Rows-rows-ptr __raw) (Rows-pool-ptr __raw) (Rows-pool-len __raw) (Rows-row-count __raw) __raw)))\n\
         \x20 (def {n}-table-len ((__t {n}Table)) -> i64\n\
         \x20   (slab-table-len ({n}Table-raw __t)))\n\
         \x20 (def {n}-table-retain ((__t {n}Table)) -> {n}Table !ffi\n\
         \x20   (make-{n}Table (slab-table-retain ({n}Table-raw __t))))\n\
         \x20 (def {n}-table-release ((__t {n}Table)) -> i64 !ffi\n\
         \x20   (slab-table-release ({n}Table-raw __t)))\n\
         \x20 (def {n}-table-keep ((__t {n}Table)) -> Task\n\
         \x20   (task-bind (table-keep ({n}Table-raw __t)) (lambda (__kt) (task-ok (make-{n}Table __kt)))))\n\
         \x20 (def {n}-table-release-task ((__t {n}Table)) -> Task\n\
         \x20   (table-release ({n}Table-raw __t)))\n\
         \x20 (def {n}-stream-send ((__t {n}Table)) -> Task\n\
         \x20   (stream-send ({n}Table-raw __t)))\n\
         \x20 (def {n}-rows-len ((__r {n}Rows)) -> i64\n\
         \x20   ({n}Rows-row-count __r))"
    );

    // Per-column zero-copy getters using precomputed `rows-ptr`/`pool-ptr`, compile-time
    // constant stride/offsets/null masks, and unboxed fixnum offset arithmetic.
    let stride = tbl.stride;
    let row_off_expr = |col_off: usize| -> String {
        let base = if stride.is_power_of_two() {
            format!("(fxshl __i {})", stride.trailing_zeros())
        } else {
            format!("(fx* __i {stride})")
        };
        if col_off == 0 {
            base
        } else {
            format!("(fx+ {base} {col_off})")
        }
    };
    let mut col_params = Vec::with_capacity(tbl.columns.len());
    for col in &tbl.columns {
        let kc = alien_kebab(&col.name);
        let getter = format!("{n}-rows-{kc}");
        add_exp(getter.clone());
        let base_ty = match col.kind {
            ColKind::F64 => "f64".to_owned(),
            ColKind::I64 | ColKind::U32 => "int".to_owned(),
            ColKind::Bool => "bool".to_owned(),
            ColKind::Str => col.string_enum.clone().unwrap_or_else(|| "str".to_owned()),
            ColKind::Unit => "any".to_owned(),
        };
        let ret_ty = if col.nullable {
            format!("(Opt {base_ty})")
        } else {
            base_ty.clone()
        };
        col_params.push((kc.clone(), ret_ty.clone(), col));

        let off_expr = row_off_expr(col.offset);
        let read_raw_at = |p_var: &str, off_var: &str| -> String {
            match col.kind {
                ColKind::F64 => format!("(ffi-read-f64 {p_var} {off_var})"),
                ColKind::I64 => format!("(ffi-read-i64 {p_var} {off_var})"),
                ColKind::U32 => format!("(ffi-read-u32 {p_var} {off_var})"),
                ColKind::Bool => format!("(fx> (ffi-read-u32 {p_var} {off_var}) 0)"),
                ColKind::Str => {
                    let s = format!(
                        "(let* ((__fo {off_var}) (__so (ffi-read-u32 {p_var} __fo)) (__sl (ffi-read-u32 {p_var} (fx+ __fo 4))))\n\
                         \x20     (if (fx= __sl 0)\n\
                         \x20       \"\"\n\
                         \x20       (if (fx> (fx+ __so __sl) ({n}Rows-pool-len __r))\n\
                         \x20         (error \"E_TABLE: string range out of bounds\")\n\
                         \x20         (ffi-read-str (ffi-ptr-add ({n}Rows-pool-ptr __r) __so) __sl))))"
                    );
                    if let Some(en) = &col.string_enum {
                        let canon = se_map
                            .get(en.as_str())
                            .and_then(|d| d.alias_of.as_deref())
                            .unwrap_or(en.as_str());
                        format!(
                            "(let ((__ev ({canon}-from-str {s}))) (if (null __ev) ({canon}-default) __ev))"
                        )
                    } else {
                        s
                    }
                }
                ColKind::Unit => "nil".to_owned(),
            }
        };
        if col.nullable {
            let null_word_off = if col.field_index < 32 { 0 } else { 4 };
            let null_mask = 1u64 << (col.field_index % 32);
            let base_expr = row_off_expr(0);
            let null_off = if null_word_off == 0 {
                "__b".to_owned()
            } else {
                "(fx+ __b 4)".to_owned()
            };
            let field_off = if col.offset == 0 {
                "__b".to_owned()
            } else {
                format!("(fx+ __b {})", col.offset)
            };
            let read_raw = read_raw_at("__p", &field_off);
            let _ = writeln!(
                out,
                "  (def {getter} ((__r {n}Rows) (__i i64)) -> {ret_ty} !ffi\n\
                 \x20   (let ((__p ({n}Rows-rows-ptr __r)) (__b {base_expr}))\n\
                 \x20     (if (not (fx= (fxand (ffi-read-u32 __p {null_off}) {null_mask}) 0)) (None) (Some {read_raw}))))"
            );
        } else {
            let p_expr = format!("({n}Rows-rows-ptr __r)");
            let read_raw = if matches!(col.kind, ColKind::Str) {
                format!("(let ((__p {p_expr})) {})", read_raw_at("__p", &off_expr))
            } else {
                read_raw_at(&p_expr, &off_expr)
            };
            let _ = writeln!(
                out,
                "  (def {getter} ((__r {n}Rows) (__i i64)) -> {ret_ty} !ffi\n\
                 \x20   {read_raw})"
            );
        }
    }

    // Builder helpers (`new`, `push-cols`, `finish`).
    let _ = writeln!(
        out,
        "  (def {n}-builder-new () -> {n}Builder !ffi\n\
         \x20   (make-{n}Builder (slab-builder-new {} {} {has_null})))",
        tbl.schema_id, tbl.stride
    );

    let pdecl: Vec<String> = col_params
        .iter()
        .enumerate()
        .map(|(i, (_, ty, _))| format!("(__c{i} {ty})"))
        .collect();
    let _ = writeln!(
        out,
        "  (def {n}-builder-push-cols ((__b {n}Builder) {}) -> bool !ffi\n\
         \x20   (let* ((__raw ({n}Builder-raw __b))\n\
         \x20          (__off (slab-builder-push-row-start __raw)))",
        pdecl.join(" ")
    );
    let mut ind = "      ".to_owned();
    let mut closes = 0usize;
    for (i, (_, _, col)) in col_params.iter().enumerate() {
        let var = format!("__c{i}");
        let put_nonnull = |v: &str| -> String {
            match col.kind {
                ColKind::F64 => format!("(slab-builder-put-f64 __raw __off {} {v})", col.offset),
                ColKind::I64 => format!(
                    "(progn (ffi-write-u64 (ffi-read-u64 (SlabBuilder-hdr __raw) 24) (+ __off {}) {v}) t)",
                    col.offset
                ),
                ColKind::U32 => format!(
                    "(progn (ffi-write-i32 (ffi-read-u64 (SlabBuilder-hdr __raw) 24) (+ __off {}) {v}) t)",
                    col.offset
                ),
                ColKind::Bool => format!(
                    "(progn (slab-builder-put-bool __raw __off {} {v}) t)",
                    col.offset
                ),
                ColKind::Str => {
                    let s_expr = if let Some(en) = &col.string_enum {
                        format!("({en}-to-str {v})")
                    } else {
                        v.to_owned()
                    };
                    format!("(slab-builder-put-str __raw __off {} {s_expr})", col.offset)
                }
                ColKind::Unit => "t".to_owned(),
            }
        };
        let step_expr = if col.nullable {
            format!(
                "(match {var} ((None) (progn (slab-builder-set-null __raw __off {}) t)) ((Some __cv) {}))",
                col.field_index,
                put_nonnull("__cv")
            )
        } else {
            put_nonnull(&var)
        };
        let _ = writeln!(out, "{ind}(if (not {step_expr})\n{ind}  nil");
        ind.push_str("  ");
        closes += 1;
    }
    let _ = writeln!(out, "{ind}t");
    for _ in 0..closes {
        out.push(')');
    }
    out.push_str("))\n");

    let _ = writeln!(
        out,
        "  (def {n}-builder-finish ((__b {n}Builder)) -> (? {n}Table) !ffi\n\
         \x20   (let ((__t (slab-builder-finish ({n}Builder-raw __b))))\n\
         \x20     (if (null __t) nil (make-{n}Table __t))))"
    );

    // Record-coupled helpers when `RecordIr` exists in `exact_types`.
    if rec.is_some() {
        for sym in [
            format!("{n}-rows-get"),
            format!("{n}-rows-to-list"),
            format!("{n}-builder-push"),
            format!("{n}-table-from-list"),
        ] {
            add_exp(sym);
        }
        let get_args: Vec<String> = col_params
            .iter()
            .map(|(kc, _, _)| format!("({n}-rows-{kc} __r __i)"))
            .collect();
        let push_args: Vec<String> = col_params
            .iter()
            .map(|(kc, _, _)| format!("({n}-{kc} __row)"))
            .collect();
        let _ = writeln!(
            out,
            "  (def {n}-rows-get ((__r {n}Rows) (__i i64)) -> {n} !ffi\n\
             \x20   (make-{n} {}))\n\
             \x20 (def- {n}-rows-loop ((__r {n}Rows) (__i i64) (__n i64) (__acc (list {n}))) -> (list {n}) !ffi\n\
             \x20   (if (>= __i __n) (list-rev __acc) ({n}-rows-loop __r (+ __i 1) __n (cons ({n}-rows-get __r __i) __acc))))\n\
             \x20 (def {n}-rows-to-list ((__r {n}Rows)) -> (list {n}) !ffi\n\
             \x20   ({n}-rows-loop __r 0 ({n}-rows-len __r) nil))\n\
             \x20 (def {n}-builder-push ((__b {n}Builder) (__row {n})) -> bool !ffi\n\
             \x20   ({n}-builder-push-cols __b {}))\n\
             \x20 (def- {n}-from-list-loop ((__b {n}Builder) (__xs (list {n}))) -> bool !ffi\n\
             \x20   (if (null __xs) t (if ({n}-builder-push __b (car __xs)) ({n}-from-list-loop __b (cdr __xs)) nil)))\n\
             \x20 (def {n}-table-from-list ((__xs (list {n}))) -> (? {n}Table) !ffi\n\
             \x20   (let ((__b ({n}-builder-new)))\n\
             \x20     (if ({n}-from-list-loop __b __xs)\n\
             \x20       ({n}-builder-finish __b)\n\
             \x20       (progn (slab-builder-free ({n}Builder-raw __b)) nil))))\n",
            get_args.join(" "),
            push_args.join(" ")
        );
    } else {
        out.push('\n');
    }
}
