//! Pin a provider and its dependencies in one publication asset, or in one directory if it has lazy
//! imports.
use super::bundler::{inputs, minify, read_graph, Entry, Job};
use super::*;
use exact_js_ts_build::Tools;
use exact_module_schema::{local, local::rust::web, FieldDecl, ModuleSchema, Target, TypeRef};
use oxc_ast::{ast::Expression, AstKind};
use sha2::{Digest, Sha256};
use std::fs;

/// The module that gives a provider the address of a file in the app's `modules/web`.
const MODULES: &str = "exact:modules";
/// The bundler keeps this name at each call, whatever the provider calls its import.
const MODULE_URL: &str = "__exactModuleURL";
/// The scanner's decoder runs in a worker, so it stands outside `exact-pkg/local/`, whose scripts
/// run in the page.
const SCANNER_FILES: &str = "exact-pkg/barcode-scanner/";

/// What `web/image-decoder` gets for `exact:rust`: a script, and the module that it loads.
const RUST_DECODER: [&str; 2] = ["rust-decoder.mjs", "rust-decoder.wasm"];

/// The address is relative to the provider's own, so both come from one build under any base path.
/// `mark` stands for the content-hashed directory while the provider is bundled. The files of a split
/// provider are one directory deeper.
fn modules_source(mark: &str) -> String {
    format!(
        r#"const {MODULE_URL} = name => {{
  const directory = new URL("../../../{mark}", import.meta.url).href;
  const url = new URL(name.replace(/[%?#]/g, encodeURIComponent), directory).href;
  if (!url.startsWith(directory)) throw new Error("moduleURL(" + JSON.stringify(name) + ") is outside modules/web");
  return url;
}};
export {{ {MODULE_URL} as moduleURL }};
"#
    )
}

/// The text of a literal, or of a variable that always holds it. The bundler writes a `const` of
/// the provider as `var`.
fn spelled_name<'a>(
    semantic: &oxc_semantic::Semantic<'a>,
    name: &'a Expression<'a>,
) -> Option<&'a str> {
    let mut name = name;
    if let Expression::Identifier(id) = name {
        let scopes = semantic.scoping();
        let symbol = scopes.get_reference(id.reference_id.get()?).symbol_id()?;
        let declaration = semantic.nodes().kind(scopes.symbol_declaration(symbol));
        let AstKind::VariableDeclarator(variable) = declaration else {
            return None;
        };
        if !variable.id.is_binding_identifier()
            || scopes.symbol_is_mutated(symbol)
            || !scopes.symbol_redeclarations(symbol).is_empty()
        {
            return None;
        }
        name = variable.init.as_ref()?;
    }
    match name {
        Expression::StringLiteral(text) => text.value.as_str(),
        Expression::TemplateLiteral(text) if text.expressions.is_empty() => {
            text.quasis[0].value.cooked.and_then(|text| text.as_str())
        }
        _ => None,
    }
}

/// Publishes `modules/web` for a provider that imports `moduleURL`, checks the names that its files
/// spell out and returns the directory of `modules/web`.
fn link_modules<'a>(
    app: &Path,
    file: &str,
    texts: impl Iterator<Item = &'a String>,
    assets: &mut BTreeMap<String, Vec<u8>>,
) -> Result<String, Refused> {
    let mut published = BTreeMap::new();
    if app.join("modules/web").is_dir() {
        bundle_app_web_dir(app, &mut published)?;
    }
    for name in contract::Manifest::read(app)?.assets(app, "web")? {
        let bytes = fs::read(app.join(&name)).map_err(|e| format!("Cannot read {name}: {e}"))?;
        if published
            .insert(format!("{APP_FILES}{name}"), bytes)
            .is_some()
        {
            return Err(format!("modules/web/{name} has the address of {name}. Rename it").into());
        }
    }
    let names: Vec<_> = published
        .keys()
        .map(|path| path[APP_FILES.len()..].to_owned())
        .collect();
    for text in texts {
        check_names(file, text, &names)?;
    }
    for (path, bytes) in published {
        // The entry of an account app differs from its source.
        assets.entry(path).or_insert(bytes);
    }
    Ok(addressed_directory(assets, APP_FILES).1)
}

