//! Shared package builder for compiled app code (`app.rs`, `app.c`, `app.cpp`, `app.zig`,
//! `app.lsr`, `app.blood`, `app.swift`, `app.kt`) beside `app.contract` (LLP 1279 D2, D5, D6).
mod apple;
mod blood;
mod c;
pub mod capabilities;
mod cargo_toml;
pub mod code_config;
mod code_text;
pub use apple::{apple_target, apple_triple, xcrun_sdk_path, AppleTarget};
pub use code_config::drawing_only_module;
pub mod codegen;
pub mod codegen_blood;
pub mod codegen_c;
pub mod codegen_cpp;
pub mod codegen_kotlin;
mod codegen_kotlin_jni;
mod codegen_kotlin_native;
mod codegen_kotlin_table;
pub mod codegen_laser;
pub mod codegen_packages;
pub mod codegen_packages_kotlin;
pub mod codegen_packages_swift;
mod codegen_schema_c;
pub mod codegen_swift;
pub mod codegen_zig;
mod cpp;
pub mod delivery;
pub mod desktop;
pub mod direct;
mod direct_blood;
mod direct_c;
mod direct_cpp;
mod direct_kotlin;
mod direct_laser;
mod direct_swift;
mod direct_zig;
mod host_test;
pub mod ir;
mod kotlin;
#[cfg(test)]
mod kotlin_android_tests;
mod kotlin_maven;
pub mod kotlin_native;
mod kotlin_native_desktop;
mod kotlin_scope;
mod laser;
#[cfg(test)]
mod random_tests;
pub mod rust_naming;
mod rust_streams;
mod services;
mod streams;
pub use streams::app_streams;
mod swift;
#[cfg(test)]
mod swift_android_tests;
mod swift_cross;
mod swift_desktop;
mod swift_pkg;
#[cfg(test)]
mod swift_pkg_tests;
pub mod swift_sdk;
mod swift_wasm;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod typed_blood_tests;
#[cfg(test)]
mod typed_c_tests;
#[cfg(test)]
mod typed_cpp_tests;
#[cfg(test)]
mod typed_kotlin_tests;
#[cfg(test)]
mod typed_laser_tests;
#[cfg(test)]
mod typed_swift_tests;
#[cfg(test)]
mod typed_tests;
#[cfg(test)]
mod typed_zig_tests;
mod zig;

pub use blood::{blood_types_source, find_blood, REQUIRED_BLOOD_VERSION};
pub use c::{c_headers, c_types_source};
pub use capabilities::Host;
pub use codegen::{ContractPlans, StringEnumDecl, TaggedEnumDecl, TaggedVariantDecl};
pub use cpp::{cpp_headers, cpp_types_source};
pub use delivery::delivery_digest;
pub use desktop::{
    build_shared, check_desktop, library_file, uses_any, DesktopAppCode, EXPORT as DESKTOP_EXPORT,
};
pub use host_test::{build_host_libraries, BuiltHostLibrary};
pub use kotlin::{
    android_dependency_inputs, check_kotlin_tools, check_kotlin_wasm_tools, kotlin_types_source,
    stage_android_dependencies, KotlinDevCompiler,
};
/// The Android verifier checks the same class that the JNI shim opens for each library.
pub fn kotlin_entry_class(source: &Path) -> String {
    source
        .parent()
        .and_then(kotlin_scope::namespace)
        .map_or_else(
            || "ExactAppEntry".to_owned(),
            |name| format!("{name}.ExactAppEntry"),
        )
}

pub use kotlin_maven::{cmp_maven_version, kotlin_manifest_placeholders};
pub use kotlin_native::{
    build_kotlin_native_cdylib, check_kotlin_native_tools, KotlinNativeDevCompiler,
    REQUIRED_KOTLIN_NATIVE_VERSION,
};
pub use laser::{find_laser, laser_types_source, REQUIRED_LASER_COMMIT, REQUIRED_LASER_SHORT};
pub use services::{
    active_stream, check_service_grants, services_for_plan, services_need, uses_blocking,
    ServicesNeed,
};
pub use swift::swift_types_source;
pub use swift_sdk::{
    check_swift_android_tools, check_swift_wasm_tools, find_swift_android_sdk,
    find_swift_org_toolchain, find_swift_wasm_sdk, REQUIRED_SWIFT_VERSION,
};
pub use zig::{find_zig, zig_types_source, REQUIRED_ZIG_VERSION};

use oxc_allocator::Allocator;
use oxc_parser::Parser as OxcParser;
use oxc_span::SourceType;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::UNIX_EPOCH,
};

pub const FILE: &str = "app.rs";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Language {
    Rust,
    C,
    Cpp,
    Zig,
    Laser,
    Blood,
    Swift,
    Kotlin,
}

/// Whether a test can use the compiler of `language`. A machine without it says so and skips the
/// test, unless `EXACT_REQUIRE_ALL_LANGS=1`.
#[doc(hidden)]
pub fn test_compiler(language: Language) -> bool {
    has_compiler(language, false)
}

/// The same for a test that runs `language` in the browser, which Xcode's Swift can't compile for.
#[doc(hidden)]
pub fn test_web_compiler(language: Language) -> bool {
    has_compiler(language, true)
}

fn has_compiler(language: Language, web: bool) -> bool {
    let found: Result<(), String> = match language {
        Language::Zig => find_zig(&[]).map(|_| ()),
        Language::Laser => find_laser(&[]).map(|_| ()),
        Language::Blood => find_blood(&[]).map(|_| ()),
        Language::Swift => {
            if cfg!(target_os = "macos") && !web {
                Ok(())
            } else {
                find_swift_org_toolchain(&[], web).map(|_| ())
            }
        }
        Language::Kotlin => {
            if cfg!(windows) {
                check_kotlin_native_tools(&[])
            } else {
                check_kotlin_tools()
            }
        }
        _ => return true,
    };
    let Err(why) = found else { return true };
    assert!(
        std::env::var_os("EXACT_REQUIRE_ALL_LANGS").is_none_or(|v| v != "1"),
        "EXACT_REQUIRE_ALL_LANGS=1: {why}"
    );
    eprintln!("skipped: {why}");
    false
}

