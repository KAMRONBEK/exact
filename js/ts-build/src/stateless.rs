//! Browser packages for a fresh worker per source call (LLP 1209.001 D2).
use super::*;
use oxc_ast::ast::{ImportDeclarationSpecifier, Statement};
use oxc_span::{SourceType, Span};

#[derive(Clone)]
pub struct Module {
    pub name: String,
    pub js: String,
    pub map: Option<SourceMap>,
}

impl Module {
    fn new(role: &str, js: String, map: Option<SourceMap>) -> Self {
        let digest = sha256_hex(js.as_bytes());
        let name = format!("{role}.{}.mjs", &digest[..12]);
        Self { name, js, map }
    }
}

#[derive(PartialEq)]
struct Key {
    condition: Option<&'static str>,
    app: PathBuf,
    maps: bool,
    tools: Tools,
    grants: GrantedCapabilities,
    dependencies: BTreeMap<PathBuf, [u8; 32]>,
}

pub(super) struct Cache {
    key: Key,
    modules: BTreeMap<String, Module>,
}

pub struct Calls {
    pub entries: BTreeMap<String, Entry>,
    pub modules: Vec<Module>,
}

pub struct Entry {
    pub file: String,
    pub uses_package: bool,
}

/// App files that import each (package specifier, export) pair.
pub type ImportSites = BTreeMap<(String, String), BTreeSet<String>>;

