//! Typed Kotlin (`package exact.packages`) bindings generated from the shipped device package
//! declarations in `modules/registry/declarations/*.json`, emitting code ONLY for packages that
//! the app uses (LLP 1279 step 5c, P9, P11). Shared unchanged between JVM/Android and WebAssembly.

use crate::codegen_kotlin::{kt_enum_ident, kt_ident, kt_str};
use crate::codegen_packages::{
    contract_only_option, package_type_name, parse_package, upper_camel_name, ParsedPackage,
    PkgField, WireType, PACKAGE_DECLARATIONS,
};
use crate::kotlin::{kotlinc_wasm, run_kotlinc_jvm, KotlinTools, CP_SEP};
use crate::{cached, fingerprint, run, write_changed};
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) fn ensure_exact_packages_jar(
    pkgs_out: &Path,
    sdk_jar: &Path,
    tools: &KotlinTools,
    pkgs_src: &str,
) -> Result<PathBuf, String> {
    fs::create_dir_all(pkgs_out).map_err(|e| format!("{}: {e}", pkgs_out.display()))?;
    let pkgs_kt = pkgs_out.join("ExactPackages.kt");
    let pkgs_jar = pkgs_out.join("exact-packages.jar");
    write_changed(&pkgs_kt, pkgs_src)?;
    let stamp = fingerprint(
        &["kt-pkgs-jvm-17-v1", pkgs_src],
        &[sdk_jar, &tools.compiler_jar, &tools.stdlib_jar],
        &[],
    )?;
    cached(&pkgs_out.join("stamp"), &stamp, pkgs_jar.is_file(), || {
        let cp = format!(
            "{}{CP_SEP}{}",
            sdk_jar.display(),
            tools.stdlib_jar.display()
        );
        run_kotlinc_jvm(
            tools,
            &cp,
            &["-Werror"],
            &pkgs_jar,
            &[pkgs_kt.clone()],
            "compile ExactPackages.kt",
        )
    })?;
    Ok(pkgs_jar)
}

pub(crate) fn ensure_exact_packages_wasm_klib(
    pkgs_out: &Path,
    sdk_klib: &Path,
    tools: &KotlinTools,
    pkgs_src: &str,
) -> Result<PathBuf, String> {
    let klib_dir = pkgs_out.join("klib");
    fs::create_dir_all(&klib_dir).map_err(|e| format!("{}: {e}", klib_dir.display()))?;
    let pkgs_kt = pkgs_out.join("ExactPackages.kt");
    write_changed(&pkgs_kt, pkgs_src)?;
    let sdk_stamp = sdk_klib
        .parent()
        .and_then(|p| fs::read_to_string(p.join("wasm.stamp")).ok())
        .unwrap_or_default();
    let stamp = fingerprint(
        &["kt-pkgs-wasm-v1", &sdk_stamp, pkgs_src],
        &[
            &tools.kotlinc_js,
            &tools.compiler_jar,
            &tools.stdlib_wasm_klib,
        ],
        &[],
    )?;
    cached(
        &pkgs_out.join("wasm.stamp"),
        &stamp,
        klib_dir.join("default").is_dir(),
        || {
            let _ = fs::remove_dir_all(&klib_dir);
            fs::create_dir_all(&klib_dir).map_err(|e| format!("{}: {e}", klib_dir.display()))?;
            let libs = format!(
                "{}{CP_SEP}{}",
                tools.stdlib_wasm_klib.display(),
                sdk_klib.display()
            );
            let mut cmd = kotlinc_wasm(tools, &libs, &klib_dir, "exact_packages_wasm");
            cmd.arg("-nopack").arg(&pkgs_kt);
            run(cmd, "compile ExactPackages.kt (wasm)")
        },
    )?;
    Ok(klib_dir)
}