fn check_names(file: &str, text: &str, names: &[String]) -> Result<(), Refused> {
    let alloc = oxc_allocator::Allocator::default();
    let program = oxc_parser::Parser::new(&alloc, text, oxc_span::SourceType::mjs())
        .parse()
        .program;
    let semantic = oxc_semantic::SemanticBuilder::new()
        .with_build_nodes(true)
        .build(&program)
        .semantic;
    for node in semantic.nodes().iter() {
        let AstKind::CallExpression(call) = node.kind() else {
            continue;
        };
        if !matches!(&call.callee, Expression::Identifier(id) if id.name == MODULE_URL) {
            continue;
        }
        let argument = call.arguments.first().and_then(|a| a.as_expression());
        let Some(name) = argument.and_then(|name| spelled_name(&semantic, name)) else {
            continue;
        };
        if !names.iter().any(|known| known == name) {
            let known = if name.starts_with("assets/") {
                "List the file or its folder in `assets` in app.json".into()
            } else if names.is_empty() {
                "That directory has no files".into()
            } else {
                format!("Use one of {}", names.join(", "))
            };
            return Err(format!(
                "{file}: moduleURL({}) names no file in modules/web. {known}",
                quote(name)
            )
            .into());
        }
    }
    Ok(())
}

/// Calls the generated helper by the name that the provider imports in what the bundler reports.
fn name_helper(why: &str, mark: &str) -> String {
    let named = |part: &str| {
        let (_, path) = part.split_once(mark)?;
        let (_, rest) = path.split_once("modules.mjs")?;
        Some(format!("{MODULES}{rest}"))
    };
    let text = why
        .split('"')
        .map(|part| named(part).unwrap_or_else(|| part.to_owned()))
        .collect::<Vec<_>>()
        .join("\"");
    if text == why {
        return text;
    }
    format!("{}\n\n{MODULES} exports moduleURL.", text.trim_end())
}

pub(super) struct Bundle {
    pub path: String,
    /// The files that open a provider with lazy imports.
    pub split: split::Batches,
    /// The operations that work without a recent press.
    pub press_free: Vec<String>,
    pub needs_activation: bool,
    /// The provider can start a worker of `modules/web`.
    pub workers: bool,
    /// It runs a module in Rust in a worker whose text it holds.
    pub runs_wasm: bool,
}

fn outside(file: &str, name: &str) -> Refused {
    format!("{file}: dependency {name} is outside the app").into()
}

