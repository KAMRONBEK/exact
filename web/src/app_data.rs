//! Publication-time app sources (LLP 1177.023 §5.4 and §6).
use crate::{diagnostic, lowering, plan::Plan, provenance, resource::sources::resource_steps};
use exact_data_seam::{DataError, DataSource};
use exact_diag::Diagnostic;
use exact_plan::{asm::Asm, builder::PlanBuilder, DerivesId, Opcode, TypeKind, TypesId, Value};
use std::path::Path;

#[path = "app_data_client.rs"]
pub(crate) mod client;
#[path = "app_data_code.rs"]
pub(crate) mod code;
#[path = "app_data_code_bake.rs"]
pub(crate) mod code_bake;
#[path = "app_data_esm.rs"]
pub(crate) mod esm;
#[path = "app_data_rust.rs"]
mod rust;
#[path = "app_data_rust_module.rs"]
pub(crate) mod rust_module;
#[path = "app_data_rust_plan.rs"]
pub(crate) mod rust_plan;
#[path = "app_data_snapshot.rs"]
pub mod rust_snapshot;
pub use rust_plan::{Entry as RustBakeEntry, Refusal as RustBakeRefusal};
#[path = "app_data_types.rs"]
pub(crate) mod types;

pub(crate) const MODULE: &str = "app.ts";
pub(crate) const WASM_DIGEST: &str = "app_data_wasm_sha256";

pub(crate) enum Input {
    TypeScript(esm::Inputs, esm::AppModule),
    AppCode {
        ts_inputs: esm::Inputs,
        ts_sources: Vec<String>,
        code_files: Vec<(&'static str, Vec<u8>)>,
        direct: Option<exact_js_ts_build::direct::DirectSurface>,
        module: esm::AppModule,
    },
    Owned(esm::AppModule),
    Wasm(String),
}
const MODULE_BYTES: u64 = 1024;
const ARGUMENT_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone)]
struct Count {
    name: String,
    unit: u16,
    #[cfg(test)]
    work: tests::Work,
}

impl Count {
    // Match the entire module before interpreting its one operation. No name
    // outside the function's two local bindings is available to its body.
    fn read(name: &str, bytes: &[u8]) -> Option<Self> {
        let prefix = format!(
            "export function {name}(text: string): number {{\n  let total = 0;\n  for (let index = 0; index < text.length; index++) {{\n    if (text.charCodeAt(index) === "
        );
        let literal = std::str::from_utf8(bytes)
            .ok()?
            .trim()
            .strip_prefix(&prefix)?
            .strip_suffix(") total++;\n  }\n  return total;\n}")?;
        let unit = literal
            .parse::<u16>()
            .ok()
            .filter(|unit| unit.to_string() == literal)?;
        Some(Self {
            name: name.into(),
            unit,
            #[cfg(test)]
            work: Default::default(),
        })
    }

    fn run(&self, text: &str) -> usize {
        text.encode_utf16()
            .filter(|unit| {
                #[cfg(test)]
                self.work.visit();
                *unit == self.unit
            })
            .count()
    }
}

impl DataSource for Count {
    fn query(&mut self, source: &str, args: &[Value]) -> Result<Value, DataError> {
        if source != self.name {
            return Err(DataError::UnknownSource(source.into()));
        }
        let text = match args {
            [arg] => arg.as_str().filter(|text| text.len() <= ARGUMENT_BYTES),
            _ => None,
        }
        .ok_or_else(|| DataError::BadArguments("Expected one string of at most 16 MiB".into()))?;
        #[cfg(test)]
        self.observe_query(text);
        Ok(Value::Number(self.run(text) as f64))
    }
}

