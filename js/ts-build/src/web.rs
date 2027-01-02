//! Trusted browser sources use the same staged inputs for TypeScript and the bundler.
use crate::bindings::Bindings;
use crate::{
    bundle_error, check, snapshot, BuildError, BuildMode, BuildRequest, Location, PackageTarget,
    Tools, ACTOR_GLOBALS, TARGET_ECMASCRIPT_EDITION,
};
use sha2::{Digest, Sha256};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(super) fn check_snapshot(
    tools: &Tools,
    req: &BuildRequest<'_>,
    snapshot: &snapshot::Snapshot,
    roots: Option<&snapshot::PackageRoots>,
    direct: Option<&crate::direct::DirectSurface>,
    output: &crate::ToolOutput<'_>,
) -> Result<PathBuf, BuildError> {
    snapshot.work.package_target.set(PackageTarget::Web);
    let stage = snapshot.path().canonicalize()?;
    let source = fs::read_to_string(snapshot::input(&stage, req.entry_file)?)?;
    crate::collected::write_contract_dts(&stage, req.contract_dts, direct)?;
    check::run(
        tools.checker(),
        &stage,
        req,
        &source,
        output,
        roots,
        &snapshot.work,
    )?;
    Ok(stage)
}

type Files = BTreeMap<String, Vec<u8>>;

/// One checked bundle per development session. One-off builds pass no cache.
#[derive(Default)]
pub struct AppBundleCache {
    last: Option<Box<(BundleKey, Files)>>,
    pub(super) stage: snapshot::StageCache,
    pub(super) packages: Option<Box<crate::stateless::Cache>>,
    pub(super) builds: usize,
}

impl AppBundleCache {
    pub fn builds(&self) -> usize {
        self.builds
    }
}

#[derive(PartialEq)]
struct BundleKey {
    condition: Option<&'static str>,
    app: PathBuf,
    app_id: String,
    tools: Tools,
    sources: BTreeMap<PathBuf, [u8; 32]>,
    settings: BTreeMap<String, Option<String>>,
    contract_reads: BTreeMap<String, String>,
    types: String,
    exports: Vec<String>,
    preload: Vec<String>,
    temporary: bool,
    factory: Option<Factory>,
    rust: Option<(RustModule, Vec<String>)>,
}

/// The app's Rust sources, compiled to WebAssembly (LLP 1185.002 D4).
#[derive(Clone, PartialEq)]
pub struct RustModule {
    /// The argument types and the answer type of each source, as `web-rust.mjs` reads them.
    pub types: serde_json::Value,
    pub wasm: Vec<u8>,
    /// The base64 SHA-256 of `wasm`.
    pub digest: String,
}

/// Builds the module that answers the named sources.
pub type RustBuild<'a> = &'a mut dyn FnMut(&[String]) -> Result<RustModule, BuildError>;

/// A page that must be able to start app.ts again gets a function in place of the module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Factory {
    /// One instance per page, with access to its temporary files.
    Page,
    /// One instance per login.
    Login,
    /// The instance that `dataActor` keeps, and others. The page gives the first one a host
    /// that checks calls to `WebSocket`, `setTimeout` and `fetch` against the client's lifetime.
    Client,
}

/// Wrap a checked graph in the same factory as named app.ts sources.
pub fn factory_esm<'a>(
    tools: &Tools,
    factory: Factory,
    entry: &str,
    files: impl IntoIterator<Item = (&'a str, &'a [u8])>,
    maps: Option<&mut Vec<crate::SourceMap>>,
) -> Result<Vec<u8>, BuildError> {
    let stage = tempfile::tempdir()?;
    for (i, (name, bytes)) in files.into_iter().enumerate() {
        if !Path::new(name)
            .components()
            .all(|part| matches!(part, std::path::Component::Normal(_)))
        {
            return Err(bundle_error("Invalid browser module path"));
        }
        let path = stage.path().join(name);
        fs::create_dir_all(path.parent().unwrap())?;
        if let Some(inputs) = &maps {
            let map = inputs
                .get(i)
                .ok_or_else(|| bundle_error("missing browser input map"))?;
            let js = std::str::from_utf8(bytes).map_err(|e| bundle_error(e.to_string()))?;
            crate::maps::stage(&path, js, map, tools.bundles_with_bun())?;
        } else {
            fs::write(path, bytes)?;
        }
    }
    let mut files = emit(
        tools,
        Bindings::default(),
        Vec::new(),
        stage.path(),
        entry,
        Some(factory),
        &[],
        maps.is_some(),
    )?;
    if let Some(inputs) = maps {
        crate::maps::compose(
            &stage.path().join("__exact_web/index.mjs.map"),
            inputs,
            true,
            tools.bundles_with_bun(),
        )?;
    }
    files
        .remove("index.mjs")
        .ok_or_else(|| bundle_error("Missing account module"))
}

