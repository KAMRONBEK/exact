//! The declarations needed by TypeScript imports and package views. Data
//! imports retain their module rows for admission (LLP 1133 D6 rule 1);
//! a view's rows are retained only if the expanded root places that view.
//! The TypeScript walk matches the bake's `usedPackages`
//! (`js/bake/src/typescript.mjs`).

use super::{Loader, Package};
#[cfg(feature = "ts-imports")]
use crate::resolve::lexical;
use crate::resolve::{resolve_view_in, resolve_within_in, Origin, Resolved};
use contract_syntax::Span;
#[cfg(feature = "ts-imports")]
use oxc_ast::ast::{
    BindingIdentifier, BindingPattern, ExportAllDeclaration, ExportFromDeclaration, Expression,
    ImportDeclaration, ImportDeclarationSpecifier, ImportExpression, MemberExpression,
    VariableDeclarator,
};
#[cfg(feature = "ts-imports")]
use oxc_ast_visit::{walk, Visit};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

impl Loader<'_, '_> {
    /// Reserve data calls before implicit module declarations take their names.
    pub(super) fn data_sources_from(
        &self,
        summaries: &[contract_syntax::scope::FileRefSummary],
    ) -> BTreeSet<String> {
        summaries
            .iter()
            .enumerate()
            .flat_map(|(index, summary)| {
                summary
                    .sources
                    .iter()
                    .filter(move |name| !self.names_module(index, name))
                    .cloned()
            })
            .collect()
    }

    /// The names Contract asks `app.ts` to export.
    #[cfg_attr(not(feature = "ts-imports"), allow(dead_code))]
    fn data_calls(&self) -> BTreeSet<String> {
        let summaries: Vec<_> = self
            .units
            .iter()
            .map(|unit| contract_syntax::scope::summary(&unit.file))
            .collect();
        self.data_sources_from(&summaries)
    }

    pub(super) fn names_module(&self, index: usize, name: &str) -> bool {
        let unit = &self.units[index];
        unit.file.modules.iter().any(|m| m.name == name)
            || unit
                .file
                .uses
                .iter()
                .zip(&unit.targets)
                .any(|(u, &target)| {
                    u.names
                        .iter()
                        .any(|n| n.local() == name && self.names_module(target, &n.name))
                })
    }

    /// Load the declaration of each package `app.ts` reaches an import of,
    /// and mark the names imported by the primary data module.
    pub(super) fn load_data_packages(
        &mut self,
        module: &Path,
        target: Option<&str>,
        manifest: Option<&crate::Manifest>,
    ) -> Result<(), Vec<crate::CompileError>> {
        let directory = module.parent().unwrap_or(self.app_root);
        let mut grants = self.sources.fetch_grants.take();
        let names = imported(
            module,
            directory,
            &mut grants,
            target,
            self,
            manifest.or(self.sources.manifest.as_ref()),
        );
        self.sources.fetch_grants = grants;
        let names = names?;
        if let Some(error) = target.and_then(|host| refused_on(host, &names)) {
            return Err(vec![error]);
        }
        self.load_packages(names)
    }

    /// LLP 1172.014 E7. Resolve these roots before name allocation so
    /// multiple packages can expose the same operation in an update.
    pub(super) fn link_locals(
        &mut self,
        manifest: &crate::Manifest,
    ) -> Result<(), Vec<crate::CompileError>> {
        self.sources
            .linked_locals
            .extend(manifest.linked_locals().map(str::to_owned));
        let roots = self
            .sources
            .linked_locals
            .iter()
            .map(|id| {
                (
                    (self.app_root.to_owned(), id.clone()),
                    ImportedNames {
                        all: true,
                        ..Default::default()
                    },
                )
            })
            .collect();
        self.load_packages(roots)
    }