/// Renders the generated `ExactPackages.kt` source containing ONLY the packages in `used`
/// (P9: unused packages emit zero Kotlin code).
pub fn render_packages_kotlin(used: &BTreeSet<String>) -> Result<String, String> {
    let mut out = String::from(
        "// @generated from modules/registry/declarations; do not edit.\n\
         @file:Suppress(\"UNUSED_PARAMETER\", \"UNUSED_VARIABLE\", \"UNCHECKED_CAST\", \"ArrayInDataClass\")\n\
         package exact.packages\n\n\
         import exact.app.*\n\n",
    );
    if used.is_empty() {
        return Ok(out);
    }

    out.push_str(
        "private class PkgDecodeError : Exception()\n\
         private fun failPkgDecode(): Nothing = throw PkgDecodeError()\n\n",
    );

    for &(pkg_id, slug, text) in PACKAGE_DECLARATIONS {
        if !used.contains(pkg_id) {
            continue;
        }
        let parsed = parse_package(pkg_id, slug, text)?;
        emit_kotlin_package(&mut out, &parsed);
    }
    Ok(out)
}

fn kt_wire_ty(ty: &WireType) -> String {
    match ty {
        WireType::Unit => "Unit".into(),
        WireType::Bool => "Boolean".into(),
        WireType::Number => "Double".into(),
        WireType::String => "String".into(),
        WireType::Bytes => "ByteArray".into(),
        WireType::Named(name) => kt_ident(name),
        WireType::Option(inner) => format!("{}?", kt_wire_ty(inner)),
        WireType::List(inner) => format!("List<{}>", kt_wire_ty(inner)),
    }
}

fn emit_encode_expr(ty: &WireType, expr: &str, pkg: &ParsedPackage, views_var: &str) -> String {
    match ty {
        WireType::Unit => "Value.Unit".into(),
        WireType::Bool => format!("Value.Bool({expr})"),
        WireType::Number => format!("Value.Number({expr})"),
        WireType::String => format!("Value.Text({expr})"),
        WireType::Bytes => format!("Packages.encodeBytes({expr}, {views_var})"),
        WireType::Named(name) => {
            if pkg.enums.contains_key(name) {
                format!("Value.Text(({expr}).rawValue)")
            } else {
                format!("({expr}).toPkgValue({views_var})")
            }
        }
        WireType::Option(inner) => {
            let enc = emit_encode_expr(inner, "_v", pkg, views_var);
            format!("({expr})?.let {{ _v -> Value.some({enc}) }} ?: Value.none")
        }
        WireType::List(inner) => {
            let enc = emit_encode_expr(inner, "_v", pkg, views_var);
            format!("Value.List(({expr}).map {{ _v -> {enc} }})")
        }
    }
}

fn emit_decode_expr(ty: &WireType, expr: &str, pkg: &ParsedPackage, views_var: &str) -> String {
    match ty {
        WireType::Unit => "Unit".into(),
        WireType::Bool => format!("(({expr}).bool ?: failPkgDecode())"),
        WireType::Number => format!("(({expr}).number ?: failPkgDecode())"),
        WireType::String => format!("(({expr}).text ?: failPkgDecode())"),
        WireType::Bytes => {
            format!("(Packages.decodeBytes({expr}, {views_var}) ?: failPkgDecode())")
        }
        WireType::Named(name) => {
            let kname = kt_ident(name);
            if pkg.enums.contains_key(name) {
                format!("(({expr}).text?.let {{ {kname}.fromRaw(it) }} ?: failPkgDecode())")
            } else {
                format!("({kname}.fromPkgValue({expr}, {views_var}) ?: failPkgDecode())")
            }
        }
        WireType::Option(inner) => {
            let dec = emit_decode_expr(inner, "_inner", pkg, views_var);
            format!(
                "run {{ val _opt = ({expr}) as? Value.Option ?: failPkgDecode(); val _inner = _opt.value; if (_inner == null) null else {dec} }}"
            )
        }
        WireType::List(inner) => {
            let dec = emit_decode_expr(inner, "_item", pkg, views_var);
            format!(
                "run {{ val _list = ({expr}) as? Value.List ?: failPkgDecode(); _list.items.map {{ _item -> {dec} }} }}"
            )
        }
    }
}

fn emit_kotlin_data_class_header(out: &mut String, name: &str, fields: &[&PkgField]) {
    if fields.is_empty() {
        let _ = writeln!(out, "    class {name} {{");
        let _ = writeln!(
            out,
            "        override fun equals(other: Any?): Boolean = other is {name}\n\
             \x20       override fun hashCode(): Int = {name}::class.hashCode()"
        );
        return;
    }
    let mut params = Vec::with_capacity(fields.len());
    for f in fields {
        let fname = kt_ident(&f.wire_name);
        let fty = kt_wire_ty(&f.ty);
        if matches!(f.ty, WireType::Option(_)) {
            params.push(format!("val {fname}: {fty} = null"));
        } else {
            params.push(format!("val {fname}: {fty}"));
        }
    }
    let _ = writeln!(out, "    data class {name}({}) {{", params.join(", "));
}