pub(crate) fn specialize(
    compiled: &mut exact_plan::Plan,
    map: &contract::SourceMap,
    app: &Path,
    manifest: &serde_json::Value,
    test_hooks: bool,
    development: bool,
    check_only: bool,
    code_cache: Option<&mut code::Cache>,
    cache: Option<&mut exact_js_ts_build::AppBundleCache>,
    resolve: &mut crate::ResolveInput,
    private: Option<&mut esm::PrivateMaps>,
) -> Result<Option<Input>, Box<Diagnostic>> {
    let names = source_names(compiled);
    if code::has_app_rs(app) {
        for lang in code::Language::ALL {
            let file = app.join(lang.file_name());
            if file.is_file() {
                let _ = resolve(&file);
            }
        }
        return specialize_app_code(
            compiled,
            map,
            app,
            manifest,
            &names,
            test_hooks,
            development,
            check_only,
            code_cache,
            cache,
            resolve,
            private,
        );
    }
    let Some(name) = names.first().map(String::as_str) else {
        return Ok(None);
    };
    let client = client::Client::read(manifest, app)?;
    // Trusted sources run the crate in the page, beside app.ts. Without app.ts it runs once, here.
    let in_page = crate::modules::app_sources(manifest) && app.join(MODULE).is_file();
    if let Some(package) = manifest["rust"]["module"]["package"]
        .as_str()
        .filter(|_| !in_page)
    {
        let (plan, digest) = rust::specialize(compiled, map, app, name, package)?;
        *compiled = plan;
        return Ok(Some(Input::Wasm(digest)));
    }
    let entry = compiled
        .resources
        .iter()
        .find(|row| compiled.str(row.source) == name);
    let at = entry.map_or(name, |row| compiled.str(row.name));
    let diagnostic = |message: &str, fix: &str| {
        let message = entry.map_or_else(
            || message.into(),
            |row| crate::list_maximum::without_carrier(compiled, row.ty, at, message),
        );
        let mut d = diagnostic::refusal(
            diagnostic::STATIC,
            format!("App source {name} {message}"),
            fix,
        );
        d.range = provenance::declared(map, at, app).ok().flatten();
        Box::new(d)
    };
    let ineligible = |reason: &str| {
        diagnostic(
            &format!("cannot be specialised: {reason}"),
            "Use a declared source or export a pure named function from app.ts",
        )
    };
    let carrier = |reason: &str| {
        diagnostic(
            &format!("needs a carrier: {reason}"),
            "Give this source fixed publication arguments without refresh or use a declared source",
        )
    };
    if crate::modules::app_sources(manifest) {
        if !resolve(&app.join("modules/web/index.mjs"))
            .is_ok_and(|p| p.starts_with(app) && p.is_file())
        {
            if app.join("modules/web").exists() {
                return Err(diagnostic(
                    "needs modules/web/index.mjs because modules/web takes precedence over app.ts",
                    "Export implementation() from modules/web/index.mjs with all source methods and file handlers, or move them to named exports in app.ts and move modules/web outside the app",
                ));
            }
            if !app.join(MODULE).is_file() {
                return Err(diagnostic(
                    "needs modules/web/index.mjs or app.ts",
                    "Export the source from app.ts or provide implementation() in modules/web/index.mjs",
                ));
            }
        }
        if let Some(missing) = lacking(app, &names) {
            return Err(missing);
        }
        esm::admit_resources(compiled, &names).map_err(|reason| carrier(&reason))?;
        return Ok(Some(Input::Owned(esm::AppModule::owned(names, client))));
    }
    let path = resolve(&app.join(MODULE))
        .map_err(|_| carrier("no specialisable app.ts for this resource"))?;
    if !path.starts_with(app) || !path.is_file() {
        return Err(ineligible("app.ts must be a file inside the app directory"));
    }
    let bytes = esm::read_module(&path, MODULE).map_err(|reason| ineligible(&reason))?;
    // A runner can replace even a call whose arguments are fixed at publication.
    let try_count_bake = !test_hooks
        && client.is_none()
        && names.len() == 1
        && compiled.mutations.is_empty()
        && bytes.len() as u64 <= MODULE_BYTES;
    if try_count_bake {
        if let Some(mut data) = Count::read(name, &bytes) {
            let plan = Plan::new(compiled);
            let own = |row: &exact_plan::ResourcesRow| plan.str(row.source) == name;
            if plan.resources.is_empty() || !plan.resources.iter().all(own) {
                return Err(carrier("this slice needs only the app source's resources"));
            }
            let mut literals = Vec::with_capacity(plan.resources.len());
            for row in &plan.resources {
                if !fixed_lifetime(row) {
                    return Err(carrier(
                        "the call has a resource lifetime beyond a fixed first answer",
                    ));
                }
                if plan.type_(row.ty).kind != TypeKind::Number {
                    return Err(ineligible("the resource must answer a number"));
                }
                let Some(id) = row.args.iter().next().filter(|_| row.args.len == 1) else {
                    return Err(ineligible("the export takes one string"));
                };
                let arg = lowering::lower(&plan, plan.arg(id).expr);
                match arg.map(|body| body.value) {
                    Ok(lowering::Expr::Text(text)) if text.len() <= ARGUMENT_BYTES => {
                        literals.push(Value::str(&text));
                    }
                    Ok(lowering::Expr::Text(_)) => {
                        return Err(ineligible("the argument exceeds 16 MiB"));
                    }
                    _ => return Err(carrier("arguments can vary at run time")),
                }
            }
            let reads = resource_steps(compiled).map_err(|reason| ineligible(&reason))?;
            if reads.iter().any(|step| step.op == Opcode::Refresh) {
                return Err(carrier("the call can refresh at run time"));
            }
            let selected = vec![true; compiled.resources.len()];
            let baked = seed_literals(compiled.clone(), &mut data, literals)
                .map_err(|error| ineligible(&format!("bake failed ({error})")))?;
            *compiled = fold(baked, &reads, &selected).map_err(|reason| ineligible(&reason))?;
            return Ok(Some(Input::TypeScript(
                esm::Inputs::from([(MODULE.into(), bytes)]),
                esm::AppModule::default(),
            )));
        }
    }
    esm::admit_resources(compiled, &names).map_err(|reason| carrier(&reason))?;
    let (inputs, module) = esm::prepare_with_direct(
        app, &path, bytes, &names, client, compiled, map, resolve, private, cache, None,
    )
    .map_err(|refused| refused.report(|reason| ineligible(&reason)))?;
    Ok(Some(Input::TypeScript(inputs, module)))
}