    pub(super) fn load_implicit_packages(&mut self) -> Result<(), Vec<crate::CompileError>> {
        if self.sources.manifest.is_none() {
            let mut clipboard = false;
            if self
                .root_given
                .file_name()
                .is_some_and(|name| name == "app.contract")
            {
                if let Ok((manifest, bytes)) =
                    crate::Manifest::read_with_source_in(self.app_root, self.cx.policy.as_mut())
                {
                    self.link_locals(&manifest)?;
                    clipboard = crate::preflight::lists_package(&manifest, "@exact/clipboard");
                    self.sources.manifest = Some(manifest);
                    self.sources.manifest_bytes = bytes;
                }
                if let Some(module) = ts_file(&self.app_root.join("app")) {
                    self.load_data_packages(&module, None, None)?;
                }
            }
            let tags = self
                .units
                .iter()
                .flat_map(|u| contract_lower::module_tags(&u.file))
                .map(|(tag, _)| tag)
                .collect();
            self.load_view_packages(&tags)?;
            if clipboard {
                self.load_implicit_clipboard()?;
            }
        }
        Ok(())
    }

    pub(super) fn load_view_packages(
        &mut self,
        tags: &BTreeSet<String>,
    ) -> Result<(), Vec<crate::CompileError>> {
        if tags.is_empty()
            && !self
                .units
                .iter()
                .any(|unit| !contract_lower::module_tags(&unit.file).is_empty())
        {
            return Ok(());
        }
        let app = self.app_root;
        let bounded = self.declaration_files.boundary.is_some();
        let deps = crate::package_views::own_dependencies(app, self.cx.policy.as_mut(), bounded);
        if deps.is_empty() {
            return Ok(());
        }
        let mut selected = BTreeMap::new();
        let views = crate::package_views::declared_with(deps, |name| {
            let mut consulted = Vec::new();
            let resolved =
                resolve_view_in(self.cx.policy.as_mut(), name, app, &mut consulted, bounded);
            // Keep watch sentinels inside the app so installing a declared
            // dependency invalidates, while dropping manifests of unadmitted
            // non-Exact packages hoisted outside the app directory.
            let keep_in_app = |consulted: Vec<PathBuf>, out: &mut Vec<PathBuf>| {
                out.extend(consulted.into_iter().filter(|p| p.starts_with(app)));
            };
            let Ok(resolved) = resolved else {
                keep_in_app(consulted, &mut self.sources.consulted);
                return None;
            };
            let Origin::Package { root, .. } = &resolved.origin else {
                keep_in_app(consulted, &mut self.sources.consulted);
                return None;
            };
            if resolved.key.file_name() != Some(std::ffi::OsStr::new("exact.json")) {
                keep_in_app(consulted, &mut self.sources.consulted);
                return None;
            }
            let Ok(text) = self.declaration_files.read(&resolved, app) else {
                keep_in_app(consulted, &mut self.sources.consulted);
                return None;
            };
            let Ok(json) = serde_json::from_str(&text) else {
                keep_in_app(consulted, &mut self.sources.consulted);
                return None;
            };
            let declaration = (root.clone(), json);
            self.sources.consulted.extend(consulted);
            selected.insert(name.to_owned(), resolved);
            Some(declaration)
        });
        for (tag, view) in
            views.map_err(|e| vec![super::name_error(e.id, e.message, Span::default())])?
        {
            if let Some(prior) = self.sources.views.get(&tag) {
                return Err(vec![super::name_error(
                    "bake-view-twice",
                    format!(
                        "`{tag}` is declared by {} and {}",
                        prior.package, view.package
                    ),
                    Span::default(),
                )]);
            }
            self.sources.views.insert(tag, view);
        }
        let packages: BTreeSet<_> = self
            .sources
            .views
            .values()
            .filter(|view| tags.contains(&view.tag))
            .map(|view| view.package.clone())
            .collect();
        let mut selected_any = false;
        for name in packages {
            let Some(resolved) = selected.remove(&name) else {
                continue;
            };
            selected_any = true;
            let depth = self.active.len();
            let linked = if self
                .sources
                .origins
                .iter()
                .any(|origin| matches!(origin, Origin::Pinned(pkg) if pkg == &name))
            {
                Err(vec![super::name_error(
                    "contract-use-declaration",
                    format!("`{name}` selects both a pinned module and a view interface; use a single workspace declaration for the operations and view."),
                    Span::default(),
                )])
            } else {
                let step = crate::module_targets::PackageStep::view(&name);
                self.load_package(resolved, &name, None, step)
            };
            self.kept(depth, linked)?;
        }
        if selected_any {
            let manifest = app.join("package.json");
            if !self.sources.consulted.contains(&manifest) {
                self.sources.consulted.push(manifest);
            }
        }
        Ok(())
    }

