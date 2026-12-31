//! Typed Rust (`exact-packages`) and C (`exact_packages.h`) bindings generated from the shipped
//! device package declarations in `modules/registry/declarations/*.json`, emitting code ONLY for
//! packages that the app uses (LLP 1279 step 5c, P9, P11).

use crate::codegen::ContractPlans;
use crate::rust_naming::{field_name, type_name, variant_name};
use crate::services::{
    collect_alien_sources, collect_c_sources, collect_manifest_extra_sources, collect_rust_sources,
    collect_sibling_sources, strip_alien_comments_and_strings, strip_comments_and_strings_for,
};
use crate::{detect_all, Language};
use serde_json::Value as Json;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

macro_rules! package_declarations {
    ($($slug:literal),* $(,)?) => {
        &[$((
            concat!("@exact/", $slug),
            $slug,
            include_str!(concat!("../../../modules/registry/declarations/", $slug, ".json")),
        )),*]
    };
}

/// Every shipped `@exact/*` package declaration (`(@exact/<slug>, <slug>, json)`).
pub const PACKAGE_DECLARATIONS: &[(&str, &str, &str)] = package_declarations![
    "app-icon",
    "auth-session",
    "background",
    "barcode-scanner",
    "bluetooth",
    "calls",
    "clipboard",
    "contacts",
    "device",
    "dictionary",
    "in-app-browser",
    "keyboard",
    "language-model",
    "local-auth",
    "local-network",
    "local-server",
    "location",
    "login-item",
    "maps",
    "media",
    "notifications",
    "oauth",
    "passkeys",
    "pencil",
    "photos",
    "sensors",
    "shader",
    "sign-in",
    "translation",
    "vision",
    "webview",
];

/// Returns the `@exact/<slug>` identifier for a Rust module / C prefix name (`local_auth` ->
/// `"@exact/local-auth"`), if it matches a shipped package.
pub fn package_for_ident(ident: &str) -> Option<&'static str> {
    let hyphenated = ident.replace('_', "-");
    PACKAGE_DECLARATIONS
        .iter()
        .find_map(|&(pkg, slug, _)| (slug == hyphenated).then_some(pkg))
}

/// Looks up the embedded declaration JSON for `@exact/<slug>` (stripping any `local/` prefix).
pub fn declaration_json(package: &str) -> Option<&'static str> {
    let norm = package
        .strip_prefix("local/")
        .filter(|rest| rest.starts_with('@'))
        .unwrap_or(package);
    PACKAGE_DECLARATIONS
        .iter()
        .find_map(|&(pkg, _, text)| (pkg == norm).then_some(text))
}

fn rust_mod_name(slug: &str) -> String {
    slug.replace('-', "_")
}

/// UpperCamel type/namespace name for a package slug (`local-auth` -> `LocalAuth`).
pub(crate) fn package_type_name(slug: &str) -> String {
    let mut out = String::with_capacity(slug.len());
    for part in slug.split(['-', '_']) {
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            out.push(first.to_ascii_uppercase());
            out.push_str(chars.as_str());
        }
    }
    out
}

pub(crate) fn upper_camel_name(name: &str) -> String {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out = String::with_capacity(name.len());
    out.push(first.to_ascii_uppercase());
    out.push_str(chars.as_str());
    type_name(&out)
}

/// Matches `js/ts-build/src/local/standard.rs::contract_only` (P11): options whose presence is
/// tracked only on Contract calls and omitted from imperative app-code options structs.
pub(crate) fn contract_only_option(package: &str, option: &str) -> bool {
    match package {
        "@exact/clipboard" => matches!(option, "sensitive" | "expiresIn" | "localOnly"),
        "@exact/notifications" => matches!(option, "tapUrl" | "actions" | "at" | "daily"),
        _ => false,
    }
}

/// Collects the set of shipped `@exact/*` packages used by `app` (from Contract `plans`,
/// `app.json`, and references in compiled source code) so codegen emits only used packages (P9).
pub fn used_packages(app: &Path, plans: Option<&ContractPlans>) -> BTreeSet<String> {
    let mut used = BTreeSet::new();

    if let Some(plans) = plans {
        for m in &plans.whole.modules {
            let pkg = plans.whole.str(m.package);
            let norm = pkg
                .strip_prefix("local/")
                .filter(|r| r.starts_with('@'))
                .unwrap_or(pkg);
            if declaration_json(norm).is_some() {
                used.insert(norm.to_owned());
            }
        }
    }

    if let Ok(text) = fs::read_to_string(app.join("app.json")) {
        if let Ok(json) = serde_json::from_str::<Json>(&text) {
            for key in ["packages", "modules"] {
                if let Some(arr) = json.get(key).and_then(Json::as_array) {
                    for item in arr {
                        if let Some(name) = item.as_str() {
                            if declaration_json(name).is_some() {
                                used.insert(name.to_owned());
                            }
                        }
                    }
                }
            }
        }
    }

    for (pkg, _) in scan_compiled_package_refs(app) {
        used.insert(pkg);
    }

    used
}