/// Bundle the linked app once per source, leaving imports external. Only bindings still used in
/// that source enter its package bundle. A save with the same imports needs only the first pass.
#[allow(clippy::too_many_arguments)]
pub fn bundle(
    tools: &Tools,
    req: &BuildRequest<'_>,
    inputs: &BTreeMap<String, Vec<u8>>,
    linked: &[&str],
    sites: &ImportSites,
    maps: Option<&[SourceMap]>,
    cache: Option<&mut AppBundleCache>,
    mut observe: impl FnMut(&Path),
) -> Result<Calls, BuildError> {
    let retain = cache.is_some();
    let mut temporary = AppBundleCache::default();
    let cache = cache.unwrap_or(&mut temporary);
    let mut probes = BTreeSet::new();
    let mut roots = snapshot::PackageRoots::default();
    let staged = snapshot::stage_cached(
        req.app_dir,
        req.entry_file,
        Some(&mut roots),
        Some(&mut probes),
        Some(&mut cache.stage),
    );
    for path in probes {
        observe(&path);
    }
    let mut snapshot = staged?;
    snapshot.work.package_target.set(PackageTarget::Web);
    let stage = snapshot.path();
    // The linker and the checker must agree even if a file changed between the two reads.
    for (name, bytes) in inputs {
        let text = std::str::from_utf8(bytes).map_err(|e| bundle_error(e.to_string()))?;
        let stripped;
        let bytes = if text.contains("sourceMappingURL") {
            stripped = snapshot::strip_map_directives(text, SourceType::ts())?;
            stripped.as_bytes()
        } else {
            bytes.as_slice()
        };
        let hash: [u8; 32] = Sha256::digest(bytes).into();
        // The linker names an app file by its target. The checker stages the import spelling.
        let matches = match snapshot.digests.get(Path::new(name)) {
            Some(digest) => digest == &hash,
            None => snapshot.digests.iter().any(|(path, digest)| {
                digest == &hash
                    && !path.starts_with("node_modules")
                    && req
                        .app_dir
                        .join(path)
                        .canonicalize()
                        .is_ok_and(|target| target == req.app_dir.join(name))
            }),
        };
        if !matches {
            return Err(bundle_error(format!(
                "{name} changed during the build. Save the file and try again"
            )));
        }
    }
    let key = Key {
        condition: snapshot.work.package_target.get().condition(),
        app: req.app_dir.to_owned(),
        maps: maps.is_some(),
        tools: tools.clone(),
        grants: req.grants,
        dependencies: snapshot
            .digests
            .iter()
            .filter(|(path, _)| path.starts_with("node_modules") || path.ends_with("package.json"))
            .map(|(path, digest)| (path.clone(), *digest))
            .collect(),
    };
    let previous = cache.packages.as_ref().filter(|c| c.key == key);
    let mut packages = BTreeMap::new();
    fs::create_dir(stage.join("__exact_link"))?;
    for (i, js) in linked.iter().enumerate() {
        fs::write(
            stage.join(format!("__exact_link/m{i}.mjs")),
            snapshot::strip_map_directives(js, SourceType::mjs())?,
        )?;
    }
    let run = |target| {
        let (meta, out) = run_bundler(
            tools,
            &snapshot,
            req,
            NATIVE_ENTRY,
            &PublicEnv::default(),
            &|cmd| cmd.output(),
            target,
        )?;
        let source = out.read_source(stage, exact_js_ibex_compile::max_bundle_source_bytes())?;
        let map = fs::read_to_string(stage.join(MAP))?;
        Ok::<_, BuildError>((meta, source, map))
    };
    let mut entries = BTreeMap::new();
    let mut modules = Vec::new();
    for name in req.expected_sources {
        fs::write(
            stage.join(NATIVE_ENTRY),
            format!(
                "export {{ {} }} from './__exact_link/m0.mjs'",
                serde_json::json!(name)
            ),
        )?;
        let (_, raw, map) = run(Target::Source)?;
        let js = bun::without_debug_id(&raw);
        let map = maps
            .map(|maps| {
                let map: SourceMap =
                    serde_json::from_str(&map).map_err(|e| bundle_error(e.to_string()))?;
                map.through(|source| {
                    let index = source
                        .strip_prefix("__exact_link/m")?
                        .strip_suffix(".mjs")?;
                    maps.get(index.parse::<usize>().ok()?)
                })
            })
            .transpose()?;
        let imports = Imports::read(js)?;
        let entry = imports.entry();
        if !entry.is_empty() && !packages.contains_key(&entry) {
            let cached = previous.and_then(|c| c.modules.get(&entry)).cloned();
            let module = match cached {
                Some(module) => module,
                None => {
                    fs::write(stage.join(NATIVE_ENTRY), &entry)?;
                    let module = run(Target::Packages)
                        .and_then(|(meta, raw, map)| {
                            admit_package(req.grants, &snapshot, meta, &raw, &map, maps.is_some())
                        })
                        .map_err(|error| imports.locate(sites, error))?;
                    cache.builds += 1;
                    module
                }
            };
            packages.insert(entry.clone(), module);
        }
        let package = packages.get(&entry);
        let module = imports.link(js, map.as_ref(), package)?;
        entries.insert(
            name.clone(),
            Entry {
                file: module.name.clone(),
                uses_package: package.is_some(),
            },
        );
        modules.push(module);
    }
    web::check_snapshot(tools, req, &snapshot, Some(&roots), None, &|cmd| {
        cmd.output()
    })?;
    if retain {
        modules.extend(packages.values().cloned());
        cache.packages = Some(Box::new(Cache {
            key,
            modules: packages,
        }));
        let digests = std::mem::take(&mut snapshot.digests);
        cache.stage.keep(snapshot, digests);
    } else {
        modules.extend(packages.into_values());
    }
    Ok(Calls { entries, modules })
}

fn admit_package(
    grants: GrantedCapabilities,
    snapshot: &snapshot::Snapshot,
    meta: Metafile,
    raw: &str,
    map: &str,
    private: bool,
) -> Result<Module, BuildError> {
    let inputs: Vec<_> = meta.inputs.keys().map(String::as_str).collect();
    for path in &inputs {
        if *path != NATIVE_ENTRY
            && *path != bindings::EMPTY
            && !path.starts_with("node_modules/")
            && !path.starts_with("(disabled):")
        {
            return Err(bundle_error(format!(
                "Expected a package in node_modules, found {path}"
            )));
        }
    }
    let (source, _, _) = admit::admit_and_format(
        raw,
        map,
        &inputs,
        grants,
        &snapshot.work.mounts,
        native::Publication::Stateless,
        true,
    )?;
    let map = if private {
        let map = admit::private_map(raw, &source, map)?;
        Some(serde_json::from_str(&map).map_err(|e| bundle_error(e.to_string()))?)
    } else {
        None
    };
    Ok(Module::new("npm", source.to_string(), map))
}

/// A bundler can keep every name of an external import when only one survived tree shaking.
/// Use the binding, including aliases, to decide which package exports to request.
#[derive(Default)]
struct Imports {
    spans: Vec<Span>,
    bindings: BTreeMap<(String, String), Vec<String>>,
}