impl Language {
    pub const ALL: [Self; 8] = [
        Self::Rust,
        Self::C,
        Self::Cpp,
        Self::Zig,
        Self::Laser,
        Self::Blood,
        Self::Swift,
        Self::Kotlin,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Rust => "rust",
            Self::C => "c",
            Self::Cpp => "cpp",
            Self::Zig => "zig",
            Self::Laser => "laser",
            Self::Blood => "blood",
            Self::Swift => "swift",
            Self::Kotlin => "kotlin",
        }
    }

    pub const fn file_name(self) -> &'static str {
        match self {
            Self::Rust => "app.rs",
            Self::C => "app.c",
            Self::Cpp => "app.cpp",
            Self::Zig => "app.zig",
            Self::Laser => "app.lsr",
            Self::Blood => "app.blood",
            Self::Swift => "app.swift",
            Self::Kotlin => "app.kt",
        }
    }

    pub const fn entry_symbol(self) -> &'static str {
        match self {
            Self::Rust => "exact_library_rust",
            Self::C => "exact_library_c",
            Self::Cpp => "exact_library_cpp",
            Self::Zig => "exact_library_zig",
            Self::Laser => "exact_library_laser",
            Self::Blood => "exact_library_blood",
            Self::Swift => "exact_library_swift",
            Self::Kotlin => "exact_library_kotlin",
        }
    }

    pub const fn supports_direct(self) -> bool {
        matches!(
            self,
            Self::Rust
                | Self::C
                | Self::Cpp
                | Self::Zig
                | Self::Laser
                | Self::Blood
                | Self::Swift
                | Self::Kotlin
        )
    }

    pub const fn needs_plans(self) -> bool {
        matches!(
            self,
            Self::Rust
                | Self::C
                | Self::Cpp
                | Self::Zig
                | Self::Laser
                | Self::Blood
                | Self::Swift
                | Self::Kotlin
        )
    }

    pub const fn work_subdir(self) -> &'static str {
        match self {
            Self::Rust => "cargo",
            Self::C => "c",
            Self::Cpp => "cpp",
            Self::Zig => "zig",
            Self::Laser => "laser",
            Self::Blood => "blood",
            Self::Swift => "swift",
            Self::Kotlin => "kotlin",
        }
    }

    pub const fn export_hint(self) -> &'static str {
        match self {
            Self::Rust => "exact_app::export!",
            Self::C | Self::Cpp => "EXACT_EXPORT",
            Self::Zig => "pub const exact_sources",
            Self::Laser => "const EXACT_SOURCES",
            Self::Blood => "pub const EXACT_SOURCES",
            Self::Swift | Self::Kotlin => "exactExport",
        }
    }

    /// Refuses a language on a host that does not support it with the sentence from
    /// `app-library/tables/capabilities.toml` (P15).
    pub fn check_host(self, host: Host) -> Result<(), String> {
        capabilities::check_capability("resource", self.id(), host)
    }

    /// The exported source names declared in the text of this language's app file. The export
    /// line must start in column 0 and appear exactly once.
    pub fn sources_in(self, text: &str) -> Result<Vec<String>, String> {
        match self {
            Self::Rust => Ok(direct::parse_export_header(text)?.sources),
            Self::C => Ok(direct_c::parse_c_export_header(text)?.sources),
            Self::Cpp => Ok(direct_cpp::parse_cpp_export_header(text)?.sources),
            Self::Zig => Ok(direct_zig::parse_zig_export_header(text)?.sources),
            Self::Laser => Ok(direct_laser::parse_laser_export_header(text)?.sources),
            Self::Blood => Ok(direct_blood::parse_blood_export_header(text)?.sources),
            Self::Swift => Ok(direct_swift::parse_swift_export_header(text)?.sources),
            Self::Kotlin => Ok(direct_kotlin::parse_kotlin_export_header(text)?.sources),
        }
    }
}

