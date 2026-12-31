//! Generates `exact_types.aln`, `exact_entry.aln` (native and Wasm32 variants), and the thin
//! native `exact_alien_bridge.c` from [`AppIr`] (LLP 1279 D1, D4, D6; LLP 1279.000 D2).

use crate::codegen::ContractPlans;
use crate::codegen_alien_entry::{render_bridge_c, render_entry_aln};
use crate::codegen_alien_table::emit_table;
use crate::direct::{AppDirectSurface, ExportDecl};
use crate::direct_alien::{alien_kebab, resolve_alien_fn_name, AlienHooks};
use crate::ir::{self, AppIr, DefaultVal, RecordIr, StringEnumIr, TaggedEnumIr, TypeRef};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

/// Complete generated Alien + native bridge artifacts for one app.
pub struct GeneratedAlien {
    pub types_aln: String,
    pub entry_native_aln: String,
    pub entry_wasm_aln: String,
    pub bridge_c: String,
    /// Symbols exported from wrapped `exact_user_app.aln`.
    pub user_exports: Vec<String>,
}

/// Generates all Alien files from `plans`, `decl`, `direct`, and `hooks`.
pub(crate) fn generate_alien_files(
    plans: &ContractPlans,
    decl: &ExportDecl,
    direct: &AppDirectSurface,
    hooks: &AlienHooks,
) -> Result<GeneratedAlien, String> {
    let app_ir = ir::build(plans, decl, direct)?;
    let types_aln = render_types_aln(&app_ir);
    let entry_native_aln = render_entry_aln(&app_ir, hooks, false);
    let entry_wasm_aln = render_entry_aln(&app_ir, hooks, true);
    let bridge_c = render_bridge_c(&app_ir);

    let mut seen = BTreeSet::new();
    let mut user_exports = Vec::new();
    let mut push_exp = |sym: String| {
        if seen.insert(sym.to_ascii_lowercase()) {
            user_exports.push(sym);
        }
    };
    if !decl.sources.is_empty() {
        push_exp("exact-sources".into());
    }
    if !decl.direct.is_empty() {
        push_exp("exact-direct".into());
    }
    if hooks.has_app_init {
        push_exp("app-init".into());
    }
    if !hooks.main_handlers.is_empty() {
        push_exp("exact-main".into());
        for m in &hooks.main_handlers {
            push_exp(resolve_alien_fn_name(m, hooks));
        }
    }
    for s in &app_ir.sources {
        if s.active && s.exported {
            push_exp(resolve_alien_fn_name(&s.name, hooks));
        }
    }
    for f in &app_ir.direct_functions {
        push_exp(resolve_alien_fn_name(&f.name, hooks));
    }

    Ok(GeneratedAlien {
        types_aln,
        entry_native_aln,
        entry_wasm_aln,
        bridge_c,
        user_exports,
    })
}

pub(crate) fn alien_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn alien_f64(v: f64) -> String {
    if v == 0.0 {
        return "0.0".into();
    }
    let s = format!("{v}");
    if s.contains('.') || s.contains('e') || s.contains('E') {
        s
    } else {
        format!("{s}.0")
    }
}

