//! Publish named TypeScript sources as browser ES modules (LLP 1208 D1/D5).
use super::client::Client;
use crate::control_emission::{choose, optional, pick};
use crate::diagnostic::{reject_if, Refused};
use crate::events::Template;
use crate::{plan::Plan, resource::quote, resource::sources};
use exact_js_ts_build::{Factory, GrantExport, GrantedCapabilities, MapWriter};
use exact_plan::{ResourcesRow, TypeKind, TypesId};
use oxc_ast::{ast, AstKind};
use oxc_span::{GetSpan, SourceType, Span};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

#[path = "app_data_esm_admit.rs"]
mod admit;
#[path = "app_data_erase.rs"]
mod erase;
#[path = "app_data_imports.rs"]
mod imports;
use admit::{
    check_object_pattern_purity, check_top_const_decls, is_forbidden_prop_name, is_math_ident,
    is_object_or_reflect_ident, key_name, restricted_object, static_string_expr, FORBIDDEN_GLOBALS,
};
use imports::{relative_module, replace_import_specifier};

const MAX_ESM_BYTES: usize = 256 * 1024;

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct AppModule {
    /// Emitted asset path (e.g. `"assets/app.<hash12>.mjs"`) when an ESM carrier is active.
    pub(crate) asset_path: String,
    /// Local names backed by app.ts, app.rs or a typed package operation.
    pub(crate) exports: BTreeSet<String>,
    #[serde(skip)]
    pub(crate) assets: BTreeMap<String, Vec<u8>>,
    /// The standalone entry includes app.ts.
    pub(crate) typescript: bool,
    pub(crate) local_imports: bool,
    pub(super) iterator_sources: BTreeSet<String>,
    pub(crate) owned_sources: bool,
    pub(crate) client: Option<Client>,
    pub(crate) wasm_paths: Vec<String>,
    pub(crate) extra_modules: Vec<String>,
    pub(crate) fetch_origins: Vec<String>,
}

const APP_SOURCES: &str = "exact-app-modules/index.mjs";

impl AppModule {
    pub(super) fn owned(names: Vec<String>, client: Option<Client>) -> Self {
        Self {
            asset_path: APP_SOURCES.into(),
            exports: names.into_iter().collect(),
            owned_sources: true,
            client,
            ..Self::default()
        }
    }

    pub(crate) fn links_wasm(&self) -> bool {
        !self.wasm_paths.is_empty()
    }

    pub(crate) fn has_owned_sources(&self) -> bool {
        self.owned_sources || self.asset_path == APP_SOURCES
    }

    pub(crate) fn has_standalone_asset(&self) -> bool {
        !self.asset_path.is_empty() && self.asset_path != APP_SOURCES
    }

    pub(crate) fn attach(mut self, plan: &mut Plan, assets: &mut BTreeMap<String, Vec<u8>>) {
        self.exports
            .extend(plan.facts.modules.data_operations(plan));
        assets.append(&mut self.assets);
        plan.facts.app_module = self;
    }

    pub(crate) fn checked_by_bundler(&self) -> bool {
        self.local_imports || stateless_calls(&self.assets)
    }

    pub(crate) fn enabled(&self) -> bool {
        !self.asset_path.is_empty() || !self.exports.is_empty()
    }

    /// Load the module only on a page that asks one of its sources.
    pub(crate) fn select(&mut self, sources: &BTreeSet<String>) {
        if !self.has_owned_sources() && self.exports.is_disjoint(sources) {
            *self = Self::default();
        }
    }

    pub(crate) fn has_source(&self, name: &str) -> bool {
        self.exports.contains(name)
    }
}

/// True when `row` is answered by the bundled browser ESM `app.ts` carrier.
pub(crate) fn resource(plan: &Plan, row: &ResourcesRow) -> bool {
    plan.facts.app_module.enabled() && plan.facts.app_module.has_source(plan.str(row.source))
}

/// A page can use the module adapter without displaying intermediate results.
pub(crate) fn script_streams(plan: &Plan) -> bool {
    let module = &plan.facts.app_module;
    module.local_imports
        && plan
            .resources
            .iter()
            .any(|row| module.iterator_sources.contains(plan.str(row.source)))
}

pub(crate) fn page_streams(plan: &Plan) -> bool {
    let module = &plan.facts.app_module;
    plan.resource_pages.iter().any(|page| {
        let row = plan.resource(page.resource);
        let name = plan.str(row.source);
        resource(plan, row)
            && (module.has_owned_sources() || module.iterator_sources.contains(name))
            && !super::client::answers_once(plan, name)
    })
}

/// True when this plan needs the ESM dispatcher.
pub(crate) fn enabled(plan: &Plan) -> bool {
    plan.facts.app_module.enabled()
}

pub(super) fn read_module(path: &Path, name: &str) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(MAX_ESM_BYTES as u64 + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("cannot read {name}: {e}"))?;
    if bytes.len() > MAX_ESM_BYTES {
        return Err(format!("{name} exceeds {} KiB limit", MAX_ESM_BYTES / 1024));
    }
    Ok(bytes)
}

pub(crate) type Inputs = BTreeMap<String, Vec<u8>>;
pub(crate) use imports::stateless_calls;
pub(crate) type PrivateMaps = BTreeMap<String, serde_json::Value>;

/// Direct-function linking context passed to [`prepare_with_direct`].
pub(crate) struct DirectLink<'a> {
    pub(crate) surface: &'a exact_js_ts_build::direct::DirectSurface,
    pub(crate) build: Box<
        dyn FnOnce(
                &BTreeSet<String>,
                bool,
            ) -> Result<(String, BTreeMap<String, Vec<u8>>, Vec<String>), String>
            + 'a,
    >,
}