/// Scans compiled source files (`app.rs`, `app.c`, `app.cpp` and the files beside them) for references
/// to `exact_packages::<mod>` or `exact_pkg_<mod>_<op>`, returning `(package_id, op_or_stream_names)`
/// where an empty `BTreeSet` means the whole package module was referenced.
pub fn scan_compiled_package_refs(app: &Path) -> BTreeMap<String, BTreeSet<String>> {
    let mut out: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let Ok(entries) = detect_all(app) else {
        return out;
    };
    let mut rust_code = String::new();
    let mut c_code = String::new();
    let mut alien_code = String::new();
    let mut swift_code = String::new();
    let mut kotlin_code = String::new();
    let mut has_rust = false;
    let mut has_c = false;
    let mut has_alien = false;
    let mut has_swift = false;
    let mut has_kotlin = false;
    for (lang, path) in entries {
        if let Ok(raw) = fs::read_to_string(&path) {
            match lang {
                Language::Rust => {
                    has_rust = true;
                    rust_code.push('\n');
                    rust_code.push_str(&strip_comments_and_strings_for(&raw, true));
                }
                Language::C | Language::Cpp => {
                    has_c = true;
                    c_code.push('\n');
                    c_code.push_str(&strip_comments_and_strings_for(&raw, false));
                }
                Language::Alien => {
                    has_alien = true;
                    alien_code.push('\n');
                    alien_code.push_str(&strip_alien_comments_and_strings(&raw));
                }
                Language::Swift => {
                    has_swift = true;
                    swift_code.push('\n');
                    swift_code.push_str(&strip_comments_and_strings_for(&raw, true));
                }
                Language::Kotlin => {
                    has_kotlin = true;
                    kotlin_code.push('\n');
                    kotlin_code.push_str(&strip_comments_and_strings_for(&raw, true));
                }
                _ => {}
            }
        }
    }
    if has_rust {
        collect_rust_sources(app, app, &mut rust_code);
    }
    if has_c {
        collect_c_sources(app, app, &mut c_code);
    }
    if has_alien {
        collect_alien_sources(app, &mut alien_code);
    }
    if has_swift {
        collect_sibling_sources(app, "swift", "app.swift", &mut swift_code);
        collect_manifest_extra_sources(app, "swift", &mut swift_code);
    }
    if has_kotlin {
        collect_sibling_sources(app, "kt", "app.kt", &mut kotlin_code);
        collect_manifest_extra_sources(app, "kotlin", &mut kotlin_code);
    }
    if !rust_code.is_empty() {
        scan_rust_exact_packages(&rust_code, &mut out);
    }
    if !c_code.is_empty() {
        scan_c_exact_packages(&c_code, &mut out);
    }
    if !alien_code.is_empty() {
        crate::codegen_alien_packages::scan_alien_exact_packages(&alien_code, &mut out);
    }
    if !swift_code.is_empty() {
        scan_swift_exact_packages(&swift_code, &mut out);
    }
    if !kotlin_code.is_empty() {
        scan_kotlin_exact_packages(&kotlin_code, &mut out);
    }
    out
}

fn package_for_type_ident(ident: &str) -> Option<&'static str> {
    PACKAGE_DECLARATIONS
        .iter()
        .find_map(|&(pkg, slug, _)| (package_type_name(slug) == ident).then_some(pkg))
}

fn map_camel_member_to_declared(pkg: &str, camel: &str) -> Option<String> {
    if pkg == "@exact/location" && camel == "current" {
        return Some("getCurrentPosition".to_owned());
    }
    let text = declaration_json(pkg)?;
    let doc: Json = serde_json::from_str(text).ok()?;
    for op in doc["operations"].as_array().into_iter().flatten() {
        if let Some(name) = op["name"].as_str() {
            if name == camel {
                return Some(name.to_owned());
            }
        }
    }
    if let Some(streams) = doc["streams"].as_object() {
        for name in streams.keys() {
            if name == camel {
                return Some(name.clone());
            }
        }
    }
    None
}

fn scan_dot_package_refs(
    code: &str,
    prefix: &str,
    allow_unqualified: bool,
    out: &mut BTreeMap<String, BTreeSet<String>>,
) {
    let mut pos = 0;
    while let Some(rel) = code[pos..].find(prefix) {
        let hit = pos + rel;
        if hit > 0 && is_ident_char(code.as_bytes()[hit - 1]) {
            pos = hit + prefix.len();
            continue;
        }
        let after = hit + prefix.len();
        if let Some((ty_ident, next)) = read_ident(code, after) {
            if let Some(pkg) = package_for_type_ident(ty_ident) {
                let set = out.entry(pkg.to_owned()).or_default();
                let tail = code[next..].trim_start();
                if let Some(after_dot) = tail.strip_prefix('.') {
                    if let Some((member, _)) = read_ident(after_dot, 0) {
                        if let Some(decl) = map_camel_member_to_declared(pkg, member) {
                            set.insert(decl);
                        }
                    }
                }
            }
        }
        pos = after;
    }

    if !allow_unqualified {
        return;
    }
    for &(pkg, slug, _) in PACKAGE_DECLARATIONS {
        let ty = package_type_name(slug);
        let needle = format!("{ty}.");
        let mut p = 0;
        while let Some(rel) = code[p..].find(&needle) {
            let hit = p + rel;
            let prev_ok = hit == 0
                || (!is_ident_char(code.as_bytes()[hit - 1]) && code.as_bytes()[hit - 1] != b'.');
            let after = hit + needle.len();
            if prev_ok {
                if let Some((member, _)) = read_ident(code, after) {
                    if let Some(decl) = map_camel_member_to_declared(pkg, member) {
                        out.entry(pkg.to_owned()).or_default().insert(decl);
                    }
                }
            }
            p = after;
        }
    }
}

fn scan_swift_exact_packages(code: &str, out: &mut BTreeMap<String, BTreeSet<String>>) {
    let imports_pkg = code.contains("import ExactPackages");
    scan_dot_package_refs(code, "ExactPackages.", imports_pkg, out);
}

fn scan_kotlin_exact_packages(code: &str, out: &mut BTreeMap<String, BTreeSet<String>>) {
    let wildcard = code.contains("import exact.packages.*");
    scan_dot_package_refs(code, "exact.packages.", wildcard, out);
    // Also scan explicit single-package imports (`import exact.packages.Device` + `Device.getInfo()`).
    let prefix = "import exact.packages.";
    let mut pos = 0;
    while let Some(rel) = code[pos..].find(prefix) {
        let after = pos + rel + prefix.len();
        if let Some((ty_ident, _)) = read_ident(code, after) {
            if let Some(pkg) = package_for_type_ident(ty_ident) {
                let set = out.entry(pkg.to_owned()).or_default();
                let needle = format!("{ty_ident}.");
                let mut p = 0;
                while let Some(r2) = code[p..].find(&needle) {
                    let hit = p + r2;
                    let prev_ok = hit == 0
                        || (!is_ident_char(code.as_bytes()[hit - 1])
                            && code.as_bytes()[hit - 1] != b'.');
                    let after2 = hit + needle.len();
                    if prev_ok {
                        if let Some((member, _)) = read_ident(code, after2) {
                            if let Some(decl) = map_camel_member_to_declared(pkg, member) {
                                set.insert(decl);
                            }
                        }
                    }
                    p = after2;
                }
            }
        }
        pos = after;
    }
}

fn is_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn read_ident(s: &str, start: usize) -> Option<(&str, usize)> {
    let b = s.as_bytes();
    let mut i = start;
    while i < b.len() && b[i].is_ascii_whitespace() {
        i += 1;
    }
    let id_start = i;
    while i < b.len() && is_ident_char(b[i]) {
        i += 1;
    }
    (i > id_start).then_some((&s[id_start..i], i))
}