/// Bundles `source` for a worker and publishes it as `name` in a directory under `folder` that its
/// digest names. `file` is what an error calls the source. `rust` compiles the module that the source
/// gets for `exact:rust`, and runs only if the source uses it.
fn worker(
    tools: &Tools,
    app: &Path,
    release: bool,
    (folder, name): (&str, &str),
    (source, file): (&str, &str),
    rust: Option<&dyn Fn() -> Result<Vec<u8>, Refused>>,
    assets: &mut BTreeMap<String, Vec<u8>>,
) -> Result<String, Refused> {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let input = dir.path().join("worker.mjs");
    fs::write(&input, source).map_err(|e| e.to_string())?;
    let out = dir.path().join("worker");
    let graph = dir.path().join("worker.json");
    let made = RUST_DECODER.map(|name| dir.path().join(name));
    let mut alias = Vec::new();
    if rust.is_some() {
        // Only the bundler knows whether a script uses the import, so it first gets an empty module.
        for (path, bytes) in made.iter().zip([super::rust::DECODER, ""]) {
            fs::write(path, bytes).map_err(|e| e.to_string())?;
        }
        alias.push((web::IMPORT, &*made[0]));
    }
    let job = Job {
        entry: Entry::Source(&input),
        name,
        wasm: "[name]",
        alias,
        external: None,
        splitting: false,
        minify: release,
        out: &out,
        graph: &graph,
    };
    job.run(tools, app, release)
        .map_err(|e| e.app(|why| format!("{file}: {why}")))?;
    let made = made.map(|path| path.canonicalize().ok());
    // The bundler names the files of a linked module by their real place.
    let own = file
        .split(' ')
        .next()
        .and_then(|file| Path::new(file).parent());
    let own = own.and_then(|dir| app.join(dir).canonicalize().ok());
    let mut in_rust = false;
    for name in inputs(&read_graph(&graph)?)? {
        let path = app.join(name).canonicalize().map_err(|e| e.to_string())?;
        if !path.starts_with(app) && !own.as_ref().is_some_and(|dir| path.starts_with(dir)) {
            if !made.contains(&Some(path)) {
                return Err(outside(file, name));
            }
            in_rust = true;
            continue;
        }
        exact_js_ts_build::refuse_mixed(name, &path).map_err(|e| e.to_string())?;
    }
    // The bundler names each input in a comment. The generated ones have a new path in each build.
    let mark = dir.path().file_name().unwrap().to_string_lossy();
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(&out).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let mut bytes = fs::read(entry.path()).map_err(|e| e.to_string())?;
        if in_rust && entry.path().extension() == Some("mjs".as_ref()) {
            let text = String::from_utf8_lossy(&bytes);
            let lines = text.split_inclusive('\n');
            let lines = lines.filter(|line| !(line.starts_with("//") && line.contains(&*mark)));
            bytes = lines.collect::<String>().into_bytes();
        }
        files.insert(entry.file_name().to_string_lossy().into_owned(), bytes);
    }
    if let Some(compile) = rust.filter(|_| in_rust) {
        files.insert(RUST_DECODER[1].into(), compile()?);
    }
    let version = digest(files.iter().map(|(name, bytes)| (name.as_str(), &**bytes)));
    for (name, bytes) in files {
        assets.insert(format!("{folder}{version}/{name}"), bytes);
    }
    Ok(format!("{folder}{version}/{name}.mjs"))
}

/// Publishes the scanner's decoder for browsers that have none. Returns its address as the provider
/// spells it.
fn decoder(
    tools: &Tools,
    app: &Path,
    release: bool,
    assets: &mut BTreeMap<String, Vec<u8>>,
) -> Result<String, Refused> {
    let file = format!(
        "{} (run npm install zxing-wasm@3 in the app)",
        local::scanner::PACKAGE_ID
    );
    let place = (SCANNER_FILES, "decoder");
    let path = worker(
        tools,
        app,
        release,
        place,
        (local::scanner::DECODER, &file),
        None,
        assets,
    )?;
    Ok(format!("../../../{path}"))
}

/// Publishes the worker that decodes pictures with `web/image-decoder` of the module, if it has one
/// and the app displays an `image` or requests an `Image`.
pub(super) fn image_decoder(
    plan: &Plan,
    app: &Path,
    pkg: &str,
    assets: &mut BTreeMap<String, Vec<u8>>,
) -> Result<Option<String>, Refused> {
    let app = app.canonicalize().map_err(|e| e.to_string())?;
    let Ok(slug) = local::slug(pkg) else {
        return Ok(None);
    };
    let names = ["mjs", "js", "ts"].map(|e| format!("modules/{slug}/web/image-decoder.{e}"));
    let mut found = names.iter().filter(|name| app.join(name).is_file());
    let Some(file) = found.next() else {
        return Ok(None);
    };
    if !crate::image_decoder::has_images(plan) {
        return Ok(None);
    }
    if let Some(other) = found.next() {
        return Err(format!("Keep one of {file} and {other}").into());
    }
    let tools = crate::app_data::types::required(&app)
        .map_err(|e| Refused::build(e, |e| format!("{pkg}: {e}")))?;
    let source = format!(
        "import {{decode}} from {};\n{}",
        quote(&format!("./{file}")),
        crate::image_decoder::WORKER
    );
    let rust = || {
        let entry = format!("modules/{slug}/{}", local::rust::ENTRY);
        if !app.join(&entry).is_file() {
            return Err(format!("{file} imports {}, so the app needs {entry}", web::IMPORT).into());
        }
        let schema = local::load(&app, pkg, Target::Web)?;
        super::rust::decoder(&schema, slug, &app).map_err(|why| format!("{pkg}: {why}").into())
    };
    let release = !plan.facts.development;
    let place = (crate::image_decoder::FILES, slug);
    let source = (&*source, &**file);
    worker(&tools, &app, release, place, source, Some(&rust), assets).map(Some)
}