/// Link native ESM imports by module index. Hashing the linked group allows
/// shared and cyclic imports to retain their ordinary browser module identity.
#[allow(clippy::too_many_arguments)]
pub(crate) fn prepare_with_direct(
    root: &Path,
    entry: &Path,
    entry_bytes: Vec<u8>,
    required_exports: &[String],
    client: Option<Client>,
    plan: &exact_plan::Plan,
    map: &contract::SourceMap,
    resolve: &mut crate::ResolveInput,
    private: Option<&mut PrivateMaps>,
    cache: Option<&mut exact_js_ts_build::AppBundleCache>,
    direct: Option<DirectLink<'_>>,
) -> Result<(Inputs, AppModule), Refused> {
    // 31 bytes matches `"./exact-direct.<12hex>.mjs"` so non-bundled column offsets stay aligned.
    const DIRECT_SENTINEL: &str = "./__exact_direct_module_spec__!";
    let mut files = vec![entry.to_owned()];
    let mut indices = BTreeMap::from([(entry.to_owned(), 0usize)]);
    let mut entry_bytes = Some(entry_bytes);
    let mut inputs = Inputs::new();
    let mut modules = Vec::new();
    let mut maps = private.as_ref().map(|_| Vec::new());
    let mut grants = GrantedCapabilities::default();
    let mut local = false;
    let mut packages = exact_js_ts_build::stateless::ImportSites::new();
    let mut iterator_sources = BTreeSet::new();
    let mut direct_fns = BTreeSet::new();
    let mut direct_table = false;
    let mut required = vec![(0, required_exports.to_vec())];
    // Finish the runtime graph first. A file reached both ways still gets one ESM index.
    let mut types = BTreeSet::new();
    let direct_surface = direct.as_ref().map(|d| d.surface);
    while let Some(file) = files
        .get(modules.len())
        .cloned()
        .or_else(|| types.pop_first())
    {
        let name = file
            .strip_prefix(root)
            .map_err(|_| "module is outside the app")?
            .to_str()
            .ok_or("TypeScript module paths must be UTF-8")?
            .replace('\\', "/");
        let type_only = modules.len() == files.len();
        if type_only && inputs.contains_key(&name) {
            continue;
        }
        let bytes = match entry_bytes.take() {
            Some(bytes) => bytes,
            None => read_module(&file, &name)?,
        };
        let source =
            std::str::from_utf8(&bytes).map_err(|_| format!("{name} must be valid UTF-8"))?;
        let parent = file.parent().expect("canonical app file");
        let allocator = oxc_allocator::Allocator::default();
        let parsed = oxc_parser::Parser::new(&allocator, source, SourceType::ts()).parse();
        if let Some(error) = parsed.diagnostics.first() {
            return Err(format!("{name} failed to parse: {error}").into());
        }
        let granted = match modules.is_empty() {
            true => exact_js_ts_build::app_grant_export(&parsed.program, &mut grants)
                .map_err(|e| e.located(&name, source))?,
            false => None,
        };
        let semantic = oxc_semantic::SemanticBuilder::new()
            .with_build_nodes(true)
            .build(&parsed.program)
            .semantic;
        if modules.is_empty() && (map.imports_module_stream() || client.is_some()) {
            iterator_sources = admit::iterator_sources(&semantic, required_exports);
        }
        // Linking consumes runtime imports. Only the checker needs the rest.
        let mut imports = parsed.module_record.requested_modules;
        if (imports.keys()).any(|id| id.starts_with(exact_js_ts_build::CONVEX)) {
            return Err(exact_js_ts_build::CONVEX_NEEDS_MODULE.into());
        }
        let link = |specifier: &str, names: Vec<String>| {
            imports.remove(specifier);
            if specifier == "exact:app" {
                for fn_name in &names {
                    let offered = direct_surface
                        .is_some_and(|s| s.functions.iter().any(|f| f.name == *fn_name));
                    if !offered {
                        return Err(format!(
                            "app.ts imports direct function `{fn_name}`, which app.rs does not offer."
                        ));
                    }
                    direct_fns.insert(fn_name.clone());
                }
                return Ok(DIRECT_SENTINEL.to_owned());
            }
            if specifier == "exact:table" {
                if direct_surface.is_none_or(|s| s.functions.is_empty()) {
                    return Err(exact_js_api::direct::NO_DIRECT_TABLE_REFUSAL.to_owned());
                }
                if let Some(other) = names.iter().find(|name| *name != "table") {
                    return Err(format!("exact:table only exports `table`, not `{other}`"));
                }
                direct_table = true;
                return Ok(DIRECT_SENTINEL.to_owned());
            }
            if specifier.starts_with("local/") || specifier.starts_with("@exact/") {
                for name in names {
                    if !plan.modules.iter().any(|m| {
                        (m.send || m.live && specifier.starts_with("local/"))
                            && plan.str(m.package) == specifier
                            && plan.str(m.declared) == name
                    }) {
                        return Err(format!("{specifier} has no selected operation {name}"));
                    }
                }
                local = true;
                return Ok(specifier.to_string());
            }
            if exact_js_ts_build::stateless::is_package(specifier) {
                for imported in names {
                    packages
                        .entry((specifier.to_owned(), imported))
                        .or_default()
                        .insert(name.clone());
                }
                return Ok(specifier.to_owned());
            }
            let path = relative_module(root, parent, specifier, resolve)?;
            let index = *indices.entry(path.clone()).or_insert_with(|| {
                files.push(path);
                files.len() - 1
            });
            required.push((index, names));
            Ok(format!("./m{index}.mjs"))
        };
        if !type_only {
            let mut positions = maps.as_ref().map(|_| MapWriter::default());
            let module = transpile_and_admit(
                &semantic,
                (grants, granted),
                client.is_some(),
                link,
                positions.as_mut(),
            )
            .map_err(|reason| {
                if modules.is_empty() {
                    reason
                } else {
                    format!("{name}: {reason}")
                }
            })?;
            if let (Some(maps), Some(positions)) = (&mut maps, positions) {
                maps.push(positions.finish(&name));
            }
            modules.push(module);
        }
        // Inline import("./file").Type has no static module request.
        let inline = semantic
            .nodes()
            .iter()
            .filter_map(|node| match node.kind() {
                AstKind::TSImportType(t) => t.source.value.as_str(),
                _ => None,
            });
        for specifier in imports.keys().map(|s| s.as_str()).chain(inline) {
            if specifier.starts_with("./") || specifier.starts_with("../") {
                types.insert(relative_module(root, parent, specifier, resolve)?);
            }
        }
        inputs.insert(name, bytes);
    }
    let account = crate::admission::auth::declared(plan);
    let grouped = !local && !account && client.is_none() && required.len() > 1;
    for (index, names) in required {
        for name in names {
            if !modules[index].1.contains(&name) {
                return Err(format!(
                    "{} does not export `{name}`",
                    files[index].strip_prefix(root).unwrap().display()
                )
                .into());
            }
        }
    }
    if local && client.is_some() {
        return Err(
            "dataActor on the web cannot call a package from app.ts. Call it from Contract".into(),
        );
    }
    let has_direct_imports = !direct_fns.is_empty() || direct_table;
    if !packages.is_empty() {
        if local || client.is_some() || has_direct_imports {
            return Err("Pure npm imports need stateless sources. Call device operations from Contract or use app-sources for trusted page code".into());
        }
        let (dts, _) = super::types::signatures(plan, map)?;
        let module = imports::publish(
            root,
            &dts,
            required_exports,
            grants,
            &inputs,
            &modules,
            &packages,
            maps.as_deref(),
            private,
            cache,
            resolve,
            account,
        )?;
        // The entry names the digests of the calls, which name those of their dependencies.
        inputs.insert(
            module.asset_path.clone(),
            module.assets[&module.asset_path].clone(),
        );
        return Ok((inputs, module));
    }
    let bundled_with_direct = has_direct_imports && (local || account || client.is_some());
    if bundled_with_direct {
        // The bundler wraps `local` in a function (`bind`) and `account`/`client` in an async factory
        // (`create`) where nested ES imports are illegal; route through a virtual bridge module
        // reading `__exactDirect` and prepend the static ES import at the top of the output.
        let bridge_idx = modules.len();
        let bridge_rel = format!("./m{bridge_idx}.mjs");
        for (js, _) in &mut modules {
            replace_import_specifier(js, DIRECT_SENTINEL, &bridge_rel);
        }
        let mut bridge = String::new();
        for name in &direct_fns {
            bridge.push_str(&format!("export const {name}=__exactDirect.{name};\n"));
        }
        if direct_table {
            bridge.push_str("export const table=__exactDirect.table;\n");
        }
        if let Some(maps) = &mut maps {
            let mut w = MapWriter::default();
            w.copy(&bridge);
            maps.push(w.finish("__exact_direct_bridge.mjs"));
        }
        modules.push((bridge, BTreeSet::new()));
    }
    if local {
        use exact_js_ts_build::{bundle_local_esm, BuildMode, BuildRequest};
        let mut contract_dts = contract::typescript(plan)?;
        map.declare_stream_reads(plan, &mut contract_dts, false);
        let req = BuildRequest {
            app_dir: root,
            entry_file: super::MODULE,
            contract_dts: &contract_dts,
            expected_sources: required_exports,
            dep_root: None,
            grants,
            mode: BuildMode::Release,
        };
        let linked = modules
            .iter()
            .map(|(js, _)| js.as_str())
            .collect::<Vec<_>>();
        let tools = super::types::required(root)?;
        let bundle = bundle_local_esm(
            &tools,
            &req,
            &linked,
            maps.as_mut(),
            direct_surface.filter(|_| has_direct_imports),
        )?;
        modules.truncate(1);
        modules[0].0 = bundle;
    } else if account || client.is_some() {
        let paths = (0..modules.len())
            .map(|i| format!("m{i}.mjs"))
            .collect::<Vec<_>>();
        let graph = paths
            .iter()
            .zip(&modules)
            .map(|(path, (js, _))| (path.as_str(), js.as_bytes()));
        let tools = super::types::required(root)?;
        let factory = match client {
            Some(_) => Factory::Client,
            None => Factory::Login,
        };
        let bundle =
            exact_js_ts_build::factory_esm(&tools, factory, "m0.mjs", graph, maps.as_mut())?;
        modules.truncate(1);
        modules[0].0 = String::from_utf8(bundle).map_err(|e| e.to_string())?;
    }
    let mut direct_assets = BTreeMap::new();
    let mut direct_extra_modules = Vec::new();
    let mut direct_wasm_paths = Vec::new();
    if has_direct_imports {
        let Some(direct) = direct else {
            return Err("exact:app requires a compiled app file (such as app.rs or app.c) in the app directory".into());
        };
        let (direct_file, extra, wasm_paths) =
            (direct.build)(&direct_fns, direct_table).map_err(Refused::from)?;
        let rel = if grouped {
            format!("../{direct_file}")
        } else {
            format!("./{direct_file}")
        };
        if bundled_with_direct {
            modules[0].0 = format!("import * as __exactDirect from {rel:?};\n{}", modules[0].0);
            if let Some(maps) = &mut maps {
                maps[0].mappings.insert(0, ';');
            }
        } else {
            for (js, _) in &mut modules {
                replace_import_specifier(js, DIRECT_SENTINEL, &rel);
            }
        }
        for path in extra.keys() {
            if path.ends_with(".mjs") {
                direct_extra_modules.push(path.clone());
            }
        }
        direct_assets = extra;
        direct_wasm_paths = wasm_paths;
    }
    let mut digest = Sha256::new();
    for (js, _) in &modules {
        if grouped {
            digest.update((js.len() as u64).to_be_bytes());
        }
        digest.update(js.as_bytes());
    }
    let hash = format!("{:x}", digest.finalize());
    let path = |index| {
        if grouped {
            format!("assets/app.{}/m{index}.mjs", &hash[..12])
        } else {
            format!("assets/app.{}.mjs", &hash[..12])
        }
    };
    if let (Some(private), Some(maps)) = (private, maps) {
        if maps.len() != modules.len() {
            return Err("expected a private map for each app module".into());
        }
        for (i, map) in maps.into_iter().enumerate() {
            let sha256 = format!("{:x}", Sha256::digest(modules[i].0.as_bytes()));
            private.insert(path(i), serde_json::json!({ "sha256": sha256, "map": map }));
        }
    }
    let mut assets: BTreeMap<String, Vec<u8>> = modules
        .into_iter()
        .enumerate()
        .map(|(i, (js, _))| (path(i), js.into_bytes()))
        .collect();
    assets.extend(direct_assets);
    Ok((
        inputs,
        AppModule {
            asset_path: path(0),
            typescript: true,
            local_imports: local,
            iterator_sources,
            client,
            exports: required_exports.iter().cloned().collect(),
            assets,
            wasm_paths: direct_wasm_paths,
            extra_modules: direct_extra_modules,
            ..AppModule::default()
        },
    ))
}