pub(crate) fn map_snake_member_to_declared(pkg: &str, snake: &str) -> Option<String> {
    if pkg == "@exact/location" && snake == "current" {
        return Some("getCurrentPosition".to_owned());
    }
    let text = declaration_json(pkg)?;
    let doc: Json = serde_json::from_str(text).ok()?;
    for op in doc["operations"].as_array().into_iter().flatten() {
        if let Some(name) = op["name"].as_str() {
            if field_name(name) == snake {
                return Some(name.to_owned());
            }
        }
    }
    if let Some(streams) = doc["streams"].as_object() {
        for name in streams.keys() {
            if field_name(name) == snake {
                return Some(name.clone());
            }
        }
    }
    None
}

fn scan_rust_exact_packages(code: &str, out: &mut BTreeMap<String, BTreeSet<String>>) {
    let needle = "exact_packages::";
    let mut mod_aliases: Vec<(String, &'static str)> = Vec::new();
    let mut pos = 0;
    while let Some(rel) = code[pos..].find(needle) {
        let hit = pos + rel;
        if hit > 0 && is_ident_char(code.as_bytes()[hit - 1]) {
            pos = hit + needle.len();
            continue;
        }
        let after = hit + needle.len();
        let rest = code[after..].trim_start();
        if let Some(braced) = rest.strip_prefix('{') {
            if let Some(end) = braced.find('}') {
                for entry in braced[..end].split(',') {
                    let trimmed = entry.trim();
                    let mod_name = trimmed
                        .split("::")
                        .next()
                        .unwrap_or("")
                        .split_whitespace()
                        .next()
                        .unwrap_or("");
                    if let Some(pkg) = package_for_ident(mod_name) {
                        out.entry(pkg.to_owned()).or_default();
                        if !trimmed.contains("::") {
                            let alias = trimmed
                                .split(" as ")
                                .nth(1)
                                .map(str::trim)
                                .unwrap_or(mod_name);
                            if !alias.is_empty() {
                                mod_aliases.push((alias.to_owned(), pkg));
                            }
                        }
                    }
                }
            }
        } else if let Some((mod_ident, next)) = read_ident(code, after) {
            if let Some(pkg) = package_for_ident(mod_ident) {
                let set = out.entry(pkg.to_owned()).or_default();
                let tail = code[next..].trim_start();
                if let Some(after_colons) = tail.strip_prefix("::") {
                    let after_colons = after_colons.trim_start();
                    if let Some(braced) = after_colons.strip_prefix('{') {
                        if let Some(end) = braced.find('}') {
                            for item in braced[..end].split(',') {
                                let name = item.trim().split_whitespace().next().unwrap_or("");
                                if let Some(decl) = map_snake_member_to_declared(pkg, name) {
                                    set.insert(decl);
                                }
                            }
                        }
                    } else if let Some((member, _)) = read_ident(after_colons, 0) {
                        if let Some(decl) = map_snake_member_to_declared(pkg, member) {
                            set.insert(decl);
                        }
                    }
                } else {
                    let alias = if let Some(after_as) = tail.strip_prefix("as") {
                        if after_as.starts_with(char::is_whitespace) {
                            read_ident(after_as.trim_start(), 0)
                                .map(|(id, _)| id)
                                .unwrap_or(mod_ident)
                        } else {
                            mod_ident
                        }
                    } else {
                        mod_ident
                    };
                    mod_aliases.push((alias.to_owned(), pkg));
                }
            }
        }
        pos = after;
    }
    for (alias, pkg) in mod_aliases {
        let prefix = format!("{alias}::");
        let mut p = 0;
        while let Some(rel) = code[p..].find(&prefix) {
            let hit = p + rel;
            if hit > 0 && is_ident_char(code.as_bytes()[hit - 1]) {
                p = hit + prefix.len();
                continue;
            }
            let after = hit + prefix.len();
            if let Some((member, _)) = read_ident(code, after) {
                if let Some(decl) = map_snake_member_to_declared(pkg, member) {
                    out.entry(pkg.to_owned()).or_default().insert(decl);
                }
            }
            p = after;
        }
    }
}

fn scan_c_exact_packages(code: &str, out: &mut BTreeMap<String, BTreeSet<String>>) {
    let needle = "exact_pkg_";
    let mut pos = 0;
    while let Some(rel) = code[pos..].find(needle) {
        let hit = pos + rel;
        if hit > 0 && is_ident_char(code.as_bytes()[hit - 1]) {
            pos = hit + needle.len();
            continue;
        }
        let after = hit + needle.len();
        if let Some((full, _)) = read_ident(code, after) {
            // Match longest package module prefix (`local_auth_can_authenticate` -> `local_auth`).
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
                if let Some(decl) = map_snake_member_to_declared(pkg, member) {
                    set.insert(decl);
                }
            }
        }
        pos = after;
    }
}

#[derive(Clone, Debug)]
pub(crate) enum WireType {
    Unit,
    Bool,
    Number,
    String,
    Bytes,
    Named(String),
    Option(Box<WireType>),
    List(Box<WireType>),
}

impl WireType {
    fn from_json(v: &Json) -> Result<Self, String> {
        let kind = v["kind"].as_str().ok_or("missing wire type `kind`")?;
        Ok(match kind {
            "unit" => Self::Unit,
            "bool" => Self::Bool,
            "int" | "float" => Self::Number,
            "string" => Self::String,
            "bytes" => Self::Bytes,
            "named" => Self::Named(
                v["name"]
                    .as_str()
                    .ok_or("named wire type missing `name`")?
                    .to_owned(),
            ),
            "option" => Self::Option(Box::new(Self::from_json(&v["inner"])?)),
            "list" => Self::List(Box::new(Self::from_json(&v["item"])?)),
            other => return Err(format!("unknown package wire type `{other}`")),
        })
    }

