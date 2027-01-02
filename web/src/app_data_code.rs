//! Compiles `app.rs`, `app.c`, or `app.kt` to WebAssembly and generates the browser ES module
//! that calls it through `app-library/web/carrier.mjs` (LLP 1279 D1, D2; LLP 1279.000 D2, D3).
use crate::app_data::esm::AppModule;
use crate::resource::quote;
use exact_grants::{FetchTarget, Grant, GrantSet, Origin};
use exact_library_build::{CrateType, Package};
pub(crate) use exact_library_build::{Host, Language};
use exact_plan::{Plan, RenderPolicy, TypeKind, TypesId};
use oxc_allocator::Allocator;
use oxc_parser::Parser as OxcParser;
use oxc_span::SourceType;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};
use wasmparser::{ExternalKind, Parser as WasmParser, Payload, Validator};

#[path = "app_data_worker.rs"]
mod worker;
pub(crate) use worker::Turns;

#[path = "app_data_code_link.rs"]
mod link;
pub(crate) use link::{
    build_direct_module, check_swift_wasm, combine_all_modules, stage_kotlin_browser_assets,
    stage_swift_wasm_assets,
};

const CARRIER_JS: &str = include_str!("../../app-library/web/carrier.mjs");
const ABI_JS: &[u8] = include_bytes!("../../app-library/web/abi.mjs");
const SERVICES_JS: &str = include_str!("../../app-library/web/services.mjs");
const NET_JS: &str = include_str!("../../app-library/web/net.mjs");
const DIRECT_RUNTIME_JS: &str = include_str!("../../app-library/web/direct.mjs");
const DIRECT_POOL_JS: &str = include_str!("../../app-library/web/direct_pool.mjs");
const TARGET: &str = "wasm32-unknown-unknown";

pub(super) const REQUIRED_EXPORTS: &[(&str, ExternalKind)] = &[
    ("memory", ExternalKind::Memory),
    ("exact_library", ExternalKind::Func),
    ("exact_reserve", ExternalKind::Func),
    ("exact_open", ExternalKind::Func),
    ("exact_turn", ExternalKind::Func),
    ("exact_release", ExternalKind::Func),
    ("exact_close", ExternalKind::Func),
];

const REQUIRED_KOTLIN_EXPORTS: &[(&str, ExternalKind)] = &[
    ("exact_library", ExternalKind::Func),
    ("exact_reserve", ExternalKind::Func),
    ("exact_open", ExternalKind::Func),
    ("exact_turn", ExternalKind::Func),
    ("exact_release", ExternalKind::Func),
    ("exact_close", ExternalKind::Func),
];

/// Compiled WebAssembly output for the browser: plain Wasm (`app.rs`, `app.c`), Swift WASI
/// reactor (`app.swift`), or browser Wasm-GC (`app.kt` with compiler-emitted JS import object).
#[derive(Clone)]
pub(crate) enum CompiledCode {
    Plain(Vec<u8>),
    SwiftWasi(Vec<u8>),
    KotlinBrowser {
        wasm: Vec<u8>,
        import_object: Vec<u8>,
        js_builtins: Vec<u8>,
    },
}

/// Keeps the compiled WebAssembly per language between builds of `exact dev web`, so that an
/// edit to none of the files a language was compiled from does not recompile it.
#[derive(Default)]
pub(crate) struct Cache {
    entries: BTreeMap<(Language, PathBuf), Compiled>,
    builds: usize,
}

struct Compiled {
    app: PathBuf,
    release: bool,
    /// Digest of generated `exact_types` (tracks Contract types/sources + direct sigs).
    types_digest: Option<[u8; 32]>,
    /// Digest of optional language manifest (`Cargo.toml` / `app.json`) and `Cargo.lock`.
    manifest_digest: [Option<[u8; 32]>; 2],
    lock_digest: Option<[u8; 32]>,
    /// Every compiled file excluding `.contract` files (whose type/source effects live in `types_digest`).
    files: Vec<(PathBuf, Option<[u8; 32]>)>,
    /// Contract files watched by dev alongside `files`.
    contract_files: Vec<PathBuf>,
    code: CompiledCode,
}

