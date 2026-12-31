//! Typed Alien (`exact_packages.aln`) bindings generated from the shipped device package
//! declarations in `modules/registry/declarations/*.json`, emitting code ONLY for packages that
//! the app uses (LLP 1279 step 6c, P9, P11).

use crate::codegen_alien::alien_str;
use crate::codegen_packages::{
    contract_only_option, map_snake_member_to_declared, parse_package, ParsedPackage, PkgField,
    WireType, PACKAGE_DECLARATIONS,
};
use crate::direct_alien::alien_kebab;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

fn pascal_slug(slug: &str) -> String {
    let mut out = String::new();
    for part in slug.split('-') {
        let mut chars = part.chars();
        if let Some(c) = chars.next() {
            out.push(c.to_ascii_uppercase());
            out.push_str(chars.as_str());
        }
    }
    out
}

fn is_alien_tok_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')
}

/// Scans stripped Alien source code for `pkg-<slug>-<member>` references so Contract & host
/// builds discover and link only the `@exact/*` packages `app.aln` actually uses (P9).
pub(crate) fn scan_alien_exact_packages(code: &str, out: &mut BTreeMap<String, BTreeSet<String>>) {
    let lower = code.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let needle = "pkg-";
    let mut pos = 0usize;
    while let Some(rel) = lower[pos..].find(needle) {
        let hit = pos + rel;
        if hit > 0 && is_alien_tok_char(bytes[hit - 1]) {
            pos = hit + needle.len();
            continue;
        }
        let after = hit + needle.len();
        let mut end = after;
        while end < bytes.len() && is_alien_tok_char(bytes[end]) {
            end += 1;
        }
        let full = &lower[after..end];
        // Skip generic runtime helpers (`pkg-call`, `pkg-subscribe`, `pkg-sub-next`, `pkg-unsubscribe`).
        if !matches!(full, "call" | "subscribe" | "sub-next" | "unsubscribe") {
            let mut best: Option<(&'static str, &str)> = None;
            for &(pkg, slug, _) in PACKAGE_DECLARATIONS {
                if let Some(rem) = full.strip_prefix(slug) {
                    if let Some(member_kebab) = rem.strip_prefix('-') {
                        let member_kebab =
                            member_kebab.strip_suffix("-next").unwrap_or(member_kebab);
                        if best.is_none_or(|(_, b_rem)| member_kebab.len() < b_rem.len()) {
                            best = Some((pkg, member_kebab));
                        }
                    }
                }
            }
            if let Some((pkg, member_kebab)) = best {
                let set = out.entry(pkg.to_owned()).or_default();
                let snake = member_kebab.replace('-', "_");
                if let Some(decl) = map_snake_member_to_declared(pkg, &snake) {
                    set.insert(decl);
                }
            }
        }
        pos = end.max(after);
    }
}

fn alien_pkg_type(ty: &WireType, pkg_pfx: &str, enums: &BTreeMap<String, Vec<String>>) -> String {
    match ty {
        WireType::Unit => "any".into(),
        WireType::Bool => "bool".into(),
        WireType::Number => "f64".into(),
        WireType::String | WireType::Bytes => "str".into(),
        WireType::Named(n) => {
            if enums.contains_key(n) {
                "str".into()
            } else {
                format!("{pkg_pfx}-{n}")
            }
        }
        WireType::Option(inner) => format!("(Opt {})", alien_pkg_type(inner, pkg_pfx, enums)),
        WireType::List(inner) => format!("(list {})", alien_pkg_type(inner, pkg_pfx, enums)),
    }
}

fn encode_pv_expr(
    ty: &WireType,
    val: &str,
    pkg_pfx: &str,
    enums: &BTreeMap<String, Vec<String>>,
    helpers: &mut String,
    seq: &mut usize,
) -> String {
    match ty {
        WireType::Unit => format!("(let ((__u {val})) (cons (PvUnit) __vs))"),
        WireType::Bool => format!("(cons (PvBool {val}) __vs)"),
        WireType::Number => format!("(cons (PvNum {val}) __vs)"),
        WireType::String => format!("(cons (PvText {val}) __vs)"),
        WireType::Bytes => format!("(__pkg-enc-bytes {val} __vs)"),
        WireType::Named(n) => {
            if enums.contains_key(n) {
                format!("(cons (PvText {val}) __vs)")
            } else {
                format!("(__pkg-w-{pkg_pfx}-{n} {val} __vs)")
            }
        }
        WireType::Option(inner) => {
            *seq += 1;
            let ov = format!("__po{}", *seq);
            let inner_enc = encode_pv_expr(inner, &ov, pkg_pfx, enums, helpers, seq);
            format!(
                "(match {val} ((None) (cons (PvNone) __vs)) ((Some {ov}) (let ((__r {inner_enc})) (cons (PvSome (car __r)) (cdr __r)))))"
            )
        }
        WireType::List(inner) => {
            *seq += 1;
            let id = *seq;
            let hname = format!("__pkg-w-list-{id}");
            let lty = alien_pkg_type(ty, pkg_pfx, enums);
            let elem_enc = encode_pv_expr(inner, "(car __xs)", pkg_pfx, enums, helpers, seq);
            let _ = writeln!(
                helpers,
                "  (def- {hname}-loop ((__xs {lty}) (__vs (list str)) (__acc (list PvVal))) -> (pair PvVal (list str))\n\
                 \x20   (if (null __xs)\n\
                 \x20     (cons (PvList (pv-list-rev __acc)) __vs)\n\
                 \x20     (let ((__er {elem_enc}))\n\
                 \x20       ({hname}-loop (cdr __xs) (cdr __er) (cons (car __er) __acc)))))\n"
            );
            format!("({hname}-loop {val} __vs nil)")
        }
    }
}

fn decode_pv_expr(
    ty: &WireType,
    val: &str,
    pkg_pfx: &str,
    enums: &BTreeMap<String, Vec<String>>,
    helpers: &mut String,
    seq: &mut usize,
) -> String {
    match ty {
        WireType::Unit => format!("(let ((__u {val})) (cons 'ok nil))"),
        WireType::Bool => {
            format!("(match {val} ((PvBool __b) (cons 'ok __b)) (_ (cons 'err \"expected bool\")))")
        }
        WireType::Number => format!(
            "(match {val} ((PvNum __n) (cons 'ok __n)) (_ (cons 'err \"expected number\")))"
        ),
        WireType::String => format!(
            "(match {val} ((PvText __s) (cons 'ok __s)) (_ (cons 'err \"expected string\")))"
        ),
        WireType::Bytes => format!("(__pkg-dec-bytes {val} __vs)"),
        WireType::Named(n) => {
            if enums.contains_key(n) {
                format!("(match {val} ((PvText __s) (cons 'ok __s)) (_ (cons 'err \"expected enum string\")))")
            } else {
                format!("(__pkg-r-{pkg_pfx}-{n} {val} __vs)")
            }
        }
        WireType::Option(inner) => {
            *seq += 1;
            let iv = format!("__pi{}", *seq);
            let rd = format!("__pd{}", *seq);
            let inner_dec = decode_pv_expr(inner, &iv, pkg_pfx, enums, helpers, seq);
            format!(
                "(match {val}\n\
                 \x20 ((PvNone) (cons 'ok (None)))\n\
                 \x20 ((PvSome {iv}) (let (({rd} {inner_dec})) (if (eq (car {rd}) 'err) {rd} (cons 'ok (Some (cdr {rd}))))))\n\
                 \x20 (_ (cons 'err \"expected option\")))"
            )
        }
        WireType::List(inner) => {
            *seq += 1;
            let id = *seq;
            let hname = format!("__pkg-r-list-{id}");
            let lty = alien_pkg_type(ty, pkg_pfx, enums);
            let elem_dec = decode_pv_expr(inner, "(car __xs)", pkg_pfx, enums, helpers, seq);
            let _ = writeln!(
                helpers,
                "  (def- {hname}-loop ((__xs (list PvVal)) (__vs (list str)) (__acc {lty})) -> any\n\
                 \x20   (if (null __xs)\n\
                 \x20     (cons 'ok (pv-list-rev __acc))\n\
                 \x20     (let ((__er {elem_dec}))\n\
                 \x20       (if (eq (car __er) 'err) __er ({hname}-loop (cdr __xs) __vs (cons (cdr __er) __acc))))))\n"
            );
            format!(
                "(match {val} ((PvList __items) ({hname}-loop __items __vs nil)) (_ (cons 'err \"expected list\")))"
            )
        }
    }
}

fn emit_shape_codecs(
    body: &mut String,
    helpers: &mut String,
    seq: &mut usize,
    add_exp: &mut impl FnMut(String),
    struct_name: &str,
    fields: &[PkgField],
    pkg_pfx: &str,
    enums: &BTreeMap<String, Vec<String>>,
    emit_reader: bool,
    emit_writer: bool,
) {
    add_exp(struct_name.to_owned());
    add_exp(format!("make-{struct_name}"));
    for f in fields {
        let kf = alien_kebab(&f.wire_name);
        add_exp(format!("{struct_name}-{kf}"));
        add_exp(format!("{struct_name}-with-{kf}"));
    }

    if fields.is_empty() {
        let _ = writeln!(body, "  (struct {struct_name} (unused bool))");
    } else {
        let _ = writeln!(body, "  (struct {struct_name}");
        for f in fields {
            let kf = alien_kebab(&f.wire_name);
            let _ = writeln!(body, "    ({kf} {})", alien_pkg_type(&f.ty, pkg_pfx, enums));
        }
        body.push_str("  )\n");
    }

    if emit_writer {
        if fields.is_empty() {
            let _ = writeln!(
                body,
                "  (def- __pkg-w-{struct_name} ((__rec {struct_name}) (__vs (list str))) -> (pair PvVal (list str))\n\
                 \x20   (let ((__u __rec)) (cons (PvRec nil) __vs)))\n"
            );
        } else {
            let _ = writeln!(
                body,
                "  (def- __pkg-w-{struct_name} ((__rec {struct_name}) (__vs0 (list str))) -> (pair PvVal (list str))\n    (let* ("
            );
            let mut cur_vs = "__vs0".to_owned();
            let mut fvals = Vec::with_capacity(fields.len());
            for (i, f) in fields.iter().enumerate() {
                let kf = alien_kebab(&f.wire_name);
                let rv = format!("__pr{i}");
                let nv = format!("__vs{}", i + 1);
                let expr = encode_pv_expr(
                    &f.ty,
                    &format!("({struct_name}-{kf} __rec)"),
                    pkg_pfx,
                    enums,
                    helpers,
                    seq,
                )
                .replace("__vs", &cur_vs);
                let _ = writeln!(body, "           ({rv} {expr})");
                let _ = writeln!(body, "           ({nv} (cdr {rv}))");
                fvals.push(format!("(car {rv})"));
                cur_vs = nv;
            }
            let _ = writeln!(
                body,
                "          )\n      (cons (PvRec (list {})) {cur_vs})))\n",
                fvals.join(" ")
            );
        }
    }

    if emit_reader {
        if fields.is_empty() {
            let _ = writeln!(
                body,
                "  (def- __pkg-r-{struct_name} ((__v PvVal) (__vs (list str))) -> any\n\
                 \x20   (let ((__u __v) (__u2 __vs)) (cons 'ok (make-{struct_name} nil))))\n"
            );
        } else {
            let _ = writeln!(
                body,
                "  (def- __pkg-r-{struct_name} ((__v PvVal) (__vs (list str))) -> any\n\
                 \x20   (match __v\n\
                 \x20     ((PvRec __fs)\n\
                 \x20      (if (not (= (len __fs) {}))\n\
                 \x20        (cons 'err \"wrong field count for {struct_name}\")",
                fields.len()
            );
            let mut ind = "         ".to_owned();
            let mut fvars = Vec::with_capacity(fields.len());
            for (i, f) in fields.iter().enumerate() {
                let lv = format!("__fl{i}");
                let dv = format!("__fd{i}");
                let prev_list = if i == 0 {
                    "__fs".to_owned()
                } else {
                    format!("(cdr __fl{})", i - 1)
                };
                let dec =
                    decode_pv_expr(&f.ty, &format!("(car {lv})"), pkg_pfx, enums, helpers, seq);
                let _ = writeln!(body, "{ind}(let* (({lv} {prev_list}) ({dv} {dec}))");
                let _ = writeln!(body, "{ind}  (if (eq (car {dv}) 'err) {dv}");
                ind.push_str("    ");
                fvars.push(format!("(cdr {dv})"));
            }
            let _ = writeln!(
                body,
                "{ind}(cons 'ok (make-{struct_name} {}))",
                fvars.join(" ")
            );
            for _ in 0..fields.len() {
                body.push_str("))");
            }
            let _ = writeln!(
                body,
                "))\n      (_ (cons 'err \"expected record for {struct_name}\"))))\n"
            );
        }
    }
}

fn emit_alien_package(
    body: &mut String,
    helpers: &mut String,
    seq: &mut usize,
    add_exp: &mut impl FnMut(String),
    pkg: &ParsedPackage,
) {
    let pfx = pascal_slug(&pkg.slug);
    let _ = writeln!(body, "  ;; --- Package {} ---", pkg.package_id);

    // 1. Shapes (emitted in declaration order; structs + PV encoders/decoders).
    for (shape_name, fields) in &pkg.shapes {
        let sname = format!("{pfx}-{shape_name}");
        emit_shape_codecs(
            body, helpers, seq, add_exp, &sname, fields, &pfx, &pkg.enums, true, true,
        );
    }

    // 2. Operations (`pkg-<slug>-<op-kebab>`).
    for op in &pkg.operations {
        let op_kebab = alien_kebab(&op.wire_name);
        let fn_name = format!("pkg-{}-{op_kebab}", pkg.slug);
        add_exp(fn_name.clone());

        let visible_opts: Vec<PkgField> = op
            .options
            .iter()
            .filter(|f| !contract_only_option(&pkg.package_id, &f.wire_name))
            .cloned()
            .collect();

        let dec_ret = decode_pv_expr(
            &op.result,
            "(PkgReply-value __rep)",
            &pfx,
            &pkg.enums,
            helpers,
            seq,
        )
        .replace("__vs", "(PkgReply-views __rep)");

        if visible_opts.is_empty() {
            let args_expr = if op.options.is_empty() {
                "(PvList nil)".to_owned()
            } else {
                let nones = vec!["(PvNone)"; op.options.len()].join(" ");
                format!("(PvList (list (PvRec (list {nones}))))")
            };
            let dec_body = if matches!(op.result, WireType::Unit) {
                "(task-ok (Ok nil))".to_owned()
            } else {
                format!(
                    "(let ((__d {dec_ret}))\n\
                     \x20           (if (eq (car __d) 'err)\n\
                     \x20             (task-ok (Err (app-error \"E_DECODE\" (__pkg-err-msg (cdr __d)))))\n\
                     \x20             (task-ok (Ok (cdr __d)))))"
                )
            };
            let _ = writeln!(
                body,
                "  (def {fn_name} () -> Task\n\
                 \x20   (task-bind (pkg-call {} {} {args_expr} nil)\n\
                 \x20     (lambda (__rep)\n\
                 \x20       (if (not (PkgReply-ok __rep))\n\
                 \x20         (task-ok (Err (app-error (PkgReply-code __rep) (PkgReply-message __rep))))\n\
                 \x20         {dec_body}))))\n",
                alien_str(&pkg.package_id),
                alien_str(&op.wire_name),
            );
        } else {
            let mut op_pascal = String::new();
            let mut cs = op.wire_name.chars();
            if let Some(c) = cs.next() {
                op_pascal.push(c.to_ascii_uppercase());
                op_pascal.push_str(cs.as_str());
            }
            let opts_struct = format!("{pfx}-{op_pascal}Opts");
            emit_shape_codecs(
                body,
                helpers,
                seq,
                add_exp,
                &opts_struct,
                &visible_opts,
                &pfx,
                &pkg.enums,
                false,
                false,
            );
            // Emit encoder filling contract-only option slots with PvNone at their sorted indices.
            let _ = writeln!(
                body,
                "  (def- __pkg-w-{opts_struct} ((__rec {opts_struct}) (__vs0 (list str))) -> (pair PvVal (list str))\n    (let* ("
            );
            let mut cur_vs = "__vs0".to_owned();
            let mut fvals = Vec::with_capacity(op.options.len());
            for (i, f) in op.options.iter().enumerate() {
                if contract_only_option(&pkg.package_id, &f.wire_name) {
                    fvals.push("(PvNone)".to_owned());
                } else {
                    let kf = alien_kebab(&f.wire_name);
                    let rv = format!("__pr{i}");
                    let nv = format!("__vs{}", i + 1);
                    let expr = encode_pv_expr(
                        &f.ty,
                        &format!("({opts_struct}-{kf} __rec)"),
                        &pfx,
                        &pkg.enums,
                        helpers,
                        seq,
                    )
                    .replace("__vs", &cur_vs);
                    let _ = writeln!(body, "           ({rv} {expr})");
                    let _ = writeln!(body, "           ({nv} (cdr {rv}))");
                    fvals.push(format!("(car {rv})"));
                    cur_vs = nv;
                }
            }
            let _ = writeln!(
                body,
                "          )\n      (cons (PvRec (list {})) {cur_vs})))\n",
                fvals.join(" ")
            );
            let dec_body = if matches!(op.result, WireType::Unit) {
                "(task-ok (Ok nil))".to_owned()
            } else {
                format!(
                    "(let ((__d {dec_ret}))\n\
                     \x20             (if (eq (car __d) 'err)\n\
                     \x20               (task-ok (Err (app-error \"E_DECODE\" (__pkg-err-msg (cdr __d)))))\n\
                     \x20               (task-ok (Ok (cdr __d)))))"
                )
            };
            let _ = writeln!(
                body,
                "  (def {fn_name} ((__opts {opts_struct})) -> Task\n\
                 \x20   (let ((__enc (__pkg-w-{opts_struct} __opts nil)))\n\
                 \x20     (task-bind (pkg-call {} {} (PvList (list (car __enc))) (pv-list-rev (cdr __enc)))\n\
                 \x20       (lambda (__rep)\n\
                 \x20         (if (not (PkgReply-ok __rep))\n\
                 \x20           (task-ok (Err (app-error (PkgReply-code __rep) (PkgReply-message __rep))))\n\
                 \x20           {dec_body})))))\n",
                alien_str(&pkg.package_id),
                alien_str(&op.wire_name),
            );
        }
    }

    if pkg.package_id == "@exact/location" {
        add_exp("pkg-location-current".into());
        body.push_str(
            "  (def pkg-location-current () -> Task (pkg-location-get-current-position))\n\n",
        );
    }

    // 3. Streams (`pkg-<slug>-<stream-kebab>` + `pkg-<slug>-<stream-kebab>-next`).
    for st in &pkg.streams {
        let st_kebab = alien_kebab(&st.wire_name);
        let sub_fn = format!("pkg-{}-{st_kebab}", pkg.slug);
        let next_fn = format!("{sub_fn}-next");
        add_exp(sub_fn.clone());
        add_exp(next_fn.clone());

        let visible_opts: Vec<PkgField> = st
            .options
            .iter()
            .filter(|f| !contract_only_option(&pkg.package_id, &f.wire_name))
            .cloned()
            .collect();

        if visible_opts.is_empty() {
            let args_expr = if st.options.is_empty() {
                "(PvList nil)".to_owned()
            } else {
                let nones = vec!["(PvNone)"; st.options.len()].join(" ");
                format!("(PvList (list (PvRec (list {nones}))))")
            };
            let _ = writeln!(
                body,
                "  (def {sub_fn} () -> Task\n\
                 \x20   (pkg-subscribe {} {} {args_expr} nil))\n",
                alien_str(&pkg.package_id),
                alien_str(&st.wire_name),
            );
        } else {
            let mut st_pascal = String::new();
            let mut cs = st.wire_name.chars();
            if let Some(c) = cs.next() {
                st_pascal.push(c.to_ascii_uppercase());
                st_pascal.push_str(cs.as_str());
            }
            let opts_struct = format!("{pfx}-{st_pascal}Opts");
            emit_shape_codecs(
                body,
                helpers,
                seq,
                add_exp,
                &opts_struct,
                &visible_opts,
                &pfx,
                &pkg.enums,
                false,
                false,
            );
            let _ = writeln!(
                body,
                "  (def- __pkg-w-{opts_struct} ((__rec {opts_struct}) (__vs0 (list str))) -> (pair PvVal (list str))\n    (let* ("
            );
            let mut cur_vs = "__vs0".to_owned();
            let mut fvals = Vec::with_capacity(st.options.len());
            for (i, f) in st.options.iter().enumerate() {
                if contract_only_option(&pkg.package_id, &f.wire_name) {
                    fvals.push("(PvNone)".to_owned());
                } else {
                    let kf = alien_kebab(&f.wire_name);
                    let rv = format!("__pr{i}");
                    let nv = format!("__vs{}", i + 1);
                    let expr = encode_pv_expr(
                        &f.ty,
                        &format!("({opts_struct}-{kf} __rec)"),
                        &pfx,
                        &pkg.enums,
                        helpers,
                        seq,
                    )
                    .replace("__vs", &cur_vs);
                    let _ = writeln!(body, "           ({rv} {expr})");
                    let _ = writeln!(body, "           ({nv} (cdr {rv}))");
                    fvals.push(format!("(car {rv})"));
                    cur_vs = nv;
                }
            }
            let _ = writeln!(
                body,
                "          )\n      (cons (PvRec (list {})) {cur_vs})))\n",
                fvals.join(" ")
            );
            let _ = writeln!(
                body,
                "  (def {sub_fn} ((__opts {opts_struct})) -> Task\n\
                 \x20   (let ((__enc (__pkg-w-{opts_struct} __opts nil)))\n\
                 \x20     (pkg-subscribe {} {} (PvList (list (car __enc))) (pv-list-rev (cdr __enc)))))\n",
                alien_str(&pkg.package_id),
                alien_str(&st.wire_name),
            );
        }

        let dec_item = decode_pv_expr(
            &st.item,
            "(PkgEvent-value __ev)",
            &pfx,
            &pkg.enums,
            helpers,
            seq,
        )
        .replace("__vs", "(PkgEvent-views __ev)");
        let item_body = if matches!(st.item, WireType::Unit) {
            "(task-ok (Ok (Some nil)))".to_owned()
        } else {
            format!(
                "(let ((__d {dec_item}))\n\
                 \x20                (if (eq (car __d) 'err)\n\
                 \x20                  (task-ok (Err (app-error \"E_DECODE\" (__pkg-err-msg (cdr __d)))))\n\
                 \x20                  (task-ok (Ok (Some (cdr __d))))))"
            )
        };
        let _ = writeln!(
            body,
            "  (def {next_fn} ((__sub-id i64)) -> Task\n\
             \x20   (task-bind (pkg-sub-next __sub-id)\n\
             \x20     (lambda (__ev)\n\
             \x20       (let ((__k (PkgEvent-kind __ev)))\n\
             \x20         (cond\n\
             \x20           ((= __k (PKG_EVENT_END)) (task-ok (Ok (None))))\n\
             \x20           ((= __k (PKG_EVENT_ERROR)) (task-ok (Err (app-error (PkgEvent-code __ev) (PkgEvent-message __ev)))))\n\
             \x20           (t {item_body}))))))\n"
        );
    }
}

/// Renders `exact_packages.aln` containing ONLY the packages in `used` (P9).
pub fn render_packages_alien(used: &BTreeSet<String>) -> Result<String, String> {
    if used.is_empty() {
        return Ok(
            ";; @generated from modules/registry/declarations; do not edit.\n\
             (module exact_packages\n\
             \x20 (export exact-packages-version)\n\
             \x20 (def exact-packages-version () -> i64 1))\n"
                .to_owned(),
        );
    }

    let mut exports: Vec<String> = vec!["exact-packages-version".into()];
    let mut seen_exp: BTreeSet<String> = BTreeSet::new();
    seen_exp.insert("exact-packages-version".into());
    let mut add_exp = |s: String| {
        if seen_exp.insert(s.to_ascii_lowercase()) {
            exports.push(s);
        }
    };

    let mut body = String::new();
    let mut helpers = String::new();
    let mut seq = 0usize;

    for &(pkg_id, slug, json) in PACKAGE_DECLARATIONS {
        if used.contains(pkg_id) {
            let parsed = parse_package(pkg_id, slug, json)?;
            emit_alien_package(&mut body, &mut helpers, &mut seq, &mut add_exp, &parsed);
        }
    }

    let mut out = String::from(
        ";; @generated from modules/registry/declarations; do not edit.\n\
         (module exact_packages\n  (export",
    );
    for (i, e) in exports.iter().enumerate() {
        if i % 5 == 0 {
            out.push_str("\n    ");
        } else {
            out.push(' ');
        }
        out.push_str(e);
    }
    out.push_str(
        ")\n\n\
         \x20 (import exact_pv)\n\
         \x20 (import exact_app)\n\n\
         \x20 (def exact-packages-version () -> i64 1)\n\n\
         \x20 (def- __pkg-err-msg ((v any)) -> str\n\
         \x20   (if (stringp v) v \"decode failed\"))\n\n\
         \x20 (def- __pkg-nth-str ((xs (list str)) (idx i64)) -> (? str)\n\
         \x20   (if (null xs) nil (if (= idx 0) (car xs) (__pkg-nth-str (cdr xs) (- idx 1)))))\n\n\
         \x20 (def- __pkg-parse-uint ((s str) (i i64) (n i64) (acc i64)) -> i64\n\
         \x20   (if (>= i n)\n\
         \x20     acc\n\
         \x20     (let ((c (char-code-at s i)))\n\
         \x20       (if (and (>= c 48) (<= c 57))\n\
         \x20         (__pkg-parse-uint s (+ i 1) n (+ (* acc 10) (- c 48)))\n\
         \x20         -1))))\n\n\
         \x20 (def- __pkg-enc-bytes ((data str) (vs (list str))) -> (pair PvVal (list str))\n\
         \x20   (let ((idx (len vs)))\n\
         \x20     (cons (PvText (cat \"@\" (number-to-string idx))) (cons data vs))))\n\n\
         \x20 (def- __pkg-dec-bytes ((v PvVal) (vs (list str))) -> any\n\
         \x20   (match v\n\
         \x20     ((PvText s)\n\
         \x20      (if (and (> (len s) 1) (= (char-code-at s 0) 64))\n\
         \x20        (let ((idx (__pkg-parse-uint s 1 (len s) 0)))\n\
         \x20          (if (< idx 0)\n\
         \x20            (cons 'err \"invalid sidecar view index\")\n\
         \x20            (let ((found (__pkg-nth-str vs idx)))\n\
         \x20              (if (null found) (cons 'err \"missing sidecar view\") (cons 'ok found)))))\n\
         \x20        (cons 'ok s)))\n\
         \x20     (_ (cons 'err \"expected bytes text\"))))\n\n",
    );
    out.push_str(&body);
    out.push_str(&helpers);
    out.push_str(")\n");
    Ok(out)
}
