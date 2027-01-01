//! Typed Swift 6 (`ExactPackages`) bindings generated from the shipped device package
//! declarations in `modules/registry/declarations/*.json`, emitting code ONLY for packages that
//! the app uses (LLP 1279 step 5c, P9, P11).

use crate::codegen_packages::{
    contract_only_option, package_type_name, parse_package, upper_camel_name, ParsedPackage,
    PkgField, WireType, PACKAGE_DECLARATIONS,
};
use crate::codegen_swift::{swift_case_name, swift_ident, swift_str};
use std::collections::BTreeSet;
use std::fmt::Write as _;

/// Renders the generated `ExactPackages.swift` module source containing ONLY the packages in
/// `used` (P9: unused packages emit zero Swift code).
pub fn render_packages_swift(used: &BTreeSet<String>) -> Result<String, String> {
    let mut out = String::from(
        "// @generated from modules/registry/declarations; do not edit.\n\
         import ExactApp\n\n",
    );
    if used.is_empty() {
        return Ok(out);
    }

    for &(pkg_id, slug, text) in PACKAGE_DECLARATIONS {
        if !used.contains(pkg_id) {
            continue;
        }
        let parsed = parse_package(pkg_id, slug, text)?;
        emit_swift_package(&mut out, &parsed);
    }
    Ok(out)
}

fn swift_wire_ty(ty: &WireType, is_return: bool) -> String {
    match ty {
        WireType::Unit => {
            if is_return {
                "Void".into()
            } else {
                "ExactUnit".into()
            }
        }
        WireType::Bool => "Bool".into(),
        WireType::Number => "Double".into(),
        WireType::String => "String".into(),
        WireType::Bytes => "[UInt8]".into(),
        WireType::Named(name) => swift_ident(name),
        WireType::Option(inner) => format!("{}?", swift_wire_ty(inner, false)),
        WireType::List(inner) => format!("[{}]", swift_wire_ty(inner, false)),
    }
}

fn swift_lower_camel(wire_name: &str) -> String {
    swift_ident(wire_name)
}

fn emit_encode_expr(ty: &WireType, expr: &str, pkg: &ParsedPackage, views_var: &str) -> String {
    match ty {
        WireType::Unit => "Value.unit".into(),
        WireType::Bool => format!("Value.bool({expr})"),
        WireType::Number => format!("Value.number({expr})"),
        WireType::String => format!("Value.text({expr})"),
        WireType::Bytes => format!("Packages.encodeBytes({expr}, views: &{views_var})"),
        WireType::Named(name) => {
            if pkg.enums.contains_key(name) {
                format!("Value.text(({expr}).rawValue)")
            } else {
                format!("({expr}).toPkgValue(views: &{views_var})")
            }
        }
        WireType::Option(inner) => {
            let enc = emit_encode_expr(inner, "v", pkg, views_var);
            format!("({expr}).map {{ v in Value.some({enc}) }} ?? Value.none")
        }
        WireType::List(inner) => {
            let enc = emit_encode_expr(inner, "v", pkg, views_var);
            format!("Value.list(({expr}).map {{ v in {enc} }})")
        }
    }
}

fn emit_decode_expr(ty: &WireType, expr: &str, pkg: &ParsedPackage, views_var: &str) -> String {
    match ty {
        WireType::Unit => "Optional<ExactUnit>.some(ExactUnit())".into(),
        WireType::Bool => format!("({expr}).bool"),
        WireType::Number => format!("Double.fromExactValue({expr})"),
        WireType::String => format!("({expr}).text"),
        WireType::Bytes => format!("Packages.decodeBytes({expr}, views: &{views_var})"),
        WireType::Named(name) => {
            let sname = swift_ident(name);
            if pkg.enums.contains_key(name) {
                format!("({expr}).text.flatMap({sname}.init(rawValue:))")
            } else {
                format!("{sname}.fromPkgValue({expr}, views: &{views_var})")
            }
        }
        WireType::Option(inner) => {
            let dec = emit_decode_expr(inner, "inner", pkg, views_var);
            let inner_ty = swift_wire_ty(inner, false);
            format!(
                "({{ () -> {inner_ty}?? in guard case .option(let opt) = ({expr}) else {{ return nil }}; guard let inner = opt else {{ return .some(nil) }}; guard let dec = {dec} else {{ return nil }}; return .some(dec) }})()"
            )
        }
        WireType::List(inner) => {
            let dec = emit_decode_expr(inner, "item", pkg, views_var);
            let inner_ty = swift_wire_ty(inner, false);
            format!(
                "({{ () -> [{inner_ty}]? in guard case .list(let items) = ({expr}) else {{ return nil }}; var out: [{inner_ty}] = []; out.reserveCapacity(items.count); for item in items {{ guard let dec = {dec} else {{ return nil }}; out.append(dec) }}; return out }})()"
            )
        }
    }
}