pub(super) fn bundle(
    plan: &Plan,
    app: &Path,
    pkg: &str,
    views: &mut BTreeMap<String, (String, String)>,
    assets: &mut BTreeMap<String, Vec<u8>>,
    grants: &mut BTreeSet<String>,
) -> Result<Bundle, Refused> {
    let scanner = pkg == local::SCANNER_PROVIDER;
    let standard = scanner || pkg == local::MAPS_PROVIDER;
    let (slug, schema) = if scanner {
        ("barcode-scanner", local::scanner::linked(plan)?)
    } else if standard {
        let mut schema = local::maps::projected(local::maps::Level::of(plan));
        // A web app cannot set it.
        schema.views[0].props.retain(|p| p.name != "mapType");
        ("maps", schema)
    } else {
        (local::slug(pkg)?, local::load(app, pkg, Target::Web)?)
    };
    local::check_operation_modes(plan, &schema)?;
    for grant in &schema.slices[0].grants {
        if let exact_module_schema::GrantSpec::Capability { name } = grant {
            grants.insert(name.clone());
        }
    }
    let mut workers = scanner && !schema.views.is_empty();
    let app = app.canonicalize().map_err(|e| e.to_string())?;
    let in_package = |e| Refused::build(e, |e| format!("{pkg}: {e}"));
    let tools = crate::app_data::types::required(&app).map_err(in_package)?;
    let release = !plan.facts.development;
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let meta = dir.path().join("graph.json");
    let output = dir.path().join("provider");
    let modules = dir.path().join("modules.mjs");
    // This directory's random name occurs in no source of the app.
    let mark = dir.path().file_name().unwrap().to_string_lossy();
    let run = |job: &Job, file: &str| {
        job.run(&tools, &app, release)
            .map_err(|e| e.app(|why| format!("{file}: {}", name_helper(&why, &mark))))
    };
    let rust = dir.path().join("rust.mjs");
    let input = dir.path().join("standard.mjs");
    let mut module_in_rust = None;
    let mut in_rust = None;
    let mut job = Job {
        entry: Entry::Source(&input),
        name: "index",
        wasm: "[name]-[hash]",
        alias: Vec::new(),
        external: None,
        splitting: false,
        minify: false,
        out: &output,
        graph: &meta,
    };
    let file = if standard {
        // Resolve the SDK inside the app without writing a provider into its source tree.
        let (source, file) = if scanner {
            let mut address = String::new();
            if workers {
                address = decoder(&tools, &app, release, assets)?;
            }
            (
                local::scanner::web(&schema, &address),
                local::scanner::PACKAGE_ID.into(),
            )
        } else {
            let hint = "(run npm install maplibre-gl@5.24.2 in the app directory)";
            let level = local::maps::Level::of(plan);
            (local::maps::web(level), format!("{} {hint}", local::MAPS))
        };
        fs::write(&input, source).map_err(|e| e.to_string())?;
        file
    } else {
        let entry = &schema.slices[0]
            .adapter_sources(Target::Web)
            .ok_or("missing web provider")?[0];
        format!("modules/{slug}/{entry}")
    };
    if !standard {
        fs::write(&modules, modules_source(&format!("{mark}/"))).map_err(|e| e.to_string())?;
        job.entry = Entry::File(&file);
        job.splitting = true;
        job.alias.push((MODULES, &modules));
        if web::imported(&app.join("modules").join(slug))? {
            // `web/image-decoder` can name the import for itself, and its Rust need not compile as a
            // provider.
            let (trial, graph) = (dir.path().join("trial"), dir.path().join("trial.json"));
            let trial = Job {
                alias: job.alias.clone(),
                external: Some(web::IMPORT),
                out: &trial,
                graph: &graph,
                ..job
            };
            run(&trial, &file)?;
            let graph = read_graph(&graph)?;
            let files = graph["inputs"].as_object().into_iter().flatten();
            let imports = files.flat_map(|(_, file)| file["imports"].as_array());
            if imports.flatten().any(|i| i["path"] == web::IMPORT) {
                let (module, source) = super::rust::provider(&schema, slug, &app)
                    .map_err(|why| format!("{pkg}: {why}"))?;
                module_in_rust = Some(module);
                fs::write(&rust, source).map_err(|e| e.to_string())?;
                job.alias.push((web::IMPORT, &rust));
            }
        }
    }
    run(&job, &file)?;
    let meta = read_graph(&meta)?;
    let mut generated = None;
    // The bundler names the files of a linked module by their real place.
    let module = app.join("modules").join(slug).canonicalize();
    let module = module.ok().filter(|_| !standard);
    for name in inputs(&meta)? {
        let path = app.join(name).canonicalize().map_err(|e| e.to_string())?;
        if modules.canonicalize().is_ok_and(|modules| modules == path) {
            generated = Some(name);
            continue;
        }
        if rust.canonicalize().is_ok_and(|rust| rust == path) {
            // A comment can name the import too. Only the bundler knows that a script uses it.
            assets.extend(module_in_rust.take());
            in_rust = Some(name);
            continue;
        }
        if !path.starts_with(&app) && !module.as_ref().is_some_and(|dir| path.starts_with(dir)) {
            return Err(outside(&file, name));
        }
        exact_js_ts_build::refuse_mixed(name, &path).map_err(|e| e.to_string())?;
    }
    let outputs = meta["outputs"]
        .as_object()
        .ok_or("missing provider output")?;
    let mut files = BTreeMap::new();
    let mut wasm = Vec::new();
    let mut exports = None;
    for (path, out) in outputs {
        let name = path.rsplit('/').next().unwrap();
        if name.ends_with(".wasm") {
            let bytes = fs::read(output.join(name)).map_err(|e| e.to_string())?;
            wasm.push((name, bytes));
            continue;
        }
        if !name.ends_with(".mjs") {
            return Err(format!("{file}: package styles and assets separately").into());
        }
        if name == split::ENTRY {
            exports = out["exports"].as_array();
        }
        let text = fs::read_to_string(output.join(name)).map_err(|e| e.to_string())?;
        files.insert(name.to_owned(), text);
    }
    let exports = exports.ok_or("missing provider exports")?;
    let has = |name: &str| exports.iter().any(|v| v.as_str() == Some(name));
    if !has("implementation") {
        for name in schema
            .operations
            .iter()
            .map(|op| &op.name)
            .chain(schema.streams.iter().map(|op| &op.name))
            .chain(schema.published_values.iter().map(|op| &op.name))
        {
            if !has(name) {
                return Err(
                    format!("{file}: missing export {} or implementation(context)", name).into(),
                );
            }
        }
    }
    if !schema.views.is_empty() && !has("roster") {
        return Err(format!("{file}: export a roster for the declared views").into());
    }
    for view in &schema.views {
        if let Some(row) = views.get_mut(&local::view_tag(pkg, &view.name)) {
            row.1.clone_from(&view.name);
        }
    }
    split::own_imports(&meta, &mut files)?;
    let Some(links) = split::links(&files) else {
        return Err(format!("{file}: use static paths to bundle every imported dependency").into());
    };
    files.retain(|name, _| links.contains_key(name));
    let lazy = links.values().any(split::Links::any);
    if has("__exact") {
        return Err(format!("{file}: __exact is reserved for generated bindings").into());
    }
    // The bundler names an input in a comment, and in a string if a script loads it with
    // `require()`. A generated one has a new path in each build.
    for text in files.values_mut() {
        *text = text
            .split_inclusive('\n')
            .filter(|line| !(line.starts_with("//") && line.contains(&*mark)))
            .collect();
        if let Some(name) = in_rust {
            *text = text.replace(name, web::IMPORT);
        }
    }
    if let Some(name) = generated {
        let directory = link_modules(&app, &file, files.values(), assets)?;
        for text in files.values_mut() {
            *text = text.replace(name, MODULES);
            let up = if lazy { "../" } else { "" };
            let address = format!("\"../../../{mark}/\"");
            *text = text.replace(&address, &format!("\"{up}../../../{directory}\""));
            if text.contains(&*mark) {
                return Err(format!("{file}: the bundle names a temporary directory").into());
            }
        }
        workers = assets.keys().any(|name| name.starts_with(APP_FILES));
    }
    let api = provider_api(&schema);
    let entry = files.get_mut(split::ENTRY).unwrap();
    entry.push_str(&format!("\nexport const __exact = {api};\n"));
    let finish = |files: &mut _| -> Result<(), Refused> {
        if release {
            minify(&tools, files).map_err(|e| e.app(|why| format!("{file}: {why}")))?;
        }
        Ok(())
    };
    let (path, split) = if lazy {
        let split = split::publish(slug, &app, &meta, &files, finish, assets)?;
        (split.last().unwrap().last().unwrap().0.clone(), split)
    } else {
        finish(&mut files)?;
        let bytes = files.remove(split::ENTRY).unwrap().into_bytes();
        let digest = Sha256::digest(&bytes);
        let name = format!("exact-pkg/local/{slug}/{digest:x}.mjs");
        assets.insert(name.clone(), bytes);
        (name, Vec::new())
    };
    // The provider names each file by an address beside its own.
    let (beside, _) = path.rsplit_once('/').unwrap();
    for (name, bytes) in wasm {
        assets.insert(format!("{beside}/{name}"), bytes);
    }
    let free = schema.operations.iter();
    let free = free.filter(|op| !op.requires_user_activation);
    Ok(Bundle {
        path,
        split,
        press_free: free.map(|op| op.name.clone()).collect(),
        needs_activation: schema
            .operations
            .iter()
            .any(|op| op.requires_user_activation),
        workers,
        runs_wasm: in_rust.is_some(),
    })
}