fn transpile_and_admit(
    semantic: &oxc_semantic::Semantic<'_>,
    (grants, granted): (GrantedCapabilities, Option<GrantExport>),
    // The module keeps its state, and has the names that the build binds to its host.
    client: bool,
    mut resolve_import: impl FnMut(&str, Vec<String>) -> Result<String, String>,
    positions: Option<&mut MapWriter>,
) -> Result<(String, BTreeSet<String>), String> {
    let source = semantic.source_text();
    if semantic
        .nodes()
        .iter()
        .any(|node| matches!(node.kind(), AstKind::ImportMeta(_)))
    {
        return Err("app.ts reads `import.meta`; add \"modules\": [\"app-sources\"] to app.json, which runs app.ts in the page".into());
    }
    let (mut exports, mut consts, mut table_bindings) =
        (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    for stmt in &semantic.nodes().program().body {
        if let ast::Statement::ImportDeclaration(import) = stmt {
            if !import.import_kind.is_type() && import.source.value.as_str() == Some("exact:table")
            {
                if let Some(specs) = &import.specifiers {
                    for spec in specs {
                        if let ast::ImportDeclarationSpecifier::ImportSpecifier(spec) = spec {
                            if !spec.import_kind.is_type() && spec.imported.name() == "table" {
                                table_bindings.insert(spec.local.name.as_str().to_owned());
                            }
                        }
                    }
                }
            }
        }
    }
    let mut edits = Vec::new();

    for stmt in &semantic.nodes().program().body {
        match stmt {
            ast::Statement::ImportDeclaration(import) => {
                if import.import_kind.is_type() {
                    edits.push((import.span, String::new()));
                } else {
                    if import.with_clause.is_some() || import.phase.is_some() {
                        return Err("app.ts requires ordinary named TypeScript imports".into());
                    }
                    let mut bindings = Vec::new();
                    let mut names = Vec::new();
                    let specs = import
                        .specifiers
                        .as_ref()
                        .filter(|s| !s.is_empty())
                        .ok_or("app.ts needs a named import")?;
                    for spec in specs {
                        let ast::ImportDeclarationSpecifier::ImportSpecifier(spec) = spec else {
                            return Err("app.ts needs a named import".into());
                        };
                        if !spec.import_kind.is_type() {
                            names.push(spec.imported.name().as_str().to_owned());
                            bindings.push(spec.span.source_text(source));
                        }
                    }
                    let js = if names.is_empty() {
                        String::new()
                    } else {
                        let specifier =
                            import.source.value.as_str().ok_or("invalid module path")?;
                        let path = resolve_import(specifier, names)?;
                        format!("import {{{}}} from {};", bindings.join(","), quote(&path))
                    };
                    edits.push((import.span, js));
                }
            }
            ast::Statement::ExportAllDeclaration(_) | ast::Statement::ExportFromDeclaration(_) => {
                return Err("app.ts re-exports are not admitted in static web ESM".into());
            }
            ast::Statement::ExportDefaultDeclaration(_) => {
                return Err("app.ts must use named exports matching Contract resources".into());
            }
            ast::Statement::VariableDeclaration(_) if client => {}
            ast::Statement::VariableDeclaration(decl) => {
                check_top_const_decls(decl, &mut consts, &table_bindings)?;
            }
            ast::Statement::ExportDeclaration(decl) => match &decl.declaration {
                ast::Declaration::TSTypeAliasDeclaration(_)
                | ast::Declaration::TSInterfaceDeclaration(_) => {
                    edits.push((decl.span, String::new()));
                }
                ast::Declaration::FunctionDeclaration(f) if f.body.is_none() => {
                    edits.push((decl.span, ";".into()));
                }
                ast::Declaration::FunctionDeclaration(f) => {
                    if let Some(id) = &f.id {
                        exports.insert(id.name.as_str().to_owned());
                    }
                }
                ast::Declaration::VariableDeclaration(v) => {
                    let start = decl.span.start as usize;
                    if granted.as_ref().is_some_and(|g| g.range.start == start) {
                        // Its value has been read, so it is constant.
                        consts.insert("grants".to_owned());
                    } else if !client {
                        check_top_const_decls(v, &mut consts, &table_bindings)?;
                    }
                    for d in &v.declarations {
                        if let ast::BindingPattern::BindingIdentifier(id) = &d.id {
                            exports.insert(id.name.as_str().to_owned());
                        }
                    }
                }
                ast::Declaration::ClassDeclaration(_) => {}
                _ => {
                    return Err("unsupported TypeScript declaration in app.ts".into());
                }
            },
            ast::Statement::ExportNamedDeclaration(decl) => {
                if decl.export_kind.is_type() {
                    edits.push((decl.span, String::new()));
                    continue;
                }
                let mixed = decl.specifiers.iter().any(|s| s.export_kind.is_type());
                let mut values = Vec::new();
                for spec in decl.specifiers.iter().filter(|s| !s.export_kind.is_type()) {
                    let name = spec.exported.name();
                    exports.insert(name.as_str().to_owned());
                    if mixed {
                        let local = spec.local.name();
                        values.push(if local == name {
                            local.to_string()
                        } else {
                            format!("{local} as {name}")
                        });
                    }
                }
                if mixed {
                    let js = optional(!values.is_empty(), || {
                        format!("export {{{}}};", values.join(","))
                    });
                    edits.push((decl.span, js));
                }
            }
            ast::Statement::TSTypeAliasDeclaration(_)
            | ast::Statement::TSInterfaceDeclaration(_)
            | ast::Statement::FunctionDeclaration(_)
            | ast::Statement::ClassDeclaration(_)
            | ast::Statement::EmptyStatement(_) => {}
            ast::Statement::TSEnumDeclaration(_)
            | ast::Statement::TSNamespaceDeclaration(_)
            | ast::Statement::TSGlobalDeclaration(_)
            | ast::Statement::TSImportEqualsDeclaration(_)
            | ast::Statement::TSExportAssignment(_)
            | ast::Statement::TSNamespaceExportDeclaration(_) => {
                return Err("unsupported TypeScript declaration in app.ts".into());
            }
            _ if client => {}
            _ => {
                return Err(
                    "top-level executable statements are forbidden in pure app.ts modules".into(),
                );
            }
        }
    }

    let scoping = semantic.scoping();

    for (name, refs) in scoping.root_unresolved_references() {
        let ident = name.as_str();
        if !FORBIDDEN_GLOBALS.contains(&ident)
            || client && matches!(ident, "WebSocket" | "setTimeout" | "setInterval")
        {
            continue;
        }
        let granted = |&id| {
            let node = scoping.get_reference(id).node_id();
            let mut ancestors = semantic.nodes().ancestor_kinds(node);
            let direct = match ancestors.next() {
                Some(AstKind::NewExpression(expr)) => {
                    ident == "Date"
                        && grants.clock
                        && expr.callee.span() == semantic.nodes().kind(node).span()
                }
                Some(AstKind::StaticMemberExpression(member)) => {
                    let allowed = match (ident, member.property.name.as_str()) {
                        ("Date", "now") => grants.clock,
                        ("Date", "UTC" | "parse") => true,
                        ("crypto", "randomUUID") => grants.crypto_random,
                        _ => false,
                    };
                    allowed
                        && matches!(ancestors.next(), Some(AstKind::CallExpression(call)) if call.callee.span() == member.span)
                }
                _ => false,
            };
            direct
                && ancestors.any(|kind| {
                    matches!(
                        kind,
                        AstKind::Function(_) | AstKind::ArrowFunctionExpression(_)
                    )
                })
        };
        if !refs.iter().all(granted) {
            return Err(format!("app.ts references forbidden global `{ident}`"));
        }
    }

    for node in semantic.nodes().iter() {
        erase::types(&mut edits, semantic, node);
        match node.kind() {
            AstKind::StaticMemberExpression(m) => {
                if is_math_ident(&m.object) && m.property.name == "random" {
                    return Err("app.ts cannot call `Math.random`".into());
                }
                if is_object_or_reflect_ident(&m.object)
                    && matches!(
                        m.property.name.as_str(),
                        "getPrototypeOf"
                            | "setPrototypeOf"
                            | "getOwnPropertyDescriptor"
                            | "getOwnPropertyDescriptors"
                            | "defineProperty"
                            | "defineProperties"
                    )
                {
                    return Err(format!(
                        "app.ts cannot access prototype/descriptor helper `{}`",
                        m.property.name
                    ));
                }
                if is_forbidden_prop_name(m.property.name.as_str()) {
                    return Err(format!(
                        "app.ts cannot access property `{}`",
                        m.property.name
                    ));
                }
            }
            AstKind::ComputedMemberExpression(m) => {
                if restricted_object(&m.object) {
                    return Err("computed member access on `Math`/`Object`/`Reflect` is forbidden in app.ts".into());
                }
                if let Some(prop) = static_string_expr(&m.expression) {
                    if is_forbidden_prop_name(&prop) || prop == "random" {
                        return Err(format!("app.ts cannot access property `{prop}`"));
                    }
                } else {
                    // Reject chained computed member access (e.g. `obj[k][k]`) and non-numeric
                    // bracket access on object/function literals that could reach `constructor`.
                    if matches!(
                        m.object.get_inner_expression(),
                        ast::Expression::ObjectExpression(_)
                            | ast::Expression::FunctionExpression(_)
                            | ast::Expression::ArrowFunctionExpression(_)
                            | ast::Expression::ComputedMemberExpression(_)
                    ) {
                        return Err("app.ts cannot index an object literal, a function or the result of another computed access, as in `rows[i][j]`; for an array, use `rows.at(i)`".into());
                    }
                }
            }
            AstKind::VariableDeclarator(d) => {
                if let ast::BindingPattern::ObjectPattern(pat) = &d.id {
                    check_object_pattern_purity(pat, d.init.as_ref().is_some_and(is_math_ident))?;
                } else if d.init.as_ref().is_some_and(restricted_object) {
                    return Err(
                        "aliasing `Math`, `Object`, or `Reflect` is forbidden in app.ts".into(),
                    );
                }
            }
            AstKind::ObjectPattern(pat) => check_object_pattern_purity(pat, false)?,
            AstKind::AssignmentExpression(assign) => {
                use ast::AssignmentTargetProperty::*;
                let ast::AssignmentTarget::ObjectAssignmentTarget(pat) = &assign.left else {
                    continue;
                };
                let rhs_is_math = is_math_ident(&assign.right);
                for prop in &pat.properties {
                    let name = match prop {
                        AssignmentTargetPropertyProperty(p) if p.computed => {
                            return Err(
                                "computed destructuring assignment is forbidden in app.ts".into()
                            );
                        }
                        AssignmentTargetPropertyProperty(p) => key_name(&p.name),
                        AssignmentTargetPropertyIdentifier(p) => Some(p.binding.name.as_str()),
                    };
                    if let Some(name) = name {
                        if is_forbidden_prop_name(name) || (rhs_is_math && name == "random") {
                            return Err(format!("app.ts cannot destructure property `{name}`"));
                        }
                    }
                }
            }
            AstKind::CallExpression(call) => {
                if matches!(
                    call.callee.get_inner_expression(),
                    ast::Expression::ComputedMemberExpression(_)
                ) {
                    return Err(
                        "calling a computed member expression is forbidden in app.ts".into(),
                    );
                }
                if call
                    .arguments
                    .iter()
                    .any(|arg| arg.as_expression().is_some_and(restricted_object))
                {
                    return Err("passing `Math`, `Object`, or `Reflect` as an argument is forbidden in app.ts".into());
                }
            }
            AstKind::NewExpression(ne) => {
                if matches!(
                    ne.callee.get_inner_expression(),
                    ast::Expression::ComputedMemberExpression(_)
                ) {
                    return Err(
                        "constructing via a computed member expression is forbidden in app.ts"
                            .into(),
                    );
                }
            }
            AstKind::WithStatement(_) => {
                return Err("`with` statement is forbidden in app.ts".into());
            }
            AstKind::ImportExpression(_) => {
                return Err("dynamic import is forbidden in app.ts".into());
            }
            _ => {}
        }
    }

    let js = erase::apply(source, edits, positions);

    // Fail-closed: verify stripped output parses cleanly as standard browser ESM.
    let js_alloc = oxc_allocator::Allocator::default();
    let check = oxc_parser::Parser::new(&js_alloc, &js, SourceType::mjs()).parse();
    if let Some(error) = check.diagnostics.first() {
        return Err(format!("app.ts has syntax that the web cannot turn into JavaScript, such as an enum or a parameter property: {error}"));
    }
    Ok((js, exports))
}

/// Express a Contract value at a JavaScript call boundary, naming record fields by their declared type.
pub(crate) fn encode_arg(
    plan: &Plan,
    ty: TypesId,
    value: &str,
    depth: usize,
) -> Result<String, String> {
    reject_if(depth > 32, "JavaScript argument type nests deeper than 32")?;
    let row = plan.type_(ty);
    Ok(match row.kind {
        TypeKind::Number | TypeKind::Bool | TypeKind::String | TypeKind::Unit => value.into(),
        TypeKind::Option => {
            let elem = row.elem.ok_or("option element")?;
            let inner = encode_arg(plan, elem, "v", depth + 1)?;
            if inner == "v" {
                value.into()
            } else {
                format!("(v=>v==null?null:{inner})({value})")
            }
        }
        TypeKind::List => {
            let elem = row.elem.ok_or("list element")?;
            let inner = encode_arg(plan, elem, "v", depth + 1)?;
            if inner == "v"
                && (!plan.resource_pages.is_empty() || plan.facts.app_module.has_owned_sources())
            {
                // Browser code may sort an input shared with the committed state.
                format!("({value}).slice()")
            } else if inner == "v" {
                value.into()
            } else {
                format!("({value}).map(v=>{inner})")
            }
        }
        TypeKind::Record => {
            let fields = row
                .fields
                .iter()
                .enumerate()
                .map(|(idx, fid)| {
                    let f = plan.field(fid);
                    let k = quote(plan.str(f.name));
                    let v = encode_arg(plan, f.ty, &format!("v[{idx}]"), depth + 1)?;
                    Ok(format!("{k}:{v}"))
                })
                .collect::<Result<Vec<_>, String>>()?
                .join(",");
            format!("(v=>({{{fields}}}))({value})")
        }
    })
}

pub(crate) fn source_arguments(plan: &Plan, name: &str, args: &[String]) -> Result<String, String> {
    encode_arguments(plan, name, args, |_, ty, arg| encode_arg(plan, ty, arg, 0))
}

pub(crate) fn encode_arguments(
    plan: &Plan,
    source_name: &str,
    args: &[String],
    encode: impl Fn(usize, TypesId, &str) -> Result<String, String>,
) -> Result<String, String> {
    let source_row = plan
        .sources
        .iter()
        .find(|s| plan.str(s.name) == source_name)
        .ok_or("missing source declaration")?;
    if args.len() != source_row.params.len as usize {
        return Err(format!("source {source_name} argument count"));
    }
    Ok(source_row
        .params
        .iter()
        .zip(args)
        .enumerate()
        .map(|(index, (id, arg))| encode(index, plan.source_params[id.0 as usize].ty, arg))
        .collect::<Result<Vec<_>, _>>()?
        .join(","))
}

pub(crate) fn request_arguments(
    plan: &Plan,
    row: &ResourcesRow,
    indexed: bool,
) -> Result<Vec<String>, String> {
    if indexed {
        return Ok((0..row.args.len).map(|i| format!("args[{i}]")).collect());
    }
    row.args
        .iter()
        .map(|id| crate::expr::request_expr(plan, plan.arg(id).expr))
        .collect()
}

pub(crate) fn arguments(plan: &Plan, row: &ResourcesRow) -> Result<String, String> {
    let args = request_arguments(plan, row, false)?;
    source_arguments(plan, plan.str(row.source), &args)
}

pub(crate) fn page_calls(plan: &Plan) -> bool {
    plan.resource_pages
        .iter()
        .any(|page| resource(plan, plan.resource(page.resource)))
}

// A rollback can restore a row's request identity. The login generation
// lives outside the snapshot and still retires that request.
pub(crate) fn request_id(plan: &Plan) -> &'static str {
    choose(
        crate::admission::auth::declared(plan),
        "{gen:accountGen}",
        "++$appSeq",
    )
}