fn emit_swift_options_struct(out: &mut String, struct_name: &str, fields: &[&PkgField]) {
    let _ = writeln!(out, "  public struct {struct_name}: Equatable, Sendable {{");
    for f in fields {
        let fname = swift_lower_camel(&f.wire_name);
        let fty = swift_wire_ty(&f.ty, false);
        let _ = writeln!(out, "    public var {fname}: {fty}");
    }
    let mut params = Vec::with_capacity(fields.len());
    for f in fields {
        let fname = swift_lower_camel(&f.wire_name);
        let fty = swift_wire_ty(&f.ty, false);
        if matches!(f.ty, WireType::Option(_)) {
            params.push(format!("{fname}: {fty} = nil"));
        } else {
            params.push(format!("{fname}: {fty}"));
        }
    }
    let _ = writeln!(out, "    public init({}) {{", params.join(", "));
    for f in fields {
        let fname = swift_lower_camel(&f.wire_name);
        let _ = writeln!(out, "      self.{fname} = {fname}");
    }
    out.push_str("    }\n  }\n");
}

fn emit_swift_package(out: &mut String, pkg: &ParsedPackage) {
    let mod_ty = swift_ident(&package_type_name(&pkg.slug));
    let _ = writeln!(out, "public enum {mod_ty} {{");
    let _ = writeln!(
        out,
        "  public static let packageId: String = {}",
        swift_str(&pkg.package_id)
    );

    // Enums.
    for (enum_name, values) in &pkg.enums {
        let ename = swift_ident(enum_name);
        let mut used_cases = BTreeSet::new();
        let mut cases = Vec::with_capacity(values.len());
        for v in values {
            let mut cname = swift_case_name(v);
            while !used_cases.insert(cname.clone()) {
                cname.push('_');
            }
            cases.push((cname, v.as_str()));
        }
        let _ = writeln!(
            out,
            "  public enum {ename}: String, Equatable, Hashable, Sendable, CaseIterable {{"
        );
        for (cname, raw) in &cases {
            let _ = writeln!(out, "    case {} = {}", swift_ident(cname), swift_str(raw));
        }
        if let Some((first, _)) = cases.first() {
            let _ = writeln!(
                out,
                "    public static let defaultValue: {ename} = .{}",
                swift_ident(first)
            );
        }
        out.push_str("  }\n");
    }

    // Shapes.
    for (shape_name, fields) in &pkg.shapes {
        let sname = swift_ident(shape_name);
        let _ = writeln!(out, "  public struct {sname}: Equatable, Sendable {{");
        for f in fields {
            let fname = swift_lower_camel(&f.wire_name);
            let fty = swift_wire_ty(&f.ty, false);
            let _ = writeln!(out, "    public var {fname}: {fty}");
        }
        let mut params = Vec::with_capacity(fields.len());
        for f in fields {
            let fname = swift_lower_camel(&f.wire_name);
            let fty = swift_wire_ty(&f.ty, false);
            if matches!(f.ty, WireType::Option(_)) {
                params.push(format!("{fname}: {fty} = nil"));
            } else {
                params.push(format!("{fname}: {fty}"));
            }
        }
        let _ = writeln!(out, "    public init({}) {{", params.join(", "));
        for f in fields {
            let fname = swift_lower_camel(&f.wire_name);
            let _ = writeln!(out, "      self.{fname} = {fname}");
        }
        out.push_str("    }\n");
        out.push_str("    internal func toPkgValue(views: inout [[UInt8]]) -> Value {\n");
        let _ = writeln!(out, "      _ = views.count");
        out.push_str("      return .record([\n");
        for f in fields {
            let expr = format!("self.{}", swift_lower_camel(&f.wire_name));
            let _ = writeln!(
                out,
                "        {},",
                emit_encode_expr(&f.ty, &expr, pkg, "views")
            );
        }
        out.push_str("      ])\n    }\n");
        let _ = writeln!(
            out,
            "    internal static func fromPkgValue(_ value: Value, views: inout [[UInt8]]) -> {sname}? {{\n\
             \x20     _ = views.count\n\
             \x20     guard case .record(let items) = value, items.count == {} else {{ return nil }}",
            fields.len()
        );
        let mut init_args = Vec::with_capacity(fields.len());
        for (idx, f) in fields.iter().enumerate() {
            let dec = emit_decode_expr(&f.ty, &format!("items[{idx}]"), pkg, "views");
            let _ = writeln!(out, "      guard let f{idx} = {dec} else {{ return nil }}");
            init_args.push(format!("{}: f{idx}", swift_lower_camel(&f.wire_name)));
        }
        let _ = writeln!(
            out,
            "      return {sname}({})\n    }}\n  }}",
            init_args.join(", ")
        );
    }

    // Operations.
    for op in &pkg.operations {
        let fn_name = swift_lower_camel(&op.wire_name);
        let ret_ty = swift_wire_ty(&op.result, true);
        let visible_opts: Vec<&PkgField> = op
            .options
            .iter()
            .filter(|f| !contract_only_option(&pkg.package_id, &f.wire_name))
            .collect();
        if visible_opts.is_empty() {
            let args_expr = if op.options.is_empty() {
                "Value.list([])".to_owned()
            } else {
                let nones = vec!["Value.none"; op.options.len()].join(", ");
                format!("Value.list([Value.record([{nones}])])")
            };
            let _ = writeln!(
                out,
                "  public static func {fn_name}() async throws -> {ret_ty} {{\n\
                 \x20   let (val, replyViews) = try await Packages.call(\n\
                 \x20     package: packageId, operation: {}, args: {args_expr}\n\
                 \x20   )",
                swift_str(&op.wire_name)
            );
            emit_return_decode(out, &op.result, pkg, &op.wire_name);
            out.push_str("  }\n");
        } else {
            let opt_struct = format!("{}Options", upper_camel_name(&op.wire_name));
            emit_swift_options_struct(out, &opt_struct, &visible_opts);
            let all_optional = visible_opts
                .iter()
                .all(|f| matches!(f.ty, WireType::Option(_)));
            let default_suffix = if all_optional {
                format!(" = {opt_struct}()")
            } else {
                String::new()
            };
            let _ = writeln!(
                out,
                "  public static func {fn_name}(_ options: {opt_struct}{default_suffix}) async throws -> {ret_ty} {{\n\
                 \x20   var reqViews: [[UInt8]] = []\n\
                 \x20   reqViews.reserveCapacity(0)\n\
                 \x20   let rec = Value.record(["
            );
            for f in &op.options {
                if contract_only_option(&pkg.package_id, &f.wire_name) {
                    out.push_str("      Value.none,\n");
                } else {
                    let expr = format!("options.{}", swift_lower_camel(&f.wire_name));
                    let _ = writeln!(
                        out,
                        "      {},",
                        emit_encode_expr(&f.ty, &expr, pkg, "reqViews")
                    );
                }
            }
            let _ = writeln!(
                out,
                "    ])\n\
                 \x20   let (val, replyViews) = try await Packages.call(\n\
                 \x20     package: packageId, operation: {}, args: Value.list([rec]), views: reqViews\n\
                 \x20   )",
                swift_str(&op.wire_name)
            );
            emit_return_decode(out, &op.result, pkg, &op.wire_name);
            out.push_str("  }\n");
        }
    }

    if pkg.package_id == "@exact/location" {
        out.push_str(
            "  /// Convenience alias for `getCurrentPosition()`.\n\
             \x20 public static func current() async throws -> GeolocationResult {\n\
             \x20   try await getCurrentPosition()\n\
             \x20 }\n",
        );
    }

    // Event / stream subscriptions (`PackageEvents<T>` conforms to `AsyncSequence`).
    for st in &pkg.streams {
        let fn_name = swift_lower_camel(&st.wire_name);
        let item_ty = swift_wire_ty(&st.item, false);
        let decode_body = if matches!(st.item, WireType::Unit) {
            "ExactUnit()".to_owned()
        } else {
            emit_decode_expr(&st.item, "val", pkg, "views")
        };
        if st.options.is_empty() {
            let _ = writeln!(
                out,
                "  public static func {fn_name}() throws -> PackageEvents<{item_ty}> {{\n\
                 \x20   try Packages.subscribe(\n\
                 \x20     package: packageId, event: {}, args: Value.list([])\n\
                 \x20   ) {{ val, views in\n\
                 \x20     _ = views.count\n\
                 \x20     return {decode_body}\n\
                 \x20   }}\n\
                 \x20 }}",
                swift_str(&st.wire_name)
            );
        } else {
            let opt_struct = format!("{}Options", upper_camel_name(&st.wire_name));
            let opt_refs: Vec<&PkgField> = st.options.iter().collect();
            emit_swift_options_struct(out, &opt_struct, &opt_refs);
            let all_optional = st
                .options
                .iter()
                .all(|f| matches!(f.ty, WireType::Option(_)));
            let default_suffix = if all_optional {
                format!(" = {opt_struct}()")
            } else {
                String::new()
            };
            let _ = writeln!(
                out,
                "  public static func {fn_name}(_ options: {opt_struct}{default_suffix}) throws -> PackageEvents<{item_ty}> {{\n\
                 \x20   var reqViews: [[UInt8]] = []\n\
                 \x20   reqViews.reserveCapacity(0)\n\
                 \x20   let rec = Value.record(["
            );
            for f in &st.options {
                let expr = format!("options.{}", swift_lower_camel(&f.wire_name));
                let _ = writeln!(
                    out,
                    "      {},",
                    emit_encode_expr(&f.ty, &expr, pkg, "reqViews")
                );
            }
            let _ = writeln!(
                out,
                "    ])\n\
                 \x20   return try Packages.subscribe(\n\
                 \x20     package: packageId, event: {}, args: Value.list([rec]), views: reqViews\n\
                 \x20   ) {{ val, views in\n\
                 \x20     _ = views.count\n\
                 \x20     return {decode_body}\n\
                 \x20   }}\n\
                 \x20 }}",
                swift_str(&st.wire_name)
            );
        }
    }

    out.push_str("}\n\n");
}