pub(crate) fn is_ident(arg: &str) -> bool {
    let mut chars = arg.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

mod providers;
use providers::{detect_for_target, provider_package};
pub use providers::{provider_conflict, provider_root, provider_roots_for, supplies_missing};

/// Each static archive has one entry. The matching host and compiler walk the
/// libraries in manifest order. A standalone dynamic library keeps the SDK name.
pub fn entry_symbols(langs: &[Language]) -> Vec<String> {
    langs
        .iter()
        .enumerate()
        .map(|(i, lang)| {
            let name = lang.entry_symbol();
            if langs[..i].contains(lang) {
                format!("{name}_{i}")
            } else {
                name.to_owned()
            }
        })
        .collect()
}

pub(crate) fn entry_path(app: &Path, lang: Language) -> PathBuf {
    app.join(lang.file_name())
}

/// Finds every compiled app code file in `app` and checks that `host` supports each one.
pub fn detect_all_for(app: &Path, host: Host) -> Result<Vec<(Language, PathBuf)>, String> {
    let found = providers::detect(app, host)?;
    for (lang, _) in &found {
        lang.check_host(host)?;
    }
    let has = |language| found.iter().any(|(lang, _)| *lang == language);
    if host == Host::Windows && has(Language::Kotlin) {
        for other in [Language::Swift, Language::Blood]
            .into_iter()
            .filter(|&l| has(l))
        {
            return Err(format!(
                "On Windows app.kt cannot be in one app with {}: Kotlin/Native links with MinGW's C runtime and {} with Microsoft's. Remove one of them.",
                other.file_name(),
                other.file_name()
            ));
        }
    }
    Ok(found)
}

/// The linker gives WebAssembly 64 KB of stack, and can place it where too deep a call overwrites
/// the library's data. This is `rustc`'s choice: 1 MB, below the data, so such a call traps.
pub(crate) const WASM_STACK: [&str; 2] = ["-zstack-size=1048576", "--stack-first"];

/// Any compiled code file the app selects.
pub fn file(app: &Path, host: Host) -> Option<PathBuf> {
    std::iter::once(app.to_owned())
        .chain(
            provider_roots_for(app, host)
                .into_iter()
                .map(|(_, dir)| dir),
        )
        .flat_map(|dir| {
            Language::ALL
                .into_iter()
                .map(move |lang| dir.join(lang.file_name()))
        })
        .find(|path| path.is_file())
}

/// The package is part of the wire name. Each library still implements its local method.
pub fn qualified_source(package: &str, name: &str) -> String {
    format!("{package}.{name}")
}

fn source_names(
    app: &Path,
    file: &Path,
    lang: Language,
    text: &str,
) -> Result<Vec<String>, String> {
    let mut names = lang.sources_in(text)?;
    if file.parent() != Some(app) {
        if let Some(package) = provider_package(file) {
            for name in &mut names {
                *name = qualified_source(&package, name);
            }
        }
    }
    Ok(names)
}

/// Exported source names grouped by compiled language in `app`.
pub fn sources_by_language(app: &Path, host: Host) -> Result<Vec<(Language, Vec<String>)>, String> {
    let langs = providers::detect(app, host)?;
    let mut out = Vec::with_capacity(langs.len());
    for (lang, file) in langs {
        let text = fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        out.push((lang, source_names(app, &file, lang, &text)?));
    }
    Ok(out)
}

/// All sources named across every compiled code file in `app`. The others are `app.ts`'s.
pub fn sources(app: &Path, host: Host) -> Result<Vec<String>, String> {
    let by_lang = sources_by_language(app, host)?;
    let mut seen: BTreeMap<String, Language> = BTreeMap::new();
    let mut all = Vec::new();
    for (lang, list) in by_lang {
        for name in list {
            if let Some(prev) = seen.insert(name.clone(), lang) {
                return Err(format!(
                    "{} and {} both answer `{name}`. Remove it from one of them.",
                    prev.file_name(),
                    lang.file_name()
                ));
            }
            all.push(name);
        }
    }
    Ok(all)
}

/// The sources that an `app.rs` text names.
pub fn sources_in(text: &str) -> Result<Vec<String>, String> {
    Language::Rust.sources_in(text)
}

/// Value export names declared by `app.ts`, following relative `export * from '...'` re-exports
/// inside `app`.
pub fn ts_exported_names_in(app: &Path) -> Result<BTreeSet<String>, String> {
    let mut visited = BTreeSet::new();
    let mut exports = BTreeSet::new();
    collect_ts_exports(app, &app.join("app.ts"), &mut visited, &mut exports)?;
    Ok(exports)
}

/// Whether `app.ts` (or a relative local module it imports) imports `"exact:app"` or
/// `"exact:table"`. Syntax errors return `Ok(false)` so the TypeScript build reports them.
pub fn ts_imports_direct(app: &Path) -> Result<bool, String> {
    let entry = app.join("app.ts");
    if !entry.is_file() {
        return Ok(false);
    }
    let mut visited = BTreeSet::new();
    collect_ts_direct_imports(app, &entry, &mut visited)
}

/// Whether `app` has any compiled file exporting direct functions imported by `app.ts`.
pub fn uses_direct(app: &Path, host: Host) -> bool {
    let Ok(langs) = providers::detect(app, host) else {
        return false;
    };
    langs.iter().any(|(l, _)| l.supports_direct())
        && ts_imports_direct(app).unwrap_or(false)
        && direct::inspect(app, host).is_ok_and(|surface| !surface.functions.is_empty())
}

pub(crate) fn refuse_non_direct_lang(lang: Language) -> String {
    capabilities::check_capability("direct", lang.id(), Host::Hostless)
        .expect_err("non-direct language capability is refused in capabilities.toml")
}

fn collect_ts_direct_imports(
    root: &Path,
    file: &Path,
    visited: &mut BTreeSet<PathBuf>,
) -> Result<bool, String> {
    let key = file.canonicalize().unwrap_or_else(|_| file.to_path_buf());
    if !visited.insert(key) {
        return Ok(false);
    }
    let source = fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let allocator = Allocator::default();
    let st = SourceType::from_path(file).unwrap_or_else(|_| SourceType::ts());
    let parsed = OxcParser::new(&allocator, &source, st).parse();
    if !parsed.diagnostics.is_empty() {
        return Ok(false);
    }
    let Some(dir) = file.parent() else {
        return Ok(false);
    };
    let root_canon = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    for spec in parsed.module_record.requested_modules.keys() {
        let spec = spec.as_str();
        if matches!(spec, "exact:app" | "exact:table") || spec.starts_with("exact:app/") {
            return Ok(true);
        }
        if !(spec.starts_with("./") || spec.starts_with("../")) {
            continue;
        }
        if let Some(target) = resolve_local_ts(dir, spec) {
            let canon = target.canonicalize().unwrap_or_else(|_| target.clone());
            if canon.starts_with(&root_canon) && collect_ts_direct_imports(root, &target, visited)?
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn collect_ts_exports(
    root: &Path,
    file: &Path,
    visited: &mut BTreeSet<PathBuf>,
    exports: &mut BTreeSet<String>,
) -> Result<(), String> {
    let key = file.canonicalize().unwrap_or_else(|_| file.to_path_buf());
    if !visited.insert(key) {
        return Ok(());
    }
    let source = fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let allocator = Allocator::default();
    let st = SourceType::from_path(file).unwrap_or_else(|_| SourceType::ts());
    let parsed = OxcParser::new(&allocator, &source, st).parse();
    if let Some(error) = parsed.diagnostics.first() {
        return Err(format!("{} failed to parse: {error}", file.display()));
    }
    for entry in parsed
        .module_record
        .local_export_entries
        .iter()
        .chain(&parsed.module_record.indirect_export_entries)
    {
        if !entry.is_type {
            if let Some(span) = entry.export_name.span() {
                exports.insert(
                    span.source_text(&source)
                        .trim_matches(['"', '\''])
                        .to_owned(),
                );
            }
        }
    }
    let Some(dir) = file.parent() else {
        return Ok(());
    };
    let root_canon = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    for star in &parsed.module_record.star_export_entries {
        let Some(req) = &star.module_request else {
            continue;
        };
        let spec = req.name.as_str();
        if !(spec.starts_with("./") || spec.starts_with("../")) {
            continue;
        }
        if let Some(target) = resolve_local_ts(dir, spec) {
            let canon = target.canonicalize().unwrap_or_else(|_| target.clone());
            if canon.starts_with(&root_canon) {
                collect_ts_exports(root, &target, visited, exports)?;
            }
        }
    }
    Ok(())
}

fn resolve_local_ts(dir: &Path, spec: &str) -> Option<PathBuf> {
    let base = dir.join(spec);
    if base.is_file() {
        return Some(base);
    }
    for ext in ["ts", "tsx", "mts", "js", "mjs"] {
        let p = base.with_extension(ext);
        if p.is_file() {
            return Some(p);
        }
    }
    for idx in [
        "index.ts",
        "index.tsx",
        "index.mts",
        "index.js",
        "index.mjs",
    ] {
        let p = base.join(idx);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

/// Shared source-ownership check for all hosts across every compiled file in `app`: refuses
/// `exact:app` / `exact:table` imports when no compiled language present supports direct
/// functions, refuses duplicate source ownership between two compiled files or between a compiled
/// file and `app.ts`, and validates direct function uniqueness.
pub fn check_all_sources(
    app: &Path,
    host: Host,
    plan_sources: &[String],
) -> Result<Vec<(Language, Vec<String>)>, String> {
    let langs = providers::detect(app, host)?;
    if langs.is_empty() {
        return Ok(Vec::new());
    }
    if !langs.iter().any(|(l, _)| l.supports_direct()) && ts_imports_direct(app)? {
        return Err(refuse_non_direct_lang(langs[0].0));
    }

    let ts_exports = if !plan_sources.is_empty() && app.join("app.ts").is_file() {
        Some(ts_exported_names_in(app)?)
    } else {
        None
    };

    let mut owned: BTreeMap<String, Language> = BTreeMap::new();
    let mut by_lang = Vec::with_capacity(langs.len());
    for (lang, path) in langs {
        let exported = if lang == Language::Cpp {
            direct_cpp::cpp_exports(path.parent().unwrap(), delivery::config_target(host))?
                .for_entry(&path)
                .sources
        } else {
            let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            source_names(app, &path, lang, &text)?
        };
        for name in &exported {
            if let Some(prev) = owned.insert(name.clone(), lang) {
                return Err(format!(
                    "{} and {} both answer `{name}`. Remove it from one of them.",
                    prev.file_name(),
                    lang.file_name()
                ));
            }
        }
        if let Some(ts) = &ts_exports {
            if let Some(name) = plan_sources
                .iter()
                .find(|name| exported.contains(name) && ts.contains(name.as_str()))
            {
                return Err(format!(
                    "{} and app.ts both answer `{name}`. Remove it from one of them.",
                    lang.file_name()
                ));
            }
        }
        by_lang.push((lang, exported));
    }
    // A module or `store.rs` can answer a source whose name the Rust code also uses.
    if owned.values().any(|lang| *lang == Language::Rust)
        && !["modules", "store.rs"]
            .iter()
            .any(|own| app.join(own).exists())
    {
        let answered = |name: &String| {
            owned.contains_key(name) || ts_exports.as_ref().is_some_and(|ts| ts.contains(name))
        };
        let rust = code_text::compiled_code(app, host, None);
        let written = |name: &&String| {
            let method = format!("fn {}(&self", rust_naming::field_name(name));
            (rust.iter()).any(|c| c.language == Language::Rust && c.text.contains(&method))
        };
        if let Some(name) = plan_sources.iter().filter(|n| !answered(n)).find(written) {
            return Err(format!(
                "app.rs has `{name}`, but not in its `exact_app::export!` list. Add `{name}` there."
            ));
        }
    }
    // Validate no duplicate direct function names across compiled files.
    let _ = direct::inspect(app, host)?;
    Ok(by_lang)
}

/// The grants of an app, one on each line. Its library reads them as it opens, so a wrong one is
/// refused before.
pub fn grants(manifest: &serde_json::Value) -> Result<String, String> {
    let lines = manifest["grants"].as_array().into_iter().flatten();
    let lines: Vec<_> = lines.filter_map(|line| line.as_str()).collect();
    for line in &lines {
        if let Some(service) = line.strip_prefix("net.dns-sd ") {
            if !exact_grants::is_service_type(service) {
                return Err(
                    "app.json: write a Bonjour type such as net.dns-sd _speaker._tcp.".into(),
                );
            }
        } else if capability(line).starts_with("net.") {
            let words: Vec<_> = line.split_whitespace().collect();
            if words[1..] == [exact_grants::LOCAL_NETWORK, exact_grants::DEVELOPMENT] {
                return Err(format!(
                    "app.json: write `{} local-network` without `development`.",
                    words[0]
                ));
            }
            exact_grants::GrantSet::parse(line).map_err(|why| format!("app.json: {why}"))?;
        } else if capability(line) == "secret.keep" {
            let words: Vec<_> = line.split_whitespace().collect();
            if words.len() != 2 || words[1].is_empty() {
                return Err("app.json: write `secret.keep <key>` with one secret name.".into());
            }
        }
    }
    Ok(lines.join("\n"))
}

/// Where the requests of the code can use plain HTTP (LLP 1133.036 D5).
pub fn plain_http(manifest: &serde_json::Value) -> Result<exact_grants::PlainHttp, String> {
    let grants = grants(manifest)?;
    let fetch = grants
        .lines()
        .filter(|line| capability(line) == "net.fetch");
    let fetch = fetch.collect::<Vec<_>>().join("\n");
    Ok(exact_grants::GrantSet::parse(&fetch)?.plain_http())
}

/// Writes the C file that names every compiled library of this app, its grants, and the source
/// names the build expects the compiled libraries to export.
pub fn write_entry(
    work: &Path,
    manifest: &serde_json::Value,
    entry_symbols: &[String],
    expected_sources: &[String],
) -> Result<PathBuf, String> {
    let grants = grants(manifest)?;
    let sources_joined = expected_sources.join("\n");
    let grant_bytes: String = grants.bytes().map(|byte| format!("{byte},")).collect();
    let source_bytes: String = sources_joined
        .bytes()
        .map(|byte| format!("{byte},"))
        .collect();
    let mut decls = String::new();
    for sym in entry_symbols {
        decls.push_str(&format!("const void *{sym}(const void *);\n"));
    }
    let list = entry_symbols.join(", ");
    let text = format!(
        "#include <stddef.h>\n#include <stdint.h>\n\
         typedef const void *(*library)(const void *);\n{decls}\
         static const library entries[] = {{{list}}};\n\
         static const uint8_t grants[] = {{{grant_bytes}0}};\n\
         static const uint8_t sources[] = {{{source_bytes}0}};\n\
         static const struct {{ const library *entries; size_t count; const uint8_t *grants; size_t length; const uint8_t *sources; size_t sources_length; }}\n\
         libraries = {{entries, {}, grants, {}, sources, {}}};\n\
         #ifdef _WIN32\n__declspec(dllexport)\n#endif\n\
         const void *exact_app_libraries(void) {{ return &libraries; }}\n",
        entry_symbols.len(),
        grants.len(),
        sources_joined.len(),
    );
    fs::create_dir_all(work).map_err(|e| format!("{}: {e}", work.display()))?;
    let file = work.join("entry.c");
    write_changed(&file, &text)?;
    Ok(file)
}

fn capability(grant: &str) -> &str {
    grant.split_whitespace().next().unwrap_or_default()
}

/// Whether the code can send a request, so that the host links a sender.
pub fn sends(manifest: &serde_json::Value) -> bool {
    let mut lines = manifest["grants"].as_array().into_iter().flatten();
    lines.any(|line| {
        line.as_str()
            .is_some_and(|line| capability(line) == "net.fetch")
    })
}

/// Whether the app declares any `net.websocket` grant so the host links its native WebSocket client.
pub fn opens_sockets(manifest: &serde_json::Value) -> bool {
    manifest["grants"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|line| {
            line.as_str()
                .is_some_and(|line| capability(line) == "net.websocket")
        })
}

/// Whether the app declares any `secret.keep` grant so the host links its native secret store.
pub fn keeps_secrets(manifest: &serde_json::Value) -> bool {
    manifest["grants"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|line| {
            line.as_str()
                .is_some_and(|line| capability(line) == "secret.keep")
        })
}

/// Whether the app declares any `background_tasks` or `background.sync` grant.
pub fn has_background_tasks(manifest: &serde_json::Value) -> bool {
    manifest["background_tasks"]
        .as_array()
        .is_some_and(|rows| !rows.is_empty())
        || manifest["grants"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|line| {
                line.as_str()
                    .is_some_and(|line| capability(line) == "background.sync")
            })
}

/// Computes a 64-bit FNV-1a stamp over string keys, file metadata (`path`, canonical path, size,
/// mtime — without reading large binaries or spawning subprocesses), and source file bytes.
pub(crate) fn fingerprint(
    extra: &[&str],
    meta_files: &[&Path],
    content_files: &[PathBuf],
) -> Result<String, String> {
    let mut hash: u64 = 0xcbf29ce484222325;
    let mut mix = |bytes: &[u8]| {
        for &b in bytes {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x100000001b3);
        }
        hash ^= 0xff;
        hash = hash.wrapping_mul(0x100000001b3);
    };
    for part in extra {
        mix(part.as_bytes());
    }
    for file in meta_files {
        mix(file.to_string_lossy().as_bytes());
        if let Ok(canon) = fs::canonicalize(file) {
            mix(canon.to_string_lossy().as_bytes());
        }
        let meta = fs::metadata(file).map_err(|e| format!("{}: {e}", file.display()))?;
        mix(&meta.len().to_le_bytes());
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0u128, |d| d.as_nanos());
        mix(&mtime.to_le_bytes());
    }
    for file in content_files {
        mix(file.to_string_lossy().as_bytes());
        let bytes = fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
        mix(&bytes);
    }
    Ok(format!("{hash:016x}\n"))
}

/// Exclusive lock on a work folder (`.exact.lock`), serializing concurrent builds in one folder.
pub struct WorkLock(#[allow(dead_code)] fs::File);

pub fn lock_work(dir: &Path) -> Result<WorkLock, String> {
    fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let path = dir.join(".exact.lock");
    let file = fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .open(&path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    file.lock()
        .map_err(|e| format!("lock {}: {e}", path.display()))?;
    Ok(WorkLock(file))
}

pub(crate) fn env_value<'a>(env: &'a [(&'a str, &'a str)], key: &str) -> Option<&'a str> {
    env.iter().rev().find_map(|&(k, v)| (k == key).then_some(v))
}

pub(crate) fn is_system_path(path: &Path) -> bool {
    path.file_name().and_then(|n| n.to_str()) == Some("SDKSettings.json")
        || [
            "/Applications/",
            "/System/",
            "/usr/",
            "/opt/homebrew/",
            "/Library/",
        ]
        .iter()
        .any(|p| path.starts_with(p))
}

/// Runs `build` and writes `stamp_path` unless `ready` is true and `stamp_path` matches `stamp`.
pub(crate) fn cached(
    stamp_path: &Path,
    stamp: &str,
    ready: bool,
    build: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    if ready && fs::read_to_string(stamp_path).ok().as_deref() == Some(stamp) {
        return Ok(());
    }
    let _ = fs::remove_file(stamp_path);
    build()?;
    fs::write(stamp_path, stamp.as_bytes()).map_err(|e| format!("{}: {e}", stamp_path.display()))
}

pub(crate) fn collect_ext(dir: &Path, ext: &str) -> Result<Vec<PathBuf>, String> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some(ext))
        .collect();
    files.sort();
    if files.is_empty() {
        return Err(format!("no .{ext} sources in {}", dir.display()));
    }
    Ok(files)
}

pub(crate) fn write_depfile<'a>(
    library: &Path,
    files: impl IntoIterator<Item = &'a Path>,
) -> Result<(), String> {
    let esc = |p: &Path| p.to_string_lossy().replace(' ', "\\ ");
    let mut line = format!("{}:", esc(library));
    for path in files {
        line.push(' ');
        line.push_str(&esc(path));
    }
    line.push('\n');
    let dep = library.with_extension("d");
    fs::write(&dep, line.as_bytes()).map_err(|e| format!("{}: {e}", dep.display()))
}

/// The shared build folder that `exact check` and `exact test` reuse for compiled app code
/// (LLP 1279 D5, LLP 1279.000 D6).
pub fn check_work_dir(app: &Path) -> PathBuf {
    for apps in app.ancestors().filter(|p| p.ends_with("apps")) {
        let Some(root) = apps.parent() else { continue };
        if root.join("loop/tables/units.toml").is_file()
            && root.join("cli/tables/operations.toml").is_file()
        {
            if let Ok(rel) = app.strip_prefix(root) {
                return root.join("target/app-code-check").join(rel);
            }
        }
    }
    app.join(".exact/app-code-check")
}

/// The Rust/Clang target triple for the machine running `exact check` or `exact test`.
pub fn host_target() -> String {
    format!(
        "{}-{}",
        std::env::consts::ARCH,
        match std::env::consts::OS {
            "macos" => "apple-darwin",
            "linux" => "unknown-linux-gnu",
            "windows" => "pc-windows-msvc",
            _ => "unknown-unknown",
        }
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrateType {
    StaticLib,
    Cdylib,
}

impl CrateType {
    fn as_str(self) -> &'static str {
        match self {
            Self::StaticLib => "staticlib",
            Self::Cdylib => "cdylib",
        }
    }

    fn artifact(self, target: &str) -> &'static str {
        match self {
            Self::StaticLib if target.contains("windows-msvc") => "exact_app_code.lib",
            Self::StaticLib => "libexact_app_code.a",
            Self::Cdylib if target.starts_with("wasm32") => "exact_app_code.wasm",
            Self::Cdylib if target.contains("apple") => "libexact_app_code.dylib",
            Self::Cdylib if target.contains("windows") => "exact_app_code.dll",
            Self::Cdylib => "libexact_app_code.so",
        }
    }
}

pub struct Package<'a> {
    pub app: &'a Path,
    /// Exact checkout (or installed toolchain root) containing `app-library/`.
    pub root: &'a Path,
    /// Keeps compiler outputs for the next build.
    pub work: &'a Path,
    pub target: &'a str,
    pub crate_type: CrateType,
    pub env: &'a [(&'a str, &'a str)],
    /// Whole-Contract and per-host plans for typed `app.rs` (`exact_types`). Required for `app.rs`.
    pub plans: Option<&'a ContractPlans>,
}