// Contract has already checked the entity and the enum member. Use the browser's string codec
// even when the value is nested in a list or option.
fn wire_type(schema: &ModuleSchema, ty: &TypeRef) -> TypeRef {
    let mut wire = ty.wire();
    let mut leaf = &mut wire;
    while let TypeRef::Option { inner } | TypeRef::List { item: inner, .. } = leaf {
        leaf = inner;
    }
    if matches!(leaf, TypeRef::Named { name } if schema.enums.iter().any(|e| e.name == *name)) {
        *leaf = TypeRef::String { max_bytes: None };
    }
    wire
}

pub(super) fn provider_api(schema: &ModuleSchema) -> Value {
    let wire_type = |ty: &TypeRef| wire_type(schema, ty);
    let fields = |fields: &[FieldDecl]| -> BTreeMap<String, TypeRef> {
        let wire = |f: &FieldDecl| match wire_type(&f.ty) {
            inner if f.optional && !matches!(inner, TypeRef::Option { .. }) => TypeRef::Option {
                inner: Box::new(inner),
            },
            ty => ty,
        };
        fields.iter().map(|f| (f.name.clone(), wire(f))).collect()
    };
    let mut api = serde_json::json!({"ops":{},"events":{},"commands":{},"streams":{},"props":{},"values":{},"types":{},"grants":schema.slices[0].grants});
    for op in &schema.operations {
        api["ops"][&op.name] = serde_json::json!([
            fields(&op.args),
            wire_type(&op.result),
            op.requires_user_activation
        ]);
    }
    for shape in &schema.shapes {
        api["types"][&shape.name] = serde_json::json!(fields(&shape.fields));
    }
    for st in &schema.streams {
        let mut row = vec![
            serde_json::json!(wire_type(&st.item)),
            serde_json::json!(st.contract),
        ];
        if !st.args.is_empty() {
            row.push(serde_json::json!(fields(&st.args)));
        }
        api["streams"][&st.name] = row.into();
    }
    for value in &schema.published_values {
        api["values"][&value.name] = serde_json::json!(wire_type(&value.ty));
    }
    for view in &schema.views {
        api["props"][&view.name] = serde_json::json!(fields(&view.props));
        for event in &view.events {
            api["events"][&view.name][&event.name] = serde_json::json!(wire_type(&event.payload));
        }
        for command in &view.commands {
            let args = serde_json::json!(fields(&command.args));
            api["commands"][&view.name][&command.name] = match command.answers() {
                true => serde_json::json!([args, wire_type(&command.result)]),
                false => args,
            };
        }
    }
    api
}