    /// Each bare specifier resolves from the directory of the file importing it.
    fn load_packages(
        &mut self,
        names: BTreeMap<(PathBuf, String), ImportedNames>,
    ) -> Result<(), Vec<crate::CompileError>> {
        let app_root = self.app_root;
        for ((directory, name), imported) in names {
            let depth = self.active.len();
            let mut consulted = Vec::new();
            let resolved = match resolve_within_in(
                self.cx.policy.as_mut(),
                &name,
                &directory,
                &Origin::App,
                app_root,
                &mut consulted,
                self.declaration_files.boundary.is_some(),
            ) {
                Ok(resolved) => resolved,
                Err((id, message))
                    if name.starts_with("local/")
                        || matches!(
                            id,
                            "contract-use-standard-unavailable" | "contract-use-package-outside"
                        ) =>
                {
                    self.kept(
                        depth,
                        Err(vec![super::name_error(id, message, Span::at(1, 0, 0, 0))]),
                    )?;
                    continue;
                }
                // A package the importer's own manifest does not declare is
                // refused when an installation beyond it is an Exact
                // declaration; any other module is TypeScript's alone.
                Err((id @ "contract-use-package", message))
                    if resolve_within_in(
                        self.cx.policy.as_mut(),
                        &name,
                        &directory,
                        &Origin::App,
                        app_root,
                        &mut Vec::new(),
                        false,
                    )
                    .is_ok_and(|beyond| beyond.key.file_name() == Some("exact.json".as_ref())) =>
                {
                    self.kept(
                        depth,
                        Err(vec![super::name_error(id, message, Span::at(1, 0, 0, 0))]),
                    )?;
                    continue;
                }
                Err(_) => continue,
            };
            self.sources.consulted.extend(consulted);
            let within = crate::module_targets::relative_source_root(app_root, &directory)
                .map(|within| crate::module_targets::portable_path(&within))
                .unwrap_or_default();
            let step = crate::module_targets::PackageStep::data(&name, within);
            let linked = self.load_package(resolved, &name, Some(&imported), step);
            self.kept(depth, linked)?;
        }
        Ok(())
    }

    fn load_package(
        &mut self,
        resolved: Resolved,
        name: &str,
        imported: Option<&ImportedNames>,
        step: crate::module_targets::PackageStep,
    ) -> Result<(), Vec<crate::CompileError>> {
        let span = Span::at(1, 0, 0, 0);
        match &resolved.origin {
            Origin::Pinned(_) if imported.is_some() => (),
            Origin::Package {
                version,
                root,
                manifest,
                ..
            } if resolved.key.file_name().is_some_and(|f| f == "exact.json") => {
                let package = Package {
                    name: name.to_owned(),
                    version: version.clone(),
                    root: root.clone(),
                    manifest: manifest.clone(),
                };
                if !self.sources.packages.contains(&package) {
                    self.sources.packages.push(package);
                }
            }
            _ => return Ok(()),
        }
        let described = if self.sources.linked_locals.contains(name) {
            format!("`{name}`, which app.json links ahead of use")
        } else if imported.is_some() {
            format!("`{name}`, which the app's data code imports")
        } else {
            format!("`{name}`, which serves a view the app places")
        };
        let view = imported.is_none();
        let view_only = view && !self.cache.contains_key(&resolved.key);
        let unit = self.load_resolved(resolved, step, &described, span)?;
        // An imported group reaches each member it names.
        let declaration = imported.map(|_| {
            serde_json::from_str::<serde_json::Value>(&self.sources.texts[unit]).unwrap_or_default()
        });
        let names: BTreeSet<String> = imported
            .into_iter()
            .flat_map(|bindings| &bindings.names)
            .flat_map(|name| {
                let members = declaration
                    .as_ref()
                    .map(|declaration| crate::declaration::group_members(declaration, name));
                std::iter::once(name.clone()).chain(members.into_iter().flatten())
            })
            .collect();
        if name.starts_with("local/") {
            let file = &self.units[unit].file;
            if let Some(missing) = imported
                .into_iter()
                .flat_map(|bindings| &bindings.types)
                .find(|n| !file.shapes.iter().any(|s| s.name == **n))
            {
                return Err(vec![super::name_error(
                    "contract-use-unknown",
                    format!("{described}, exports no type named `{missing}`"),
                    span,
                )]);
            }
            let modules = &file.modules;
            if let Some(missing) = names
                .iter()
                .find(|n| !modules.iter().any(|m| m.declared == **n))
            {
                return Err(vec![super::name_error(
                    "contract-use-unknown",
                    format!("{described}, exports no value named `{missing}`"),
                    span,
                )]);
            }
            let members = imported.into_iter().flat_map(|bindings| &bindings.members);
            if let Some(member) = names.iter().chain(members).find(|n| {
                modules
                    .iter()
                    .any(|m| m.declared == **n && m.kind == contract_syntax::ModuleKind::Source)
            }) {
                return Err(vec![super::name_error(
                    "contract-module-kind",
                    format!("Use `{member}` from `{name}` as a Contract resource. TypeScript can call only `async` and `present` operations."),
                    span,
                )]);
            }
        }
        // A press reaches a Contract call. It is spent before TypeScript runs.
        let presses: BTreeSet<&str> = declaration
            .iter()
            .flat_map(|d| d["operations"].as_array())
            .flatten()
            .filter(|op| op["activation"] == true)
            .filter_map(|op| op["name"].as_str())
            .collect();
        let read = |op: &str| imported.is_some_and(|b| b.reads(op)) || names.contains(op);
        if let Some(op) = presses.iter().find(|op| read(op)) {
            return Err(vec![needs_press(op, name, "", span)]);
        }
        let all = imported.is_some_and(|bindings| bindings.all);
        let linked = self.sources.linked_locals.contains(name);
        for module in &mut self.units[unit].file.modules {
            if linked || !name.starts_with("local/") || !module.declared.contains('.') {
                // A whole-module import brings in only what TypeScript can call.
                let callable = linked
                    || !presses.contains(module.declared.as_str())
                        && (!name.starts_with("local/")
                            || module.kind != contract_syntax::ModuleKind::Source);
                module.imported |= all && callable || names.contains(&module.declared);
            }
            module.view_only |= view_only;
        }
        Ok(())
    }
}