fn upload_grants(stage: &Path) -> Result<serde_json::Value, BuildError> {
    use exact_grants::{Grant, GrantSet};
    let source = fs::read_to_string(stage.join("app.ts"))?;
    let mut origins = Vec::new();
    let mut prefixes = Vec::new();
    if let Some(export) = crate::check_app_grants(&source).map_err(|e| bundle_error(e.message))? {
        let count = export.fetch.len();
        let lines = crate::filter_native_fetch_grants(export.fetch);
        if lines.len() != count {
            origins.push("self".to_owned());
        }
        let spec = lines
            .into_iter()
            .chain(export.files)
            .collect::<Vec<_>>()
            .join("\n");
        for grant in GrantSet::parse(&spec).map_err(bundle_error)?.iter() {
            match grant {
                Grant::Fetch(origin) => {
                    let port = match (origin.scheme.as_str(), origin.port) {
                        ("http", 80) | ("https", 443) => String::new(),
                        (_, port) => format!(":{port}"),
                    };
                    origins.push(format!("{}://{}{port}", origin.scheme, origin.host));
                }
                Grant::FsRead(path) => prefixes.push(path.components().join("/")),
                _ => {
                    return Err(bundle_error(
                        "For a web upload grant net.fetch self or one exact HTTP origin per line",
                    ))
                }
            }
        }
    }
    Ok(serde_json::json!({ "origins": origins, "prefixes": prefixes }))
}

/// The code of a refusal of [`bundle_app_sources`] for an import that calls a package of host
/// operations. Its message is the name of the package, and its place is the import.
pub const PAGE_PACKAGE: &str = "contract-ts-page-package";