pub struct Built {
    pub library: PathBuf,
    /// Every file that it was compiled from.
    pub files: Vec<PathBuf>,
    /// Extra linker flags (e.g. `-framework Accelerate`, `-lm`) requested in `app.json`.
    pub link_flags: Vec<String>,
    /// SwiftPM resource `.bundle` directories to copy into the app bundle.
    pub resource_bundles: Vec<PathBuf>,
    /// Selected `.framework` slices from SwiftPM `.xcframework` binary targets.
    pub frameworks: Vec<PathBuf>,
}

struct PreparedRust {
    manifest: PathBuf,
    work: PathBuf,
    app: PathBuf,
    package: PathBuf,
    author: cargo_toml::AuthorManifest,
    extra_files: Vec<PathBuf>,
}

/// Relative build directory for a selected library, also used when the
/// Android packager takes the Kotlin jars and their native dependencies.
pub fn library_work(root: &Path, source: &Path) -> PathBuf {
    let folder = source.parent().unwrap_or(root);
    if folder == root {
        return PathBuf::new();
    }
    let package = provider_package(source).expect("a module library has a declaration");
    Path::new("modules").join(package)
}

impl Package<'_> {
    fn for_source<T>(&self, source: &Path, f: impl FnOnce(&Package<'_>) -> T) -> T {
        let app = source.parent().unwrap_or(self.app);
        if app == self.app {
            return f(self);
        }
        let work = self.work.join(library_work(self.app, source));
        f(&Package {
            app,
            work: &work,
            ..*self
        })
    }

    pub fn build_lang(&self, lang: Language, release: bool) -> Result<Built, String> {
        let lock = lock_work(self.work)?;
        self.build_lang_with_lock(lang, release, &lock)
    }

    pub fn build_lang_with_lock(
        &self,
        lang: Language,
        release: bool,
        _lock: &WorkLock,
    ) -> Result<Built, String> {
        let source = detect_for_target(self.app, self.target)?
            .into_iter()
            .find_map(|(language, file)| (language == lang).then_some(file))
            .unwrap_or_else(|| entry_path(self.app, lang));
        if !source.is_file() {
            return Err(format!(
                "{} is missing in {}",
                lang.file_name(),
                self.app.display()
            ));
        }
        self.for_source(&source, |pkg| {
            let built = pkg.build_entry(lang, &source, release, lang.entry_symbol())?;
            if release && self.signed_updates() {
                delivery::check(pkg, &source, lang, &built.files)?;
            }
            Ok(built)
        })
    }

    fn build_entry(
        &self,
        lang: Language,
        source: &Path,
        release: bool,
        symbol: &str,
    ) -> Result<Built, String> {
        match lang {
            Language::Rust => self.build_rust(release, symbol),
            Language::C => self.build_c(release, source, symbol),
            Language::Cpp => self.build_cpp(source, release, symbol),
            Language::Zig => self.build_zig(source, release, symbol),
            Language::Laser => self.build_laser(source, release, symbol),
            Language::Blood => self.build_blood(source, release, symbol),
            Language::Swift => self.build_swift(release, source, symbol),
            Language::Kotlin => self.build_kotlin(release, source, symbol),
        }
    }

    pub fn build_all(&self, release: bool) -> Result<Vec<(Language, Built)>, String> {
        let lock = lock_work(self.work)?;
        self.build_all_with_lock(release, &lock)
    }

    pub fn build_all_with_lock(
        &self,
        release: bool,
        lock: &WorkLock,
    ) -> Result<Vec<(Language, Built)>, String> {
        self.build_all_with_compiler(release, lock, None)
    }

    pub fn build_all_with_compiler(
        &self,
        release: bool,
        _lock: &WorkLock,
        compiler: Option<&mut KotlinNativeDevCompiler>,
    ) -> Result<Vec<(Language, Built)>, String> {
        self.compile_all(release, release && self.signed_updates(), compiler)
    }

    fn signed_updates(&self) -> bool {
        self.plans.is_some_and(|plans| plans.signed_updates)
    }

    fn compile_all(
        &self,
        release: bool,
        verify: bool,
        mut compiler: Option<&mut KotlinNativeDevCompiler>,
    ) -> Result<Vec<(Language, Built)>, String> {
        let langs = detect_for_target(self.app, self.target)?;
        if langs.is_empty() {
            return Err(format!(
                "no compiled app code file in {}",
                self.app.display()
            ));
        }
        let symbols = entry_symbols(&langs.iter().map(|(lang, _)| *lang).collect::<Vec<_>>());
        let mut out = Vec::with_capacity(langs.len());
        for ((lang, source), symbol) in langs.into_iter().zip(symbols) {
            let entry = match self.crate_type {
                CrateType::StaticLib => symbol.as_str(),
                CrateType::Cdylib if lang == Language::Swift => symbol.as_str(),
                CrateType::Cdylib => lang.entry_symbol(),
            };
            let built = self.for_source(&source, |pkg| match (lang, compiler.as_deref_mut()) {
                (Language::Kotlin, Some(dev)) if !release => {
                    pkg.compile_native(false, &source, Some(dev), entry)
                }
                _ => pkg.build_entry(lang, &source, release, entry),
            })?;
            if verify {
                delivery::check(self, &source, lang, &built.files)?;
            }
            out.push((lang, built));
        }
        Ok(out)
    }

    /// Builds the single compiled language in `app` (used by single-language tests and tools).
    pub fn build(&self, release: bool) -> Result<Built, String> {
        let lock = lock_work(self.work)?;
        let langs = detect_for_target(self.app, self.target)?;
        let (lang, _) = langs
            .into_iter()
            .next()
            .ok_or_else(|| format!("no compiled app code file in {}", self.app.display()))?;
        self.build_lang_with_lock(lang, release, &lock)
    }

    /// Type-checks every compiled language present in `app` (Rust via `cargo check`, C via
    /// `clang -fsyntax-only` against generated `exact_types.h`).
    pub fn check_all(&self, release: bool) -> Result<(), String> {
        let lock = lock_work(self.work)?;
        self.check_all_with_lock(release, &lock)
    }

    pub fn check_all_with_lock(&self, release: bool, _lock: &WorkLock) -> Result<(), String> {
        // A type check alone cannot tell us which files the compiler read.
        if self.signed_updates() {
            return self.compile_all(release, true, None).map(drop);
        }
        for (lang, source) in detect_for_target(self.app, self.target)? {
            self.for_source(&source, |pkg| {
                match lang {
                    Language::Rust => {
                        let prep = pkg.prepare_rust(release, lang.entry_symbol())?;
                        let cargo = pkg.cargo_command(&prep, "check", release);
                        let res = run(cargo, "check app.rs");
                        if res.is_ok() {
                            prep.author
                                .sync_lock_after(&prep.app, &prep.package, release)?;
                        }
                        res?;
                    }
                    Language::C => {
                        pkg.check_c(&source)?;
                    }
                    Language::Cpp => {
                        pkg.check_cpp(&source)?;
                    }
                    Language::Zig => {
                        pkg.check_zig(&source)?;
                    }
                    Language::Laser => {
                        pkg.check_laser(&source)?;
                    }
                    Language::Blood => {
                        pkg.check_blood(&source)?;
                    }
                    Language::Swift => {
                        if pkg.target.contains("android")
                            || pkg.target.contains("linux")
                            || pkg.target.contains("windows")
                            || pkg.target.starts_with("wasm32")
                            || (cfg!(target_os = "macos") && apple_target(pkg.target).is_ok())
                        {
                            pkg.check_swift(&source, release)?;
                        }
                    }
                    Language::Kotlin => {
                        pkg.check_kotlin(&source, release)?;
                    }
                }
                Ok::<_, String>(())
            })?;
        }
        Ok(())
    }

    fn prepare_rust(&self, release: bool, symbol: &str) -> Result<PreparedRust, String> {
        // Cargo runs in another folder.
        let absolute = |path: &Path| {
            path.canonicalize()
                .map_err(|e| format!("{}: {e}", path.display()))
        };
        fs::create_dir_all(self.work.join("package")).map_err(|e| e.to_string())?;
        let (app, work) = (absolute(self.app)?, absolute(self.work)?);
        let package = work.join("package");
        let path_toml = |path: &Path| toml::Value::try_from(path).map_err(|e| e.to_string());
        let release_profile = if self.target.starts_with("wasm32") {
            "opt-level = \"z\"\nlto = true\ncodegen-units = 1\npanic = \"abort\"\nstrip = true"
        } else {
            "opt-level = 3\nlto = true\ncodegen-units = 1\ndebug = \"line-tables-only\""
        };
        let sdk_path = self.root.join("app-library/sdk");
        let plans = self
            .plans
            .ok_or_else(|| "app.rs requires compiled Contract plans for exact_types.".to_owned())?;
        let source = entry_path(&app, Language::Rust);
        let rs_text =
            fs::read_to_string(&source).map_err(|e| format!("{}: {e}", source.display()))?;
        let decl = direct::rust_exports(&rs_text, Some(&app), self.target)?.for_entry(&source);
        let direct_surface = direct::inspect_for_build(&app, &rs_text)?;

        // Generate `package/types` (`exact_types` crate).
        let types_dir = package.join("types");
        fs::create_dir_all(types_dir.join("src")).map_err(|e| e.to_string())?;
        let sdk_toml = path_toml(&sdk_path)?;
        write_changed(
            &types_dir.join("Cargo.toml"),
            &format!(
                "[package]\nname = \"exact-types\"\nversion = \"0.0.0\"\nedition = \"2021\"\npublish = false\n\n\
                 [dependencies]\nexact-app = {{ path = {sdk_toml} }}\n"
            ),
        )?;
        let ir = ir::build(plans, &decl, &direct_surface)?;
        let types_src = codegen::render_rust_entry(&ir, symbol)?;
        write_changed(&types_dir.join("src/lib.rs"), &types_src)?;
        codegen_packages::prepare_rust_crate(&package, &app, &sdk_path, plans)?;

        // Validate and merge optional `<app>/Cargo.toml` and sync `<app>/Cargo.lock`.
        let app = source.parent().unwrap().to_owned();
        let author = cargo_toml::load(&app)?;
        author.sync_lock_before(&app, &package, release)?;
        let mut deps_section = author.render_dependencies(&sdk_path)?;
        if ir.screenshot_reads.is_some() {
            let fs = path_toml(&self.root.join("fs"))?;
            deps_section.push_str(&format!("\n[dependencies.exact-fs]\npath = {fs}\n"));
        }

        let manifest_text = format!(
            "[package]\nname = \"exact-app-code\"\nversion = \"0.0.0\"\nedition = \"2021\"\npublish = false\n\n\
             [lib]\npath = {}\ncrate-type = [\"{}\"]\n\n\
             {deps_section}\n\
             [profile.dev]\ndebug = \"line-tables-only\"\n\n\
             [profile.release]\n{release_profile}\n\n[workspace]\n",
            path_toml(&source)?,
            self.crate_type.as_str(),
        );
        let manifest = package.join("Cargo.toml");
        write_changed(&manifest, &manifest_text)?;

        let extra_files = author.files.clone();
        Ok(PreparedRust {
            manifest,
            work,
            app,
            package,
            author,
            extra_files,
        })
    }

    fn cargo_command(&self, prep: &PreparedRust, subcommand: &str, release: bool) -> Command {
        let mut cargo = Command::new("cargo");
        // The checkout names the compiler.
        cargo
            .current_dir(self.root)
            .arg(subcommand)
            .args((!prep.author.present).then_some("--offline"))
            .args((prep.author.present && release).then_some("--locked"))
            .args(["--quiet", "--target", self.target])
            .args(release.then_some("--release"))
            .arg("--manifest-path")
            .arg(&prep.manifest)
            .arg("--target-dir")
            .arg(prep.work.join("cargo"))
            // Cargo then takes no flag or wrapper from the author's own configuration, such as one
            // that ends the app at a panic.
            .env("CARGO_ENCODED_RUSTFLAGS", "")
            .env("RUSTC_WRAPPER", "")
            .env("RUSTC_WORKSPACE_WRAPPER", "");
        for &(key, value) in self.env {
            cargo.env(key, value);
        }
        cargo
    }

    fn build_rust(&self, release: bool, symbol: &str) -> Result<Built, String> {
        let prep = self.prepare_rust(release, symbol)?;
        let cargo = self.cargo_command(&prep, "build", release);
        run(cargo, "compile app.rs")?;
        self.finish_rust(prep, release, self.crate_type.artifact(self.target))
    }

    fn finish_rust(
        &self,
        prep: PreparedRust,
        release: bool,
        artifact: &str,
    ) -> Result<Built, String> {
        prep.author
            .sync_lock_after(&prep.app, &prep.package, release)?;
        let mut extra = prep.extra_files;
        let author_lock = prep.app.join("Cargo.lock");
        if author_lock.is_file() && !extra.contains(&author_lock) {
            extra.push(author_lock);
        }
        let extra_list: String = extra
            .iter()
            .map(|p| format!("{}\n", p.to_string_lossy()))
            .collect();
        write_changed(&prep.package.join("extra-files.txt"), &extra_list)?;
        let mut built = self.built_artifact("cargo", release, artifact)?;
        for file in extra {
            if !built.files.contains(&file) {
                built.files.push(file);
            }
        }
        Ok(built)
    }

    /// All files that the last builds across every compiled language in `app` were compiled from.
    pub fn built_files(&self, release: bool) -> Vec<PathBuf> {
        let mut all = BTreeSet::new();
        if let Ok(langs) = detect_for_target(self.app, self.target) {
            for (lang, source) in langs {
                if let Ok(built) =
                    self.for_source(&source, |pkg| pkg.built_in(lang.work_subdir(), release))
                {
                    all.extend(built.files);
                }
            }
        }
        all.into_iter().collect()
    }

    pub(crate) fn built_in(&self, dir: &str, release: bool) -> Result<Built, String> {
        self.built_artifact(dir, release, self.crate_type.artifact(self.target))
    }

    fn built_artifact(&self, dir: &str, release: bool, artifact: &str) -> Result<Built, String> {
        let library = self
            .work
            .join(dir)
            .join(self.target)
            .join(if release { "release" } else { "debug" })
            .join(artifact);
        let record = library.with_extension("d");
        let text = fs::read_to_string(&record).map_err(|e| format!("{}: {e}", record.display()))?;
        let mut files = depends(&text);
        if dir == "cargo" {
            if let Ok(extra) = fs::read_to_string(self.work.join("package/extra-files.txt")) {
                for line in extra.lines().filter(|l| !l.is_empty()) {
                    let path = PathBuf::from(line);
                    if !files.contains(&path) {
                        files.push(path);
                    }
                }
            }
        }
        Ok(Built {
            library,
            files,
            link_flags: Vec::new(),
            resource_bundles: Vec::new(),
            frameworks: Vec::new(),
        })
    }
}