// An owned source gets a private copy of each list, including those inside
// records. Compare only the immutable Contract inputs, never the module's copy.
pub(crate) fn reuse_inputs(plan: &Plan, row: &ResourcesRow) -> bool {
    plan.facts.app_module.has_owned_sources()
        && !crate::admission::auth::declared(plan)
        && plan.resource_pages.is_empty()
        && resource(plan, row)
        && plan.sources.iter().any(|s| {
            s.name == row.source
                && s.params.iter().any(|p| {
                    matches!(
                        plan.type_(plan.source_params[p.0 as usize].ty).kind,
                        TypeKind::List | TypeKind::Record
                    )
                })
        })
}

pub(crate) fn split_arguments(plan: &Plan, row: &ResourcesRow) -> Result<(String, String), String> {
    let raw = request_arguments(plan, row, false)?.join(",");
    let indexed = request_arguments(plan, row, true)?;
    Ok((raw, source_arguments(plan, plan.str(row.source), &indexed)?))
}

/// Emit the `resources[i]` table entry for a resource backed by `app.ts` ESM.
pub(crate) fn resource_row(plan: &Plan, row: &ResourcesRow) -> Result<String, String> {
    if !row.each.is_empty() {
        return crate::resource::sources::keyed_row(plan, row);
    }
    let initial = crate::resource::sources::resource(plan, row)?;
    let source_name = plan.str(row.source);
    let args = if reuse_inputs(plan, row) {
        let (raw, encoded) = split_arguments(plan, row)?;
        format!("rawArgs:()=>[{raw}],args(args=this.rawArgs()){{return [{encoded}]}}")
    } else {
        format!("args:()=>[{}]", arguments(plan, row)?)
    };
    let gates = sources::gates(plan, row)?;
    let app = sources::app_reply(plan, row);
    let marks = sources::Marks::of(plan, source_name);
    let decode = sources::decode_app(plan, row.ty, plan.str(row.name), app, marks)?;
    // Use the same provider lookup as the dispatcher. Loading app.ts does
    // not make package operations exports of that module on a refresh.
    // A page can close this gate. Calls sharing its module also need to
    // wait for release so a loaded export cannot jump ahead of page zero.
    let deferred = if plan.facts.app_module.has_owned_sources()
        || plan.module_named(source_name).is_some()
        || page_calls(plan)
        || !plan.resource_pages.is_empty()
            && plan.any_instruction(
                crate::active::resource_inputs(plan, row).collect(),
                |step| super::reads_page(plan, step),
            ) {
        "afterPages:true,"
    } else {
        ""
    };
    let gate = crate::mutation::resource_gate(&gates, &initial);
    let first = optional(super::client::row_restarts(plan, row), || {
        format!("initial:()=>{initial},")
    });
    Ok(format!(
        "{{appEsm:{},{deferred}{first}value:{initial},pending:false,failed:false,failure:null,active:null,{args},lastKey:null,seq:0,gate:{},decode:v=>{decode},source:{}}}",
        quote(source_name),
        gate,
        quote(source_name),
    ))
}