fn needs_press(op: &str, package: &str, host: &str, span: Span) -> crate::CompileError {
    super::name_error(
        "contract-ts-press",
        format!("{host}`{op}` from `{package}` must run directly from a press, so TypeScript cannot call it. Remove the import and use `{op}` in an action in Contract."),
        span,
    )
}

/// A standard operation that TypeScript can call on some hosts, but not on this one.
fn refused_on(
    host: &str,
    names: &BTreeMap<(PathBuf, String), ImportedNames>,
) -> Option<crate::CompileError> {
    names.iter().find_map(|((_, id), used)| match id.as_str() {
        // Contract compiles this statement to a host command, so no
        // provider is linked for TypeScript to call.
        "@exact/clipboard" if host != "web" && used.reads("writeText") => Some(super::name_error(
            "contract-module-target-unsupported",
            format!("On {host}, `writeText` from `@exact/clipboard` runs only as a Contract statement. Remove it from the TypeScript import and call it in an action."),
            Span::default(),
        )),
        // The Apple provider starts from the screen that holds the press.
        "@exact/media" if matches!(host, "ios" | "macos") && used.reads("startAudioRecording") => {
            let on = format!("On {host}, ");
            Some(needs_press("startAudioRecording", id, &on, Span::default()))
        }
        // The Linux worker for app.ts sends no calls to a provider.
        "@exact/notifications" if host == "linux" => {
            let name = ["scheduleLocal", "cancelLocal"].into_iter().find(|name| used.reads(name))?;
            Some(super::name_error(
                "contract-module-target-unsupported",
                format!("On {host}, `{name}` from `@exact/notifications` runs only from Contract. Remove it from the TypeScript import and call it in an action."),
                Span::default(),
            ))
        }
        _ => None,
    })
}