    fn from_field(field: &Json) -> Result<Self, String> {
        let base = Self::from_json(&field["wire"])?;
        let optional = field["optional"].as_bool().unwrap_or(false);
        if optional && !matches!(base, Self::Option(_)) {
            Ok(Self::Option(Box::new(base)))
        } else {
            Ok(base)
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct PkgField {
    pub(crate) wire_name: String,
    pub(crate) ty: WireType,
}

#[derive(Clone, Debug)]
pub(crate) struct PkgOp {
    pub(crate) wire_name: String,
    pub(crate) options: Vec<PkgField>,
    pub(crate) result: WireType,
}

#[derive(Clone, Debug)]
pub(crate) struct PkgStream {
    pub(crate) wire_name: String,
    pub(crate) options: Vec<PkgField>,
    pub(crate) item: WireType,
}

pub(crate) struct ParsedPackage {
    pub(crate) package_id: String,
    pub(crate) slug: String,
    pub(crate) enums: BTreeMap<String, Vec<String>>,
    pub(crate) shapes: BTreeMap<String, Vec<PkgField>>,
    pub(crate) operations: Vec<PkgOp>,
    pub(crate) streams: Vec<PkgStream>,
}

fn parse_fields(obj: &Json) -> Result<Vec<PkgField>, String> {
    let Some(map) = obj.as_object() else {
        return Ok(Vec::new());
    };
    let sorted: BTreeMap<&str, &Json> = map.iter().map(|(k, v)| (k.as_str(), v)).collect();
    let mut out = Vec::with_capacity(sorted.len());
    for (name, field) in sorted {
        out.push(PkgField {
            wire_name: name.to_owned(),
            ty: WireType::from_field(field)?,
        });
    }
    Ok(out)
}

pub(crate) fn parse_package(
    package_id: &str,
    slug: &str,
    text: &str,
) -> Result<ParsedPackage, String> {
    let doc: Json = serde_json::from_str(text).map_err(|e| format!("{package_id}: {e}"))?;
    let mut enums = BTreeMap::new();
    if let Some(map) = doc["enums"].as_object() {
        for (name, list) in map {
            let values: Vec<String> = list
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect();
            enums.insert(name.clone(), values);
        }
    }
    let mut shapes = BTreeMap::new();
    if let Some(map) = doc["shapes"].as_object() {
        for (name, fields) in map {
            shapes.insert(name.clone(), parse_fields(fields)?);
        }
    }
    let mut operations = Vec::new();
    for op in doc["operations"].as_array().into_iter().flatten() {
        let wire_name = op["name"]
            .as_str()
            .ok_or_else(|| format!("{package_id}: operation missing name"))?
            .to_owned();
        let options = parse_fields(&op["options"])?;
        let result = WireType::from_json(&op["result"])?;
        operations.push(PkgOp {
            wire_name,
            options,
            result,
        });
    }
    let mut streams = Vec::new();
    if let Some(map) = doc["streams"].as_object() {
        let sorted: BTreeMap<&str, &Json> = map.iter().map(|(k, v)| (k.as_str(), v)).collect();
        for (name, st) in sorted {
            let options = parse_fields(&st["options"])?;
            let item = WireType::from_json(&st["item"])?;
            streams.push(PkgStream {
                wire_name: name.to_owned(),
                options,
                item,
            });
        }
    }
    Ok(ParsedPackage {
        package_id: package_id.to_owned(),
        slug: slug.to_owned(),
        enums,
        shapes,
        operations,
        streams,
    })
}

/// Renders the generated `exact-packages/src/lib.rs` crate containing ONLY the packages in `used`
/// (P9: unused packages emit zero Rust code).
pub fn render_packages_rust(used: &BTreeSet<String>) -> Result<String, String> {
    let mut out = String::from(
        "// @generated from modules/registry/declarations; do not edit.\n\
         #![allow(dead_code, unused_imports, unused_variables, clippy::all)]\n\n",
    );
    if used.is_empty() {
        return Ok(out);
    }

    // Shared sidecar bytes codec helpers for generated package modules (moves Vec<u8> without copying).
    out.push_str(
        "#[doc(hidden)]\n\
         pub mod __wire {\n\
             use ::exact_app::__private::{ContractValue, Value};\n\
             pub fn encode_bytes(data: ::std::vec::Vec<u8>, views: &mut ::std::vec::Vec<::std::vec::Vec<u8>>) -> Value {\n\
                 let idx = views.len();\n\
                 views.push(data);\n\
                 Value::Text(::std::format!(\"@{idx}\"))\n\
             }\n\
             pub fn decode_bytes(val: &Value, views: &mut [::std::vec::Vec<u8>]) -> ::core::option::Option<::std::vec::Vec<u8>> {\n\
                 let text = val.text()?;\n\
                 if let ::core::option::Option::Some(rest) = text.strip_prefix('@') {\n\
                     let idx: usize = rest.parse().ok()?;\n\
                     return views.get_mut(idx).map(::core::mem::take);\n\
                 }\n\
                 decode_base64(text)\n\
             }\n\
             fn decode_base64(input: &str) -> ::core::option::Option<::std::vec::Vec<u8>> {\n\
                 let mut out = ::std::vec::Vec::with_capacity(input.len() * 3 / 4);\n\
                 let mut buf = 0u32;\n\
                 let mut bits = 0u8;\n\
                 for b in input.bytes() {\n\
                     if b == b'=' || b.is_ascii_whitespace() { continue; }\n\
                     let v = match b {\n\
                         b'A'..=b'Z' => b - b'A',\n\
                         b'a'..=b'z' => b - b'a' + 26,\n\
                         b'0'..=b'9' => b - b'0' + 52,\n\
                         b'+' | b'-' => 62,\n\
                         b'/' | b'_' => 63,\n\
                         _ => return ::core::option::Option::None,\n\
                     };\n\
                     buf = (buf << 6) | u32::from(v);\n\
                     bits += 6;\n\
                     if bits >= 8 {\n\
                         bits -= 8;\n\
                         out.push((buf >> bits) as u8);\n\
                     }\n\
                 }\n\
                 ::core::option::Option::Some(out)\n\
             }\n\
             pub trait PkgEncode {\n\
                 fn pkg_encode(self, views: &mut ::std::vec::Vec<::std::vec::Vec<u8>>) -> Value;\n\
             }\n\
             pub trait PkgDecode: Sized {\n\
                 fn pkg_decode(val: &Value, views: &mut [::std::vec::Vec<u8>]) -> ::core::option::Option<Self>;\n\
             }\n\
             impl PkgEncode for () { fn pkg_encode(self, _: &mut ::std::vec::Vec<::std::vec::Vec<u8>>) -> Value { Value::Unit } }\n\
             impl PkgDecode for () { fn pkg_decode(_: &Value, _: &mut [::std::vec::Vec<u8>]) -> ::core::option::Option<Self> { ::core::option::Option::Some(()) } }\n\
             impl PkgEncode for bool { fn pkg_encode(self, _: &mut ::std::vec::Vec<::std::vec::Vec<u8>>) -> Value { Value::Bool(self) } }\n\
             impl PkgDecode for bool { fn pkg_decode(v: &Value, _: &mut [::std::vec::Vec<u8>]) -> ::core::option::Option<Self> { bool::from_value(v) } }\n\
             impl PkgEncode for f64 { fn pkg_encode(self, _: &mut ::std::vec::Vec<::std::vec::Vec<u8>>) -> Value { Value::Number(self) } }\n\
             impl PkgDecode for f64 { fn pkg_decode(v: &Value, _: &mut [::std::vec::Vec<u8>]) -> ::core::option::Option<Self> { f64::from_value(v) } }\n\
             impl PkgEncode for ::std::string::String { fn pkg_encode(self, _: &mut ::std::vec::Vec<::std::vec::Vec<u8>>) -> Value { Value::Text(self) } }\n\
             impl PkgDecode for ::std::string::String { fn pkg_decode(v: &Value, _: &mut [::std::vec::Vec<u8>]) -> ::core::option::Option<Self> { ::std::string::String::from_value(v) } }\n\
             impl<T: PkgEncode> PkgEncode for ::core::option::Option<T> {\n\
                 fn pkg_encode(self, views: &mut ::std::vec::Vec<::std::vec::Vec<u8>>) -> Value {\n\
                     Value::Option(self.map(|v| ::std::boxed::Box::new(v.pkg_encode(views))))\n\
                 }\n\
             }\n\
             impl<T: PkgDecode> PkgDecode for ::core::option::Option<T> {\n\
                 fn pkg_decode(v: &Value, views: &mut [::std::vec::Vec<u8>]) -> ::core::option::Option<Self> {\n\
                     match v {\n\
                         Value::Option(::core::option::Option::None) => ::core::option::Option::Some(::core::option::Option::None),\n\
                         Value::Option(::core::option::Option::Some(inner)) => ::core::option::Option::Some(::core::option::Option::Some(T::pkg_decode(inner, views)?)),\n\
                         _ => ::core::option::Option::None,\n\
                     }\n\
                 }\n\
             }\n\
             impl<T: PkgEncode> PkgEncode for ::std::vec::Vec<T> {\n\
                 fn pkg_encode(self, views: &mut ::std::vec::Vec<::std::vec::Vec<u8>>) -> Value {\n\
                     Value::List(self.into_iter().map(|v| v.pkg_encode(views)).collect())\n\
                 }\n\
             }\n\
             impl<T: PkgDecode> PkgDecode for ::std::vec::Vec<T> {\n\
                 fn pkg_decode(v: &Value, views: &mut [::std::vec::Vec<u8>]) -> ::core::option::Option<Self> {\n\
                     let Value::List(items) = v else { return ::core::option::Option::None; };\n\
                     items.iter().map(|item| T::pkg_decode(item, views)).collect()\n\
                 }\n\
             }\n\
         }\n\n",
    );

    for &(pkg_id, slug, text) in PACKAGE_DECLARATIONS {
        if !used.contains(pkg_id) {
            continue;
        }
        let parsed = parse_package(pkg_id, slug, text)?;
        emit_rust_package_mod(&mut out, &parsed);
    }
    Ok(out)
}

fn rust_wire_ty(ty: &WireType) -> String {
    match ty {
        WireType::Unit => "()".to_owned(),
        WireType::Bool => "bool".to_owned(),
        WireType::Number => "f64".to_owned(),
        WireType::String => "::std::string::String".to_owned(),
        WireType::Bytes => "::std::vec::Vec<u8>".to_owned(),
        WireType::Named(name) => type_name(name),
        WireType::Option(inner) => format!("::core::option::Option<{}>", rust_wire_ty(inner)),
        WireType::List(inner) => format!("::std::vec::Vec<{}>", rust_wire_ty(inner)),
    }
}

fn emit_rust_encode_expr(ty: &WireType, expr: &str) -> String {
    match ty {
        WireType::Bytes => format!("crate::__wire::encode_bytes({expr}, views)"),
        WireType::Option(inner) if matches!(inner.as_ref(), WireType::Bytes) => format!(
            "Value::Option(({expr}).map(|b| ::std::boxed::Box::new(crate::__wire::encode_bytes(b, views))))"
        ),
        _ => format!("crate::__wire::PkgEncode::pkg_encode({expr}, views)"),
    }
}

fn emit_rust_decode_expr(ty: &WireType, expr: &str) -> String {
    match ty {
        WireType::Bytes => format!("crate::__wire::decode_bytes({expr}, views)"),
        WireType::Option(inner) if matches!(inner.as_ref(), WireType::Bytes) => format!(
            "match {expr} {{ Value::Option(::core::option::Option::None) => ::core::option::Option::Some(::core::option::Option::None), Value::Option(::core::option::Option::Some(inner)) => ::core::option::Option::Some(::core::option::Option::Some(crate::__wire::decode_bytes(inner, views)?)), _ => ::core::option::Option::None }}"
        ),
        _ => format!("crate::__wire::PkgDecode::pkg_decode({expr}, views)"),
    }
}

fn emit_rust_package_mod(out: &mut String, pkg: &ParsedPackage) {
    let mod_name = rust_mod_name(&pkg.slug);
    writeln!(out, "pub mod {mod_name} {{").unwrap();
    writeln!(
        out,
        "    use ::exact_app::__private::{{ContractValue, Value}};"
    )
    .unwrap();
    writeln!(
        out,
        "    pub const PACKAGE_ID: &str = {:?};",
        pkg.package_id
    )
    .unwrap();

    // Enums.
    for (enum_name, values) in &pkg.enums {
        let rname = type_name(enum_name);
        writeln!(
            out,
            "    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]\n    pub enum {rname} {{"
        )
        .unwrap();
        for v in values {
            writeln!(out, "        {},", variant_name(v)).unwrap();
        }
        writeln!(out, "    }}").unwrap();
        if let Some(first) = values.first() {
            writeln!(
                out,
                "    impl Default for {rname} {{ fn default() -> Self {{ Self::{} }} }}",
                variant_name(first)
            )
            .unwrap();
        }
        writeln!(out, "    impl {rname} {{").unwrap();
        writeln!(out, "        pub fn as_str(self) -> &'static str {{").unwrap();
        writeln!(out, "            match self {{").unwrap();
        for v in values {
            writeln!(out, "                Self::{} => {:?},", variant_name(v), v).unwrap();
        }
        writeln!(out, "            }}").unwrap();
        writeln!(out, "        }}").unwrap();
        writeln!(out, "        pub fn parse(s: &str) -> Option<Self> {{").unwrap();
        writeln!(out, "            match s {{").unwrap();
        for v in values {
            writeln!(
                out,
                "                {:?} => Some(Self::{}),",
                v,
                variant_name(v)
            )
            .unwrap();
        }
        writeln!(out, "                _ => None,").unwrap();
        writeln!(out, "            }}").unwrap();
        writeln!(out, "        }}").unwrap();
        writeln!(out, "    }}").unwrap();
        writeln!(
            out,
            "    impl crate::__wire::PkgEncode for {rname} {{\n\
                 fn pkg_encode(self, _: &mut ::std::vec::Vec<::std::vec::Vec<u8>>) -> Value {{ Value::Text(self.as_str().to_owned()) }}\n\
             }}\n\
             impl crate::__wire::PkgDecode for {rname} {{\n\
                 fn pkg_decode(v: &Value, _: &mut [::std::vec::Vec<u8>]) -> Option<Self> {{ Self::parse(v.text()?) }}\n\
             }}"
        )
        .unwrap();
    }

    // Shapes.
    for (shape_name, fields) in &pkg.shapes {
        let rname = type_name(shape_name);
        writeln!(
            out,
            "    #[derive(Clone, Debug, Default, PartialEq)]\n    pub struct {rname} {{"
        )
        .unwrap();
        for f in fields {
            writeln!(
                out,
                "        pub {}: {},",
                field_name(&f.wire_name),
                rust_wire_ty(&f.ty)
            )
            .unwrap();
        }
        writeln!(out, "    }}").unwrap();

        writeln!(
            out,
            "    impl crate::__wire::PkgEncode for {rname} {{\n\
                 fn pkg_encode(self, views: &mut ::std::vec::Vec<::std::vec::Vec<u8>>) -> Value {{\n\
                     Value::Record(::std::vec!["
        )
        .unwrap();
        for f in fields {
            let expr = format!("self.{}", field_name(&f.wire_name));
            writeln!(
                out,
                "                        {},",
                emit_rust_encode_expr(&f.ty, &expr)
            )
            .unwrap();
        }
        writeln!(
            out,
            "                    ])\n\
                 }}\n\
             }}\n\
             impl crate::__wire::PkgDecode for {rname} {{\n\
                 fn pkg_decode(v: &Value, views: &mut [::std::vec::Vec<u8>]) -> Option<Self> {{\n\
                     let Value::Record(items) = v else {{ return None; }};\n\
                     if items.len() != {}usize {{ return None; }}\n\
                     Some(Self {{",
            fields.len()
        )
        .unwrap();
        for (idx, f) in fields.iter().enumerate() {
            writeln!(
                out,
                "                        {}: {}?,",
                field_name(&f.wire_name),
                emit_rust_decode_expr(&f.ty, &format!("&items[{idx}usize]"))
            )
            .unwrap();
        }
        writeln!(
            out,
            "                    }})\n                }}\n            }}"
        )
        .unwrap();
    }

    // Operations.
    for op in &pkg.operations {
        let fn_name = field_name(&op.wire_name);
        let ret_ty = rust_wire_ty(&op.result);
        let visible_opts: Vec<&PkgField> = op
            .options
            .iter()
            .filter(|f| !contract_only_option(&pkg.package_id, &f.wire_name))
            .collect();
        if visible_opts.is_empty() {
            writeln!(
                out,
                "    pub async fn {fn_name}() -> ::core::result::Result<{ret_ty}, ::exact_app::Error> {{\n\
                     let args = Value::List({});\n\
                     let (val, mut reply_views) = ::exact_app::packages::call(PACKAGE_ID, {:?}, args, ::std::vec::Vec::new()).await?;\n\
                     let views = reply_views.as_mut_slice();\n\
                     {} .ok_or_else(|| ::exact_app::Error::code(\"E_PROTOCOL\", \"unexpected reply from {}.{}\"))\n\
                 }}",
                if op.options.is_empty() {
                    "::std::vec::Vec::new()".to_owned()
                } else {
                    let nones = vec!["Value::Option(None)"; op.options.len()].join(", ");
                    format!("::std::vec![Value::Record(::std::vec![{nones}])]")
                },
                op.wire_name,
                emit_rust_decode_expr(&op.result, "&val"),
                pkg.package_id,
                op.wire_name,
            )
            .unwrap();
        } else {
            let opt_struct = format!("{}Options", upper_camel_name(&op.wire_name));
            writeln!(
                out,
                "    #[derive(Clone, Debug, Default, PartialEq)]\n    pub struct {opt_struct} {{"
            )
            .unwrap();
            for f in &visible_opts {
                writeln!(
                    out,
                    "        pub {}: {},",
                    field_name(&f.wire_name),
                    rust_wire_ty(&f.ty)
                )
                .unwrap();
            }
            writeln!(out, "    }}").unwrap();
            writeln!(
                out,
                "    pub async fn {fn_name}(options: {opt_struct}) -> ::core::result::Result<{ret_ty}, ::exact_app::Error> {{\n\
                     let mut views = ::std::vec::Vec::new();\n\
                     let views = &mut views;\n\
                     let rec = Value::Record(::std::vec!["
            )
            .unwrap();
            for f in &op.options {
                if contract_only_option(&pkg.package_id, &f.wire_name) {
                    writeln!(out, "            Value::Option(None),").unwrap();
                } else {
                    let expr = format!("options.{}", field_name(&f.wire_name));
                    writeln!(out, "            {},", emit_rust_encode_expr(&f.ty, &expr)).unwrap();
                }
            }
            writeln!(
                out,
                "        ]);\n\
                     let (val, mut reply_views) = ::exact_app::packages::call(PACKAGE_ID, {:?}, Value::List(::std::vec![rec]), ::core::mem::take(views)).await?;\n\
                     let views = reply_views.as_mut_slice();\n\
                     {} .ok_or_else(|| ::exact_app::Error::code(\"E_PROTOCOL\", \"unexpected reply from {}.{}\"))\n\
                 }}",
                op.wire_name,
                emit_rust_decode_expr(&op.result, "&val"),
                pkg.package_id,
                op.wire_name,
            )
            .unwrap();
        }
    }

    if pkg.package_id == "@exact/location" {
        writeln!(
            out,
            "    /// Convenience alias for [`get_current_position`].\n\
             pub async fn current() -> ::core::result::Result<GeolocationResult, ::exact_app::Error> {{\n\
                 get_current_position().await\n\
             }}"
        )
        .unwrap();
    }

    // Package event / stream subscriptions.
    for st in &pkg.streams {
        let fn_name = field_name(&st.wire_name);
        let item_ty = rust_wire_ty(&st.item);
        if st.options.is_empty() {
            writeln!(
                out,
                "    pub fn {fn_name}() -> ::exact_app::PackageEvents<{item_ty}> {{\n\
                     ::exact_app::packages::subscribe(PACKAGE_ID, {:?}, Value::List(::std::vec::Vec::new()), ::std::vec::Vec::new(), |val, views| {{\n\
                         {}\n\
                     }})\n\
                 }}",
                st.wire_name,
                emit_rust_decode_expr(&st.item, "val"),
            )
            .unwrap();
        } else {
            let opt_struct = format!("{}Options", upper_camel_name(&st.wire_name));
            writeln!(
                out,
                "    #[derive(Clone, Debug, Default, PartialEq)]\n    pub struct {opt_struct} {{"
            )
            .unwrap();
            for f in &st.options {
                writeln!(
                    out,
                    "        pub {}: {},",
                    field_name(&f.wire_name),
                    rust_wire_ty(&f.ty)
                )
                .unwrap();
            }
            writeln!(out, "    }}").unwrap();
            writeln!(
                out,
                "    pub fn {fn_name}(options: {opt_struct}) -> ::exact_app::PackageEvents<{item_ty}> {{\n\
                     let mut views = ::std::vec::Vec::new();\n\
                     let views = &mut views;\n\
                     let rec = Value::Record(::std::vec!["
            )
            .unwrap();
            for f in &st.options {
                let expr = format!("options.{}", field_name(&f.wire_name));
                writeln!(out, "            {},", emit_rust_encode_expr(&f.ty, &expr)).unwrap();
            }
            writeln!(
                out,
                "        ]);\n\
                     ::exact_app::packages::subscribe(PACKAGE_ID, {:?}, Value::List(::std::vec![rec]), ::core::mem::take(views), |val, views| {{\n\
                         {}\n\
                     }})\n\
                 }}",
                st.wire_name,
                emit_rust_decode_expr(&st.item, "val"),
            )
            .unwrap();
        }
    }

    writeln!(out, "}}\n").unwrap();
}

/// Renders `exact_packages.h` for C/C++ app code, containing ONLY the packages in `used` (P9).
pub fn render_packages_c(used: &BTreeSet<String>) -> Result<String, String> {
    let mut out = String::from(
        "/* @generated from modules/registry/declarations; do not edit. */\n\
         #ifndef EXACT_PACKAGES_H\n\
         #define EXACT_PACKAGES_H\n\n\
         #include \"exact_app.h\"\n\n",
    );
    for &(pkg_id, slug, text) in PACKAGE_DECLARATIONS {
        if !used.contains(pkg_id) {
            continue;
        }
        let parsed = parse_package(pkg_id, slug, text)?;
        emit_c_package(&mut out, &parsed);
    }
    out.push_str("#endif /* EXACT_PACKAGES_H */\n");
    Ok(out)
}

fn c_snake(name: &str) -> String {
    let mut out = String::new();
    for (i, ch) in name.chars().enumerate() {
        if ch.is_ascii_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.push(ch.to_ascii_lowercase());
        } else if ch == '-' {
            out.push('_');
        } else {
            out.push(ch);
        }
    }
    out
}

fn emit_c_package(out: &mut String, pkg: &ParsedPackage) {
    let prefix = rust_mod_name(&pkg.slug);
    writeln!(out, "/* Package {} */", pkg.package_id).unwrap();
    for op in &pkg.operations {
        let cname = c_snake(&op.wire_name);
        if op.options.is_empty() {
            writeln!(
                out,
                "static inline void exact_pkg_{prefix}_{cname}(\n\
                     exact_call *call, exact_pkg_cb on_reply, exact_drop_cb on_drop, void *userdata\n\
                 ) {{\n\
                     exact_package_call(call, {:?}, {:?}, NULL, 0, NULL, 0, on_reply, on_drop, userdata);\n\
                 }}",
                pkg.package_id, op.wire_name
            )
            .unwrap();
        } else {
            writeln!(
                out,
                "static inline void exact_pkg_{prefix}_{cname}(\n\
                     exact_call *call, const uint8_t *args_encoded, size_t args_len,\n\
                     const exact_bytes *views, size_t view_count,\n\
                     exact_pkg_cb on_reply, exact_drop_cb on_drop, void *userdata\n\
                 ) {{\n\
                     exact_package_call(call, {:?}, {:?}, args_encoded, args_len, views, view_count, on_reply, on_drop, userdata);\n\
                 }}",
                pkg.package_id, op.wire_name
            )
            .unwrap();
        }
    }
    if pkg.package_id == "@exact/location" {
        writeln!(
            out,
            "static inline void exact_pkg_location_current(\n\
                 exact_call *call, exact_pkg_cb on_reply, exact_drop_cb on_drop, void *userdata\n\
             ) {{\n\
                 exact_pkg_location_get_current_position(call, on_reply, on_drop, userdata);\n\
             }}"
        )
        .unwrap();
    }
    for st in &pkg.streams {
        let cname = c_snake(&st.wire_name);
        writeln!(
            out,
            "static inline uint64_t exact_pkg_{prefix}_{cname}(\n\
                 exact_call *call, const uint8_t *args_encoded, size_t args_len,\n\
                 const exact_bytes *views, size_t view_count,\n\
                 exact_pkg_event_cb on_event, exact_drop_cb on_drop, void *userdata\n\
             ) {{\n\
                 return exact_package_subscribe(call, {:?}, {:?}, args_encoded, args_len, views, view_count, on_event, on_drop, userdata);\n\
             }}",
            pkg.package_id, st.wire_name
        )
        .unwrap();
    }
    out.push('\n');
}

/// Writes the generated `exact-packages` crate beside `exact-types` inside `package/packages/`,
/// emitting bindings only for packages used by `app` (P9).
pub(crate) fn prepare_rust_crate(
    package: &Path,
    app: &Path,
    sdk_path: &Path,
    plans: &ContractPlans,
) -> Result<(), String> {
    let used = used_packages(app, Some(plans));
    let pkg_dir = package.join("packages");
    fs::create_dir_all(pkg_dir.join("src")).map_err(|e| e.to_string())?;
    let sdk_toml = toml::Value::try_from(sdk_path).map_err(|e| e.to_string())?;
    crate::write_changed(
        &pkg_dir.join("Cargo.toml"),
        &format!(
            "[package]\nname = \"exact-packages\"\nversion = \"0.0.0\"\nedition = \"2021\"\npublish = false\n\n\
             [dependencies]\nexact-app = {{ path = {sdk_toml} }}\n"
        ),
    )?;
    let src = render_packages_rust(&used)?;
    crate::write_changed(&pkg_dir.join("src/lib.rs"), &src)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_every_shipped_package_in_rust_and_c_and_only_used_ones() {
        let empty = BTreeSet::new();
        let empty_rs = render_packages_rust(&empty).unwrap();
        assert!(
            !empty_rs.contains("pub mod "),
            "P9: empty used set emits zero modules"
        );
        let empty_c = render_packages_c(&empty).unwrap();
        assert!(
            !empty_c.contains("exact_pkg_"),
            "P9: empty used set emits zero C wrappers"
        );

        let only_loc: BTreeSet<String> = ["@exact/location".to_owned()].into_iter().collect();
        let loc_rs = render_packages_rust(&only_loc).unwrap();
        assert!(loc_rs.contains("pub mod location"));
        assert!(loc_rs.contains("pub async fn get_current_position"));
        assert!(loc_rs.contains("pub async fn current"));
        assert!(
            !loc_rs.contains("pub mod device"),
            "P9: unused packages omitted"
        );

        let all: BTreeSet<String> = PACKAGE_DECLARATIONS
            .iter()
            .map(|&(pkg, _, _)| pkg.to_owned())
            .collect();
        let all_rs = render_packages_rust(&all).unwrap();
        assert!(all_rs.contains("pub mod bluetooth"));
        assert!(all_rs.contains("pub mod clipboard"));
        assert!(all_rs.contains("pub fn network_changes"));
        let all_c = render_packages_c(&all).unwrap();
        assert!(all_c.contains("exact_pkg_location_get_current_position"));
        assert!(all_c.contains("exact_pkg_bluetooth_scan"));

        // Verify the generated Rust crate for ALL 31 packages compiles cleanly with zero errors.
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let pkg_dir = tmp.path().join("packages");
        fs::create_dir_all(pkg_dir.join("src")).unwrap();
        let sdk_toml = toml::Value::try_from(root.join("app-library/sdk")).unwrap();
        fs::write(
            pkg_dir.join("Cargo.toml"),
            format!(
                "[package]\nname = \"exact-packages\"\nversion = \"0.0.0\"\nedition = \"2021\"\npublish = false\n\n\
                 [dependencies]\nexact-app = {{ path = {sdk_toml} }}\n\n[workspace]\n"
            ),
        )
        .unwrap();
        fs::write(pkg_dir.join("src/lib.rs"), &all_rs).unwrap();
        let status = std::process::Command::new("cargo")
            .current_dir(root)
            .args(["check", "--offline", "--quiet", "--manifest-path"])
            .arg(pkg_dir.join("Cargo.toml"))
            .arg("--target-dir")
            .arg(tmp.path().join("target"))
            .env("CARGO_ENCODED_RUSTFLAGS", "")
            .status()
            .unwrap();
        assert!(
            status.success(),
            "generated exact-packages for all 31 packages failed to compile"
        );

        // Verify the generated C header for ALL 31 packages passes clang -std=c11 -Werror.
        let c_header = tmp.path().join("exact_packages.h");
        fs::write(&c_header, &all_c).unwrap();
        let c_probe = tmp.path().join("probe.c");
        fs::write(&c_probe, "#include \"exact_packages.h\"\n").unwrap();
        let c_status = std::process::Command::new("clang")
            .args(["-std=c11", "-Wall", "-Wextra", "-Werror", "-fsyntax-only"])
            .arg("-I")
            .arg(tmp.path())
            .arg("-I")
            .arg(root.join("app-library/abi/include"))
            .arg("-I")
            .arg(root.join("app-library/c"))
            .arg(&c_probe)
            .status()
            .unwrap();
        assert!(
            c_status.success(),
            "generated exact_packages.h for all 31 packages failed clang"
        );
    }

    #[test]
    fn scans_rust_and_c_package_references() {
        let mut refs = BTreeMap::new();
        scan_rust_exact_packages(
            "use exact_packages::location::current;\nlet x = exact_packages::device::get_info().await?;",
            &mut refs,
        );
        assert!(refs["@exact/location"].contains("getCurrentPosition"));
        assert!(refs["@exact/device"].contains("getInfo"));

        let mut crefs = BTreeMap::new();
        scan_c_exact_packages(
            "exact_pkg_local_auth_can_authenticate(call, cb, NULL, ud);",
            &mut crefs,
        );
        assert!(crefs["@exact/local-auth"].contains("canAuthenticate"));
    }

    #[test]
    fn generates_activation_operations_in_rust_and_c() {
        let pkgs: BTreeSet<String> = [
            "@exact/clipboard",
            "@exact/photos",
            "@exact/local-auth",
            "@exact/notifications",
            "@exact/passkeys",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        let rs = render_packages_rust(&pkgs).unwrap();
        assert!(
            rs.contains("pub async fn read_text"),
            "clipboard::read_text must be generated for Rust"
        );
        assert!(
            rs.contains("pub async fn pick_media"),
            "photos::pick_media must be generated for Rust"
        );
        assert!(
            rs.contains("pub async fn authenticate"),
            "local_auth::authenticate must be generated for Rust"
        );
        assert!(
            rs.contains("pub async fn request_notification_permission"),
            "notifications::request_notification_permission must be generated for Rust"
        );
        assert!(
            rs.contains("pub async fn create") && rs.contains("pub async fn get"),
            "passkeys::create/get must be generated for Rust"
        );
        let c = render_packages_c(&pkgs).unwrap();
        assert!(
            c.contains("exact_pkg_clipboard_read_text"),
            "clipboard read_text must be generated for C"
        );
        assert!(
            c.contains("exact_pkg_photos_pick_media"),
            "photos pick_media must be generated for C"
        );
        assert!(
            c.contains("exact_pkg_local_auth_authenticate"),
            "local_auth authenticate must be generated for C"
        );
    }
}