fn emit_return_decode(out: &mut String, ret: &WireType, pkg: &ParsedPackage, op_name: &str) {
    if matches!(ret, WireType::Unit) {
        out.push_str("    _ = val\n    _ = replyViews\n");
        return;
    }
    let dec = emit_decode_expr(ret, "val", pkg, "resViews");
    let _ = writeln!(
        out,
        "    var resViews = replyViews\n\
         \x20   resViews.reserveCapacity(0)\n\
         \x20   guard let decoded = {dec} else {{\n\
         \x20     throw ExactError.code(\"E_PROTOCOL\", \"unexpected reply from {}.{op_name}\")\n\
         \x20   }}\n\
         \x20   return decoded",
        pkg.package_id
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_all_shipped_packages_in_swift_and_only_used_ones() {
        let mut only_device = BTreeSet::new();
        only_device.insert("@exact/device".to_owned());
        let src = render_packages_swift(&only_device).unwrap();
        assert!(src.contains("public enum Device {"));
        assert!(src.contains("public static func getInfo()"));
        assert!(!src.contains("public enum Clipboard"));

        let all: BTreeSet<String> = PACKAGE_DECLARATIONS
            .iter()
            .map(|(pkg, _, _)| (*pkg).to_owned())
            .collect();
        let all_src = render_packages_swift(&all).unwrap();
        assert!(all_src.contains("public enum LocalAuth {"));
        assert!(all_src.contains("public enum Location {"));
        assert!(all_src.contains("PackageEvents<"));

        #[cfg(target_os = "macos")]
        if crate::test_compiler(crate::Language::Swift) {
            let dir = tempfile::tempdir().unwrap();
            let app = dir.path().join("app");
            std::fs::create_dir_all(&app).unwrap();
            std::fs::write(
                app.join("app.json"),
                serde_json::json!({
                    "app": { "id": "dev.exact.allpkgs", "name": "AllPkgs" },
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
                app.join("app.swift"),
                "import ExactApp\nimport ExactPackages\nlet exactApp = exactExport(App.self, \"ping\")\nfinal class App {\n  func ping() async throws -> String {\n    let info = try await Device.getInfo()\n    return info.os\n  }\n}\n",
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
            pkg.check_swift(&app.join("app.swift"), false)
                .expect("all shipped packages must compile in Swift 6");
        }
    }
}