fn emit_kotlin_package(out: &mut String, pkg: &ParsedPackage) {
    let mod_ty = kt_ident(&package_type_name(&pkg.slug));
    let _ = writeln!(out, "object {mod_ty} {{");
    let _ = writeln!(
        out,
        "    const val PACKAGE_ID: String = {}",
        kt_str(&pkg.package_id)
    );

    // Enums.
    for (enum_name, values) in &pkg.enums {
        let ename = kt_ident(enum_name);
        let mut used_cases = BTreeSet::new();
        let mut cases = Vec::with_capacity(values.len());
        for v in values {
            let mut cname = kt_enum_ident(v);
            while !used_cases.insert(cname.clone()) {
                cname.push('_');
            }
            cases.push((cname, v.as_str()));
        }
        let _ = writeln!(out, "    enum class {ename}(val rawValue: String) {{");
        for (idx, (cname, raw)) in cases.iter().enumerate() {
            let sep = if idx + 1 == cases.len() { ";" } else { "," };
            let _ = writeln!(out, "        {cname}({}){sep}", kt_str(raw));
        }
        let default_line = cases
            .first()
            .map(|(first, _)| format!("            val defaultValue: {ename} = {first}\n"))
            .unwrap_or_default();
        let _ = writeln!(
            out,
            "        companion object {{\n\
             {default_line}\
             \x20           fun fromRaw(raw: String): {ename}? = entries.firstOrNull {{ it.rawValue == raw }}\n\
             \x20       }}\n\
             \x20   }}"
        );
    }

    // Shapes.
    for (shape_name, fields) in &pkg.shapes {
        let sname = kt_ident(shape_name);
        let field_refs: Vec<&PkgField> = fields.iter().collect();
        emit_kotlin_data_class_header(out, &sname, &field_refs);

        out.push_str("        internal fun toPkgValue(views: MutableList<ByteArray>): Value = Value.Record(listOf(\n");
        for f in fields {
            let expr = format!("this.{}", kt_ident(&f.wire_name));
            let _ = writeln!(
                out,
                "            {},",
                emit_encode_expr(&f.ty, &expr, pkg, "views")
            );
        }
        out.push_str("        ))\n");
        let _ = writeln!(
            out,
            "        companion object {{\n\
             \x20           internal fun fromPkgValue(value: Value, views: List<ByteArray>): {sname}? = try {{\n\
             \x20               val items = (value as? Value.Record)?.items ?: failPkgDecode()\n\
             \x20               if (items.size != {}) failPkgDecode()",
            fields.len()
        );
        let mut init_args = Vec::with_capacity(fields.len());
        for (idx, f) in fields.iter().enumerate() {
            let dec = emit_decode_expr(&f.ty, &format!("items[{idx}]"), pkg, "views");
            let _ = writeln!(out, "                val f{idx} = {dec}");
            init_args.push(format!("{} = f{idx}", kt_ident(&f.wire_name)));
        }
        let _ = writeln!(
            out,
            "                {sname}({})\n\
             \x20           }} catch (_: PkgDecodeError) {{\n\
             \x20               null\n\
             \x20           }}\n\
             \x20       }}\n\
             \x20   }}",
            init_args.join(", ")
        );
    }

    // Operations.
    for op in &pkg.operations {
        let fn_name = kt_ident(&op.wire_name);
        let ret_ty = kt_wire_ty(&op.result);
        let visible_opts: Vec<&PkgField> = op
            .options
            .iter()
            .filter(|f| !contract_only_option(&pkg.package_id, &f.wire_name))
            .collect();
        if visible_opts.is_empty() {
            let args_expr = if op.options.is_empty() {
                "Value.List(emptyList())".to_owned()
            } else {
                let nones = vec!["Value.none"; op.options.len()].join(", ");
                format!("Value.List(listOf(Value.Record(listOf({nones}))))")
            };
            let _ = writeln!(
                out,
                "    suspend fun {fn_name}(): {ret_ty} {{\n\
                 \x20       val reply = Packages.call(PACKAGE_ID, {}, {args_expr})",
                kt_str(&op.wire_name)
            );
            emit_return_decode(out, &op.result, pkg, &op.wire_name);
            out.push_str("    }\n");
        } else {
            let opt_cls = format!("{}Options", upper_camel_name(&op.wire_name));
            emit_kotlin_data_class_header(out, &opt_cls, &visible_opts);
            out.push_str("    }\n");
            let all_optional = visible_opts
                .iter()
                .all(|f| matches!(f.ty, WireType::Option(_)));
            let default_suffix = if all_optional {
                format!(" = {opt_cls}()")
            } else {
                String::new()
            };
            let _ = writeln!(
                out,
                "    suspend fun {fn_name}(options: {opt_cls}{default_suffix}): {ret_ty} {{\n\
                 \x20       val reqViews = ArrayList<ByteArray>()\n\
                 \x20       val rec = Value.Record(listOf("
            );
            for f in &op.options {
                if contract_only_option(&pkg.package_id, &f.wire_name) {
                    out.push_str("            Value.none,\n");
                } else {
                    let expr = format!("options.{}", kt_ident(&f.wire_name));
                    let _ = writeln!(
                        out,
                        "            {},",
                        emit_encode_expr(&f.ty, &expr, pkg, "reqViews")
                    );
                }
            }
            let _ = writeln!(
                out,
                "        ))\n\
                 \x20       val reply = Packages.call(PACKAGE_ID, {}, Value.List(listOf(rec)), reqViews)",
                kt_str(&op.wire_name)
            );
            emit_return_decode(out, &op.result, pkg, &op.wire_name);
            out.push_str("    }\n");
        }
    }

    if pkg.package_id == "@exact/location" {
        out.push_str(
            "    /** Convenience alias for [getCurrentPosition]. */\n\
             \x20   suspend fun current(): GeolocationResult = getCurrentPosition()\n",
        );
    }

    // Event / stream subscriptions (`PackageEvents<T>`, plus `.asFlow()` via `exact-coroutines.jar`).
    for st in &pkg.streams {
        let fn_name = kt_ident(&st.wire_name);
        let item_ty = kt_wire_ty(&st.item);
        let decode_expr = emit_decode_expr(&st.item, "evVal", pkg, "evViews");
        if st.options.is_empty() {
            let _ = writeln!(
                out,
                "    suspend fun {fn_name}(): PackageEvents<{item_ty}> =\n\
                 \x20       Packages.subscribe(PACKAGE_ID, {}, Value.List(emptyList())) {{ evVal, evViews ->\n\
                 \x20           try {{ {decode_expr} }} catch (_: PkgDecodeError) {{ null }}\n\
                 \x20       }}",
                kt_str(&st.wire_name)
            );
        } else {
            let opt_cls = format!("{}Options", upper_camel_name(&st.wire_name));
            let opt_refs: Vec<&PkgField> = st.options.iter().collect();
            emit_kotlin_data_class_header(out, &opt_cls, &opt_refs);
            out.push_str("    }\n");
            let all_optional = st
                .options
                .iter()
                .all(|f| matches!(f.ty, WireType::Option(_)));
            let default_suffix = if all_optional {
                format!(" = {opt_cls}()")
            } else {
                String::new()
            };
            let _ = writeln!(
                out,
                "    suspend fun {fn_name}(options: {opt_cls}{default_suffix}): PackageEvents<{item_ty}> {{\n\
                 \x20       val reqViews = ArrayList<ByteArray>()\n\
                 \x20       val rec = Value.Record(listOf("
            );
            for f in &st.options {
                let expr = format!("options.{}", kt_ident(&f.wire_name));
                let _ = writeln!(
                    out,
                    "            {},",
                    emit_encode_expr(&f.ty, &expr, pkg, "reqViews")
                );
            }
            let _ = writeln!(
                out,
                "        ))\n\
                 \x20       return Packages.subscribe(PACKAGE_ID, {}, Value.List(listOf(rec)), reqViews) {{ evVal, evViews ->\n\
                 \x20           try {{ {decode_expr} }} catch (_: PkgDecodeError) {{ null }}\n\
                 \x20       }}\n\
                 \x20   }}",
                kt_str(&st.wire_name)
            );
        }
    }

    out.push_str("}\n\n");
}