impl Cache {
    #[cfg(test)]
    pub(crate) fn builds(&self) -> usize {
        self.builds
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct FetchGrants {
    pub(crate) rules: Vec<FetchRule>,
    pub(crate) ws_rules: Vec<RuleTarget>,
    pub(crate) csp_origins: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FetchRule {
    pub(crate) target: RuleTarget,
    pub(crate) methods: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum RuleTarget {
    SelfOrigin,
    Origin(String),
    Subdomains {
        proto: String,
        host: String,
        port: String,
    },
    Scheme(String),
}

pub(crate) fn has_app_rs(app: &Path) -> bool {
    exact_library_build::file(app, exact_library_build::Host::Web).is_some()
}

pub(crate) fn read_all_app_code(app: &Path) -> Result<Vec<(Language, PathBuf, Vec<u8>)>, String> {
    let found = exact_library_build::detect_all_for(app, Host::Web)?;
    if found.is_empty() {
        return Err(format!("no compiled app code file in {}", app.display()));
    }
    let mut out = Vec::with_capacity(found.len());
    for (lang, path) in found {
        let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let _ = std::str::from_utf8(&bytes)
            .map_err(|_| format!("{} must be valid UTF-8", lang.file_name()))?;
        out.push((lang, path, bytes));
    }
    Ok(out)
}

/// The `net.fetch` and `net.websocket` lines of `app.json` that a page can honor. The other lines
/// are for the app's native hosts: a call that needs one fails in the browser and says why.
pub(crate) fn parse_fetch_grants(manifest: &serde_json::Value) -> Result<FetchGrants, String> {
    let mut out = FetchGrants::default();
    let lines = manifest["grants"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(serde_json::Value::as_str);
    for raw in lines {
        let line = raw.trim();
        let mut words = line.split_whitespace();
        let cap = words.next();
        if cap == Some("net.websocket") {
            let rest: Vec<&str> = words.collect();
            if rest.first().copied() == Some("self") {
                if rest.len() != 1 {
                    return Err(format!(
                        "Invalid net.websocket grant `{line}`; use `net.websocket self` or one origin per line."
                    ));
                }
                out.ws_rules.push(RuleTarget::SelfOrigin);
                continue;
            }
            let parsed = GrantSet::parse(line)?;
            for grant in parsed.iter() {
                match grant {
                    Grant::WebSocket(origin) => {
                        push_ws_target(&mut out, FetchTarget::Origin(origin.clone()))?
                    }
                    Grant::WebSocketSubdomains(origin) => {
                        push_ws_target(&mut out, FetchTarget::Subdomains(origin.clone()))?
                    }
                    Grant::WebSocketScheme(scheme) => {
                        push_ws_target(&mut out, FetchTarget::Scheme(scheme.clone()))?
                    }
                    _ => {}
                }
            }
            continue;
        }
        if cap != Some("net.fetch") {
            continue;
        }
        let rest: Vec<&str> = words.collect();
        if rest.first().copied() == Some("self") {
            if rest.len() != 1 {
                return Err(format!(
                    "Invalid net.fetch grant `{line}`; use `net.fetch self` or one origin per line."
                ));
            }
            out.rules.push(FetchRule {
                target: RuleTarget::SelfOrigin,
                methods: None,
            });
            continue;
        }
        let parsed = GrantSet::parse(line)?;
        for grant in parsed.iter() {
            match grant {
                Grant::Fetch(origin) => {
                    push_target(&mut out, FetchTarget::Origin(origin.clone()), None)?
                }
                Grant::FetchSubdomains(origin) => {
                    push_target(&mut out, FetchTarget::Subdomains(origin.clone()), None)?
                }
                Grant::FetchScheme(scheme) => {
                    push_target(&mut out, FetchTarget::Scheme(scheme.clone()), None)?
                }
                Grant::FetchMethods { target, methods } => {
                    let list = methods.iter().map(|m| m.as_str().to_owned()).collect();
                    push_target(&mut out, target.clone(), Some(list))?;
                }
                _ => {}
            }
        }
    }
    Ok(out)
}

fn format_origin(origin: &Origin) -> String {
    let port = match (origin.scheme.as_str(), origin.port) {
        ("http", 80) | ("https", 443) | ("ws", 80) | ("wss", 443) => String::new(),
        (_, port) => format!(":{port}"),
    };
    format!("{}://{}{port}", origin.scheme, origin.host)
}

fn push_ws_target(out: &mut FetchGrants, target: FetchTarget) -> Result<(), String> {
    let rule_target = match target {
        FetchTarget::Origin(origin) => {
            let formatted = format_origin(&origin);
            if !out.csp_origins.contains(&formatted) {
                out.csp_origins.push(formatted.clone());
            }
            RuleTarget::Origin(formatted)
        }
        FetchTarget::Subdomains(origin) => {
            let port = match (origin.scheme.as_str(), origin.port) {
                ("ws", 80) | ("wss", 443) => String::new(),
                (_, port) => format!(":{port}"),
            };
            let formatted = format!("{}://*.{}{port}", origin.scheme, origin.host);
            if !out.csp_origins.contains(&formatted) {
                out.csp_origins.push(formatted);
            }
            RuleTarget::Subdomains {
                proto: format!("{}:", origin.scheme),
                host: origin.host,
                port: origin.port.to_string(),
            }
        }
        FetchTarget::Scheme(scheme) => {
            let formatted = format!("{scheme}:");
            if !out.csp_origins.contains(&formatted) {
                out.csp_origins.push(formatted.clone());
            }
            RuleTarget::Scheme(formatted)
        }
        FetchTarget::LocalNetwork { .. } => return Ok(()),
    };
    out.ws_rules.push(rule_target);
    Ok(())
}

fn push_target(
    out: &mut FetchGrants,
    target: FetchTarget,
    methods: Option<Vec<String>>,
) -> Result<(), String> {
    let rule_target = match target {
        FetchTarget::Origin(origin) => {
            let formatted = format_origin(&origin);
            if !out.csp_origins.contains(&formatted) {
                out.csp_origins.push(formatted.clone());
            }
            RuleTarget::Origin(formatted)
        }
        FetchTarget::Subdomains(origin) => {
            let port = match (origin.scheme.as_str(), origin.port) {
                ("http", 80) | ("https", 443) => String::new(),
                (_, port) => format!(":{port}"),
            };
            let formatted = format!("{}://*.{}{port}", origin.scheme, origin.host);
            if !out.csp_origins.contains(&formatted) {
                out.csp_origins.push(formatted);
            }
            RuleTarget::Subdomains {
                proto: format!("{}:", origin.scheme),
                host: origin.host,
                port: origin.port.to_string(),
            }
        }
        FetchTarget::Scheme(scheme) => {
            let formatted = format!("{scheme}:");
            if !out.csp_origins.contains(&formatted) {
                out.csp_origins.push(formatted.clone());
            }
            RuleTarget::Scheme(formatted)
        }
        FetchTarget::LocalNetwork { .. } => return Ok(()),
    };
    out.rules.push(FetchRule {
        target: rule_target,
        methods,
    });
    Ok(())
}

/// Refuses any build-time route or snapshot that would have to run a source in compiled app code.
pub(crate) fn check_build_time_rendering(
    compiled: &Plan,
    manifest: &serde_json::Value,
    rust_sources: &[String],
    file: &str,
) -> Result<(), String> {
    if rust_sources.is_empty() {
        return Ok(());
    }
    let rust: BTreeSet<&str> = rust_sources.iter().map(String::as_str).collect();
    let view = crate::plan::Plan::new(compiled);

    for (index, route) in compiled.routes.iter().enumerate() {
        if route.render != RenderPolicy::Build {
            continue;
        }
        let pattern = compiled.str(route.pattern);
        let pages = compiled.str(route.pages);
        if !pages.is_empty() && pages != exact_plan::STATIC_PAGES {
            return Err(format!(
                "Route `{pattern}` renders at build time with dynamic pages and cannot run {file}; render the route on the client or use static pages."
            ));
        }
        for guard in compiled
            .route_guards
            .iter()
            .filter(|g| g.route.0 as usize == index)
        {
            for res_idx in compiled.route_guard_resources(guard) {
                let source = compiled.str(compiled.resources[res_idx as usize].source);
                if rust.contains(source) {
                    return Err(format!(
                        "Route `{pattern}` renders at build time and its guard reads `{source}` from {file}; render the route on the client or remove `{source}` from build-time routes."
                    ));
                }
            }
        }
        let sample = if route.notfound {
            crate::routes::unmatched_address(&view)
        } else if crate::static_pages::is_static_pages_route(&view, route) {
            crate::static_pages::expand_route_documents(&view, route)
                .ok()
                .and_then(|docs| docs.into_iter().next().map(|(url, _)| url))
                .unwrap_or_else(|| crate::routes::requests::sample(pattern))
        } else {
            crate::routes::requests::sample(pattern)
        };
        if let Some(source) = route_rust_resource(&view, &sample, &rust) {
            let label = if route.notfound { "notfound" } else { pattern };
            return Err(format!(
                "Route `{label}` renders at build time and reads `{source}` from {file}; render the route on the client or move `{source}` out of build-time pages."
            ));
        }
    }

    if let Some(urls) = manifest
        .pointer("/web/url_states")
        .and_then(serde_json::Value::as_array)
    {
        for url in urls.iter().filter_map(serde_json::Value::as_str) {
            if let Some(source) = route_rust_resource(&view, url, &rust) {
                return Err(format!(
                    "Snapshot route `{url}` renders at build time and reads `{source}` from {file}; remove `{url}` from web.url_states or move `{source}` out of snapshot routes."
                ));
            }
        }
    }
    Ok(())
}

fn route_rust_resource<'a>(
    plan: &'a crate::plan::Plan<'a>,
    url: &str,
    rust: &BTreeSet<&'a str>,
) -> Option<&'a str> {
    let runner = plan.boot(url).ok()?;
    let arms = if plan.router.is_some() {
        Some(crate::regions::selection(plan, &runner))
    } else {
        None
    };
    let reached = crate::page_data::reached_resource_sources(plan, arms);
    reached
        .into_iter()
        .find_map(|name| rust.get(name.as_str()).copied())
}

pub(super) fn exact_root() -> PathBuf {
    let sdk = contract::root::sdk_root();
    if sdk.join("app-library/sdk/Cargo.toml").is_file() {
        return sdk.canonicalize().unwrap_or_else(|_| sdk.to_path_buf());
    }
    let fallback = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("workspace root");
    fallback
        .canonicalize()
        .unwrap_or_else(|_| fallback.to_path_buf())
}

fn library_dir(root_app: &Path, app: &Path, lang: Language) -> PathBuf {
    let source = app.join(lang.file_name());
    work_dir(root_app).join(exact_library_build::library_work(root_app, &source))
}

fn work_dir(app: &Path) -> PathBuf {
    for apps in app.ancestors().filter(|path| path.ends_with("apps")) {
        let Some(root) = apps.parent() else { continue };
        if root.join("loop/tables/units.toml").is_file()
            && root.join("cli/tables/operations.toml").is_file()
        {
            if let Ok(relative) = app.strip_prefix(root) {
                return root.join("target/app-code-web").join(relative);
            }
        }
    }
    app.join(".exact/app-code-web")
}

fn digest(file: &Path) -> Option<[u8; 32]> {
    Some(Sha256::digest(fs::read(file).ok()?).into())
}

fn compile_types_digest(
    app: &Path,
    lang: Language,
    plans: &exact_library_build::ContractPlans,
) -> Option<[u8; 32]> {
    let src = match lang {
        Language::Rust => exact_library_build::codegen::types_source(app, plans).ok()?,
        Language::C => exact_library_build::c_types_source(app, plans).ok()?,
        Language::Cpp => exact_library_build::cpp_types_source(app, plans).ok()?,
        Language::Zig => exact_library_build::zig_types_source(app, plans).ok()?,
        Language::Laser => exact_library_build::laser_types_source(app, plans).ok()?,
        Language::Blood => exact_library_build::blood_types_source(app, plans).ok()?,
        Language::Swift => exact_library_build::swift_types_source(app, plans).ok()?,
        Language::Kotlin => exact_library_build::kotlin_types_source(app, plans).ok()?,
    };
    Some(Sha256::digest(src.as_bytes()).into())
}

/// Compiles one compiled language in `app` to WebAssembly, unless `cache` holds the result for
/// the same files. Shows each of those files to `resolve`, so that development watches it.
#[cfg(test)]
pub(crate) fn compile_code_lang(
    app: &Path,
    lang: Language,
    plan: Option<&Plan>,
    release: bool,
    cache: Option<&mut Cache>,
    resolve: &mut crate::ResolveInput,
) -> Result<CompiledCode, String> {
    compile_code_file(app, app, lang, plan, release, cache, resolve)
}

pub(crate) fn compile_code_file(
    root_app: &Path,
    app: &Path,
    lang: Language,
    plan: Option<&Plan>,
    release: bool,
    cache: Option<&mut Cache>,
    resolve: &mut crate::ResolveInput,
) -> Result<CompiledCode, String> {
    lang.check_host(Host::Web)?;
    let plans = if lang.needs_plans() {
        Some(contract::app_code_plans(root_app, plan, Some("web"))?)
    } else {
        None
    };
    let current_types = plans
        .as_ref()
        .and_then(|p| compile_types_digest(app, lang, p));
    let current_manifest = [
        digest(&exact_library_build::code_config::manifest_path(app)),
        if lang == Language::Rust {
            digest(&app.join("Cargo.toml"))
        } else {
            None
        },
    ];
    let current_lock = match lang {
        Language::Rust => digest(&app.join("Cargo.lock")),
        Language::Swift => digest(&app.join("Package.resolved")),
        _ => None,
    };
    let key = (lang, app.to_path_buf());
    let last = cache.as_deref().and_then(|cache| cache.entries.get(&key));
    if let Some(last) = last.filter(|last| {
        last.app == app
            && last.release == release
            && last.types_digest == current_types
            && last.manifest_digest == current_manifest
            && last.lock_digest == current_lock
    }) {
        // Also when this build fails, because the error can be in one of them.
        for (file, _) in &last.files {
            let _ = resolve(file);
        }
        for file in &last.contract_files {
            let _ = resolve(file);
        }
        let mut files = last.files.iter();
        if files.all(|(file, was)| was.is_some() && digest(file) == *was) {
            return Ok(last.code.clone());
        }
    }
    let root = exact_root();
    if lang == Language::C {
        for file in exact_library_build::c_headers(app, &root, TARGET, &[]) {
            let _ = resolve(&file);
        }
    } else if lang == Language::Cpp {
        for file in exact_library_build::cpp_headers(app, &root, TARGET, &[]) {
            let _ = resolve(&file);
        }
    }
    let work = library_dir(root_app, app, lang);
    let lock = exact_library_build::lock_work(&work)?;
    let began = SystemTime::now();
    let built = Package {
        app,
        root: &root,
        work: &work,
        target: TARGET,
        crate_type: CrateType::Cdylib,
        env: &[],
        plans: plans.as_ref(),
    }
    .build_lang_with_lock(lang, release, &lock)?;
    for file in &built.files {
        let _ = resolve(file);
    }
    let library = &built.library;
    let wasm = fs::read(library).map_err(|e| format!("{}: {e}", library.display()))?;
    let code = if lang == Language::Kotlin {
        check_kotlin_wasm(&wasm)?;
        let out_dir = library
            .parent()
            .ok_or("missing Kotlin/Wasm output folder")?;
        let import_object = fs::read(out_dir.join("exact_app_code.import-object.mjs"))
            .map_err(|e| format!("read Kotlin/Wasm import object: {e}"))?;
        let js_builtins = fs::read(out_dir.join("exact_app_code.js-builtins.mjs"))
            .map_err(|e| format!("read Kotlin/Wasm js-builtins: {e}"))?;
        CompiledCode::KotlinBrowser {
            wasm,
            import_object,
            js_builtins,
        }
    } else if lang == Language::Swift {
        check_swift_wasm(&wasm)?;
        CompiledCode::SwiftWasi(wasm)
    } else {
        check_plain_wasm(&wasm, lang)?;
        CompiledCode::Plain(wasm)
    };
    if let Some(cache) = cache {
        let contract_files = plans
            .as_ref()
            .map(|p| p.contract_files.clone())
            .unwrap_or_default();
        let files = built
            .files
            .into_iter()
            .filter(|file| !contract_files.contains(file))
            .map(|file| {
                let generated = file.starts_with(&work);
                let changed = fs::metadata(&file).and_then(|file| file.modified());
                let of = digest(&file)
                    .filter(|_| generated || changed.is_ok_and(|changed| changed < began));
                (file, of)
            });
        let updated_lock = match lang {
            Language::Rust => digest(&app.join("Cargo.lock")),
            Language::Swift => digest(&app.join("Package.resolved")),
            _ => None,
        };
        cache.entries.insert(
            key,
            Compiled {
                app: app.to_owned(),
                release,
                types_digest: current_types,
                manifest_digest: current_manifest,
                lock_digest: updated_lock,
                files: files.collect(),
                contract_files,
                code: code.clone(),
            },
        );
        cache.builds += 1;
    }
    Ok(code)
}

pub(crate) fn check_plain_wasm(module: &[u8], lang: Language) -> Result<(), String> {
    let file = lang.file_name();
    Validator::new()
        .validate_all(module)
        .map_err(|e| format!("{file} built an invalid WebAssembly module: {e}"))?;
    let mut memories = 0usize;
    let mut exports = BTreeMap::new();
    for payload in WasmParser::new(0).parse_all(module) {
        match payload.map_err(|e| e.to_string())? {
            Payload::ImportSection(section) => {
                for import in section {
                    let import = import.map_err(|e| e.to_string())?;
                    let allowed = import.module == "exact"
                        && matches!(import.name, "wake" | "read")
                        && matches!(import.ty, wasmparser::TypeRef::Func(_));
                    if !allowed {
                        return Err(format!(
                            "{file} imports `{}.{}`, which plain WebAssembly app code does not allow; remove the host import or crate feature that requires it.",
                            import.module, import.name
                        ));
                    }
                }
            }
            Payload::MemorySection(section) => {
                for memory in section {
                    let memory = memory.map_err(|e| e.to_string())?;
                    memories += 1;
                    if memory.shared || memory.memory64 {
                        return Err(format!(
                            "{file} must use one private 32-bit WebAssembly memory."
                        ));
                    }
                }
            }
            Payload::ExportSection(section) => {
                for export in section {
                    let export = export.map_err(|e| e.to_string())?;
                    exports.insert(export.name.to_owned(), export.kind);
                }
            }
            _ => {}
        }
    }
    if memories != 1 {
        return Err(format!(
            "{file} produced {memories} WebAssembly memories and requires one."
        ));
    }
    let hint = lang.export_hint();
    for &(name, kind) in REQUIRED_EXPORTS {
        if exports.get(name) != Some(&kind) {
            return Err(format!(
                "{file} WebAssembly module does not export `{name}`; export it with {hint}."
            ));
        }
    }
    Ok(())
}

/// Validates a Kotlin/Wasm browser-kind WebAssembly module (Wasm-GC + JS string builtins +
/// standardized exception handling). Accepts only the imports Exact and the Kotlin standard
/// library need, refusing author `js(...)`, `external`, and `@WasmImport` declarations.
pub(crate) fn check_kotlin_wasm(module: &[u8]) -> Result<(), String> {
    Validator::new()
        .validate_all(module)
        .map_err(|e| format!("app.kt built an invalid WebAssembly module: {e}"))?;
    let mut exports = BTreeMap::new();
    for payload in WasmParser::new(0).parse_all(module) {
        match payload.map_err(|e| e.to_string())? {
            Payload::ImportSection(section) => {
                for import in section {
                    let import = import.map_err(|e| e.to_string())?;
                    let allowed = match import.module {
                        "./exact-host.mjs" => {
                            matches!(import.name, "wake" | "read" | "grow")
                                && matches!(import.ty, wasmparser::TypeRef::Func(_))
                        }
                        "wasm:js-string" => matches!(import.ty, wasmparser::TypeRef::Func(_)),
                        "'" => matches!(import.ty, wasmparser::TypeRef::Global(_)),
                        "intrinsics" => {
                            (import.name == "memory"
                                && matches!(
                                    import.ty,
                                    wasmparser::TypeRef::Memory(_) | wasmparser::TypeRef::Global(_)
                                ))
                                || (import.name == "tag"
                                    && matches!(import.ty, wasmparser::TypeRef::Tag(_)))
                        }
                        "js_code" => {
                            // The Kotlin compiler forbids user code from declaring `package kotlin.*`,
                            // so `kotlin.*` `js_code` keys come exclusively from the Kotlin stdlib.
                            if !import.name.starts_with("kotlin.")
                                || !matches!(import.ty, wasmparser::TypeRef::Func(_))
                            {
                                return Err(format!(
                                    "app.kt uses `{}` via JavaScript interop (`js(...)` or `external`), which Exact does not allow on the web; keep app logic in portable Kotlin.",
                                    import.name
                                ));
                            }
                            true
                        }
                        _ => false,
                    };
                    if !allowed {
                        return Err(format!(
                            "app.kt imports `{}.{}`, which Exact does not allow on the web; remove the `@WasmImport` declaration.",
                            import.module, import.name
                        ));
                    }
                }
            }
            Payload::ExportSection(section) => {
                for export in section {
                    let export = export.map_err(|e| e.to_string())?;
                    exports.insert(export.name.to_owned(), export.kind);
                }
            }
            _ => {}
        }
    }
    for &(name, kind) in REQUIRED_KOTLIN_EXPORTS {
        if exports.get(name) != Some(&kind) {
            return Err(format!(
                "app.kt WebAssembly module does not export `{name}`; check exactExport in app.kt."
            ));
        }
    }
    Ok(())
}

pub(crate) fn hash12(bytes: &[u8]) -> String {
    let hex = format!("{:x}", Sha256::digest(bytes));
    hex[..12].to_owned()
}

pub(super) fn direct_runtime_js(carrier_file: &str) -> String {
    DIRECT_RUNTIME_JS.replace("'./carrier.mjs'", &quote(&format!("./{carrier_file}")))
}

pub(super) fn direct_pool_js(runtime_file: &str) -> String {
    DIRECT_POOL_JS.replace("'./direct.mjs'", &quote(&format!("./{runtime_file}")))
}

pub(crate) fn add_mjs_asset(
    assets: &mut BTreeMap<String, Vec<u8>>,
    extra_modules: &mut Vec<String>,
    stem: &str,
    bytes: Vec<u8>,
) -> String {
    let file = format!("{stem}.{}.mjs", hash12(&bytes));
    let path = format!("assets/{file}");
    assets.insert(path.clone(), bytes);
    if !extra_modules.contains(&path) {
        extra_modules.push(path);
    }
    file
}

pub(crate) fn decoder_services(assets: &mut BTreeMap<String, Vec<u8>>) -> String {
    let mut extra = vec![];
    let abi = add_mjs_asset(assets, &mut extra, "exact-abi", ABI_JS.to_vec());
    let services = SERVICES_JS.replace("'./abi.mjs'", &quote(&format!("./{abi}")));
    add_mjs_asset(assets, &mut extra, "exact-services", services.into_bytes())
}

pub(super) fn add_carrier_assets(
    assets: &mut BTreeMap<String, Vec<u8>>,
    extra_modules: &mut Vec<String>,
) -> String {
    carrier_assets(assets, extra_modules, false).0
}

fn carrier_assets(
    assets: &mut BTreeMap<String, Vec<u8>>,
    extra_modules: &mut Vec<String>,
    in_worker: bool,
) -> (String, String) {
    let mut add = |stem: &str, bytes: Vec<u8>| add_mjs_asset(assets, extra_modules, stem, bytes);
    let link = |js: &str, from: &str, file: &str| {
        js.replace(&format!("'./{from}.mjs'"), &quote(&format!("./{file}")))
    };
    let abi_file = add("exact-abi", ABI_JS.to_vec());
    let services_src = link(SERVICES_JS, "abi", &abi_file);
    let services_file = add("exact-services", services_src.into_bytes());
    let net_src = link(&link(NET_JS, "abi", &abi_file), "services", &services_file);
    let net_file = add("exact-net", net_src.into_bytes());
    let (template, batch) = worker::carrier(in_worker);
    let carrier_src = link(
        &link(&template, "abi", &abi_file),
        "services",
        &services_file,
    );
    let carrier_src = link(&carrier_src, "net", &net_file);
    (add("exact-library", carrier_src.into_bytes()), batch)
}

/// Generates the ES module for compiled app code sources alongside content-addressed assets.
/// `rust_sources` are the exports exposed to the web plan; `rust_offered` are every source the
/// compiled file exports, verified when the library opens.
pub(crate) fn build_code_module(
    app: Option<&Path>,
    plan: &Plan,
    rust_sources: &[String],
    rust_offered: &[String],
    code: CompiledCode,
    turns: Turns,
    grants: &FetchGrants,
    account: bool,
    module_prefix: &str,
    wasm_prefix: &str,
) -> Result<AppModule, String> {
    let mut assets = BTreeMap::new();
    let mut extra_modules = Vec::new();
    let (carrier_file, batch) = carrier_assets(
        &mut assets,
        &mut extra_modules,
        matches!(turns, Turns::Worker { .. }),
    );

    let (wasm_bytes, wasm_file, kotlin_files, swift_adapter) = match code {
        CompiledCode::Plain(wasm) => {
            let file = format!("{wasm_prefix}.{}.wasm", hash12(&wasm));
            (wasm, file, None, None)
        }
        CompiledCode::SwiftWasi(wasm) => {
            let file = format!("{wasm_prefix}.{}.wasm", hash12(&wasm));
            let adapter = stage_swift_wasm_assets(&mut assets, &mut extra_modules);
            (wasm, file, None, Some(adapter))
        }
        CompiledCode::KotlinBrowser {
            wasm,
            import_object,
            js_builtins,
        } => {
            let wasm_file = format!("{wasm_prefix}.{}.wasm", hash12(&wasm));
            let pair = stage_kotlin_browser_assets(
                &import_object,
                &js_builtins,
                &mut assets,
                &mut extra_modules,
            )?;
            (wasm, wasm_file, Some(pair), None)
        }
    };

    let wasm_path = format!("assets/{wasm_file}");
    let runtime_js = direct_runtime_js(&carrier_file);
    let runtime_file = format!("exact-direct-rt.{}.mjs", hash12(runtime_js.as_bytes()));
    let worker = match turns {
        Turns::Inline => None,
        Turns::Worker { restartable } => Some((
            worker::stage(
                &mut assets,
                &mut extra_modules,
                kotlin_files.as_ref(),
                swift_adapter.as_deref(),
                &batch,
            ),
            restartable,
            crate::chunk_api::inline_digest(&wasm_bytes),
        )),
    };
    let (js, uses_direct_rt) = generate_esm(
        app,
        plan,
        rust_sources,
        rust_offered,
        (&wasm_file, needs_ahead(&wasm_bytes)),
        &carrier_file,
        &runtime_file,
        kotlin_files
            .as_ref()
            .map(|(adapter, imports)| (adapter.as_str(), imports.as_str())),
        swift_adapter.as_deref(),
        worker,
        grants,
        account,
    )?;
    verify_esm(&js)?;

    let js_hash = hash12(js.as_bytes());
    let asset_path = format!("assets/{module_prefix}.{js_hash}.mjs");
    if uses_direct_rt {
        let _ = add_mjs_asset(
            &mut assets,
            &mut extra_modules,
            "exact-direct-rt",
            runtime_js.into_bytes(),
        );
    }
    assets.insert(asset_path.clone(), js.into_bytes());
    assets.insert(wasm_path.clone(), wasm_bytes);

    Ok(AppModule {
        asset_path,
        exports: rust_sources.iter().cloned().collect(),
        assets,
        wasm_paths: vec![wasm_path],
        extra_modules,
        fetch_origins: grants.csp_origins.clone(),
        ..AppModule::default()
    })
}

#[allow(clippy::too_many_arguments)]
fn generate_esm(
    app: Option<&Path>,
    plan: &Plan,
    rust_sources: &[String],
    rust_offered: &[String],
    (wasm_file, ahead): (&str, bool),
    carrier_file: &str,
    runtime_file: &str,
    kotlin: Option<(&str, &str)>,
    swift_adapter: Option<&str>,
    worker: Option<(String, bool, String)>,
    grants: &FetchGrants,
    account: bool,
) -> Result<(String, bool), String> {
    let mut rows = Vec::with_capacity(rust_sources.len());
    let mut needs_writer = false;
    let mut needs_empty_args = false;
    let mut needs_ibsl_enc = false;
    let mut needs_ibsl_dec = false;
    for name in rust_sources {
        let row = plan
            .sources
            .iter()
            .find(|s| plan.str(s.name) == name)
            .ok_or_else(|| format!("Contract declares no source `{name}`."))?;
        let mut scalar_count = 0usize;
        for pid in row.params.iter() {
            let ty = plan.source_params[pid.0 as usize].ty;
            if exact_slab::flat_list_layout(plan, ty).is_some() {
                needs_ibsl_enc = true;
            } else {
                scalar_count += 1;
            }
        }
        if exact_slab::flat_list_layout(plan, row.ty).is_some() {
            needs_ibsl_dec = true;
        }
        if scalar_count == 0 {
            needs_empty_args = true;
        } else {
            needs_writer = true;
        }
        rows.push((name.as_str(), row));
    }

    let mut pkg_rows = Vec::new();
    let mut seen_pkgs = BTreeSet::new();
    let view = crate::plan::Plan::new(plan);
    for mrow in &plan.modules {
        if !(mrow.send || mrow.live) {
            continue;
        }
        let pkg = plan.str(mrow.package);
        let decl = plan.str(mrow.declared);
        if !seen_pkgs.insert((pkg, decl)) {
            continue;
        }
        let ext = crate::modules::row_name(&view, mrow);
        let src = &plan.sources[mrow.source.0 as usize];
        pkg_rows.push((pkg, decl, ext, mrow.live, src));
    }
    if !pkg_rows.is_empty() {
        needs_writer = true;
    }

    let mut js = String::new();
    writeln!(
        js,
        "import {{start,createWebNetService as $net}} from {};",
        quote(&format!("./{carrier_file}"))
    )
    .unwrap();
    let needs_ibsl = needs_ibsl_enc || needs_ibsl_dec;
    if needs_ibsl {
        let mut imports = Vec::new();
        if needs_ibsl_enc {
            imports.push("encodeIbsl as $ibsl");
        }
        if needs_ibsl_dec {
            imports.push("decodeIbsl as $dibsl");
        }
        writeln!(
            js,
            "import {{{}}} from {};",
            imports.join(","),
            quote(&format!("./{runtime_file}"))
        )
        .unwrap();
    }
    if let Some((adapter_file, imports_file)) = kotlin {
        writeln!(
            js,
            "import {{adaptKotlinWasm as $KA,KOTLIN_WASM_OPTIONS as $KO}} from {};",
            quote(&format!("./{adapter_file}"))
        )
        .unwrap();
        writeln!(
            js,
            "import {{importObject as $KI}} from {};",
            quote(&format!("./{imports_file}"))
        )
        .unwrap();
    }
    if let Some(adapter_file) = swift_adapter {
        writeln!(
            js,
            "import {{adaptSwiftWasm as $SA}} from {};",
            quote(&format!("./{adapter_file}"))
        )
        .unwrap();
    }
    let expected_list = rust_offered
        .iter()
        .map(|s| quote(s))
        .collect::<Vec<_>>()
        .join(",");
    writeln!(
        js,
        "const $W=new URL({},import.meta.url),$T=[{expected_list}],$d=new TextDecoder('utf-8',{{fatal:true,ignoreBOM:true}}),$K=['a number','a bool','a string','unit','null','an option','an array','an object'];",
        quote(&format!("./{wasm_file}"))
    )
    .unwrap();
    if needs_empty_args {
        writeln!(js, "const $A0=new Uint8Array([6,0,0,0,0]);").unwrap();
    }
    if needs_writer {
        js.push_str("const $e=new TextEncoder();\n");
        if worker.is_some() {
            js.push_str(&WRITER_JS.replace(
                "s(x){const u=",
                "s(x){if(typeof x!=='string')throw TypeError('expected a string');const u=",
            ));
        } else {
            js.push_str(WRITER_JS);
        }
    }
    js.push_str(READER_JS);
    emit_net_service(&mut js, grants);
    emit_pkg_service(app, plan, &pkg_rows, &mut js)?;
    if let Some((script, restartable, digest)) = worker {
        let options = if kotlin.is_some() { ",$KO" } else { "" };
        writeln!(js, "let $mod;const $load=()=>$mod??=WebAssembly.compileStreaming(fetch($W,{{integrity:'sha256-{digest}'}}){options}).then(compiled=>({{compiled,expected:$T,url:new URL('./{script}',import.meta.url),restartable:{restartable}}})).catch(e=>{{$mod=null;throw e;}});").unwrap();
    } else if kotlin.is_some() {
        js.push_str(
            "let $mod;const $load=()=>$mod??=WebAssembly.compileStreaming(fetch($W),$KO).then($m=>$KA($m,$KI)).catch(e=>{$mod=null;throw e;});\n",
        );
    } else if swift_adapter.is_some() {
        js.push_str(
            "let $mod;const $load=()=>$mod??=WebAssembly.compileStreaming(fetch($W)).then($m=>$SA($m)).catch(e=>{$mod=null;throw e;});\n",
        );
    } else {
        let (ahead, then) = if ahead {
            (AHEAD_JS, ".then($ahead)")
        } else {
            ("", "")
        };
        writeln!(
            js,
            "{ahead}let $mod;const $load=()=>$mod??=WebAssembly.compileStreaming(fetch($W)){then}.catch(e=>{{$mod=null;throw e;}});",
        )
        .unwrap();
    }

    let mut body = String::new();
    for (i, (name, row)) in rows.iter().enumerate() {
        let params: Vec<String> = (0..row.params.len).map(|j| format!("$a{j}")).collect();
        let mut scalar_params = Vec::new();
        let mut table_exprs = Vec::new();
        for (j, pid) in row.params.iter().enumerate() {
            let ty = plan.source_params[pid.0 as usize].ty;
            if let Some(layout) = exact_slab::flat_list_layout(plan, ty) {
                let spec = ibsl_spec_js(plan, ty, &layout)?;
                table_exprs.push(format!("$ibsl($a{j},{spec})"));
            } else {
                scalar_params.push((j, ty));
            }
        }
        let mut encode = String::new();
        // A File argument borrows an object URL until the call or its returned stream ends.
        let has_writer = !scalar_params.is_empty();
        let args_expr = if !has_writer {
            "$A0"
        } else {
            writeln!(
                encode,
                "const $w=new $Wr();try{{$w.c(6,{});",
                scalar_params.len()
            )
            .unwrap();
            for (j, ty) in scalar_params {
                let expr = encode_value(plan, ty, &format!("$a{j}"), 0)?;
                writeln!(encode, "{expr};").unwrap();
            }
            "$w.out()"
        };
        let tables_arg = if table_exprs.is_empty() {
            String::new()
        } else {
            format!(",[{}]", table_exprs.join(","))
        };
        let decode = decode_value(plan, row.ty, 0)?;
        let raw_expr = match plan.type_(row.ty).kind {
            TypeKind::String => "if($raw)return $b64($b);",
            _ => "if($raw)throw $bad('a string');",
        };
        let table_decode = if let Some(layout) = exact_slab::flat_list_layout(plan, row.ty) {
            let spec = ibsl_spec_js(plan, row.ty, &layout)?;
            format!("if($b.byteLength>=64&&$b[0]===73&&$b[1]===66&&$b[2]===83&&$b[3]===76)return $dibsl($b,{spec});")
        } else {
            String::new()
        };
        let (stream_writer, cleanup) = if has_writer {
            (",$w", "}finally{$w.close();}")
        } else {
            ("", "")
        };
        writeln!(
            body,
            "async function $f{i}({}){{{encode}const $dec=($b,$raw)=>{{{raw_expr}{table_decode}const $r=new $Rd($b),$v={decode};$r.end();return $v;}};const $res=await $ask({},{args_expr}{tables_arg});if($res&&$res.__exactStream)return $strm($res,$dec{stream_writer});return $dec($res,false);{cleanup}}}",
            params.join(","),
            quote(name),
        )
        .unwrap();
    }

    js.push_str(LIBRARY_JS);
    js.push_str(&body);
    let close = quote(CLOSE);
    let with = quote(WITH);
    let host = quote(HOST);
    if account {
        let sources = rows.iter().enumerate();
        let sources = sources.map(|(i, (name, _))| format!("[{}]:of($f{i})", quote(name)));
        let sources: Vec<String> = sources.collect();
        writeln!(
            js,
            "export function create(){{const g=$g,of=f=>async(...a)=>{{if(g!==$g)throw $gone();return f(...a);}};return {{{},{close}:$close,{with}:$with,{host}:$host}};}}\nexport {{$close as {close},$host as {host}}};",
            sources.join(",")
        )
        .unwrap();
    } else {
        let sources = rows.iter().enumerate();
        let sources = sources.map(|(i, (name, _))| format!("$f{i} as {}", quote(name)));
        let sources: Vec<String> = sources.collect();
        writeln!(
            js,
            "export {{{},$close as {close},$with as {with},$host as {host}}};",
            sources.join(",")
        )
        .unwrap();
    }
    Ok((js, needs_ibsl))
}

#[path = "app_data_code_pkg.rs"]
pub(super) mod pkg;
use pkg::{emit_pkg_service, BytesShape};

fn emit_net_service(js: &mut String, grants: &FetchGrants) {
    if grants.rules.is_empty() {
        js.push_str("const $allow=()=>false;\n");
    } else {
        let checks: Vec<String> = grants
            .rules
            .iter()
            .map(|rule| {
                let target = match &rule.target {
                    RuleTarget::SelfOrigin => "u.origin===globalThis.location?.origin".to_owned(),
                    RuleTarget::Origin(origin) => format!("u.origin==={}", quote(origin)),
                    RuleTarget::Subdomains { proto, host, port } => {
                        let dot_host = format!(".{host}");
                        format!(
                            "(u.protocol==={}&&(u.port||(u.protocol==='https:'?'443':'80'))==={}&&!/^\\.|\\.\\./.test(u.hostname)&&u.hostname.endsWith({}))",
                            quote(proto),
                            quote(port),
                            quote(&dot_host),
                        )
                    }
                    RuleTarget::Scheme(scheme) => format!("u.protocol==={}", quote(scheme)),
                };
                match &rule.methods {
                    Some(methods) => {
                        let list = methods
                            .iter()
                            .map(|m| quote(m))
                            .collect::<Vec<_>>()
                            .join(",");
                        format!("({target}&&[{list}].includes(m))")
                    }
                    None => target,
                }
            })
            .collect();
        writeln!(
            js,
            "function $allow(u,m){{return (u.protocol==='http:'||u.protocol==='https:')&&({});}}",
            checks.join("||")
        )
        .unwrap();
    }
    if grants.ws_rules.is_empty() {
        js.push_str("const $allowWs=()=>false;\n");
    } else {
        let ws_checks: Vec<String> = grants
            .ws_rules
            .iter()
            .map(|target| match target {
                RuleTarget::SelfOrigin => "(globalThis.location&&u.host===globalThis.location.host&&((globalThis.location.protocol==='https:'&&u.protocol==='wss:')||(globalThis.location.protocol==='http:'&&u.protocol==='ws:')))".to_owned(),
                RuleTarget::Origin(origin) => format!("u.origin==={}", quote(origin)),
                RuleTarget::Subdomains { proto, host, port } => {
                    let dot_host = format!(".{host}");
                    format!(
                        "(u.protocol==={}&&(u.port||(u.protocol==='wss:'?'443':'80'))==={}&&!/^\\.|\\.\\./.test(u.hostname)&&u.hostname.endsWith({}))",
                        quote(proto),
                        quote(port),
                        quote(&dot_host),
                    )
                }
                RuleTarget::Scheme(scheme) => format!("u.protocol==={}", quote(scheme)),
            })
            .collect();
        writeln!(
            js,
            "function $allowWs(u){{return (u.protocol==='ws:'||u.protocol==='wss:')&&({});}}",
            ws_checks.join("||")
        )
        .unwrap();
    }
    js.push_str("const $netSvc=$net({allowHttp:$allow,allowWs:$allowWs});\n");
}

fn encode_value(plan: &Plan, ty: TypesId, expr: &str, depth: usize) -> Result<String, String> {
    if depth > 64 {
        return Err("a source argument type nests deeper than 64".into());
    }
    let row = plan.type_(ty);
    Ok(match row.kind {
        TypeKind::Number => format!("$w.f({expr})"),
        TypeKind::Bool => format!("$w.o({expr})"),
        TypeKind::String => format!("$w.s({expr})"),
        TypeKind::Unit => "$w.u()".into(),
        TypeKind::Option => {
            let elem = row.elem.ok_or("option element")?;
            let v = format!("$x{depth}");
            let inner = encode_value(plan, elem, &v, depth + 1)?;
            format!("$w.q({expr},{v}=>{inner})")
        }
        TypeKind::List => {
            let elem = row.elem.ok_or("list element")?;
            let v = format!("$x{depth}");
            let inner = encode_value(plan, elem, &v, depth + 1)?;
            format!("$w.l({expr},{v}=>{inner})")
        }
        TypeKind::Record => {
            let v = format!("$x{depth}");
            let mut parts = Vec::with_capacity(row.fields.len as usize + 1);
            parts.push(format!("$w.c(7,{})", row.fields.len));
            for fid in row.fields.iter() {
                let field = plan.field(fid);
                let access = format!("{v}[{}]", quote(plan.str(field.name)));
                parts.push(encode_value(plan, field.ty, &access, depth + 1)?);
            }
            format!("(({v})=>({}))({expr})", parts.join(","))
        }
    })
}

fn decode_value(plan: &Plan, ty: TypesId, depth: usize) -> Result<String, String> {
    decode_value_with_bytes(plan, ty, None, depth)
}

fn decode_value_with_bytes(
    plan: &Plan,
    ty: TypesId,
    bytes: Option<&BytesShape>,
    depth: usize,
) -> Result<String, String> {
    if depth > 64 {
        return Err("a source answer type nests deeper than 64".into());
    }
    let row = plan.type_(ty);
    Ok(match row.kind {
        TypeKind::Number => "$r.f()".into(),
        TypeKind::Bool => "$r.o()".into(),
        TypeKind::String => if matches!(bytes, Some(BytesShape::Bytes)) {
            "$r.y()"
        } else {
            "$r.s()"
        }
        .into(),
        TypeKind::Unit => "$r.u()".into(),
        TypeKind::Option => {
            let elem = row.elem.ok_or("option element")?;
            let child = match bytes {
                Some(BytesShape::Option(inner)) => Some(inner.as_ref()),
                other => other,
            };
            let inner = decode_value_with_bytes(plan, elem, child, depth + 1)?;
            format!("$r.q(()=>({inner}))")
        }
        TypeKind::List => {
            let elem = row.elem.ok_or("list element")?;
            let child = match bytes {
                Some(BytesShape::List(inner)) => Some(inner.as_ref()),
                _ => None,
            };
            let inner = decode_value_with_bytes(plan, elem, child, depth + 1)?;
            format!("$r.l(()=>({inner}))")
        }
        TypeKind::Record => {
            let rec = match bytes {
                Some(BytesShape::Record(map)) => Some(map),
                _ => None,
            };
            let fields = row
                .fields
                .iter()
                .map(|fid| {
                    let field = plan.field(fid);
                    let name = plan.str(field.name);
                    let child = rec.and_then(|m| m.get(name));
                    // `__proto__` is a field like any other in a computed key.
                    Ok(format!(
                        "[{}]:{}",
                        quote(name),
                        decode_value_with_bytes(plan, field.ty, child, depth + 1)?
                    ))
                })
                .collect::<Result<Vec<_>, String>>()?
                .join(",");
            format!("($r.r({}),{{{fields}}})", row.fields.len)
        }
    })
}

/// Formats the static IBSL layout arguments for `$ibsl` from a flat-record list type.
fn ibsl_spec_js(
    plan: &Plan,
    list_ty: TypesId,
    layout: &exact_slab::RowLayout,
) -> Result<String, String> {
    let elem = plan
        .type_(list_ty)
        .elem
        .ok_or("flat list missing element type")?;
    let fields = plan.type_(elem).fields;
    let cols: Vec<String> = fields
        .iter()
        .zip(&layout.cols)
        .map(|(fid, col)| {
            let name = quote(plan.str(plan.field(fid).name));
            format!(
                "[{name},{},{},{}]",
                col.kind as u8,
                u8::from(col.nullable),
                col.offset
            )
        })
        .collect();
    Ok(format!(
        "{},{},{},{},[{}]",
        layout.schema_id as u32,
        (layout.schema_id >> 32) as u32,
        layout.stride,
        u8::from(layout.has_null_mask),
        cols.join(",")
    ))
}

pub(super) fn verify_esm(js: &str) -> Result<(), String> {
    let alloc = Allocator::default();
    let parsed = OxcParser::new(&alloc, js, SourceType::mjs()).parse();
    if let Some(error) = parsed.diagnostics.first() {
        return Err(format!("generated app module is not valid ESM: {error}"));
    }
    Ok(())
}

/// What the page calls as a login ends. No source can have this name.
pub(super) const CLOSE: &str = "exact:close";
/// Scopes an `AbortSignal` to one compiled call so dropping a resource or mutation cancels it.
pub(super) const WITH: &str = "exact:with";
/// Connects page-level refresh and package host callbacks to the compiled module.
pub(super) const HOST: &str = "exact:host";

/// Chromium refuses `new WebAssembly.Instance` on a page's main thread for a module of more than
/// 8 MB, as a development build can be. `$ahead` keeps instances that `WebAssembly.instantiate`
/// made: one that gives the exports, one to open, and another for each that is taken.
pub(super) const AHEAD_JS: &str = "\
async function $ahead(m){const make=async()=>{let x={wake(){},read(){return 1;}};\
const i=await WebAssembly.instantiate(m,{exact:{wake:o=>x.wake(o),read:(h,f,n,d)=>x.read(h,f,n,d)}});\
return{exports:i.exports,bind(e){x=e;}};},pool=await Promise.all([make(),make()]);\
return{instantiate({exact}){const i=pool.shift();if(!i)return new WebAssembly.Instance(m,{exact});\
make().then(n=>pool.push(n),()=>{});i.bind(exact);return i;}};}\n";

pub(super) fn needs_ahead(wasm: &[u8]) -> bool {
    wasm.len() > 8 << 20
}

/// One library for the page. Closing ends its calls and requests, also those that still wait for
/// the file, and the next call opens a new one. A page that the browser keeps for Back keeps its library.
const LIBRARY_JS: &str = "\
let $car=null,$g=0,$s=null,$ns=false,$h=null;\n\
const $gone=()=>Error('the session closed'),$drop=()=>Error('the call was dropped');\n\
const $no=e=>{console.error('exact: the compiled app code does not start, so its calls fail.',e);throw e;};\n\
function $close(){$g++;const c=$car;$car=null;c?.close();}\n\
function $with(s,f,ns=false){const p=$s,pn=$ns;$s=s;$ns=!!ns;try{return f();}finally{$s=p;$ns=pn;}}\n\
function $host(h){$h=h;}\n\
function $b64(u){let s='';for(let i=0;i<u.length;i+=16384)s+=String.fromCharCode(...u.subarray(i,i+16384));return btoa(s);}\n\
function $strm(h,fn,w){const rd=h.readable.getReader(),sig=h.signal,stop=()=>rd.cancel().catch(()=>{});\
w?.hold(rd);if(sig){if(sig.aborted)stop();else{sig.addEventListener('abort',stop,{once:true});const clear=()=>sig.removeEventListener('abort',stop);rd.closed.then(clear,clear);}}\
return new ReadableStream({async pull(c){const{done,value}=await rd.read();if(done){c.close();return;}try{c.enqueue(fn(value.bytes,value.isBytes));}catch(e){c.error(e);stop();}},cancel(r){return rd.cancel(r);}});}\n\
function $open(mod){\
const pkgAborts=new Map(),pkgSubs=new Map();\
return start(mod,(replies,opfs)=>{\
const base=$netSvc(replies,opfs);\
return {\
...base,\
stop(token){base.stop(token);const k=token.opening+':'+token.request,ac=pkgAborts.get(k);if(ac){pkgAborts.delete(k);ac.abort();}},\
onRefresh(names){$h?.refresh?.(names);},\
...$pkgSvc(replies,pkgAborts,pkgSubs),\
};\
});}\n\
function $check(c){\
const o=new Set(c.exports.filter(e=>!e.function).map(e=>e.name));\
for(const n of $T)if(!o.has(n)){c.close();throw Error('the compiled library does not export expected source `'+n+'`');}\
for(const n of o)if(!$T.includes(n)){c.close();throw Error('the compiled library exports unexpected source `'+n+'`');}\
return c;}\n\
globalThis.addEventListener?.('pagehide',e=>{if(!e.persisted)$close();});\n\
async function $ask(s,a,t){const g=$g,sig=$s,ns=$ns;if(sig?.aborted)throw $drop();const m=await $load().catch($no);if(g!==$g)throw $gone();if(sig?.aborted)throw $drop();\
let car;try{car=$car??=$check($open(m));}catch(e){$no(e);}const p=car.ask(s,a,t,ns?{stream:false}:undefined);\
try{if(!sig)return await p;return await new Promise((ok,no)=>{const on=()=>{car.drop(p.id);no($drop());};sig.addEventListener('abort',on,{once:true});p.then(v=>{sig.removeEventListener('abort',on);if(v?.__exactStream)v.signal=sig;ok(v);},e=>{sig.removeEventListener('abort',on);no(e);});});}\
catch(e){if(e?.unknown)e.code='E_UNKNOWN';throw e;}}\n";

const WRITER_JS: &str = "\
class $Wr{\n\
constructor(){this.b=new Uint8Array(64);this.v=new DataView(this.b.buffer);this.n=0;}\n\
g(x){let m=this.n+x;if(m<=this.b.length)return;let c=this.b.length;while(c<m)c*=2;const b=new Uint8Array(c);b.set(this.b.subarray(0,this.n));this.b=b;this.v=new DataView(b.buffer);}\n\
f(x){this.g(9);this.b[this.n++]=0;this.v.setFloat64(this.n,x,true);this.n+=8;}\n\
o(x){this.g(2);this.b[this.n++]=1;this.b[this.n++]=x?1:0;}\n\
hold(rd){if(!this.urls)return;const release=()=>this.revoke();rd.closed.then(release,release);this.held=true;}\n\
revoke(){this.urls?.forEach(x=>URL.revokeObjectURL(x));}\n\
close(){if(!this.held)this.revoke();}\n\
s(x){if(typeof x==='object'&&x instanceof Blob){x=URL.createObjectURL(x);(this.urls??=[]).push(x);}const u=$e.encode(x);this.g(5+u.length);this.b[this.n++]=2;this.v.setUint32(this.n,u.length,true);this.n+=4;this.b.set(u,this.n);this.n+=u.length;}\n\
u(){this.g(1);this.b[this.n++]=3;}\n\
q(x,f){if(x==null){this.g(1);this.b[this.n++]=4;}else{this.g(1);this.b[this.n++]=5;f(x);}}\n\
c(t,k){this.g(5);this.b[this.n++]=t;this.v.setUint32(this.n,k,true);this.n+=4;}\n\
l(a,f){this.c(6,a.length);for(const x of a)f(x);}\n\
out(){return this.b.subarray(0,this.n);}\n\
}\n";

const READER_JS: &str = "\
function $bad(exp,got){return Object.assign(Error('the answer does not fit its type: expected '+exp+(got===undefined?'':', got '+($K[got]??'tag '+got))),{code:'shape'});}\n\
class $Rd{\n\
constructor(b,u){this.b=b;this.v=new DataView(b.buffer,b.byteOffset,b.byteLength);this.i=0;this.u=u||null;}\n\
t(e){if(this.i>=this.b.length)throw $bad($K[e]);const g=this.b[this.i++];if(g!==e)throw $bad($K[e],g);}\n\
k(){if(this.i+4>this.b.length)throw $bad('a length');const n=this.v.getUint32(this.i,true);this.i+=4;return n;}\n\
f(){this.t(0);if(this.i+8>this.b.length)throw $bad($K[0]);const n=this.v.getFloat64(this.i,true);this.i+=8;return n;}\n\
o(){this.t(1);if(this.i>=this.b.length)throw $bad($K[1]);const b=this.b[this.i++];if(b>1)throw $bad($K[1]);return b===1;}\n\
s(){this.t(2);const n=this.k();if(this.i+n>this.b.length)throw $bad($K[2]);try{const s=$d.decode(this.b.subarray(this.i,this.i+n));this.i+=n;return s;}catch{throw $bad($K[2]);}}\n\
y(){const s=this.s();if(this.u&&this.u.length&&s.charCodeAt(0)===64){const idx=Number(s.slice(1));if(Number.isInteger(idx)&&idx>=0&&idx<this.u.length)return $b64(this.u[idx]);}return s;}\n\
u(){this.t(3);return undefined;}\n\
q(f){if(this.i>=this.b.length)throw $bad($K[5]);const g=this.b[this.i++];if(g===4)return null;if(g===5)return f();throw $bad($K[5],g);}\n\
l(f){this.t(6);const n=this.k(),a=[];for(let j=0;j<n;j++)a.push(f());return a;}\n\
r(e){this.t(7);const n=this.k();if(n!==e)throw $bad('a record of '+e+' fields');}\n\
end(){if(this.i!==this.b.length)throw $bad('end of value');}\n\
}\n";

#[cfg(test)]
#[path = "app_data_code_tests.rs"]
mod tests;