const APP_CODE: &str = r#"function $appCode(e){try{for(let o=e,n=0;o&&(typeof o==='object'||typeof o==='function')&&n<32;n++,o=Object.getPrototypeOf(o)){const d=Object.getOwnPropertyDescriptor(o,'code');if(d)return 'value' in d&&typeof d.value==='string'&&/^[\x21-\x7e]{1,64}$/.test(d.value)?d.value:'error';}}catch{}return 'error';}"#;

/// Emit the lazy ESM dispatcher for app exports and typed package operations.
pub(crate) fn runtime(plan: &Plan) -> String {
    if !enabled(plan) {
        return String::new();
    }
    let module = &plan.facts.app_module;
    let account = crate::admission::auth::declared(plan);
    // Import off the session stack so the browser need not reparse it to locate the caller.
    let path = quote(&format!(
        "{}{}",
        crate::embed_build::root(plan),
        module.asset_path
    ));
    let mut load = format!("Promise.resolve().then(()=>import({path}))");
    let owned = module.has_owned_sources();
    if owned && module.asset_path == APP_SOURCES {
        load = if account {
            "$modReady.then(h=>{accountStill(gen);return h.dataSources()})"
        } else {
            "$modReady.then(h=>h.dataSources())"
        }
        .to_owned();
    } else if owned {
        load = if module.client.is_some() {
            format!(
                "Promise.all([$modReady.then(h=>h.dataSources()),{load}]).then(([a,b])=>({{create:async c=>Object.assign(await a.create(c),b.create()),'exact:close':b['exact:close']}}))"
            )
        } else if account {
            format!(
                "Promise.all([$modReady.then(h=>{{accountStill(gen);return h.dataSources()}}),{load}.then(m=>{{accountStill(gen);return m.create()}})]).then(([a,b])=>Object.assign({{}},a,b))"
            )
        } else {
            format!(
                "Promise.all([$modReady.then(h=>h.dataSources()),{load}]).then(([a,b])=>Object.assign({{}},a,b))"
            )
        };
    } else if account && !module.local_imports {
        // Package imports export bind instead. Each call binds to its own login-checked lease.
        load.push_str(".then(m=>{accountStill(gen);return m.create({})})");
    }
    let mut providers = Vec::new();
    for name in &module.exports {
        if let Some(row) = plan.module_named(name) {
            let extension = quote(crate::modules::row_name(plan, row));
            let operation = quote(plan.str(row.declared));
            providers.push(format!(
                "[{}]:(a,signal)=>$modHost.call({extension},{operation},a?[a]:[],signal).then(answer)",
                quote(name)
            ));
        }
    }
    let has_provider = !providers.is_empty();
    let mut dispatch = String::new();
    if has_provider {
        let operations = providers.join(",");
        // Native adapters can report a refusal as an error record.
        dispatch = format!(
            "function answer(v){{if(typeof v?.error==='string')throw Object.assign(Error(v.error),{{code:v.error}});return v}}\
             const $packageCalls={{{operations}}};"
        );
        let package = "$modReady.then(()=>$packageCalls)";
        if module.asset_path.is_empty() {
            load = package.into();
        } else {
            dispatch.push_str(&format!(
                "function $appLoad(name,live){{return Object.hasOwn($packageCalls,name)?{package}:$loadLocal(name,live);}}"
            ));
        }
    }
    let loader = choose(
        has_provider && !module.asset_path.is_empty(),
        "$loadLocal",
        "$appLoad",
    );
    let release = if page_calls(plan) {
        concat!(
            "const byIndex=new Map(jobs.map(job=>[job[0],job]));",
            "for(const [i,row]of resources.entries()){",
            "const entry=row.active;",
            "if(row.pageLimit&&entry?.request.pageArgs&&!entry.started)releasePageApp(entry);",
            "const job=byIndex.get(i);if(!job)continue;",
            "const [,seq,fnName,args,prom]=job;"
        )
    } else {
        "for(const [i,seq,fnName,args,prom]of jobs){"
    };
    let (selection, indices) = if plan.resource_pages.is_empty() && !owned {
        ("", "let i=0;i<resources.length;i++")
    } else {
        (
            ",only",
            "const i of only===undefined?resources.keys():[only]",
        )
    };
    let local = module.local_imports;
    let handled = crate::resource::sources::handle_length(plan, "row.family??i", false);
    let member = pick(
        crate::resource::sources::keyed(plan),
        "familyRows(resources[row.family]);",
    );
    let wasm = module.links_wasm();
    let scripts = script_streams(plan);
    let iterators = scripts || module.client.is_some();
    let (stream, retire_stream, start) = if owned || iterators || wasm {
        use crate::routes::select_template;
        let stream = select_template(include_str!("source-stream.js"), "owned", owned);
        let stream = select_template(&stream, "paged", page_streams(plan));
        let stream = select_template(&stream, "client", module.client.is_some());
        let stream = select_template(&stream, "wasm", wasm);
        let stream = select_template(&stream, "script", scripts);
        (
            select_template(&stream, "iterator", iterators),
            "$retireSources();",
            "$sourceResult(i,seq,v,settle)",
        )
    } else {
        (String::new(), "", "settle(true,v)")
    };
    let call = choose(owned, "$sourceCall(fn,args)", "fn(...args)");
    let live = "{read:seq,live:()=>resources[i]?.seq===seq&&resources[i].pending}";
    let release_inner = match (owned, wasm) {
        (true, true) => {
            "m['exact:with']?m['exact:with']($ac.signal,()=>$sourceCall(fn,args)):$sourceCall(fn,args)"
        }
        (false, true) => {
            "m['exact:with']?m['exact:with']($ac.signal,()=>fn(...args)):fn(...args)"
        }
        (_, false) => call,
    };
    let call = crate::test_hooks::source_call(plan, "fnName", "args", call, live);
    let release_call = crate::test_hooks::source_call(plan, "fnName", "args", release_inner, live);
    let id = request_id(plan);
    let counter = pick(!account, "$appSeq=0,");
    let retired = if account { "null" } else { id };
    let stale = pick(account, "seq.gen!==accountGen||");
    let current = pick(account, "seq.gen===accountGen&&");
    // A confirmation can still fail to commit. Defer even a loaded export until release.
    let confirmed = pick(account, "!accountSeenNow&&");
    // The guards of this turn have been asked already. An answer after the commit starts a turn that
    // asks them again.
    let guarded = pick(
        !crate::resource::sources::guard_sources(plan).is_empty(),
        "!row.fenced&&",
    );
    // A local call can change native state. Release these jobs only after the
    // app turn commits, including when the browser has already loaded the ESM.
    let wasm_bind = pick(wasm, "v['exact:host']?.($wasmHost);");
    let wasm_bind_m = pick(wasm, "m['exact:host']?.($wasmHost);");
    let (ready, loader, retire, owner) = if local {
        // Cache the JavaScript module. Each call receives its own closure so
        // a suspended continuation cannot inherit a replacement's owner.
        let call = "h.call(pkg,op,[args],lease.signal)".to_owned();
        let call = crate::test_hooks::operation_call(plan, "pkg", "args", call, "{imported:true}");
        let loader = format!(
            "const $appScopes=new Map();\
             async function {loader}(_name,live){{\
               const m=$appMod??await ($appModP??={load}.then(v=>{{{wasm_bind}return $appMod=v;}}).catch(e=>{{$appModP=null;throw e;}}));\
               const lease=new AbortController();\
               if(live){{if(hidden||!live())throw Error('retired');$appScopes.set(lease,live);}}\
               return m.bind((pkg,op,args)=>$modReady.then(h=>{{\
                 if(lease.signal.aborted||(live&&(hidden||!live())))throw Error('retired');\
                 return {call};\
               }}));\
             }}"
        );
        // The first yield clears pending. Its iterator still owns the module calls.
        let active = choose(
            scripts,
            "(resources[i].pending||$readers.get(i)?.seq===seq)",
            "resources[i].pending",
        );
        let sweep = "for(const [lease,live]of $appScopes)if(hidden||!live()){$appScopes.delete(lease);lease.abort();}";
        let (loader, retire) = if scripts {
            (
                format!("{loader}function $retireScopes(){{{sweep}}}"),
                "$retireScopes();",
            )
        } else {
            (loader, sweep)
        };
        (
            "false",
            loader,
            retire,
            format!(",()=>{current}resources[i]?.seq===seq&&{active}"),
        )
    } else {
        (
            if module.client.is_some() || wasm {
                "false"
            } else if owned {
                "$appMod&&$appMod[fnName]?.pure===true"
            } else if has_provider || !plan.resource_pages.is_empty() {
                "$appMod&&!row.afterPages"
            } else {
                "$appMod"
            },
            if let Some(client) = &module.client {
                client.runtime(plan, owned, loader, &load)
            } else if account {
                format!("function {loader}(){{\
                  const gen=accountGen;\
                  return $appModP??={load}.then(m=>{{accountStill(gen);{wasm_bind_m}return $appMod=m}}).catch(e=>{{if(gen===accountGen)$appModP=null;throw e;}});\
                }}")
            } else {
                format!("function {loader}(){{return $appMod?Promise.resolve($appMod):($appModP??={load}.then(m=>{{{wasm_bind_m}return $appMod=m}}).catch(e=>{{$appModP=null;throw e;}}));}}")
            },
            "",
            pick(module.client.is_some(), ",true").to_owned(),
        )
    };
    let keeps_records = plan.facts.keeps_records.get()
        && crate::number_rows::repeats(plan, |_, row| resource(plan, row));
    let [answer, late_answer] = [("row", "out"), ("cur", "val")].map(|(row, value)| {
        let answer = format!("{row}.decode({value})");
        if keeps_records {
            format!("$retain({row}.value,{answer})")
        } else {
            answer
        }
    });
    let misfit = crate::resource::sources::misfit(plan);
    let fields = optional(crate::resource::sources::app_records(plan), || {
        crate::resource::sources::app_fields(plan)
    });
    // The snapshot restores the inputs with lastKey on a refused turn.
    let reusable = |r: &ResourcesRow| r.each.is_empty() && reuse_inputs(plan, r);
    let check = sources::checks_calls(plan);
    let key = if check { "pageKey" } else { "JSON.stringify" };
    let (forget, prepare) = if plan.resources.iter().any(reusable) {
        let prepare = format!(
            "const raw=row.rawArgs?.();\
             if(raw&&row.enabled&&!forced.has(i)&&row.previousArgs?.every((v,j)=>Object.is(v,raw[j])))continue;\
             const args=row.args(raw),key={key}(args);\
             if(raw)row.previousArgs=raw;"
        );
        ("row.previousArgs=null;", prepare)
    } else {
        ("", format!("const args=row.args(),key={key}(args);"))
    };
    let reject = pick(
        check,
        "if(key===false){row.pending=false;row.failed=true;row.failure=readFailure(row);continue;}",
    );
    let host = || super::code::pkg::host_object(plan);
    let wasm_decl = wasm.then(host).unwrap_or_default();
    let wasm_retire = pick(
        wasm,
        "for(const [i,[seq,ac]]of $appAborts)if(hidden||!resources[i]?.pending||resources[i].seq!==seq){$appAborts.delete(i);ac.abort();}",
    );
    let wasm_start = pick(
        wasm,
        "const $ac=new AbortController();$appAborts.set(i,[seq,$ac]);",
    );
    let wasm_done = pick(
        wasm,
        "if($appAborts.get(i)?.[0]===seq)$appAborts.delete(i);",
    );
    let wasm_aborted = pick(wasm, "||$ac.signal.aborted");
    // Rollback replaces the pending row. Mark its spent answer before the recovery snapshot.
    format!(
        "{stream}{fields}function $appMessage(e){{try{{return String(e?.message??e)}}catch{{return 'module failure'}}}}\
         {APP_CODE}\
         let $appMod=null,$appModP=null,{counter}$appPending=[];{wasm_decl}\
         {dispatch}{loader}\
         function appEsmSync(clear=true{selection}){{\
           if(clear)$appPending=[];\
           let esmChanged=false;\
           for({indices}){{\
             const row=resources[i];\
             if(!row.appEsm)continue;\
             const enabled=row.gate();\
             if(!enabled){{if(row.enabled||row.pending||row.failed)esmChanged=true;row.enabled=false;row.pending=false;row.failed=false;row.failure=null;row.lastKey=null;{forget}row.seq={retired};continue;}}\
             {prepare}\
             if(row.enabled&&!forced.has(i)&&row.lastKey===key)continue;\
             esmChanged=true;row.enabled=true;row.lastKey=key;\
             const seq=row.seq={id},fnName=row.appEsm;{reject}\
             if({confirmed}{guarded}{ready}){{\
               try{{\
                 const fn=$appMod[fnName];\
                 if(typeof fn!=='function')throw Error('missing export '+fnName);\
                 const out={call};\
                 if(out&&typeof out.then==='function'){{row.pending=true;row.failed=false;row.failure=null;$appPending.push([i,seq,fnName,null,out]);}}\
                 else{{try{{row.value={answer};row.pending=false;row.failed=false;row.failure=null;}}catch(de){{row.pending=false;row.failed=true;row.failure=['shape',fnName+': {misfit}'+$appMessage(de),''];}}}}\
               }}catch(e){{row.pending=false;row.failed=true;row.failure=[$appCode(e),fnName+': '+$appMessage(e),''];}}\
             }}else{{\
               row.pending=true;row.failed=false;row.failure=null;\
               $appPending.push([i,seq,fnName,args,null]);\
             }}\
           }}\
           return esmChanged;\
         }}\
         function appEsmRelease(){{\
           {retire}{wasm_retire}const jobs=$appPending;$appPending=[];{retire_stream}\
           {release}\
             if(!prom&&({stale}hidden||resources[i]?.seq!==seq))continue;\
             {wasm_start}const settle=(ok,val)=>{{\
               {wasm_done}const cur=resources[i];if({stale}hidden||!cur||cur.seq!==seq)return;\
               const verdict=turn(()=>{{\
                 cur.pending=false;\
                 if(ok){{\
                   try{{cur.value={late_answer};cur.failed=false;cur.failure=null;}}\
                   catch(e){{cur.failed=true;cur.failure=['shape',fnName+': {misfit}'+$appMessage(e),''];}}\
                 }}else{{cur.failed=true;cur.failure=[$appCode(val),fnName+': '+$appMessage(val),''];}}\
               }});\
               const row=resources[i];\
               if(verdict==='CommitRefused'&&{current}!hidden&&row?.seq===seq){{\
                 row.pending=false;row.failed=true;row.failure=['error',$appMessage(turn.error),''];\
                 {handled}{member}turn(()=>{{}});\
               }}\
             }};\
             (prom||$appLoad(fnName{owner}).then(m=>{{\
               if({stale}hidden||resources[i]?.seq!==seq{wasm_aborted})return;\
               const fn=m[fnName];if(typeof fn!=='function')throw Error('missing export '+fnName);return {release_call};\
             }})).then(v=>{start},e=>settle(false,e));\
           }}\
         }}"
    )
}