/// The package names TypeScript reached from `app.ts` through relative
/// imports, by importing directory and name. App-owned type imports load
/// the schema so their declarations can be checked without a provider.
#[cfg(feature = "ts-imports")]
fn imported(
    module: &Path,
    app: &Path,
    grants: &mut Option<Box<crate::grants::FetchGrants>>,
    target: Option<&str>,
    loader: &Loader<'_, '_>,
    manifest: Option<&crate::Manifest>,
) -> Result<BTreeMap<(PathBuf, String), ImportedNames>, Vec<crate::CompileError>> {
    use exact_js_admit::secrets::Reservations;
    let mut names = BTreeMap::<_, ImportedNames>::new();
    let mut exports = BTreeMap::new();
    let mut asked = Vec::new();
    let mut seen = BTreeSet::new();
    let mut secret_lines = Vec::new();
    let reserved = std::cell::LazyCell::new(|| Reservations {
        auth: manifest
            .and_then(|m| m.json["auth"]["secret"].as_str())
            .map(str::to_owned),
        headers: loader
            .units
            .iter()
            .flat_map(|u| &u.file.sources)
            .flat_map(contract_lower::header_secrets)
            .map(|(name, _)| name.to_owned())
            .collect(),
    });
    let mut next = vec![module.to_path_buf()];
    while let Some(file) = next.pop() {
        if !seen.insert(file.clone()) || file.components().any(|c| c.as_os_str() == "node_modules")
        {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        let dir = file.parent().unwrap_or(app);
        let mut own = Exports::default();
        let mut refusal = None;
        let imports = imports(&file, &text, &mut own.names, |program, site| {
            if file == module && file.ends_with("app.ts") {
                if let Ok(Some(mut export)) =
                    exact_js_admit::app_grant_export(program, &mut Default::default())
                {
                    secret_lines = std::mem::take(&mut export.secrets);
                    *grants = crate::grants::FetchGrants::read(export, &text);
                }
            }
            if let Some(site) = site {
                refusal = reserved.admit(&secret_lines, program, site).err().or_else(|| {
                    let host = target.or(loader.cx.page_target.as_deref())?;
                    let why = format!("{host} cannot load `exact:secrets`. Remove the import from this target's entry.");
                    Some(("contract-module-target-unsupported", why, site))
                });
            }
        });
        if let Some((id, message, at)) = refusal {
            let before = &text[..at.start as usize];
            let line = before.matches('\n').count() as u32 + 1;
            let col = before.rsplit('\n').next().unwrap().len() as u32 + 1;
            let mut error = super::name_error(id, message, Span::at(line, col, col + at.size(), 0));
            error.file = Some(file.into());
            return Err(vec![error]);
        }
        for (spec, bindings) in imports {
            if spec == "exact:http" {
                if target == Some("android") {
                    let mut error = super::name_error(
                        "contract-module-target-unsupported",
                        "Android cannot load `exact:http`. Use a Contract HTTP source instead."
                            .into(),
                        Span::default(),
                    );
                    error.file = Some(file.into());
                    return Err(vec![error]);
                }
                *grants = None;
            } else if spec.starts_with('.') {
                let Some(target) = ts_file(&lexical(&dir.join(&spec))) else {
                    continue;
                };
                let read = bindings.names.into_iter().chain(bindings.members);
                asked.extend(read.map(|name| (target.clone(), name)));
                if bindings.star {
                    own.files.push(target.clone());
                }
                next.push(target);
            } else if !spec.starts_with("exact:") && !spec.starts_with("node:") {
                let key = (dir.to_path_buf(), spec);
                if bindings.star {
                    own.packages.push(key.clone());
                }
                let package = names.entry(key).or_default();
                package.members.extend(bindings.members);
                package.all |= bindings.all;
                package.names.extend(bindings.names);
                package.types.extend(bindings.types);
            }
        }
        exports.insert(file, own);
    }
    if exports.values().any(|own| !own.packages.is_empty()) {
        asked.extend(
            loader
                .data_calls()
                .into_iter()
                .map(|name| (module.to_path_buf(), name)),
        );
    }
    for (file, name) in asked {
        let mut packages = Vec::new();
        if !exported(&exports, &file, &name, &mut BTreeSet::new(), &mut packages) {
            for key in packages {
                names.entry(key).or_default().members.insert(name.clone());
            }
        }
    }
    Ok(names)
}

/// What a TypeScript file exports by name and through `export *`.
#[cfg(feature = "ts-imports")]
#[derive(Default)]
struct Exports {
    names: BTreeSet<String>,
    files: Vec<PathBuf>,
    packages: Vec<(PathBuf, String)>,
}

/// Whether TypeScript or an installed package can export `name` from `file`.
/// Otherwise `packages` receives each local module that `export *` reaches.
#[cfg(feature = "ts-imports")]
fn exported(
    exports: &BTreeMap<PathBuf, Exports>,
    file: &Path,
    name: &str,
    seen: &mut BTreeSet<PathBuf>,
    packages: &mut Vec<(PathBuf, String)>,
) -> bool {
    let Some(own) = exports.get(file).filter(|_| seen.insert(file.into())) else {
        return false;
    };
    packages.extend(own.packages.iter().cloned());
    own.names.contains(name)
        || (own.packages.iter())
            .any(|(_, id)| !id.starts_with("local/") && !id.starts_with("@exact/"))
        || (own.files.iter()).any(|file| exported(exports, file, name, seen, packages))
}

#[cfg(not(feature = "ts-imports"))]
fn imported(
    module: &Path,
    _app: &Path,
    _grants: &mut Option<Box<crate::grants::FetchGrants>>,
    _target: Option<&str>,
    _loader: &Loader<'_, '_>,
    _manifest: Option<&crate::Manifest>,
) -> Result<BTreeMap<(PathBuf, String), ImportedNames>, Vec<crate::CompileError>> {
    match std::fs::metadata(module) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        _ => {
            let mut error = super::name_error(
                "contract-ts-imports-disabled",
                format!(
                    "{}: cannot inspect TypeScript data module imports without `contract`'s `ts-imports` feature; rebuild `contract` with default features",
                    module.display()
                ),
                Span::default(),
            );
            error.file = Some(module.to_path_buf().into());
            Err(vec![error])
        }
    }
}