fn emit_return_decode(out: &mut String, ret: &WireType, pkg: &ParsedPackage, op_name: &str) {
    if matches!(ret, WireType::Unit) {
        return;
    }
    let dec = emit_decode_expr(ret, "reply.value", pkg, "reply.views");
    let _ = writeln!(
        out,
        "        return try {{\n\
         \x20           {dec}\n\
         \x20       }} catch (_: PkgDecodeError) {{\n\
         \x20           throw ExactError.code(\"E_PROTOCOL\", \"unexpected reply from {}.{op_name}\")\n\
         \x20       }}",
        pkg.package_id
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_all_shipped_packages_in_kotlin_and_only_used_ones() {
        let mut only_device = BTreeSet::new();
        only_device.insert("@exact/device".to_owned());
        let src = render_packages_kotlin(&only_device).unwrap();
        assert!(src.contains("object Device {"));
        assert!(src.contains("suspend fun getInfo()"));
        assert!(!src.contains("object Clipboard"));

        let all: BTreeSet<String> = PACKAGE_DECLARATIONS
            .iter()
            .map(|(pkg, _, _)| (*pkg).to_owned())
            .collect();
        let all_src = render_packages_kotlin(&all).unwrap();
        assert!(all_src.contains("object LocalAuth {"));
        assert!(all_src.contains("object Location {"));
        assert!(all_src.contains("PackageEvents<"));

        if crate::test_compiler(crate::Language::Kotlin) {
            let dir = tempfile::tempdir().unwrap();
            let app = dir.path().join("app");
            std::fs::create_dir_all(&app).unwrap();
            std::fs::write(
                app.join("app.json"),
                serde_json::json!({
                    "app": { "id": "dev.exact.allpkgs.kt", "name": "AllPkgsKt" },
                    "packages": all.iter().collect::<Vec<_>>(),
                })
                .to_string(),
            )
            .unwrap();
            std::fs::write(
                app.join("app.contract"),
                "component App:\n  resource ping = ping() as shape string else empty()\n  view:\n    text ping\n",
            )
            .unwrap();
            std::fs::write(
                app.join("app.kt"),
                "import exact.app.*\nimport exact.packages.*\nval exactApp = exactExport(::App, \"ping\")\nclass App {\n    suspend fun ping(): String {\n        val info = Device.getInfo()\n        return info.os\n    }\n}\n",
            )
            .unwrap();
            let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
            let s = b.primitive(exact_plan::TypeKind::String);
            b.source("ping", &[], s);
            let plans = crate::codegen::ContractPlans::from_plan(b.finish().unwrap());
            let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .unwrap()
                .parent()
                .unwrap();
            let work = dir.path().join("work");
            let host = crate::host_target();
            let pkg = crate::Package {
                root,
                app: &app,
                work: &work,
                target: &host,
                crate_type: crate::CrateType::Cdylib,
                env: &[],
                plans: Some(&plans),
            };
            let tools = crate::kotlin::find_kotlin_tools().unwrap();
            let sdk_jar = crate::kotlin::ensure_exact_app_jar(root, &work, &tools).unwrap();
            let pkg_jar =
                ensure_exact_packages_jar(&work.join("all-pkgs-jvm"), &sdk_jar, &tools, &all_src)
                    .unwrap();
            assert!(pkg_jar.is_file());

            // Also compile all packages to Kotlin/Wasm klib when kotlinc-js is present.
            if crate::kotlin::check_kotlin_wasm_tools().is_ok() {
                let sdk_klib =
                    crate::kotlin::ensure_exact_app_wasm_klib(root, &work, &tools).unwrap();
                let pkg_klib = ensure_exact_packages_wasm_klib(
                    &work.join("all-pkgs-wasm"),
                    &sdk_klib,
                    &tools,
                    &all_src,
                )
                .unwrap();
                assert!(pkg_klib.join("default").is_dir());
            }

            // Build an app referencing only Device and confirm end-to-end JVM build succeeds.
            let built = pkg.build_lang(crate::Language::Kotlin, false).unwrap();
            assert!(built.library.is_file());
        }
    }
}