/// Families and scalar page observers pass their identity inputs to dispatch.
/// A page request instead evaluates the expressions with the current cursor.
pub(crate) fn request(plan: &Plan, row: &ResourcesRow, indexed: bool) -> Result<String, String> {
    let args = crate::app_data::esm::request_arguments(plan, row, indexed)?;
    let call = plan
        .facts
        .modules
        .call(plan, plan.str(row.source), &args)?
        .ok_or("missing provider binding")?;
    Ok(format!("moduleRequest({call})"))
}

pub(crate) fn resource_row(plan: &Plan, row: &ResourcesRow) -> Result<String, String> {
    use crate::resource::sources;
    if sources::keyed(plan) && (plan.resource_pages.is_empty() || !row.each.is_empty()) {
        return sources::keyed_row(plan, row);
    }
    let initial = sources::resource(plan, row)?;
    let gates = sources::gates(plan, row)?;
    let gate = crate::mutation::resource_gate(&gates, &initial);
    let paged = sources::tracks_inputs(plan);
    let (inputs, parameter) = if !paged {
        (String::new(), "()")
    } else {
        (
            format!("inputs:()=>[{}],", sources::arguments(plan, row)?),
            "args",
        )
    };
    let request = request(plan, row, paged)?;
    let decode = crate::resource::decode(plan, row.ty, "v", Some(plan.str(row.name)))?;
    Ok(format!(
        "{{value:{initial},pending:false,failed:false,failure:null,active:null,gate:{gate},{inputs}request:{parameter}=>{request},decode:v=>{decode},source:{},origin:'module'}}",
        quote(plan.str(row.source))
    ))
}