/// The files in a Makefile dependency record (Cargo `.d`, clang `-MMD`, or swiftc `-emit-dependencies`),
/// with `\ ` for a space and `\` line continuations.
pub(crate) fn depends(record: &str) -> Vec<PathBuf> {
    let joined = record.replace("\\\r\n", " ").replace("\\\n", " ");
    let files = joined.split_once(": ").map_or("", |(_, files)| files);
    let files = files.lines().next().unwrap_or_default();
    let files = files.replace("\\ ", "\0");
    let files = files.split_whitespace();
    files.map(|file| file.replace('\0', " ").into()).collect()
}

pub fn write_changed(file: &Path, text: &str) -> Result<(), String> {
    if fs::read(file).ok().as_deref() == Some(text.as_bytes()) {
        return Ok(());
    }
    fs::write(file, text).map_err(|e| format!("{}: {e}", file.display()))
}

pub fn run(command: Command, what: &str) -> Result<(), String> {
    run_output(command, what).map(drop)
}

fn run_output(mut command: Command, what: &str) -> Result<Vec<u8>, String> {
    let out = command.output().map_err(|e| format!("{what}: {e}"))?;
    if out.status.success() {
        return Ok(out.stdout);
    }
    let stderr = String::from_utf8_lossy(&out.stderr);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let detail = match (stderr.trim().is_empty(), stdout.trim().is_empty()) {
        (false, _) => stderr.into_owned(),
        (true, false) => stdout.into_owned(),
        (true, true) => format!("exited with {}", out.status),
    };
    Err(format!("{what}:\n{detail}"))
}