/// The file an import of `base` names, as the bake finds it: as written,
/// with a TypeScript or JavaScript extension, as a directory's index, or a
/// `.js` or `.mjs` name for the `.ts` or `.tsx` file it is emitted from.
fn ts_file(base: &Path) -> Option<PathBuf> {
    let text = base.to_string_lossy();
    let mut candidates: Vec<String> = [
        "",
        ".ts",
        ".tsx",
        ".mts",
        ".js",
        ".mjs",
        "/index.ts",
        "/index.js",
    ]
    .iter()
    .map(|e| format!("{text}{e}"))
    .collect();
    let stem = text
        .strip_suffix(".mjs")
        .or_else(|| text.strip_suffix(".js"));
    candidates.extend(
        stem.into_iter()
            .flat_map(|s| [format!("{s}.ts"), format!("{s}.tsx")]),
    );
    candidates
        .into_iter()
        .map(PathBuf::from)
        .find(|p| p.is_file())
}

/// Runtime imports are expression and module nodes. TypeScript import types
/// use separate AST nodes, including when nested in a type query.
#[derive(Default)]
struct ImportedNames {
    all: bool,
    names: BTreeSet<String>,
    types: BTreeSet<String>,
    /// Names read from a namespace import or requested through `export *`.
    members: BTreeSet<String>,
    #[cfg(feature = "ts-imports")]
    star: bool,
}

impl ImportedNames {
    /// Whether TypeScript imports this value or reads it from a namespace.
    fn reads(&self, name: &str) -> bool {
        self.names.contains(name) || self.members.contains(name)
    }
}

#[cfg(feature = "ts-imports")]
#[derive(Default)]
struct Imports {
    rows: Vec<(String, ImportedNames)>,
    secrets: Option<oxc_span::Span>,
    /// Each namespace binding and the index of its import in `rows`.
    namespaces: Vec<(String, usize)>,
    bound: Vec<String>,
    members: Vec<(String, String)>,
}

#[cfg(feature = "ts-imports")]
fn literal_string(literal: &oxc_ast::ast::StringLiteral<'_>) -> String {
    literal
        .value
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| literal.value.display().to_string())
}

#[cfg(feature = "ts-imports")]
impl Imports {
    fn record(&mut self, source: String, bindings: ImportedNames, span: oxc_span::Span) {
        if source == exact_js_admit::secrets::IMPORT {
            self.secrets.get_or_insert(span);
        }
        self.rows.push((source, bindings));
    }

    fn namespace(&mut self, source: String, star: bool, span: oxc_span::Span) {
        self.record(
            source,
            ImportedNames {
                all: true,
                star,
                ..Default::default()
            },
            span,
        );
    }

