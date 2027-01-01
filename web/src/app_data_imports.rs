//! Resolution and publication of the imports of a stateless source.
use super::*;
use exact_js_ts_build::{stateless, AppBundleCache, BuildMode, BuildRequest, SourceMap};

pub(crate) fn stateless_calls(files: &Inputs) -> bool {
    files.keys().any(|path| {
        let hash = path
            .strip_prefix("assets/call.")
            .and_then(|s| s.strip_suffix(".mjs"));
        hash.is_some_and(|hash| hash.len() == 12 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
    })
}

pub(super) fn relative_module(
    root: &Path,
    parent: &Path,
    name: &str,
    resolve: &mut crate::ResolveInput,
) -> Result<PathBuf, String> {
    if !(name.starts_with("./") || name.starts_with("../")) {
        return Err(format!(
            "app.ts needs a relative named TypeScript import for {name:?}"
        ));
    }
    let extension = Path::new(name).extension().and_then(|v| v.to_str());
    let mut file = parent.join(name);
    let index = if extension == Some("ts") {
        None
    } else {
        let index = file.join("index.ts");
        file.as_mut_os_string().push(".ts");
        Some(index)
    };
    let mut invalid = false;
    for candidate in std::iter::once(file).chain(index) {
        let Ok(path) = resolve(&candidate) else {
            continue;
        };
        if path.starts_with(root) && path.is_file() {
            return Ok(path);
        }
        invalid = true;
    }
    Err(if invalid {
        format!("TypeScript module {name:?} must be a file inside the app directory")
    } else if matches!(extension, None | Some("ts")) {
        format!("missing TypeScript module {name:?}")
    } else {
        format!("expected a .ts module for {name:?}")
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn publish(
    root: &Path,
    dts: &str,
    names: &[String],
    grants: GrantedCapabilities,
    inputs: &Inputs,
    modules: &[(String, BTreeSet<String>)],
    packages: &stateless::ImportSites,
    maps: Option<&[SourceMap]>,
    mut private: Option<&mut PrivateMaps>,
    cache: Option<&mut AppBundleCache>,
    resolve: &mut crate::ResolveInput,
    account: bool,
) -> Result<AppModule, Refused> {
    let tools = super::super::types::required(root)?;
    let req = BuildRequest {
        app_dir: root,
        entry_file: super::super::MODULE,
        contract_dts: dts,
        expected_sources: names,
        dep_root: None,
        grants,
        mode: BuildMode::Release,
    };
    let linked: Vec<_> = modules.iter().map(|(js, _)| js.as_str()).collect();
    let calls = stateless::bundle(
        &tools,
        &req,
        inputs,
        &linked,
        packages,
        maps,
        cache,
        |path| {
            let _ = resolve(path);
        },
    )?;
    let mut assets = BTreeMap::new();
    for module in calls.modules {
        let path = format!("assets/{}", module.name);
        if let Some(private) = &mut private {
            let sha256 = format!("{:x}", Sha256::digest(module.js.as_bytes()));
            private.insert(
                path.clone(),
                serde_json::json!({"sha256": sha256, "map": module.map}),
            );
        }
        assets.insert(path, module.js.into_bytes());
    }
    let mut entry = String::new();
    let mut exports = vec![];
    for (i, (name, source)) in calls.entries.iter().enumerate() {
        let file = &source.file;
        let key = quote(name);
        // A page import would share module state across logins.
        if source.uses_package || account {
            entry += &format!(
                "const f{i}=(...args)=>call('./{file}',{key},args,{},{});\n",
                grants.clock, grants.crypto_random
            );
        } else {
            entry +=
                &format!("const f{i}=(...args)=>import('./{file}').then(m=>m[{key}](...args));\n");
        }
        exports.push(if account {
            format!("{}:f{i}", quote(name))
        } else {
            format!("f{i} as {}", quote(name))
        });
    }
    if account || calls.entries.values().any(|source| source.uses_package) {
        entry += APP_CODE;
        entry += include_str!("app-stateless.js");
    }
    let exports = exports.join(",");
    if account {
        entry += &format!("export function create(){{return {{{exports}}}}}\n");
    } else {
        entry += &format!("export {{{exports}}};\n");
    }
    let hash = format!("{:x}", Sha256::digest(entry.as_bytes()));
    let asset_path = format!("assets/app.{}.mjs", &hash[..12]);
    assets.insert(asset_path.clone(), entry.into_bytes());
    Ok(AppModule {
        asset_path,
        typescript: true,
        exports: names.iter().cloned().collect(),
        assets,
        ..AppModule::default()
    })
}

/// Replace only exact top-level `import ... from "<from>"` specifier spans, never user strings or
/// comments.
pub(super) fn replace_import_specifier(js: &mut String, from: &str, to: &str) {
    if !js.contains(from) {
        return;
    }
    let alloc = oxc_allocator::Allocator::default();
    let parsed = oxc_parser::Parser::new(&alloc, js, SourceType::mjs()).parse();
    let mut spans: Vec<Span> = parsed
        .program
        .body
        .iter()
        .filter_map(|stmt| match stmt {
            ast::Statement::ImportDeclaration(imp) if imp.source.value.as_str() == Some(from) => {
                Some(imp.source.span)
            }
            _ => None,
        })
        .collect();
    spans.sort_by_key(|s| std::cmp::Reverse(s.start));
    let replacement = quote(to);
    for span in spans {
        js.replace_range(span.start as usize..span.end as usize, &replacement);
    }
}