/// The refusal of a source in `names` that the app's own web module does not answer. A module
/// whose text does not tell what it answers has none.
fn lacking(app: &Path, names: &[String]) -> Option<Box<Diagnostic>> {
    let text = std::fs::read_to_string(app.join("modules/web/index.mjs")).ok()?;
    let answered = exact_js_ts_build::check::returned_names(&text, "implementation")?;
    let name = names.iter().find(|name| !answered.contains(name))?;
    Some(Box::new(diagnostic::refusal(
        diagnostic::STATIC,
        format!("App source {name} is missing from the object that implementation() returns in modules/web/index.mjs."),
        "Add it there. The web build does not use app.ts while modules/web exists",
    )))
}

#[allow(clippy::too_many_arguments)]
fn specialize_app_code(
    compiled: &mut exact_plan::Plan,
    map: &contract::SourceMap,
    app: &Path,
    manifest: &serde_json::Value,
    names: &[String],
    test_hooks: bool,
    development: bool,
    check_only: bool,
    mut code_cache: Option<&mut code::Cache>,
    cache: Option<&mut exact_js_ts_build::AppBundleCache>,
    resolve: &mut crate::ResolveInput,
    private: Option<&mut esm::PrivateMaps>,
) -> Result<Option<Input>, Box<Diagnostic>> {
    let refuse = |id, message: String, fix: &str| Box::new(diagnostic::refusal(id, message, fix));
    let read_files = code::read_all_app_code(app).map_err(|why| {
        refuse(
            diagnostic::APP_CODE,
            why,
            "Check compiled app code beside app.contract",
        )
    })?;
    let file = read_files[0].0.file_name();
    let grants = code::parse_fetch_grants(manifest)
        .map_err(|why| refuse(diagnostic::INPUT, why, "Check grants in app.json"))?;
    exact_library_build::check_service_grants(app, manifest, code::Host::Web).map_err(|why| {
        refuse(
            diagnostic::INPUT,
            why,
            "Check grants and settings in app.json",
        )
    })?;
    let offered_by_lang =
        exact_library_build::check_all_sources(app, exact_library_build::Host::Web, names)
            .map_err(|why| {
                refuse(
                    diagnostic::APP_CODE,
                    why,
                    "Check exported sources in compiled app code and app.ts",
                )
            })?;
    if let Some((owner, overlap)) = manifest["dataActor"]["sources"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(serde_json::Value::as_str)
        .find_map(|name| {
            offered_by_lang
                .iter()
                .find(|(_, srcs)| srcs.iter().any(|s| s == name))
                .map(|(lang, _)| (lang.file_name(), name))
        })
    {
        return Err(refuse(
            diagnostic::STATIC,
            format!(
                "dataActor names `{overlap}`, which is exported by {owner}; remove `{overlap}` from dataActor.sources ({owner} keeps its own state) or export `{overlap}` from app.ts."
            ),
            "Keep dataActor.sources for app.ts sources only",
        ));
    }
    let client = client::Client::read(manifest, app)?;
    if names.is_empty() {
        return Ok(None);
    }

    let trusted_owned = crate::modules::app_sources(manifest);
    let has_ts = app.join(MODULE).is_file();
    let mut code_files = Vec::new();
    let mut lang_sources = Vec::new();
    for ((lang, path, bytes), (_, offered)) in read_files.into_iter().zip(offered_by_lang) {
        code_files.push((lang.file_name(), bytes));
        lang_sources.push((
            lang,
            Vec::<String>::new(),
            offered,
            path.parent().unwrap().to_owned(),
        ));
    }
    let mut ts_sources = Vec::new();
    let mut owned_sources = Vec::new();
    let mut ts_entry = None;

    if trusted_owned {
        for name in names {
            if let Some((_, used, _, _)) = lang_sources
                .iter_mut()
                .find(|(_, _, offered, _)| offered.iter().any(|s| s == name))
            {
                used.push(name.clone());
            } else {
                owned_sources.push(name.clone());
            }
        }
        if !owned_sources.is_empty()
            && !resolve(&app.join("modules/web/index.mjs"))
                .is_ok_and(|p| p.starts_with(app) && p.is_file())
        {
            if app.join("modules/web").exists() {
                return Err(refuse(
                    diagnostic::STATIC,
                    format!(
                        "App source {} needs modules/web/index.mjs because modules/web takes precedence over app.ts.",
                        owned_sources[0]
                    ),
                    "Export implementation() from modules/web/index.mjs with all non-compiled source methods, or move them to app.ts",
                ));
            }
            if !has_ts {
                return Err(refuse(
                    diagnostic::STATIC,
                    format!(
                        "App source {} needs modules/web/index.mjs, app.ts, or {file}.",
                        owned_sources[0]
                    ),
                    "Export the source from compiled app code, app.ts, or modules/web/index.mjs",
                ));
            }
        }
        if let Some(missing) = lacking(app, &owned_sources) {
            return Err(missing);
        }
    } else if has_ts {
        let ts_path = resolve(&app.join(MODULE)).map_err(|_| {
            refuse(
                diagnostic::INPUT,
                "Cannot open app.ts inside the app directory.".into(),
                "Keep app.ts as a regular file inside the app directory",
            )
        })?;
        if !ts_path.starts_with(app) || !ts_path.is_file() {
            return Err(refuse(
                diagnostic::INPUT,
                "app.ts must be a file inside the app directory.".into(),
                "Keep app.ts inside the app directory",
            ));
        }
        let ts_bytes = esm::read_module(&ts_path, MODULE)
            .map_err(|why| refuse(diagnostic::INPUT, why, "Check app.ts"))?;
        if std::str::from_utf8(&ts_bytes).is_err() {
            return Err(refuse(
                diagnostic::INPUT,
                "app.ts must be valid UTF-8.".into(),
                "Save app.ts as UTF-8",
            ));
        }
        let ts_exports = exact_library_build::ts_exported_names_in(app)
            .map_err(|why| refuse(diagnostic::INPUT, why, "Check syntax in app.ts"))?;
        for name in names {
            if let Some((_, used, _, _)) = lang_sources
                .iter_mut()
                .find(|(_, _, offered, _)| offered.iter().any(|s| s == name))
            {
                used.push(name.clone());
            } else if ts_exports.contains(name) {
                ts_sources.push(name.clone());
            } else {
                return Err(refuse(
                    diagnostic::APP_CODE,
                    format!("Neither app.ts nor {file} exports `{name}`; export `{name}` from app.ts or from {file}."),
                    "Export the missing source",
                ));
            }
        }
        ts_entry = Some((ts_path, ts_bytes));
    } else {
        for name in names {
            if let Some((_, used, _, _)) = lang_sources
                .iter_mut()
                .find(|(_, _, offered, _)| offered.iter().any(|s| s == name))
            {
                used.push(name.clone());
            } else {
                return Err(refuse(
                    diagnostic::APP_CODE,
                    format!(
                        "No source exports `{name}`; export `{name}` from {file} or from app.ts."
                    ),
                    "Export the missing source or add app.ts",
                ));
            }
        }
    }

    let ts_uses_direct = !trusted_owned && has_ts && exact_js_ts_build::calls::imports_direct(app);
    let inspected_direct =
        exact_library_build::direct::inspect(app, exact_library_build::Host::Web).map_err(
            |why| {
                refuse(
                    diagnostic::APP_CODE,
                    why,
                    "Check exported direct functions in compiled app code",
                )
            },
        )?;
    let direct_owners: std::collections::BTreeMap<String, usize> = inspected_direct
        .functions
        .iter()
        .zip(&inspected_direct.owners)
        .map(|(f, &l)| (f.name.clone(), l))
        .collect();
    let direct_surface = exact_js_ts_build::direct::DirectSurface {
        tables: inspected_direct.tables,
        functions: inspected_direct.functions,
    };
    let has_direct = !direct_surface.functions.is_empty();

    let source_owners: std::collections::BTreeMap<String, code::Language> = lang_sources
        .iter()
        .flat_map(|(lang, used, _, _)| used.iter().map(move |name| (name.clone(), *lang)))
        .collect();
    let langs_present: Vec<code::Language> = lang_sources.iter().map(|(l, _, _, _)| *l).collect();
    let turns = |i: usize, folder: &std::path::Path| {
        code::Turns::select(
            folder,
            langs_present[i],
            direct_owners.values().any(|&owner| owner == i),
        )
    };
    let prefix_for = |i: usize| {
        let lang = langs_present[i];
        if langs_present[..i].contains(&lang) {
            format!("app-{}-{i}", lang.id())
        } else {
            format!("app-{}", lang.id())
        }
    };
    code_bake::specialize_build_time(
        compiled,
        map,
        app,
        manifest,
        &langs_present,
        &source_owners,
        &ts_sources,
        ts_uses_direct,
        resolve,
    )?;
    for (_, used, _, _) in &mut lang_sources {
        *used = code_bake::remaining_sources(compiled, used, has_ts);
    }
    let mut remaining_names: Vec<String> = lang_sources
        .iter()
        .flat_map(|(_, used, _, _)| used.iter().cloned())
        .collect();
    remaining_names.extend(ts_sources.iter().cloned());
    remaining_names.extend(owned_sources.iter().cloned());
    if !remaining_names.is_empty() {
        esm::admit_resources(compiled, &remaining_names)
            .map_err(|why| refuse(diagnostic::STATIC, why, "Check resource declarations"))?;
    }

    let account = crate::admission::auth::declared(compiled);
    let release = !development && !check_only;

    let any_compiled_sources = lang_sources.iter().any(|(_, used, _, _)| !used.is_empty());
    if trusted_owned {
        if !any_compiled_sources {
            let module = if owned_sources.is_empty() {
                esm::AppModule::default()
            } else {
                esm::AppModule::owned(owned_sources, client)
            };
            return Ok(Some(Input::AppCode {
                ts_inputs: esm::Inputs::new(),
                ts_sources,
                code_files,
                direct: None,
                module,
            }));
        }
        let mut compiled_by_lang = Vec::new();
        for (i, (lang, used, _, folder)) in lang_sources.iter().enumerate() {
            if used.is_empty() {
                continue;
            }
            let built = code::compile_code_file(
                app,
                folder,
                *lang,
                Some(compiled),
                release,
                code_cache.as_deref_mut(),
                resolve,
            )
            .map_err(|why| {
                refuse(
                    diagnostic::APP_CODE,
                    why,
                    "Fix the compiler error in compiled app code",
                )
            })?;
            compiled_by_lang.push((i, *lang, built));
        }
        let single_wasm = compiled_by_lang.len() == 1;
        let use_factory = account || (!owned_sources.is_empty() && client.is_some());
        let mut built_mods = Vec::new();
        for (i, (_, used, offered, folder)) in lang_sources.iter().enumerate() {
            if used.is_empty() {
                continue;
            }
            let code_val = compiled_by_lang
                .iter()
                .find_map(|(idx, _, c)| (*idx == i).then(|| c.clone()))
                .expect("compiled above");
            let wasm_prefix = if single_wasm {
                "app".to_owned()
            } else {
                prefix_for(i)
            };
            let prefix = if single_wasm && owned_sources.is_empty() {
                "app".to_owned()
            } else {
                prefix_for(i)
            };
            let m = code::build_code_module(
                Some(app),
                compiled,
                used,
                offered,
                code_val,
                turns(i, folder),
                &grants,
                use_factory,
                &prefix,
                &wasm_prefix,
            )
            .map_err(|why| {
                refuse(
                    diagnostic::INPUT,
                    why,
                    "Check compiled app code and app.contract",
                )
            })?;
            built_mods.push((m, used.clone()));
        }
        let mut module = code::combine_all_modules(None, built_mods, use_factory, test_hooks)
            .map_err(|why| refuse(diagnostic::INPUT, why, "Check compiled app code modules"))?;
        if !owned_sources.is_empty() {
            module.owned_sources = true;
            module.exports.extend(owned_sources);
            module.client = client;
        }
        return Ok(Some(Input::AppCode {
            ts_inputs: esm::Inputs::new(),
            ts_sources,
            code_files,
            direct: None,
            module,
        }));
    }

    if !any_compiled_sources && ts_sources.is_empty() && (!has_direct || !ts_uses_direct) {
        return Ok(Some(Input::AppCode {
            ts_inputs: esm::Inputs::new(),
            ts_sources,
            code_files,
            direct: None,
            module: esm::AppModule::default(),
        }));
    }

    if !any_compiled_sources && (!has_direct || !ts_uses_direct) {
        let (ts_path, ts_bytes) = ts_entry.expect("app.ts owns all sources");
        let (ts_inputs, ts_module) = esm::prepare_with_direct(
            app,
            &ts_path,
            ts_bytes,
            &ts_sources,
            client,
            compiled,
            map,
            resolve,
            private,
            cache,
            None,
        )
        .map_err(|refused| refused.report(|why| refuse(diagnostic::INPUT, why, "Check app.ts")))?;
        return Ok(Some(Input::AppCode {
            ts_inputs,
            ts_sources,
            code_files,
            direct: None,
            module: ts_module,
        }));
    }

    // Runtime compiled sources and direct functions require their declared web service grants.
    exact_library_build::check_service_grants(app, manifest, code::Host::Web).map_err(|why| {
        refuse(
            diagnostic::INPUT,
            why,
            "Check grants and settings in app.json",
        )
    })?;

    // Compile each library that owns at least one web source or a direct function used by app.ts.
    let mut compiled_by_lang: Vec<(usize, code::Language, code::CompiledCode)> = Vec::new();
    for (i, (lang, used, _, folder)) in lang_sources.iter().enumerate() {
        let owns_direct =
            has_direct && ts_uses_direct && direct_owners.values().any(|&owner| owner == i);
        if used.is_empty() && !owns_direct {
            continue;
        }
        let built = code::compile_code_file(
            app,
            folder,
            *lang,
            Some(compiled),
            release,
            code_cache.as_deref_mut(),
            resolve,
        )
        .map_err(|why| {
            refuse(
                diagnostic::APP_CODE,
                why,
                "Fix the compiler error in compiled app code",
            )
        })?;
        compiled_by_lang.push((i, *lang, built));
    }

    let single_wasm = compiled_by_lang.len() == 1;
    let wasm_prefix_for = |i: usize| -> String {
        if single_wasm {
            "app".into()
        } else {
            prefix_for(i)
        }
    };

    if ts_sources.is_empty() {
        let mut built_mods = Vec::new();
        for (i, (_, used, offered, folder)) in lang_sources.iter().enumerate() {
            if used.is_empty() {
                continue;
            }
            let code_val = compiled_by_lang
                .iter()
                .find_map(|(idx, _, c)| (*idx == i).then(|| c.clone()))
                .expect("compiled above");
            let prefix = if lang_sources
                .iter()
                .filter(|(_, u, _, _)| !u.is_empty())
                .count()
                == 1
            {
                "app".to_owned()
            } else {
                prefix_for(i)
            };
            let m = code::build_code_module(
                Some(app),
                compiled,
                used,
                offered,
                code_val,
                turns(i, folder),
                &grants,
                account,
                &prefix,
                &wasm_prefix_for(i),
            )
            .map_err(|why| {
                refuse(
                    diagnostic::INPUT,
                    why,
                    "Check compiled app code and app.contract",
                )
            })?;
            built_mods.push((m, used.clone()));
        }
        let module = code::combine_all_modules(None, built_mods, account, test_hooks)
            .map_err(|why| refuse(diagnostic::INPUT, why, "Check compiled app code modules"))?;
        return Ok(Some(Input::AppCode {
            ts_inputs: esm::Inputs::new(),
            ts_sources,
            code_files,
            direct: None,
            module,
        }));
    }

    let (ts_path, ts_bytes) = ts_entry.expect("app.ts present");
    let direct_surface_ref = &direct_surface;
    let direct_owners_ref = &direct_owners;
    let direct_wasms: Vec<_> = compiled_by_lang
        .iter()
        .filter_map(|(index, lang, c)| lang.supports_direct().then_some((*index, *lang, c)))
        .collect();
    let direct_link = has_direct.then(|| esm::DirectLink {
        surface: direct_surface_ref,
        build: Box::new(move |imported_fns, uses_table| {
            code::build_direct_module(
                direct_surface_ref,
                direct_owners_ref,
                imported_fns,
                uses_table,
                &direct_wasms,
            )
        }),
    });
    let (ts_inputs, ts_module) = esm::prepare_with_direct(
        app,
        &ts_path,
        ts_bytes,
        &ts_sources,
        client,
        compiled,
        map,
        resolve,
        private,
        cache,
        direct_link,
    )
    .map_err(|refused| refused.report(|why| refuse(diagnostic::INPUT, why, "Check app.ts")))?;
    let direct_for_check = has_direct.then_some(direct_surface);

    if !any_compiled_sources {
        return Ok(Some(Input::AppCode {
            ts_inputs,
            ts_sources,
            code_files,
            direct: direct_for_check,
            module: ts_module,
        }));
    }

    let use_factory = (account || ts_module.client.is_some()) && !ts_module.local_imports;
    let mut built_mods = Vec::new();
    for (i, (_, used, offered, folder)) in lang_sources.iter().enumerate() {
        if used.is_empty() {
            continue;
        }
        let code_val = compiled_by_lang
            .iter()
            .find_map(|(idx, _, c)| (*idx == i).then(|| c.clone()))
            .expect("compiled above");
        let m = code::build_code_module(
            Some(app),
            compiled,
            used,
            offered,
            code_val,
            turns(i, folder),
            &grants,
            use_factory,
            &prefix_for(i),
            &wasm_prefix_for(i),
        )
        .map_err(|why| {
            refuse(
                diagnostic::INPUT,
                why,
                "Check compiled app code and app.contract",
            )
        })?;
        built_mods.push((m, used.clone()));
    }
    let module = code::combine_all_modules(
        Some((ts_module, ts_sources.clone())),
        built_mods,
        account,
        test_hooks,
    )
    .map_err(|why| refuse(diagnostic::INPUT, why, "Check app.ts and compiled app code"))?;
    Ok(Some(Input::AppCode {
        ts_inputs,
        ts_sources,
        code_files,
        direct: direct_for_check,
        module,
    }))
}
/// Check the first frame over its keyed answers, then finish folding in the same builder.
fn seed_literals(
    plan: exact_plan::Plan,
    data: &mut Count,
    literals: Vec<Value>,
) -> Result<PlanBuilder, String> {
    let name = data.name.clone();
    let mut builder = PlanBuilder::from_plan(plan);
    for (index, literal) in literals.into_iter().enumerate() {
        let args = [literal];
        let value = data
            .query(&name, &args)
            .map_err(|error| error.to_string())?;
        let id = exact_plan::ResourcesId(index as u32);
        builder.set_resource_initial(id, &value);
        builder.set_resource_initial_args(id, &args);
    }
    contract::bake(builder.plan().clone(), ()).map_err(|error| error.to_string())?;
    Ok(builder)
}

pub(crate) fn source_names(plan: &exact_plan::Plan) -> Vec<String> {
    plan.sources
        .iter()
        .map(|s| plan.str(s.name))
        .filter(|name| app_source(plan, name))
        .map(str::to_owned)
        .collect()
}

fn app_source(plan: &exact_plan::Plan, name: &str) -> bool {
    !exact_plan::host_owned_source(name)
        && plan.fetch_named(name).is_none()
        && plan.module_named(name).is_none()
}

/// A page stays on its published generation. It has no pending native restart.
pub(crate) fn delivery(
    compiled: &mut exact_plan::Plan,
    manifest: &contract::Manifest,
    production: bool,
) -> Result<(), Box<Diagnostic>> {
    use exact_plan_analysis::delivery::{Delivery, SOURCE};
    if !compiled
        .resources
        .iter()
        .any(|r| compiled.str(r.source) == SOURCE)
    {
        return Ok(());
    }
    let metadata = Delivery {
        version: manifest.version().unwrap_or("1.0.0").into(),
        build_number: manifest.build_number("web").unwrap_or("1").into(),
        production,
        ..Default::default()
    };
    let mut selected = vec![false; compiled.resources.len()];
    let mut builder = PlanBuilder::from_plan(compiled.clone());
    for (index, row) in compiled.resources.iter().enumerate() {
        if compiled.str(row.source) != SOURCE || !fixed_lifetime(row) || !row.args.is_empty() {
            continue;
        }
        let fields = compiled
            .type_(row.ty)
            .fields
            .iter()
            .map(|field| {
                let name = compiled.str(compiled.field(field).name);
                match name {
                    "version" | "buildNumber" | "production" | "staged" => metadata.field(name),
                    _ => None,
                }
            })
            .collect::<Option<Vec<_>>>();
        let Some(fields) = fields else { continue };
        let value = Value::record(fields);
        if value.conforms(compiled, row.ty) {
            let id = exact_plan::ResourcesId(index as u32);
            builder.set_resource_initial(id, &value);
            builder.set_resource_initial_args(id, &[]);
            selected[index] = true;
        }
    }
    if selected.contains(&true) {
        *compiled = resource_steps(compiled)
            .and_then(|reads| fold(builder, &reads, &selected))
            .map_err(|reason| {
                diagnostic::refusal(
                    diagnostic::STATIC,
                    format!("Cannot publish exactDelivery(): {reason}"),
                    "Read version, buildNumber, production or staged without refreshing the resource",
                )
            })?;
    }
    Ok(())
}

fn fixed_lifetime(row: &exact_plan::ResourcesRow) -> bool {
    !row.reader
        && !row.keep
        && !row.transient
        && row.placeholder.is_none()
        && row.each.is_empty()
        && row.gate.is_empty()
}

fn reads_page(plan: &Plan, step: &exact_plan::bytecode::Instruction) -> bool {
    crate::active::uses_resource(step.op)
        && plan
            .pagination(exact_plan::ResourcesId(step.args[0] as u32))
            .is_some()
}

fn fold(
    mut b: PlanBuilder,
    reads: &[exact_plan::bytecode::Instruction],
    selected: &[bool],
) -> Result<exact_plan::Plan, String> {
    let guards = crate::baked_arms::mark(&mut b, selected);
    let mut answers = Vec::new();
    let mut positions = Vec::new();
    let mut retained = 0;
    for (index, &selected) in selected.iter().enumerate() {
        let plan = b.plan();
        let row = &plan.resources[index];
        if selected {
            let name = plan.str(row.name).to_owned();
            let ty = row.ty;
            let value = Value::from_bytes(plan.bytes(row.initial))
                .map_err(|_| format!("{name} has no baked answer"))?;
            if !value.conforms(plan, ty) {
                return Err(format!(
                    "{name} has a baked answer outside its declared shape"
                ));
            }
            if row.initial_args.len == 0 {
                return Err(format!("{name} has no baked argument identity"));
            }
            let mut asm = Asm::new();
            push_answer(&mut b, &mut asm, ty, &value);
            let body = b.code(asm);
            answers.push(Some(b.derive(&name, ty, body)));
            positions.push(None);
        } else {
            answers.push(None);
            positions.push(Some(exact_plan::ResourcesId(retained)));
            retained += 1;
        }
    }
    let bool_ty = b.primitive(TypeKind::Bool);
    let settled = constant(&mut b, "#app-data-current", bool_ty, &Value::Bool(true));
    let idle = constant(&mut b, "#app-data-idle", bool_ty, &Value::Bool(false));
    let failure_ty = b
        .plan()
        .types
        .iter()
        .position(|ty| b.plan().str(ty.name) == "Failure");
    let failure = failure_ty.map(|id| {
        let ty = b.option(TypesId(id as u32));
        constant(&mut b, "#app-data-failure", ty, &Value::Option(None))
    });
    let mut folded = b.finish().map_err(|error| error.to_string())?;
    for (region, subject) in guards {
        folded.regions[region].subject = subject;
    }
    for step in reads {
        let index = step.args[0] as usize;
        let code = folded.code_mut();
        let id = if let Some(position) = positions[index] {
            position.0
        } else {
            code[step.pc] = Opcode::LoadDerive as u8;
            match step.op {
                Opcode::LoadResource => answers[index].expect("the answer was selected"),
                Opcode::CurrentResource => settled,
                Opcode::FailureResource => failure.ok_or("the plan has no Failure shape")?,
                Opcode::PendingResource | Opcode::FailedResource => idle,
                _ => return Err("the call can refresh at run time".into()),
            }
            .0
        };
        code[step.pc + 1..step.pc + 5].copy_from_slice(&id.to_le_bytes());
    }
    let position = |id: exact_plan::ResourcesId| {
        positions[id.0 as usize].ok_or("a retained call depends on the lifetime of a baked call")
    };
    let mut index = 0;
    folded.resources.retain(|_| {
        let keep = positions[index].is_some();
        index += 1;
        keep
    });
    for row in &mut folded.resources {
        row.placeholder = row.placeholder.map(position).transpose()?;
    }
    for row in &mut folded.mutation_refreshes {
        row.resource = position(row.resource)?;
    }
    for page in &mut folded.resource_pages {
        page.resource = position(page.resource)?;
    }
    folded.rekey_pages()?;
    crate::resource::sources::renumber_routes(&mut folded, |id| {
        positions[id as usize].map(|place| place.0)
    });
    folded.validate().map_err(|error| error.to_string())?;
    Ok(folded)
}

fn constant(b: &mut PlanBuilder, name: &str, ty: TypesId, value: &Value) -> DerivesId {
    let body = b.constant(value);
    b.derive(name, ty, body)
}

fn push_answer(b: &mut PlanBuilder, asm: &mut Asm, ty: TypesId, value: &Value) {
    match value {
        Value::Number(n) => {
            asm.number(*n);
        }
        Value::Bool(flag) => {
            asm.bool(*flag);
        }
        text @ exact_plan::str_value!() => {
            asm.str(b.str(text.as_str().unwrap()));
        }
        Value::Unit => {
            asm.simple(Opcode::Unit);
        }
        Value::Option(None) => {
            asm.simple(Opcode::None);
        }
        Value::Option(Some(value)) => {
            push_answer(b, asm, b.plan().type_(ty).elem.unwrap(), value);
            asm.simple(Opcode::Some);
        }
        Value::List(items) => {
            let elem = b.plan().type_(ty).elem.unwrap();
            for item in items.iter() {
                push_answer(b, asm, elem, item);
            }
            asm.list(items.len() as u32);
        }
        Value::Record(items) => {
            for (field, item) in b.plan().type_(ty).fields.iter().zip(items.iter()) {
                push_answer(b, asm, b.plan().field(field).ty, item);
            }
            asm.record(ty);
        }
    }
}

#[cfg(test)]
#[path = "app_data_tests.rs"]
mod tests;