fn shape(plan: &Plan, id: exact_plan::TypesId, depth: usize) -> Result<Value, String> {
    use exact_plan::TypeKind::*;
    crate::diagnostic::reject_if(depth > 64, "view event type nests deeper than 64")?;
    let ty = plan.type_(id);
    Ok(match ty.kind {
        Unit => Value::Null,
        Number => "number".into(),
        Bool => "boolean".into(),
        String if !ty.fields.is_empty() => serde_json::json!([
            "enum",
            ty.fields
                .iter()
                .map(|id| plan.str(plan.field(id).name))
                .collect::<Vec<_>>()
        ]),
        String => "string".into(),
        List | Option => {
            let child = shape(plan, ty.elem.ok_or("missing element type")?, depth + 1)?;
            if ty.kind == List {
                serde_json::json!(["list", child, plan.list_maximum(id)])
            } else {
                serde_json::json!(["option", child])
            }
        }
        Record => {
            let fields = ty
                .fields
                .iter()
                .map(|id| {
                    let field = plan.field(id);
                    Ok((plan.str(field.name), shape(plan, field.ty, depth + 1)?))
                })
                .collect::<Result<Vec<_>, std::string::String>>()?;
            serde_json::json!(["record", fields])
        }
    })
}

/// The shapes of an action's parameters after the first `bound`, as `mounted.decode` reads them.
pub(super) fn shapes(
    plan: &Plan,
    action: exact_plan::ActionsId,
    bound: usize,
) -> Result<String, String> {
    let params = plan.action(action).params.iter().skip(bound);
    let params = params
        .map(|id| shape(plan, plan.param(id).ty, 0))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(crate::sanitize::escape_inline_script(
        &serde_json::json!(params).to_string(),
    ))
}

pub(crate) fn handler(
    plan: &Plan,
    h: &exact_plan::HandlersRow,
    press: String,
) -> Result<String, String> {
    let Some((name, bound)) = plan.view_event(h) else {
        return Ok(press);
    };
    let schema = shapes(plan, h.action, bound.len as usize)?;
    Ok(format!(
        "Object.assign({press},{{moduleEvent:{},moduleArgs:{schema}}})",
        quote(name)
    ))
}