    /// A name bound twice may hide the namespace, so its members stay with the
    /// TypeScript check.
    fn finish(mut self) -> Vec<(String, ImportedNames)> {
        for (binding, row) in self.namespaces {
            if self.bound.iter().filter(|name| **name == binding).count() == 1 {
                let read = self.members.iter().filter(|(object, _)| *object == binding);
                let members = &mut self.rows[row].1.members;
                members.extend(read.map(|(_, member)| member.clone()));
            }
        }
        self.rows
    }
}

#[cfg(feature = "ts-imports")]
impl<'a> Visit<'a> for Imports {
    fn visit_binding_identifier(&mut self, node: &BindingIdentifier<'a>) {
        self.bound.push(node.name.to_string());
    }

    fn visit_member_expression(&mut self, node: &MemberExpression<'a>) {
        if let (Expression::Identifier(object), Some(name)) =
            (node.object(), node.static_property_name())
        {
            let name = name.as_str().unwrap_or_default();
            self.members.push((object.name.to_string(), name.into()));
        }
        walk::walk_member_expression(self, node);
    }

    fn visit_variable_declarator(&mut self, node: &VariableDeclarator<'a>) {
        if let (BindingPattern::ObjectPattern(pattern), Some(Expression::Identifier(object))) =
            (&node.id, &node.init)
        {
            for name in pattern.properties.iter().filter_map(|p| p.key.name()) {
                let name = name.as_str().unwrap_or_default();
                self.members.push((object.name.to_string(), name.into()));
            }
        }
        walk::walk_variable_declarator(self, node);
    }

    fn visit_import_expression(&mut self, node: &ImportExpression<'a>) {
        if let Expression::StringLiteral(source) = &node.source {
            self.namespace(literal_string(source), false, source.span);
        }
        walk::walk_import_expression(self, node);
    }

    fn visit_import_declaration(&mut self, node: &ImportDeclaration<'a>) {
        let source = literal_string(&node.source);
        let local = source.starts_with("local/");
        let type_only = node.import_kind.is_type();
        if type_only && !local {
            return;
        }
        let mut bindings = ImportedNames::default();
        for specifier in node.specifiers.iter().flatten() {
            let (name, ty) = match specifier {
                ImportDeclarationSpecifier::ImportNamespaceSpecifier(row) => {
                    bindings.all = !type_only;
                    self.bound.push(row.local.name.to_string());
                    if !type_only {
                        self.namespaces
                            .push((row.local.name.to_string(), self.rows.len()));
                    }
                    continue;
                }
                ImportDeclarationSpecifier::ImportDefaultSpecifier(_) => {
                    ("default".into(), type_only)
                }
                ImportDeclarationSpecifier::ImportSpecifier(row) => (
                    row.imported.name().to_string(),
                    type_only || row.import_kind.is_type(),
                ),
            };
            if ty {
                bindings.types.insert(name);
            } else {
                bindings.names.insert(name);
            }
        }
        if local
            || bindings.all
            || !bindings.names.is_empty()
            || node.specifiers.as_ref().is_none_or(|rows| rows.is_empty())
        {
            self.record(source, bindings, node.source.span);
        }
    }

    fn visit_export_from_declaration(&mut self, node: &ExportFromDeclaration<'a>) {
        let source = literal_string(&node.source);
        let local = source.starts_with("local/");
        if node.export_kind.is_type() && !local {
            return;
        }
        let mut bindings = ImportedNames::default();
        for row in &node.specifiers {
            let name = row.local.name().to_string();
            if node.export_kind.is_type() || row.export_kind.is_type() {
                bindings.types.insert(name);
            } else {
                bindings.names.insert(name);
            }
        }
        if local || !bindings.names.is_empty() || node.specifiers.is_empty() {
            self.record(source, bindings, node.source.span);
        }
    }

    fn visit_export_all_declaration(&mut self, node: &ExportAllDeclaration<'a>) {
        let source = literal_string(&node.source);
        if !node.export_kind.is_type() {
            self.namespace(source, node.exported.is_none(), node.source.span);
        } else if source.starts_with("local/") {
            self.rows.push((source, ImportedNames::default()));
        }
    }
}