impl Imports {
    fn read(js: &str) -> Result<Self, BuildError> {
        let arena = oxc_allocator::Allocator::default();
        let parsed = oxc_parser::Parser::new(&arena, js, oxc_span::SourceType::mjs()).parse();
        let invalid = || bundle_error("Expected only named imports of installed packages");
        if !parsed.diagnostics.is_empty() || !parsed.module_record.dynamic_imports.is_empty() {
            return Err(invalid());
        }
        let semantic = oxc_semantic::SemanticBuilder::new()
            .build(&parsed.program)
            .semantic;
        let mut imports = Self::default();
        for stmt in &parsed.program.body {
            let Statement::ImportDeclaration(decl) = stmt else {
                continue;
            };
            let path = decl.source.value.as_str().ok_or_else(invalid)?;
            if !is_package(path) {
                return Err(bundle_error(format!(
                    "Expected an installed package, found {path:?}"
                )));
            }
            imports.spans.push(decl.span);
            for spec in decl.specifiers.iter().flatten() {
                let ImportDeclarationSpecifier::ImportSpecifier(spec) = spec else {
                    return Err(invalid());
                };
                let id = spec.local.symbol_id.get().ok_or_else(invalid)?;
                if !semantic.scoping().symbol_is_unused(id) {
                    let key = (path.to_owned(), spec.imported.name().as_str().to_owned());
                    imports
                        .bindings
                        .entry(key)
                        .or_default()
                        .push(spec.local.name.to_string());
                }
            }
        }
        Ok(imports)
    }

    fn locate(&self, sites: &ImportSites, mut error: BuildError) -> BuildError {
        // A mapped refusal can identify a direct dependency. For a transitive error
        // or one without a location, retain the imports reached by this source.
        let package = error
            .location
            .as_ref()
            .and_then(|at| node_module_pkg(at.file.to_str()?))
            .filter(|pkg| {
                self.bindings
                    .keys()
                    .any(|(path, _)| Path::new(path).starts_with(pkg))
            });
        let mut imports = Vec::new();
        for key @ (path, name) in self.bindings.keys() {
            if package.is_some_and(|pkg| !Path::new(path).starts_with(pkg)) {
                continue;
            }
            if let Some(files) = sites.get(key) {
                for file in files {
                    imports.push(format!("{file} imports {name} from {path:?}"));
                }
            }
        }
        if !imports.is_empty() {
            error.message = format!("{}: {}", imports.join("; "), error.message);
        }
        error
    }

    fn entry(&self) -> String {
        let mut entry = String::new();
        for (i, (path, name)) in self.bindings.keys().enumerate() {
            entry += &format!(
                "export {{ {} as p{i} }} from {};\n",
                serde_json::json!(name),
                serde_json::json!(path)
            );
        }
        entry
    }

    fn link(
        &self,
        js: &str,
        map: Option<&SourceMap>,
        package: Option<&Module>,
    ) -> Result<Module, BuildError> {
        let mut text = String::new();
        let mut writer = map.map(|_| MapWriter::default());
        if let Some(module) = package {
            let mut names = vec![];
            for (i, locals) in self.bindings.values().enumerate() {
                names.extend(locals.iter().map(|local| format!("p{i} as {local}")));
            }
            text = format!(
                "import {{ {} }} from './{}';\n",
                names.join(", "),
                module.name
            );
            if let Some(writer) = &mut writer {
                writer.insert(&text);
            }
        }
        let mut start = 0;
        for span in &self.spans {
            let before = &js[start..span.start as usize];
            if let Some(writer) = &mut writer {
                writer.copy(before);
                writer.remove(span.source_text(js));
            }
            text.push_str(before);
            start = span.end as usize;
        }
        text.push_str(&js[start..]);
        let map = writer
            .map(|mut writer| {
                writer.copy(&js[start..]);
                writer.finish(BUNDLE_FILENAME).through(|_| map)
            })
            .transpose()?;
        Ok(Module::new("call", text, map))
    }
}

pub fn is_package(path: &str) -> bool {
    !path.starts_with(['.', '#'])
        && path.split('/').all(|part| {
            !matches!(part, "" | "." | "..")
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"@-._+".contains(&b))
        })
}