/// Wire `appEsmSync()` and post-commit `appEsmRelease()` into `mutation.js` gates so ESM resources
/// evaluate on boot, state changes, and forced refreshes across plain, routed, and keyed-resource
/// builds while async loads launch only after `prepared = view()` validates the turn (`P13`).
pub(crate) fn wire(plan: &Plan, mut runtime: String, delivery: bool) -> Result<String, String> {
    if !enabled(plan) {
        return Ok(runtime);
    }
    // Small pages can skip derive validation, but trusted app requests
    // must still reject cycles through pending gates.
    let owned = plan.facts.app_module.has_owned_sources();
    if owned && (!plan.facts.derive_cache.get() || plan.derives.len() < 2) {
        crate::derive::reply_order(plan, true)?;
    }
    if delivery {
        // Check the raw result before await or a promise chain can unwrap it.
        if owned || plan.facts.test_hooks {
            if page_calls(plan) {
                let args = "entry.request.pageArgs";
                let original = "mod[source](...entry.request.pageArgs)";
                let call = choose(
                    owned,
                    "$sourceCall(mod[source],entry.request.pageArgs,mod)",
                    original,
                );
                let read = "{read:entry,live:current}";
                let call = crate::test_hooks::source_call(plan, "source", args, call, read);
                runtime.patch(original, &call)?;
            }
            if runtime.contains("async function appMutationStart(") {
                let original = "call(...args)";
                let call = choose(owned, "$sourceCall(call,args)", original);
                let call = crate::test_hooks::source_call(plan, "appSource", "args", call, "entry");
                runtime.patch(original, &call)?;
            }
        }
        let exports = &plan.facts.app_module.exports;
        let packages = exports.iter().any(|name| plan.module_named(name).is_some());
        let wasm = plan.facts.app_module.links_wasm();
        if (packages || wasm) && runtime.contains("async function appMutationStart(") {
            // A cancelled mutation aborts its package or compiled app call.
            let patched = match (packages, wasm) {
                (true, true) => {
                    "const run=module[appSource],sig=(entry.controller??=new AbortController()).signal,\
                     call=Object.hasOwn($packageCalls,appSource)?options=>run(options,sig):(...a)=>module['exact:with']?module['exact:with'](sig,()=>run(...a),true):run(...a);"
                }
                (true, false) => {
                    "const run=module[appSource],\
                     call=Object.hasOwn($packageCalls,appSource)?options=>run(options,(entry.controller??=new AbortController()).signal):run;"
                }
                (false, true) => {
                    "const run=module[appSource],sig=(entry.controller??=new AbortController()).signal,\
                     call=(...a)=>module['exact:with']?module['exact:with'](sig,()=>run(...a),true):run(...a);"
                }
                (false, false) => unreachable!(),
            };
            runtime.patch("const call = module[appSource];", patched)?;
        }
        if crate::resource::sources::app_records(plan)
            && runtime.contains("function appMutationReply(")
        {
            let app = choose(packages, "!Object.hasOwn($packageCalls,source)", "1");
            runtime.patch(
                ".decode(reply.value)",
                &format!(".decode(reply.value,{app})"),
            )?;
        }
        if crate::resource::sources::keyed(plan) {
            runtime.after("function gates(){", "$appPending=[];")?;
            if plan.resource_pages.is_empty() {
                runtime = runtime.replacen(
                    "forced.clear();",
                    "if(appEsmSync(false))changed=true;forced.clear();",
                    1,
                );
            } else {
                runtime.after(
                    "resources.forEach((f,family)=>{",
                    "if(f.appEsm){if(appEsmSync(false,family))changed=true;forced.delete(family);return;}",
                )?;
            }
            if runtime.contains("r.entries||r.platform") {
                runtime.after("r.entries||r.platform", "||r.appEsm")?;
            }
        } else if crate::mutation::repeat_page_gates(plan) {
            // Settle key changes before release. A prior current() check
            // must not send an obsolete reply under a new identity.
            let rows = if !crate::resource::sources::tracks_inputs(plan) {
                "do{changed=false;for(const r of resources){"
            } else {
                "do{changed=false;for(const [index,r]of resources.entries()){"
            };
            runtime.patch(rows,
                concat!(
                    "$appPending=[];do{changed=false;",
                    "for(const [index,r]of resources.entries()){",
                    "if(r.appEsm){if(appEsmSync(false,index))changed=true;forced.delete(index);continue;}"
                ),
            )?;
        } else if runtime.contains("forced.clear();}") {
            runtime = runtime.replacen("forced.clear();}", "appEsmSync();forced.clear();}", 1);
        }
        runtime.after("function release(){", "appEsmRelease();")?;
        super::client::wire(plan, &mut runtime)?;
        // Each gate pass starts a fresh queue. A synchronous turn during commit
        // must return the enclosing turn's jobs after releasing its own. A routed
        // blur skips release and joins its jobs to the enclosing turn instead.
        runtime.after("function snapshot(){return {", "jobs:$appPending,")?;
        // Loaded exports can reject even when rollback discards their replies.
        runtime.after("function putBack(saved){", "if($appPending.length){Promise.allSettled($appPending.map(([,,,,promise])=>promise));}$appPending=saved.jobs;",
        )?;
    }
    Ok(runtime)
}

/// Check that all `app.ts` resource rows are supported by the browser ESM carrier.
pub(crate) fn admit_resources(plan: &exact_plan::Plan, names: &[String]) -> Result<(), String> {
    let wrapped = Plan::new(plan);
    for row in &plan.resources {
        let src = plan.str(row.source);
        if !names.iter().any(|n| n == src) {
            continue;
        }
        let member = crate::resource::sources::family_member(&wrapped, row)?;
        crate::resource::sources::resource(&wrapped, &member)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "app_data_esm_tests.rs"]
mod tests;