fn pascal_variant(raw: &str) -> String {
    let mut out = String::new();
    let mut cap = true;
    for ch in raw.chars() {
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
    if out.is_empty() {
        out.push_str("Empty");
    }
    if out.as_bytes()[0].is_ascii_digit() {
        out.insert(0, 'V');
    }
    out
}

fn enum_variant_names(se: &StringEnumIr) -> Vec<String> {
    let mut used = BTreeSet::new();
    let mut out = Vec::with_capacity(se.values.len());
    for (idx, v) in se.values.iter().enumerate() {
        let base = format!("{}-{}", se.name, pascal_variant(v));
        let mut cand = base.clone();
        if !used.insert(cand.to_ascii_lowercase()) {
            cand = format!("{base}-{idx}");
            used.insert(cand.to_ascii_lowercase());
        }
        out.push(cand);
    }
    out
}

fn alien_type_of(ty: &TypeRef) -> String {
    match ty {
        TypeRef::Number => "f64".into(),
        TypeRef::Bool => "bool".into(),
        TypeRef::String | TypeRef::InlineStringEnum(_) => "str".into(),
        TypeRef::Unit => "any".into(),
        TypeRef::StringEnum(n) | TypeRef::Record(n) | TypeRef::TaggedEnum(n) => n.clone(),
        TypeRef::Option(inner) => format!("(Opt {})", alien_type_of(inner)),
        TypeRef::List(inner) => format!("(list {})", alien_type_of(inner)),
    }
}

fn render_types_aln(ir: &AppIr) -> String {
    let mut exports: Vec<String> = vec!["exact-types-version".into()];
    let mut body = String::new();
    let mut list_helpers = String::new();
    let mut hseq = 0usize;
    let rec_map: BTreeMap<&str, &RecordIr> =
        ir.records.iter().map(|r| (r.name.as_str(), r)).collect();
    let se_map: BTreeMap<&str, &StringEnumIr> = ir
        .string_enums
        .iter()
        .map(|s| (s.name.as_str(), s))
        .collect();
    let mut used_exports: BTreeSet<String> = BTreeSet::new();
    used_exports.insert("exact-types-version".into());
    let mut add_exp = |s: String| {
        if used_exports.insert(s.to_ascii_lowercase()) {
            exports.push(s);
        }
    };

    // 1. String enums.
    for se in &ir.string_enums {
        emit_string_enum(&mut body, &mut add_exp, se);
    }

    // 2. Records (structs + PV codecs + strict RFC 8259 / 6901 JSON codecs).
    for rec in &ir.records {
        emit_record(
            &mut body,
            &mut list_helpers,
            &mut hseq,
            &mut add_exp,
            rec,
            &se_map,
        );
    }

    // 3. Tagged enums (ADTs + flattened PV codecs + strict JSON codecs).
    for te in &ir.tagged_enums {
        emit_tagged_enum(
            &mut body,
            &mut list_helpers,
            &mut hseq,
            &mut add_exp,
            te,
            &se_map,
            &rec_map,
        );
    }

    // 4. Flat-record tables (nominal Rows, Table, Builder, zero-copy accessors).
    for tbl in &ir.tables {
        emit_table(
            &mut body,
            &mut add_exp,
            tbl,
            rec_map.get(tbl.name.as_str()).copied(),
            &se_map,
        );
    }

    let mut out = String::from(
        ";; @generated from app.contract; do not edit.\n\
         (module exact_types\n  (export",
    );
    for (i, e) in exports.iter().enumerate() {
        if i % 6 == 0 {
            out.push_str("\n    ");
        } else {
            out.push(' ');
        }
        out.push_str(e);
    }
    out.push_str(
        ")\n\n  (import exact_pv)\n  (import exact_slab)\n  (import exact_json)\n  (import exact_app)\n\n  (def exact-types-version () -> i64 1)\n\n",
    );
    out.push_str(&body);
    out.push_str(&list_helpers);
    out.push_str(")\n");
    out
}

fn emit_string_enum(out: &mut String, add_exp: &mut impl FnMut(String), se: &StringEnumIr) {
    let n = &se.name;
    if let Some(canon) = &se.alias_of {
        add_exp(n.clone());
        add_exp(format!("{n}-default"));
        add_exp(format!("{n}-to-str"));
        add_exp(format!("{n}-from-str"));
        add_exp(format!("pv-w-{n}"));
        add_exp(format!("pv-r-{n}"));
        add_exp(format!("json-w-{n}"));
        add_exp(format!("json-r-{n}"));
        let _ = writeln!(
            out,
            "  (type {n} {canon})\n\
             \x20 (def {n}-default () -> {canon} ({canon}-default))\n\
             \x20 (def {n}-to-str ((__v {canon})) -> str ({canon}-to-str __v))\n\
             \x20 (def {n}-from-str ((__s str)) -> (? {canon}) ({canon}-from-str __s))\n\
             \x20 (def pv-w-{n} ((__sb strbuf) (__v {canon})) -> strbuf (pv-w-{canon} __sb __v))\n\
             \x20 (def pv-r-{n} ((__buf str) (__pos i64)) -> any (pv-r-{canon} __buf __pos))\n\
             \x20 (def json-w-{n} ((__sb strbuf) (__v {canon})) -> strbuf (json-w-{canon} __sb __v))\n\
             \x20 (def json-r-{n} ((__jv JVal) (__path str)) -> any (json-r-{canon} __jv __path))\n"
        );
        return;
    }

    let variants = enum_variant_names(se);
    add_exp(n.clone());
    for v in &variants {
        add_exp(v.clone());
    }
    add_exp(format!("{n}-default"));
    add_exp(format!("{n}-to-str"));
    add_exp(format!("{n}-from-str"));
    add_exp(format!("pv-w-{n}"));
    add_exp(format!("pv-r-{n}"));
    add_exp(format!("json-w-{n}"));
    add_exp(format!("json-r-{n}"));

    let _ = writeln!(out, "  (data {n}");
    for v in &variants {
        let _ = writeln!(out, "    ({v})");
    }
    out.push_str("  )\n");

    let def_v = &variants[se.default_index.min(variants.len() - 1)];
    let _ = writeln!(out, "  (def {n}-default () -> {n} ({def_v}))");

    let _ = writeln!(out, "  (def {n}-to-str ((__v {n})) -> str\n    (match __v");
    for (v, raw) in variants.iter().zip(&se.values) {
        let _ = writeln!(out, "      (({v}) {})", alien_str(raw));
    }
    out.push_str("    ))\n");

    let _ = writeln!(out, "  (def {n}-from-str ((__s str)) -> (? {n})\n    (cond");
    for (v, raw) in variants.iter().zip(&se.values) {
        let _ = writeln!(out, "      ((equal __s {}) ({v}))", alien_str(raw));
    }
    out.push_str("      (t nil)))\n");

    let _ = writeln!(
        out,
        "  (def pv-w-{n} ((__sb strbuf) (__v {n})) -> strbuf\n    (pv-w-str __sb ({n}-to-str __v)))\n\
         \x20 (def pv-r-{n} ((__buf str) (__pos i64)) -> any\n\
         \x20   (let ((__r (pv-r-str __buf __pos)))\n\
         \x20     (if (and (pairp __r) (eq (car __r) 'err))\n\
         \x20       __r\n\
         \x20       (let ((__e ({n}-from-str (car __r))))\n\
         \x20         (if (null __e) (cons 'err \"unknown {n} variant\") (cons __e (cdr __r)))))))\n\
         \x20 (def json-w-{n} ((__sb strbuf) (__v {n})) -> strbuf\n\
         \x20   (json-w-str __sb ({n}-to-str __v)))\n\
         \x20 (def json-r-{n} ((__jv JVal) (__path str)) -> any\n\
         \x20   (match __jv\n\
         \x20     ((JStr __s)\n\
         \x20      (let ((__e ({n}-from-str __s)))\n\
         \x20        (if (null __e)\n\
         \x20          (cons 'err (json-err-path __path \"unknown value for {n}\"))\n\
         \x20          (cons 'ok __e))))\n\
         \x20     (_ (cons 'err (json-err-path __path \"expected string for {n}\")))))\n"
    );
}

fn emit_record(
    out: &mut String,
    helpers: &mut String,
    seq: &mut usize,
    add_exp: &mut impl FnMut(String),
    rec: &RecordIr,
    se_map: &BTreeMap<&str, &StringEnumIr>,
) {
    let n = &rec.name;
    add_exp(n.clone());
    add_exp(format!("make-{n}"));
    for f in &rec.fields {
        let kf = alien_kebab(&f.name);
        add_exp(format!("{n}-{kf}"));
        add_exp(format!("{n}-with-{kf}"));
    }
    for suf in [
        format!("pv-w-{n}"),
        format!("pv-r-{n}"),
        format!("json-finite-{n}?"),
        format!("json-w-{n}"),
        format!("json-r-{n}"),
        format!("{n}-from-json"),
        format!("{n}-to-json"),
        format!("{n}-list-from-json"),
        format!("{n}-list-to-json"),
    ] {
        add_exp(suf);
    }

    // Struct definition.
    let _ = writeln!(out, "  (struct {n}");
    for f in &rec.fields {
        let kf = alien_kebab(&f.name);
        let _ = writeln!(out, "    ({kf} {})", alien_type_of(&f.ty));
    }
    out.push_str("  )\n");

    // PV writer.
    let _ = writeln!(
        out,
        "  (def pv-w-{n} ((__sb0 strbuf) (__rec {n})) -> strbuf\n    (let* ((__sb1 (pv-w-rec __sb0 {}))",
        rec.fields.len()
    );
    let mut cur_sb = "__sb1".to_owned();
    for (idx, f) in rec.fields.iter().enumerate() {
        let kf = alien_kebab(&f.name);
        let next_sb = format!("__sb{}", idx + 2);
        let expr = pv_write_expr(
            &f.ty,
            &cur_sb,
            &format!("({n}-{kf} __rec)"),
            helpers,
            seq,
            "  ",
        );
        let _ = writeln!(out, "           ({next_sb} {expr})");
        cur_sb = next_sb;
    }
    let _ = writeln!(out, "          )\n      {cur_sb}))");

    // PV reader.
    let _ = writeln!(
        out,
        "  (def pv-r-{n} ((__buf str) (__pos i64)) -> any\n\
         \x20   (let ((__rh (pv-r-rec __buf __pos)))\n\
         \x20     (if (or (and (pairp __rh) (eq (car __rh) 'err)) (not (= (car __rh) {})))\n\
         \x20       (cons 'err \"expected {n} record\")",
        rec.fields.len()
    );
    let mut indent = "        ".to_owned();
    let mut pos_var = "(cdr __rh)".to_owned();
    let mut field_vars = Vec::with_capacity(rec.fields.len());
    for (idx, f) in rec.fields.iter().enumerate() {
        let rv = format!("__rf{idx}");
        let fv = format!("(car {rv})");
        let rexpr = pv_read_expr(&f.ty, "__buf", &pos_var, helpers, seq, "  ");
        let _ = writeln!(out, "{indent}(let (({rv} {rexpr}))");
        let _ = writeln!(
            out,
            "{indent}  (if (and (pairp {rv}) (eq (car {rv}) 'err))\n{indent}    {rv}"
        );
        indent.push_str("    ");
        pos_var = format!("(cdr {rv})");
        field_vars.push(fv);
    }
    if field_vars.is_empty() {
        let _ = writeln!(out, "{indent}(cons (make-{n}) {pos_var})");
    } else {
        let _ = writeln!(
            out,
            "{indent}(cons (make-{n} {}) {pos_var})",
            field_vars.join(" ")
        );
    }
    for _ in 0..rec.fields.len() {
        out.push_str("))");
    }
    out.push_str(")))\n");

    // Finite-number check for strict JSON encoding.
    let mut fin_checks = Vec::new();
    for f in &rec.fields {
        let kf = alien_kebab(&f.name);
        if let Some(chk) = json_finite_expr(&f.ty, &format!("({n}-{kf} __rec)"), helpers, seq, "  ")
        {
            fin_checks.push(chk);
        }
    }
    let fin_body = if fin_checks.is_empty() {
        "t".to_owned()
    } else if fin_checks.len() == 1 {
        fin_checks.remove(0)
    } else {
        format!("(and {})", fin_checks.join(" "))
    };
    let _ = writeln!(
        out,
        "  (def json-finite-{n}? ((__rec {n})) -> bool\n    {fin_body})"
    );

    // JSON writer into strbuf.
    let _ = writeln!(
        out,
        "  (def json-w-{n} ((__sb0 strbuf) (__rec {n})) -> strbuf\n    (let* ((__sb1 (strbuf-push-byte! __sb0 123))"
    );
    let mut jsb = "__sb1".to_owned();
    let mut step = 2usize;
    for (idx, f) in rec.fields.iter().enumerate() {
        let kf = alien_kebab(&f.name);
        let pfx = if idx == 0 {
            format!("{}:", alien_str(&f.name))
        } else {
            format!(",{}:", alien_str(&f.name))
        };
        let sb_k = format!("__sb{step}");
        step += 1;
        let _ = writeln!(
            out,
            "           ({sb_k} (strbuf-push-str! {jsb} {}))",
            alien_str(&pfx)
        );
        let sb_v = format!("__sb{step}");
        step += 1;
        let wexpr = json_write_expr(
            &f.ty,
            &sb_k,
            &format!("({n}-{kf} __rec)"),
            helpers,
            seq,
            "  ",
        );
        let _ = writeln!(out, "           ({sb_v} {wexpr})");
        jsb = sb_v;
    }
    let _ = writeln!(out, "          )\n      (strbuf-push-byte! {jsb} 125)))");

    // JSON reader from JVal with RFC 6901 pointer paths and Contract defaults.
    let _ = writeln!(
        out,
        "  (def json-r-{n} ((__jv JVal) (__path str)) -> any\n\
         \x20   (match __jv\n\
         \x20     ((JObj __m)"
    );
    let mut jindent = "       ".to_owned();
    let mut jvars = Vec::with_capacity(rec.fields.len());
    for (idx, f) in rec.fields.iter().enumerate() {
        let key_lit = alien_str(&f.name);
        let esc_key = escape_rfc6901(&f.name);
        let child_path = format!("(cat __path {})", alien_str(&format!("/{esc_key}")));
        let rv = format!("__jr{idx}");
        let decode_present = json_read_expr(
            &f.ty,
            &format!("(map-get __m {key_lit})"),
            &child_path,
            helpers,
            seq,
            "  ",
        );
        let missing_expr = if let Some(def) = &f.default {
            format!("(cons 'ok {})", default_val_expr(def, &f.ty, se_map))
        } else if matches!(f.ty, TypeRef::Option(_)) {
            "(cons 'ok (None))".to_owned()
        } else {
            format!("(cons 'err (json-err-path {child_path} \"missing required field\"))")
        };
        let _ = writeln!(
            out,
            "{jindent}(let (({rv} (if (map-has __m {key_lit}) {decode_present} {missing_expr})))"
        );
        let _ = writeln!(
            out,
            "{jindent}  (if (eq (car {rv}) 'err)\n{jindent}    {rv}"
        );
        jindent.push_str("    ");
        jvars.push(format!("(cdr {rv})"));
    }
    if jvars.is_empty() {
        let _ = writeln!(out, "{jindent}(cons 'ok (make-{n}))");
    } else {
        let _ = writeln!(out, "{jindent}(cons 'ok (make-{n} {}))", jvars.join(" "));
    }
    for _ in 0..rec.fields.len() {
        out.push_str("))");
    }
    let _ = writeln!(
        out,
        ")\n      (_ (cons 'err (json-err-path __path \"expected object for {n}\")))))"
    );

    // Public JSON entry wrappers (`<Record>-from-json`, `<Record>-to-json`, list variants).
    let _ = writeln!(
        out,
        "  (def {n}-from-json ((__s str)) -> (Result {n} AppError)\n\
         \x20   (let ((__p (json-parse __s)))\n\
         \x20     (if (eq (car __p) 'err)\n\
         \x20       (Err (app-error \"E_JSON\" (cdr __p)))\n\
         \x20       (let ((__d (json-r-{n} (cdr __p) \"\")))\n\
         \x20         (if (eq (car __d) 'err)\n\
         \x20           (Err (app-error \"E_JSON\" (cdr __d)))\n\
         \x20           (Ok (cdr __d)))))))\n\
         \x20 (def {n}-to-json ((__rec {n})) -> (Result str AppError)\n\
         \x20   (if (not (json-finite-{n}? __rec))\n\
         \x20     (Err (app-error \"E_JSON\" \"non-finite number in {n}\"))\n\
         \x20     (Ok (strbuf-to-str (json-w-{n} (strbuf-new 64) __rec)))))\n\
         \x20 (def- {n}-list-jdec ((__xs (list JVal)) (__i i64) (__acc (list {n}))) -> any\n\
         \x20   (if (null __xs)\n\
         \x20     (cons 'ok (list-rev __acc))\n\
         \x20     (let ((__r (json-r-{n} (car __xs) (cat \"/\" (number-to-string __i)))))\n\
         \x20       (if (eq (car __r) 'err)\n\
         \x20         __r\n\
         \x20         ({n}-list-jdec (cdr __xs) (+ __i 1) (cons (cdr __r) __acc))))))\n\
         \x20 (def {n}-list-from-json ((__s str)) -> (Result (list {n}) AppError)\n\
         \x20   (let ((__p (json-parse __s)))\n\
         \x20     (if (eq (car __p) 'err)\n\
         \x20       (Err (app-error \"E_JSON\" (cdr __p)))\n\
         \x20       (match (cdr __p)\n\
         \x20         ((JArr __items)\n\
         \x20          (let ((__d ({n}-list-jdec __items 0 nil)))\n\
         \x20            (if (eq (car __d) 'err)\n\
         \x20              (Err (app-error \"E_JSON\" (cdr __d)))\n\
         \x20              (Ok (cdr __d)))))\n\
         \x20         (_ (Err (app-error \"E_JSON\" \"expected JSON array of {n}\")))))))\n\
         \x20 (def- {n}-list-fin? ((__xs (list {n}))) -> bool\n\
         \x20   (if (null __xs) t (if (json-finite-{n}? (car __xs)) ({n}-list-fin? (cdr __xs)) nil)))\n\
         \x20 (def- {n}-list-jw ((__sb strbuf) (__xs (list {n})) (__first bool)) -> strbuf\n\
         \x20   (if (null __xs)\n\
         \x20     (strbuf-push-byte! __sb 93)\n\
         \x20     (let ((__sb1 (if __first __sb (strbuf-push-byte! __sb 44))))\n\
         \x20       ({n}-list-jw (json-w-{n} __sb1 (car __xs)) (cdr __xs) nil))))\n\
         \x20 (def {n}-list-to-json ((__xs (list {n}))) -> (Result str AppError)\n\
         \x20   (if (not ({n}-list-fin? __xs))\n\
         \x20     (Err (app-error \"E_JSON\" \"non-finite number in {n} list\"))\n\
         \x20     (Ok (strbuf-to-str ({n}-list-jw (strbuf-push-byte! (strbuf-new 64) 91) __xs t)))))\n"
    );
}

fn emit_tagged_enum(
    out: &mut String,
    helpers: &mut String,
    seq: &mut usize,
    add_exp: &mut impl FnMut(String),
    te: &TaggedEnumIr,
    se_map: &BTreeMap<&str, &StringEnumIr>,
    rec_map: &BTreeMap<&str, &RecordIr>,
) {
    let n = &te.name;
    add_exp(n.clone());
    for v in &te.variants {
        add_exp(format!("{n}-{}", v.name));
    }
    for suf in [
        format!("pv-w-{n}"),
        format!("pv-r-{n}"),
        format!("json-finite-{n}?"),
        format!("json-w-{n}"),
        format!("json-r-{n}"),
        format!("{n}-from-json"),
        format!("{n}-to-json"),
    ] {
        add_exp(suf);
    }

    // ADT definition.
    let _ = writeln!(out, "  (data {n}");
    for v in &te.variants {
        if v.fields.is_empty() {
            let _ = writeln!(out, "    ({n}-{})", v.name);
        } else {
            let fields: Vec<String> = v
                .fields
                .iter()
                .map(|f| format!("({} {})", alien_kebab(&f.name), alien_type_of(&f.ty)))
                .collect();
            let _ = writeln!(out, "    ({n}-{} {})", v.name, fields.join(" "));
        }
    }
    out.push_str("  )\n");

    // PV writer (flattened Contract record: slot 0 = "$", slots 1..N = fields or zero values).
    let total = te.plan_field_types.len();
    let _ = writeln!(
        out,
        "  (def pv-w-{n} ((__sb0 strbuf) (__v {n})) -> strbuf\n\
         \x20   (let ((__sb1 (pv-w-rec __sb0 {total})))\n\
         \x20     (match __v"
    );
    for v in &te.variants {
        let pat_vars: Vec<String> = (0..v.fields.len()).map(|i| format!("__f{i}")).collect();
        let pat = if pat_vars.is_empty() {
            format!("({n}-{})", v.name)
        } else {
            format!("({n}-{} {})", v.name, pat_vars.join(" "))
        };
        let active: BTreeMap<usize, (&str, &TypeRef)> = v
            .fields
            .iter()
            .enumerate()
            .map(|(i, f)| (f.plan_index, (pat_vars[i].as_str(), &f.ty)))
            .collect();
        let _ = writeln!(
            out,
            "        ({pat}\n         (let* ((__s0 (pv-w-str __sb1 {}))",
            alien_str(&v.name)
        );
        let mut cur = "__s0".to_owned();
        for (slot, fty) in te.plan_field_types.iter().enumerate().skip(1) {
            let next = format!("__s{slot}");
            let expr = if let Some(&(var, aty)) = active.get(&slot) {
                pv_write_expr(aty, &cur, var, helpers, seq, "  ")
            } else {
                pv_write_zero_expr(fty, &cur, se_map, rec_map)
            };
            let _ = writeln!(out, "                ({next} {expr})");
            cur = next;
        }
        let _ = writeln!(out, "               )\n           {cur}))");
    }
    out.push_str("      )))\n");

    // PV reader.
    let _ = writeln!(
        out,
        "  (def pv-r-{n} ((__buf str) (__pos i64)) -> any\n\
         \x20   (let ((__rh (pv-r-rec __buf __pos)))\n\
         \x20     (if (or (and (pairp __rh) (eq (car __rh) 'err)) (not (= (car __rh) {total})))\n\
         \x20       (cons 'err \"expected {n} tagged record\")\n\
         \x20       (let ((__rt (pv-r-str __buf (cdr __rh))))\n\
         \x20         (if (and (pairp __rt) (eq (car __rt) 'err))\n\
         \x20           __rt\n\
         \x20           (cond"
    );
    for v in &te.variants {
        let active: BTreeMap<usize, (usize, &TypeRef)> = v
            .fields
            .iter()
            .enumerate()
            .map(|(i, f)| (f.plan_index, (i, &f.ty)))
            .collect();
        let _ = writeln!(
            out,
            "              ((equal (car __rt) {})",
            alien_str(&v.name)
        );
        let mut cur_pos = "(cdr __rt)".to_owned();
        let mut ind = "               ".to_owned();
        let mut captured: Vec<String> = vec![String::new(); v.fields.len()];
        for slot in 1..total {
            let rv = format!("__rs{slot}");
            let rexpr = if let Some(&(fi, aty)) = active.get(&slot) {
                captured[fi] = format!("(car {rv})");
                pv_read_expr(aty, "__buf", &cur_pos, helpers, seq, "  ")
            } else {
                format!("(pv-r-skip __buf {cur_pos} 0)")
            };
            let _ = writeln!(out, "{ind}(let (({rv} {rexpr}))");
            let _ = writeln!(
                out,
                "{ind}  (if (and (pairp {rv}) (eq (car {rv}) 'err)) {rv}"
            );
            ind.push_str("  ");
            cur_pos = format!("(cdr {rv})");
        }
        let ctor = if captured.is_empty() {
            format!("({n}-{})", v.name)
        } else {
            format!("({n}-{} {})", v.name, captured.join(" "))
        };
        let _ = writeln!(out, "{ind}(cons {ctor} {cur_pos})");
        for _ in 1..total {
            out.push_str("))");
        }
        out.push_str(")\n");
    }
    out.push_str("              (t (cons 'err \"unknown variant for ");
    out.push_str(n);
    out.push_str("\"))))))))\n");

    // Finite-number check for tagged enum.
    let _ = writeln!(
        out,
        "  (def json-finite-{n}? ((__v {n})) -> bool\n    (match __v"
    );
    for v in &te.variants {
        let pat_vars: Vec<String> = (0..v.fields.len()).map(|i| format!("__f{i}")).collect();
        let pat = if pat_vars.is_empty() {
            format!("({n}-{})", v.name)
        } else {
            format!("({n}-{} {})", v.name, pat_vars.join(" "))
        };
        let mut checks = Vec::new();
        for (i, f) in v.fields.iter().enumerate() {
            if let Some(c) = json_finite_expr(&f.ty, &pat_vars[i], helpers, seq, "  ") {
                checks.push(c);
            }
        }
        let expr = if checks.is_empty() {
            "t".to_owned()
        } else if checks.len() == 1 {
            checks.remove(0)
        } else {
            format!("(and {})", checks.join(" "))
        };
        let _ = writeln!(out, "      ({pat} {expr})");
    }
    out.push_str("    ))\n");

    // JSON writer (`{"$":"Variant","field":...}`).
    let _ = writeln!(
        out,
        "  (def json-w-{n} ((__sb0 strbuf) (__v {n})) -> strbuf\n    (match __v"
    );
    for v in &te.variants {
        let pat_vars: Vec<String> = (0..v.fields.len()).map(|i| format!("__f{i}")).collect();
        let pat = if pat_vars.is_empty() {
            format!("({n}-{})", v.name)
        } else {
            format!("({n}-{} {})", v.name, pat_vars.join(" "))
        };
        let hdr = format!("{{\"$\":{}", alien_str(&v.name));
        let _ = writeln!(
            out,
            "      ({pat}\n       (let* ((__s0 (strbuf-push-str! __sb0 {}))",
            alien_str(&hdr)
        );
        let mut cur = "__s0".to_owned();
        let mut step = 1usize;
        for (i, f) in v.fields.iter().enumerate() {
            let k = format!(",{}:", alien_str(&f.name));
            let sk = format!("__s{step}");
            step += 1;
            let _ = writeln!(
                out,
                "              ({sk} (strbuf-push-str! {cur} {}))",
                alien_str(&k)
            );
            let sv = format!("__s{step}");
            step += 1;
            let wexpr = json_write_expr(&f.ty, &sk, &pat_vars[i], helpers, seq, "  ");
            let _ = writeln!(out, "              ({sv} {wexpr})");
            cur = sv;
        }
        let _ = writeln!(
            out,
            "             )\n         (strbuf-push-byte! {cur} 125)))"
        );
    }
    out.push_str("    ))\n");

    // JSON reader (`{"$": "Variant", ...}`).
    let _ = writeln!(
        out,
        "  (def json-r-{n} ((__jv JVal) (__path str)) -> any\n\
         \x20   (match __jv\n\
         \x20     ((JObj __m)\n\
         \x20      (if (not (map-has __m \"$\"))\n\
         \x20        (cons 'err (json-err-path (cat __path \"/$\") \"missing variant tag\"))\n\
         \x20        (match (map-get __m \"$\")\n\
         \x20          ((JStr __tag)\n\
         \x20           (cond"
    );
    for v in &te.variants {
        let _ = writeln!(out, "             ((equal __tag {})", alien_str(&v.name));
        let mut ind = "              ".to_owned();
        let mut jvars = Vec::with_capacity(v.fields.len());
        for (fi, f) in v.fields.iter().enumerate() {
            let key_lit = alien_str(&f.name);
            let esc = escape_rfc6901(&f.name);
            let cpath = format!("(cat __path {})", alien_str(&format!("/{esc}")));
            let rv = format!("__jf{fi}");
            let dec = json_read_expr(
                &f.ty,
                &format!("(map-get __m {key_lit})"),
                &cpath,
                helpers,
                seq,
                "  ",
            );
            let miss = if matches!(f.ty, TypeRef::Option(_)) {
                "(cons 'ok (None))".to_owned()
            } else {
                format!("(cons 'err (json-err-path {cpath} \"missing required field\"))")
            };
            let _ = writeln!(
                out,
                "{ind}(let (({rv} (if (map-has __m {key_lit}) {dec} {miss})))"
            );
            let _ = writeln!(out, "{ind}  (if (eq (car {rv}) 'err) {rv}");
            ind.push_str("  ");
            jvars.push(format!("(cdr {rv})"));
        }
        let ctor = if jvars.is_empty() {
            format!("({n}-{})", v.name)
        } else {
            format!("({n}-{} {})", v.name, jvars.join(" "))
        };
        let _ = writeln!(out, "{ind}(cons 'ok {ctor})");
        for _ in 0..v.fields.len() {
            out.push_str("))");
        }
        out.push_str(")\n");
    }
    let _ = writeln!(
        out,
        "             (t (cons 'err (json-err-path (cat __path \"/$\") \"unexpected variant for {n}\")))))\n\
         \x20          (_ (cons 'err (json-err-path (cat __path \"/$\") \"expected string tag\"))))))\n\
         \x20     (_ (cons 'err (json-err-path __path \"expected object for {n}\")))))\n\
         \x20 (def {n}-from-json ((__s str)) -> (Result {n} AppError)\n\
         \x20   (let ((__p (json-parse __s)))\n\
         \x20     (if (eq (car __p) 'err)\n\
         \x20       (Err (app-error \"E_JSON\" (cdr __p)))\n\
         \x20       (let ((__d (json-r-{n} (cdr __p) \"\")))\n\
         \x20         (if (eq (car __d) 'err)\n\
         \x20           (Err (app-error \"E_JSON\" (cdr __d)))\n\
         \x20           (Ok (cdr __d)))))))\n\
         \x20 (def {n}-to-json ((__v {n})) -> (Result str AppError)\n\
         \x20   (if (not (json-finite-{n}? __v))\n\
         \x20     (Err (app-error \"E_JSON\" \"non-finite number in {n}\"))\n\
         \x20     (Ok (strbuf-to-str (json-w-{n} (strbuf-new 64) __v)))))\n"
    );
}

pub(crate) fn pv_write_expr(
    ty: &TypeRef,
    sb: &str,
    val: &str,
    helpers: &mut String,
    seq: &mut usize,
    indent: &str,
) -> String {
    match ty {
        TypeRef::Number => format!("(pv-w-num {sb} {val})"),
        TypeRef::Bool => format!("(pv-w-bool {sb} {val})"),
        TypeRef::String | TypeRef::InlineStringEnum(_) => format!("(pv-w-str {sb} {val})"),
        TypeRef::Unit => format!("(let ((__u {val})) (pv-w-unit {sb}))"),
        TypeRef::StringEnum(n) | TypeRef::Record(n) | TypeRef::TaggedEnum(n) => {
            format!("(pv-w-{n} {sb} {val})")
        }
        TypeRef::Option(inner) => {
            *seq += 1;
            let ov = format!("__ov{}", *seq);
            let w_some = pv_write_expr(
                inner,
                &format!("(pv-w-some {sb})"),
                &ov,
                helpers,
                seq,
                indent,
            );
            format!("(match {val} ((None) (pv-w-none {sb})) ((Some {ov}) {w_some}))")
        }
        TypeRef::List(inner) => {
            *seq += 1;
            let id = *seq;
            let hname = format!("__pv-w-list-{id}");
            let lty = alien_type_of(ty);
            let w_elem = pv_write_expr(inner, "__ls", "(car __lp)", helpers, seq, indent);
            let _ = writeln!(
                helpers,
                "{indent}(def- {hname}-loop ((__ls strbuf) (__lp {lty})) -> strbuf\n\
                 {indent}  (if (null __lp) __ls ({hname}-loop {w_elem} (cdr __lp))))\n\
                 {indent}(def- {hname} ((__ls strbuf) (__lv {lty})) -> strbuf\n\
                 {indent}  ({hname}-loop (pv-w-list __ls (len __lv)) __lv))\n"
            );
            format!("({hname} {sb} {val})")
        }
    }
}

fn pv_write_zero_expr(
    ty: &TypeRef,
    sb: &str,
    se_map: &BTreeMap<&str, &StringEnumIr>,
    rec_map: &BTreeMap<&str, &RecordIr>,
) -> String {
    match ty {
        TypeRef::Number => format!("(pv-w-num {sb} 0.0)"),
        TypeRef::Bool => format!("(pv-w-bool {sb} nil)"),
        TypeRef::String => format!("(pv-w-str {sb} \"\")"),
        TypeRef::InlineStringEnum(vals) => {
            format!(
                "(pv-w-str {sb} {})",
                alien_str(vals.first().map_or("", String::as_str))
            )
        }
        TypeRef::Unit => format!("(pv-w-unit {sb})"),
        TypeRef::Option(_) => format!("(pv-w-none {sb})"),
        TypeRef::List(_) => format!("(pv-w-list {sb} 0)"),
        TypeRef::StringEnum(n) => {
            let def = se_map
                .get(n.as_str())
                .and_then(|s| s.values.get(s.default_index).or(s.values.first()))
                .map_or("", String::as_str);
            format!("(pv-w-str {sb} {})", alien_str(def))
        }
        TypeRef::Record(n) => {
            if let Some(rec) = rec_map.get(n.as_str()) {
                let mut expr = format!("(pv-w-rec {sb} {})", rec.fields.len());
                for f in &rec.fields {
                    expr = pv_write_zero_expr(&f.ty, &expr, se_map, rec_map);
                }
                expr
            } else {
                format!("(pv-w-unit {sb})")
            }
        }
        TypeRef::TaggedEnum(_) => format!("(pv-w-unit {sb})"),
    }
}

pub(crate) fn pv_read_expr(
    ty: &TypeRef,
    buf: &str,
    pos: &str,
    helpers: &mut String,
    seq: &mut usize,
    indent: &str,
) -> String {
    match ty {
        TypeRef::Number => format!("(pv-r-num {buf} {pos})"),
        TypeRef::Bool => format!("(pv-r-bool {buf} {pos})"),
        TypeRef::String => format!("(pv-r-str {buf} {pos})"),
        TypeRef::InlineStringEnum(vals) => {
            *seq += 1;
            let rv = format!("__is{}", *seq);
            let checks: Vec<String> = vals
                .iter()
                .map(|v| format!("(equal (car {rv}) {})", alien_str(v)))
                .collect();
            format!(
                "(let (({rv} (pv-r-str {buf} {pos})))\n\
                 \x20 (if (and (pairp {rv}) (eq (car {rv}) 'err)) {rv}\n\
                 \x20   (if (or {}) {rv} (cons 'err \"invalid string enum\"))))",
                checks.join(" ")
            )
        }
        TypeRef::Unit => format!("(pv-r-unit {buf} {pos})"),
        TypeRef::StringEnum(n) | TypeRef::Record(n) | TypeRef::TaggedEnum(n) => {
            format!("(pv-r-{n} {buf} {pos})")
        }
        TypeRef::Option(inner) => {
            *seq += 1;
            let id = *seq;
            let ro = format!("__ro{id}");
            let ri = format!("__ri{id}");
            let r_in = pv_read_expr(inner, buf, &format!("(cdr {ro})"), helpers, seq, indent);
            format!(
                "(let (({ro} (pv-r-opt {buf} {pos})))\n\
                 \x20 (if (and (pairp {ro}) (eq (car {ro}) 'err)) {ro}\n\
                 \x20   (if (not (car {ro})) (cons (None) (cdr {ro}))\n\
                 \x20     (let (({ri} {r_in}))\n\
                 \x20       (if (and (pairp {ri}) (eq (car {ri}) 'err)) {ri} (cons (Some (car {ri})) (cdr {ri})))))))"
            )
        }
        TypeRef::List(inner) => {
            *seq += 1;
            let id = *seq;
            let hname = format!("__pv-r-list-{id}");
            let lty = alien_type_of(ty);
            let r_elem = pv_read_expr(inner, "__b", "__p", helpers, seq, indent);
            let _ = writeln!(
                helpers,
                "{indent}(def- {hname}-loop ((__b str) (__p i64) (__rem i64) (__acc {lty})) -> any\n\
                 {indent}  (if (<= __rem 0) (cons (list-rev __acc) __p)\n\
                 {indent}    (let ((__re {r_elem}))\n\
                 {indent}      (if (and (pairp __re) (eq (car __re) 'err)) __re\n\
                 {indent}        ({hname}-loop __b (cdr __re) (- __rem 1) (cons (car __re) __acc))))))\n\
                 {indent}(def- {hname} ((__b str) (__p i64)) -> any\n\
                 {indent}  (let ((__rl (pv-r-list __b __p)))\n\
                 {indent}    (if (and (pairp __rl) (eq (car __rl) 'err)) __rl\n\
                 {indent}      ({hname}-loop __b (cdr __rl) (car __rl) nil))))\n"
            );
            format!("({hname} {buf} {pos})")
        }
    }
}

fn json_finite_expr(
    ty: &TypeRef,
    val: &str,
    helpers: &mut String,
    seq: &mut usize,
    indent: &str,
) -> Option<String> {
    match ty {
        TypeRef::Number => Some(format!("(json-check-f64 {val})")),
        TypeRef::Bool
        | TypeRef::String
        | TypeRef::InlineStringEnum(_)
        | TypeRef::Unit
        | TypeRef::StringEnum(_) => None,
        TypeRef::Record(n) | TypeRef::TaggedEnum(n) => Some(format!("(json-finite-{n}? {val})")),
        TypeRef::Option(inner) => {
            *seq += 1;
            let v = format!("__fo{}", *seq);
            let inner_chk = json_finite_expr(inner, &v, helpers, seq, indent)?;
            Some(format!("(match {val} ((None) t) ((Some {v}) {inner_chk}))"))
        }
        TypeRef::List(inner) => {
            *seq += 1;
            let id = *seq;
            let hname = format!("__json-fin-list-{id}");
            let lty = alien_type_of(ty);
            let inner_chk = json_finite_expr(inner, "(car __xs)", helpers, seq, indent)?;
            let _ = writeln!(
                helpers,
                "{indent}(def- {hname} ((__xs {lty})) -> bool\n\
                 {indent}  (if (null __xs) t (if {inner_chk} ({hname} (cdr __xs)) nil)))\n"
            );
            Some(format!("({hname} {val})"))
        }
    }
}

fn json_write_expr(
    ty: &TypeRef,
    sb: &str,
    val: &str,
    helpers: &mut String,
    seq: &mut usize,
    indent: &str,
) -> String {
    match ty {
        TypeRef::Number => format!("(json-w-f64 {sb} {val})"),
        TypeRef::Bool => format!("(json-w-bool {sb} {val})"),
        TypeRef::String | TypeRef::InlineStringEnum(_) => format!("(json-w-str {sb} {val})"),
        TypeRef::Unit => format!("(let ((__u {val})) (json-w-null {sb}))"),
        TypeRef::StringEnum(n) | TypeRef::Record(n) | TypeRef::TaggedEnum(n) => {
            format!("(json-w-{n} {sb} {val})")
        }
        TypeRef::Option(inner) => {
            *seq += 1;
            let ov = format!("__jo{}", *seq);
            let w_in = json_write_expr(inner, sb, &ov, helpers, seq, indent);
            format!("(match {val} ((None) (json-w-null {sb})) ((Some {ov}) {w_in}))")
        }
        TypeRef::List(inner) => {
            *seq += 1;
            let id = *seq;
            let hname = format!("__json-w-list-{id}");
            let lty = alien_type_of(ty);
            let w_elem = json_write_expr(inner, "__ls1", "(car __xs)", helpers, seq, indent);
            let _ = writeln!(
                helpers,
                "{indent}(def- {hname}-loop ((__ls strbuf) (__xs {lty}) (__first bool)) -> strbuf\n\
                 {indent}  (if (null __xs) (strbuf-push-byte! __ls 93)\n\
                 {indent}    (let ((__ls1 (if __first __ls (strbuf-push-byte! __ls 44))))\n\
                 {indent}      ({hname}-loop {w_elem} (cdr __xs) nil))))\n\
                 {indent}(def- {hname} ((__ls strbuf) (__xs {lty})) -> strbuf\n\
                 {indent}  ({hname}-loop (strbuf-push-byte! __ls 91) __xs t))\n"
            );
            format!("({hname} {sb} {val})")
        }
    }
}

fn json_read_expr(
    ty: &TypeRef,
    jv: &str,
    path: &str,
    helpers: &mut String,
    seq: &mut usize,
    indent: &str,
) -> String {
    match ty {
        TypeRef::Number => format!(
            "(match {jv} ((JNum __n) (cons 'ok __n)) (_ (cons 'err (json-err-path {path} \"expected number\"))))"
        ),
        TypeRef::Bool => format!(
            "(match {jv} ((JBool __b) (cons 'ok __b)) (_ (cons 'err (json-err-path {path} \"expected bool\"))))"
        ),
        TypeRef::String => format!(
            "(match {jv} ((JStr __s) (cons 'ok __s)) (_ (cons 'err (json-err-path {path} \"expected string\"))))"
        ),
        TypeRef::InlineStringEnum(vals) => {
            let checks: Vec<String> = vals
                .iter()
                .map(|v| format!("(equal __s {})", alien_str(v)))
                .collect();
            format!(
                "(match {jv}\n\
                 \x20 ((JStr __s) (if (or {}) (cons 'ok __s) (cons 'err (json-err-path {path} \"unexpected enum string\"))))\n\
                 \x20 (_ (cons 'err (json-err-path {path} \"expected string\"))))",
                checks.join(" ")
            )
        }
        TypeRef::Unit => format!(
            "(match {jv} ((JNull) (cons 'ok nil)) (_ (cons 'err (json-err-path {path} \"expected null\"))))"
        ),
        TypeRef::StringEnum(n) | TypeRef::Record(n) | TypeRef::TaggedEnum(n) => {
            format!("(json-r-{n} {jv} {path})")
        }
        TypeRef::Option(inner) => {
            *seq += 1;
            let id = *seq;
            let vv = format!("__jov{id}");
            let rd = format!("__jod{id}");
            let r_in = json_read_expr(inner, &vv, path, helpers, seq, indent);
            format!(
                "(let (({vv} {jv}))\n\
                 \x20 (match {vv}\n\
                 \x20   ((JNull) (cons 'ok (None)))\n\
                 \x20   (_ (let (({rd} {r_in}))\n\
                 \x20        (if (eq (car {rd}) 'err) {rd} (cons 'ok (Some (cdr {rd}))))))))"
            )
        }
        TypeRef::List(inner) => {
            *seq += 1;
            let id = *seq;
            let hname = format!("__json-r-list-{id}");
            let lty = alien_type_of(ty);
            let r_elem = json_read_expr(
                inner,
                "(car __xs)",
                "(cat __base \"/\" (number-to-string __idx))",
                helpers,
                seq,
                indent,
            );
            let _ = writeln!(
                helpers,
                "{indent}(def- {hname}-loop ((__xs (list JVal)) (__base str) (__idx i64) (__acc {lty})) -> any\n\
                 {indent}  (if (null __xs) (cons 'ok (list-rev __acc))\n\
                 {indent}    (let ((__er {r_elem}))\n\
                 {indent}      (if (eq (car __er) 'err) __er\n\
                 {indent}        ({hname}-loop (cdr __xs) __base (+ __idx 1) (cons (cdr __er) __acc))))))\n\
                 {indent}(def- {hname} ((__jv JVal) (__base str)) -> any\n\
                 {indent}  (match __jv\n\
                 {indent}    ((JArr __items) ({hname}-loop __items __base 0 nil))\n\
                 {indent}    (_ (cons 'err (json-err-path __base \"expected array\")))))\n"
            );
            format!("({hname} {jv} {path})")
        }
    }
}

fn default_val_expr(
    def: &DefaultVal,
    ty: &TypeRef,
    se_map: &BTreeMap<&str, &StringEnumIr>,
) -> String {
    match def {
        DefaultVal::Bool(b) => if *b { "t" } else { "nil" }.into(),
        DefaultVal::Number(n) => alien_f64(*n),
        DefaultVal::String(s) => alien_str(s),
        DefaultVal::StringEnum { enum_name, value } => {
            if let Some(se) = se_map.get(enum_name.as_str()) {
                let canon_name = se.alias_of.as_deref().unwrap_or(se.name.as_str());
                if let Some(cse) = se_map.get(canon_name) {
                    let variants = enum_variant_names(cse);
                    if let Some(pos) = cse.values.iter().position(|v| v == value) {
                        return format!("({})", variants[pos]);
                    }
                }
            }
            format!("({enum_name}-default)")
        }
        DefaultVal::EmptyList => "nil".into(),
        DefaultVal::None => "(None)".into(),
        DefaultVal::Some(inner) => {
            let inner_ty = match ty {
                TypeRef::Option(t) => t.as_ref(),
                other => other,
            };
            format!("(Some {})", default_val_expr(inner, inner_ty, se_map))
        }
    }
}

fn escape_rfc6901(seg: &str) -> String {
    seg.replace('~', "~0").replace('/', "~1")
}