/// Bundle the source methods and file `handlers` that the web host calls. Account pages instantiate the graph per login.
/// With `rust`, the sources that `app.ts` does not export are the Rust module's.
/// The page downloads the files of the lazy imports in `preload` once it is idle.
pub fn bundle_app_sources(
    tools: &Tools,
    app: &Path,
    app_id: &str,
    settings: &BTreeMap<String, Option<String>>,
    contract_reads: &BTreeMap<String, String>,
    contract_dts: &str,
    expected_sources: &[String],
    handlers: &[&str],
    preload: &[String],
    temporary: bool,
    factory: Option<Factory>,
    rust: Option<RustBuild<'_>>,
    cache: Option<&mut AppBundleCache>,
    mut observe: impl FnMut(&Path),
) -> Result<Files, BuildError> {
    let wrapped = factory.or(temporary.then_some(Factory::Page));
    if wrapped.is_some() && !preload.is_empty() {
        return Err(bundle_error("web_module_preload in app.json needs lazy imports in files of their own. A page with account operations, `dataActor` or `@exact/vision` keeps all of app.ts in one file, so remove web_module_preload"));
    }
    let mut types = contract_dts.to_owned();
    crate::define::declare_settings(&mut types, settings);
    types.push_str(include_str!("web-storage.d.ts"));
    let mut probes = BTreeSet::new();
    let mut roots = snapshot::PackageRoots::default();
    let mut cache = cache;
    let staged = snapshot::stage_cached(
        app,
        "app.ts",
        Some(&mut roots),
        Some(&mut probes),
        cache.as_deref_mut().map(|c| &mut c.stage),
    )
    .and_then(|snapshot| {
        crate::define::check_settings(
            app,
            "app.ts",
            settings,
            &snapshot.work.env_reads,
            |key| contract_reads.contains_key(key),
            Some(&mut probes),
        )?;
        Ok(snapshot)
    });
    for path in probes {
        observe(&path);
    }
    let mut snapshot = staged?;
    if let Some((file, at, package)) = snapshot.work.package_import.take() {
        let text = fs::read_to_string(snapshot.path().join(&file))?;
        let before = text.get(..at as usize).unwrap_or_default();
        let line = before.rfind('\n').map_or(0, |end| end + 1);
        let mut error = BuildError::new(PAGE_PACKAGE, package);
        let mounts = &snapshot.work.mounts;
        error.location = Some(Location {
            file: check::source_file(&file, app, None, Some(&roots), mounts),
            line: before.matches('\n').count() as u32 + 1,
            col: (before.len() - line) as u32 + 1,
        });
        return Err(error);
    }
    if snapshot.work.convex && factory != Some(Factory::Client) {
        return Err(bundle_error(exact_js_admit::CONVEX_NEEDS_ACTOR));
    }
    if snapshot.work.http {
        types.insert_str(0, "/// <reference path=\"./__exact_http.d.ts\" />\n");
        let http_dts = include_str!("web-http.d.ts");
        fs::write(snapshot.path().join("__exact_http.d.ts"), http_dts)?;
        if cache.is_some() {
            snapshot.digests.insert(
                PathBuf::from("__exact_http.d.ts"),
                Sha256::digest(http_dts.as_bytes()).into(),
            );
        }
    }
    let mut own = expected_sources.to_vec();
    let mut module = None;
    if let Some(build) = rust {
        let source = fs::read_to_string(snapshot.path().join("app.ts"))?;
        let names;
        (own, names) = own
            .into_iter()
            .partition(|name| check::export_offset(&source, name).is_some());
        if !names.is_empty() {
            if check::exports_all(&source) {
                return Err(bundle_error(format!(
                    "`export *` in app.ts hides whether {} is in TypeScript or in the Rust module. Export each source by name, as in export {{ {} }} from './sources'",
                    names.join(", "),
                    names[0]
                )));
            }
            module = Some((build(&names)?, names));
        }
    }
    let req = BuildRequest {
        app_dir: app,
        entry_file: "app.ts",
        contract_dts: &types,
        expected_sources: &own,
        dep_root: None,
        grants: Default::default(),
        mode: BuildMode::Release,
    };
    let sources = own.iter().map(String::as_str);
    let exports: Vec<_> = sources.chain(handlers.iter().copied()).collect();
    let pending = if let Some(cache) = cache {
        let key = BundleKey {
            condition: PackageTarget::Web.condition(),
            app: app.to_owned(),
            app_id: app_id.to_owned(),
            tools: tools.clone(),
            sources: std::mem::take(&mut snapshot.digests),
            settings: settings.clone(),
            contract_reads: contract_reads.clone(),
            types: types.clone(),
            temporary,
            exports: exports.iter().map(|name| name.to_string()).collect(),
            preload: preload.to_vec(),
            factory,
            rust: module.clone(),
        };
        if let Some((previous, files)) = cache.last.as_deref() {
            if *previous == key {
                let files = files.clone();
                cache.stage.keep(snapshot, key.sources);
                return Ok(files);
            }
        }
        Some((cache, key))
    } else {
        None
    };
    let stage = snapshot.path().canonicalize()?;
    let http = snapshot.work.runtime_http || module.is_some();
    let bundle = || {
        // An entry point retains all its exports. Re-export just the selected methods.
        let exports = exports
            .iter()
            .map(|key| serde_json::json!(key).to_string())
            .collect::<Vec<_>>()
            .join(",");
        let mut entry = format!("export {{ {exports} }} from './app.ts';\n");
        let saved_pictures = temporary && (http || snapshot.work.storage);
        if saved_pictures || snapshot.work.storage && handlers.contains(&"pickFiles") {
            // The page can display a picked file or crop a saved picture.
            entry.push_str("export { __exactStoredFile } from './__exact_storage.mjs';\n");
        }
        if let Some((_, names)) = &module {
            entry.push_str("import { run } from './__exact_rust.mjs';\n");
            for (i, name) in names.iter().enumerate() {
                let name = serde_json::json!(name);
                entry.push_str(&format!(
                    "const rust{i} = (...args) => run({name}, args);\nexport {{ rust{i} as {name} }};\n"
                ));
            }
        }
        fs::write(stage.join("__exact_entry.mjs"), entry)?;
        let mut bindings = Bindings::default();
        if snapshot.work.storage || http {
            if app_id.is_empty() {
                let feature = if snapshot.work.storage {
                    "import.meta.storage"
                } else if snapshot.work.runtime_http {
                    "exact:http"
                } else {
                    "a Rust source"
                };
                return Err(bundle_error(format!("Set app.id before using {feature}")));
            }
            let database = serde_json::json!(format!("exact:app-files:{app_id}")).to_string();
            let select = |source: &str, mark: &str, keep: bool| {
                source
                    .split(mark)
                    .enumerate()
                    .filter_map(|(i, part)| (keep || i % 2 == 0).then_some(part))
                    .collect::<String>()
            };
            let ends = |source: &str| select(source, "/*login*/", factory.is_some());
            let for_login =
                |source: &str| select(source, "/*login*/", factory == Some(Factory::Login));
            let source = for_login(include_str!("web-storage.mjs"))
                .replace("__EXACT_DATABASE_NAME__", &database);
            fs::write(stage.join("__exact_storage.mjs"), source)?;
            if snapshot.work.storage {
                bindings.inject.push("__exact_storage.mjs");
            }
            if http {
                let source = ends(include_str!("web-http.mjs"));
                let source = select(&source, "/*temporary*/", temporary);
                let source = select(&source, "/*progress*/", snapshot.work.upload_progress);
                let source = select(&source, "/*rust*/", module.is_some()).replace(
                    "__EXACT_UPLOAD_GRANTS__",
                    &upload_grants(&stage)?.to_string(),
                );
                fs::write(stage.join("__exact_http.mjs"), source)?;
                let http = (crate::HTTP_CAPABILITY, "__exact_http.mjs");
                bindings.alias.push(http);
            }
            if let Some((module, _)) = &module {
                let source = for_login(include_str!("web-rust.mjs"))
                    .replace("__EXACT_RUST_SOURCES__", &module.types.to_string())
                    .replace(
                        "__EXACT_RUST_INTEGRITY__",
                        &serde_json::json!(format!("sha256-{}", module.digest)).to_string(),
                    )
                    .replace(
                        "__EXACT_RUST_WORKER__",
                        &serde_json::json!(include_str!("web-rust-worker.js")).to_string(),
                    );
                fs::write(stage.join("__exact_rust.mjs"), source)?;
            }
        }
        let mut files = emit(
            tools,
            bindings,
            crate::define::setting_args(settings).collect(),
            &stage,
            "__exact_entry.mjs",
            wrapped,
            preload,
            false,
        )?;
        if let Some((module, _)) = &module {
            files.insert("exact-rust.wasm".into(), module.wasm.clone());
        }
        Ok(files)
    };
    let bun = tools.bundles_with_bun();
    // Bun reads its bindings from the sources, which the checker must see without them.
    let binds = snapshot.work.storage || http || factory == Some(Factory::Client);
    let one_by_one = bun && (binds || crate::bindings::turns_off(&stage)?);
    let bundled = Cell::new(None);
    let output = |command: &mut Command| {
        if one_by_one {
            return command.output();
        }
        std::thread::scope(|scope| {
            let checked = scope.spawn(|| command.output());
            bundled.set(Some(bundle()));
            checked.join().expect("the checker's thread")
        })
    };
    // Report a type error before what the bundler says of the same source.
    let files = check_snapshot(tools, &req, &snapshot, Some(&roots), None, &output)
        .and_then(|_| bundled.take().unwrap_or_else(&bundle));
    if let Some((cache, key)) = pending {
        // Bun can have failed before it put the sources back.
        if files.is_ok() || !bun {
            cache.stage.keep(snapshot, key.sources.clone());
        }
        if let Ok(files) = &files {
            cache.last = Some(Box::new((key, files.clone())));
            cache.builds += 1;
        }
    }
    files
}