#[cfg(feature = "ts-imports")]
fn imports(
    file: &Path,
    code: &str,
    exports: &mut BTreeSet<String>,
    inspect: impl FnOnce(&oxc_ast::ast::Program<'_>, Option<oxc_span::Span>),
) -> Vec<(String, ImportedNames)> {
    let source =
        oxc_span::SourceType::from_path(file).unwrap_or_else(|_| oxc_span::SourceType::ts());
    let arena = oxc_allocator::Allocator::default();
    let parsed = oxc_parser::Parser::new(&arena, code, source).parse();
    let named = parsed.module_record.exported_bindings.keys();
    exports.extend(named.map(|name| name.to_string()));
    let mut imports = Imports::default();
    imports.visit_program(&parsed.program);
    inspect(&parsed.program, imports.secrets);
    imports.finish()
}

#[cfg(all(test, not(feature = "ts-imports")))]
mod disabled_tests {
    #[test]
    fn typescript_data_module_refuses_when_ts_imports_is_disabled() {
        let dir = (0u64..)
            .find_map(|n| {
                let candidate = std::env::temp_dir().join(format!(
                    "exact-ts-imports-disabled-{}-{n}",
                    std::process::id()
                ));
                match std::fs::create_dir(&candidate) {
                    Ok(()) => Some(candidate),
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => None,
                    Err(error) => panic!("create temp dir {}: {error}", candidate.display()),
                }
            })
            .unwrap();
        let source = dir.join("app.contract");
        std::fs::write(&source, "component App\n  view\n    text \"Hello\"\n").unwrap();
        std::fs::write(dir.join("app.ts"), "export const data = {};\n").unwrap();
        let result = crate::compile_path_mapped(&source);
        std::fs::remove_dir_all(&dir).unwrap();
        let error = result.err().unwrap();
        assert_eq!(error.id, "contract-ts-imports-disabled", "{error}");
        assert!(error.message.contains("ts-imports"), "{error}");
    }
}

#[cfg(all(test, feature = "ts-imports"))]
mod tests {
    use super::*;

    fn specifiers(code: &str) -> Vec<String> {
        imports(Path::new("app.ts"), code, &mut BTreeSet::new(), |_, _| {})
            .into_iter()
            .map(|(spec, _)| spec)
            .collect()
    }

    #[test]
    fn imports_are_read_as_the_bake_reads_them() {
        let code = "import { a } from '@exact/notifications';\n\
             import type { B } from '@exact/clipboard';\n\
             import { type C } from \"zod/v4\";\n\
             export * from './local.js';\n\
             export type { D } from 'types-only';\n\
             import './side';\n\
             const later = await import(\"lazy-pkg\");\n\
             // import { d } from 'commented';\n\
             /* import { e } from 'blocked'; */\n\
             const url = 'https://example.com'; import x from 'after-url';\n\
             import type from 'named-type';\n\
             import { \"a-b\" as ab } from 'string-name';\n\
             const meta = import.meta.url;\n";
        assert_eq!(
            specifiers(code),
            [
                "@exact/notifications",
                "./local.js",
                "./side",
                "lazy-pkg",
                "after-url",
                "named-type",
                "string-name"
            ]
        );
    }

    /// A string, template or regular expression is no code: what it holds
    /// neither imports nor hides an import (ECMA-262 §12).
    #[test]
    fn a_string_or_a_comment_neither_adds_nor_drops_an_import() {
        let read = specifiers;
        assert_eq!(
            read("const note = \"/*\";\nimport { rows } from \"@exact/ledger\";\nconst end = \"*/\";\n"),
            ["@exact/ledger"]
        );
        assert_eq!(
            read("const hint = 'import { takePhoto } from \"@exact/camera\"';\nconst u = \"a//b\"; import { x } from \"@exact/real\";\n"),
            ["@exact/real"]
        );
        assert_eq!(
            read("const t = `import \"tpl\" ${await import('inside')} ${{ a: 1 }.a}`;\nimport y from 'after-template';\n"),
            ["inside", "after-template"]
        );
        assert_eq!(
            read("const r = /import \"rx\"|'/g; const q = a / b / c;\nimport z from 'after-regex';\n"),
            ["after-regex"]
        );
        assert_eq!(
            read("// a plain list, not the exact-camera view\n"),
            Vec::<String>::new()
        );
        assert_eq!(
            read("const s = \"\\\r\nimport { open } from '@exact/hid'\";\n"),
            Vec::<String>::new()
        );
        assert_eq!(
            read("\u{feff}// notes\u{2028}import\u{a0}{ open } from \"@exact/hid\";\n"),
            ["@exact/hid"]
        );
    }
}