fn emit(
    tools: &Tools,
    mut bindings: Bindings,
    defines: Vec<String>,
    stage: &Path,
    entry: &str,
    factory: Option<Factory>,
    preload: &[String],
    source_map: bool,
) -> Result<Files, BuildError> {
    let (mut banner, footer) = (String::new(), "return __exactLogin.sources;}");
    let mut entry = entry;
    if let Some(factory) = factory {
        // A fresh entry URL would still share its dependencies through the browser's
        // module map. Cache only the factory. Its body owns every module initializer.
        let path = serde_json::json!(format!("./{entry}"));
        let source = format!("import * as app from {path}; __exactLogin.sources = app;");
        entry = "__exact_login.mjs";
        fs::write(stage.join(entry), source)?;
        banner += "export async function create(__exactLogin){";
        if factory == Factory::Client {
            let globals = concat!(
                include_str!("exact-actor.mjs"),
                include_str!("exact-actor-fetch.mjs")
            );
            fs::write(stage.join(ACTOR_GLOBALS), globals)?;
            bindings.inject.push(ACTOR_GLOBALS);
            banner += "const __exact_turn_host=__exactLogin.host;";
        }
    }
    let bun = tools.bundles_with_bun();
    let mut bundler;
    if bun {
        // esbuild sets it in every minified page. Bun reads the environment instead.
        let mode = "process.env.NODE_ENV=\"production\"".to_owned();
        let defines = std::iter::once(mode).chain(defines);
        bundler = crate::bun::build(tools.bundler(), stage, defines)?;
        bundler.args([
            "--entry-naming=index.mjs",
            "--chunk-naming=chunk-[hash].mjs",
            "--no-module-preload",
        ]);
        if factory.is_some() {
            bundler.arg(format!("--banner={banner}"));
            bundler.arg(format!("--footer={footer}"));
        }
    } else {
        bundler = Command::new(tools.bundler());
        if source_map {
            bundler.arg("--sources-content=false");
        }
        bundler.args(bindings.esbuild_args()).args(defines).args([
            "--bundle",
            "--format=esm",
            "--platform=browser",
            "--tsconfig-raw={}",
            "--entry-names=index",
            "--chunk-names=chunk-[hash]",
            "--out-extension:.js=.mjs",
            "--log-level=error",
        ]);
        bundler.arg(format!("--target={TARGET_ECMASCRIPT_EDITION}"));
        if factory.is_some() {
            bundler.arg("--supported:top-level-await=true");
            bundler.arg(format!("--banner:js={banner}"));
            bundler.arg(format!("--footer:js={footer}"));
        }
    }
    PackageTarget::Web.configure(&mut bundler);
    if factory.is_none() {
        bundler.arg("--splitting");
    }
    if source_map {
        bundler.arg("--sourcemap=external");
    }
    let mut linked = match bun {
        true => bindings.link(stage, false)?,
        false => Default::default(),
    };
    let out = bundler
        .current_dir(stage)
        .args(["--minify", "--metafile=meta.json", "--outdir=__exact_web"])
        .arg(format!("./{entry}"))
        .env_remove("NODE_PATH")
        .output();
    linked.restore()?;
    let out = out.map_err(|error| crate::cannot_start(tools.bundler(), error))?;
    if !out.status.success() {
        return Err(bundle_error(String::from_utf8_lossy(&out.stderr).trim()));
    }
    let mut meta = crate::checked_metafile(stage, bun)?;
    linked.check(meta.inputs.keys())?;
    if bun {
        // Bun names its outputs from their directory.
        let outputs = std::mem::take(&mut meta.outputs).into_iter();
        meta.outputs = outputs
            .map(|(path, out)| {
                let name = path.strip_prefix("./").unwrap_or(&path);
                (format!("__exact_web/{name}"), out)
            })
            .collect();
        if source_map {
            linked.finish_map(&stage.join("__exact_web/index.mjs.map"), "../")?;
        }
    }
    let mut files = BTreeMap::new();
    for path in meta.outputs.keys() {
        if source_map && path == "__exact_web/index.mjs.map" {
            continue;
        }
        let name = path
            .strip_prefix("__exact_web/")
            .filter(|s| s.ends_with(".mjs"))
            .ok_or_else(|| bundle_error(format!("Unexpected web output {path}")))?;
        let mut bytes = fs::read(snapshot::input(stage, path)?)?;
        if bun && source_map {
            let text = std::str::from_utf8(&bytes).map_err(|e| bundle_error(e.to_string()))?;
            bytes.truncate(crate::bun::without_debug_id(text).len());
        }
        if factory.is_some() {
            let source = std::str::from_utf8(&bytes).map_err(|e| bundle_error(e.to_string()))?;
            let alloc = oxc_allocator::Allocator::default();
            let parsed =
                oxc_parser::Parser::new(&alloc, source, oxc_span::SourceType::mjs()).parse();
            if !parsed.diagnostics.is_empty()
                || !parsed.module_record.requested_modules.is_empty()
                || !parsed.module_record.dynamic_imports.is_empty()
            {
                return Err(bundle_error(
                    "Use static import paths, so that every module of app.ts can start again with it",
                ));
            }
        }
        files.insert(name.to_owned(), bytes);
    }
    if !preload.is_empty() {
        let script = crate::preload::script(&meta, preload)?;
        let entry = files.get_mut("index.mjs");
        let entry = entry.ok_or_else(|| bundle_error("Missing web entry"))?;
        entry.extend(script.into_bytes());
    }
    Ok(files)
}

#[test]
fn web_upload_grants_preserve_non_default_ports() {
    let stage = tempfile::tempdir().unwrap();
    let source = "export const grants = `net.fetch self
net.fetch http://example.org:80
net.fetch https://api.example.org
net.fetch https://api.example.org:8443`";
    fs::write(stage.path().join("app.ts"), source).unwrap();
    let grants = upload_grants(stage.path()).unwrap();
    assert_eq!(
        grants["origins"],
        serde_json::json!([
            "self",
            "http://example.org",
            "https://api.example.org",
            "https://api.example.org:8443"
        ])
    );
}

#[test]
fn web_uploads_exclude_the_native_reader() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.ts"),
        "import { fetch } from 'exact:fetch'",
    )
    .unwrap();
    let snapshot = snapshot::stage(app.path(), "app.ts", None, None, None).unwrap();
    assert!(snapshot.work.reader);
    assert!(!snapshot.work.runtime_http);
}
