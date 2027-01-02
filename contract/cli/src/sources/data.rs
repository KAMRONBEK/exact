//! The declarations needed by TypeScript imports and package views. Data
//! imports retain their module rows for admission (LLP 1133 D6 rule 1);
//! a view's rows are retained only if the expanded root places that view.
//! The TypeScript walk matches the bake's `usedPackages`
//! (`js/bake/src/typescript.mjs`).

#[cfg(feature = "ts-imports")]
use super::scripts::Script;
use super::{
    uses::{contract_only, streams},
    Loader, Package,
};
#[cfg(feature = "ts-imports")]
use crate::resolve::lexical;
use crate::resolve::{resolve_view_in, resolve_within_in, Origin, Resolved};
use contract_syntax::Span;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
#[cfg(feature = "ts-imports")]
use std::sync::Arc;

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
    ) -> Result<(Vec<Walked>, Vec<Refused>), Vec<crate::CompileError>> {
        // The local iOS worker packs no script when compiled code answers every call.
        if target == Some("ios")
            && self
                .units
                .iter()
                .any(|u| u.file.collections().iter().any(|c| c.partition.is_none()))
            && exact_library_build::file(self.app_root, exact_library_build::Host::Ios).is_some()
            && exact_library_build::sources(self.app_root, exact_library_build::Host::Ios)
                .is_ok_and(|own| {
                    self.data_calls()
                        .iter()
                        .all(|name| name == "empty" || own.contains(name))
                })
        {
            return Ok(Default::default());
        }
        let directory = module.parent().unwrap_or(self.app_root);
        let mut grants = self.sources.fetch_grants.take();
        let manifest = manifest.or(self.sources.manifest.as_ref());
        #[cfg(feature = "ts-imports")]
        let mut scripts = self.cx.take_scripts();
        let names = imported(
            module,
            directory,
            &mut grants,
            target,
            self,
            manifest,
            #[cfg(feature = "ts-imports")]
            &mut scripts,
        );
        #[cfg(feature = "ts-imports")]
        self.cx.keep_scripts(scripts);
        self.sources.fetch_grants = grants;
        let Imports {
            mut names,
            walked,
            mut refused,
        } = names?;
        if let Some(host) = target {
            let mut found = refused_on(host, &names);
            if selects_scripts(target) {
                refused.extend(found);
            } else if let Some(Refused { error, .. }) = found.next() {
                return Err(vec![error]);
            }
        }
        let mut collections = self.units.iter().flat_map(|u| u.file.collections());
        let refuse_stream =
            matches!(target, Some("ios" | "macos")) && collections.any(|c| c.partition.is_some());
        if refuse_stream {
            for bindings in names.values_mut() {
                bindings.refuse_stream = true;
            }
        }
        self.load_packages(names, target)?;
        Ok((walked, refused))
    }

    /// Loads the declaration of each `@exact/*` package referenced by compiled app code (`app.rs`,
    /// `app.c`), applying the same host refusals, grants, and slice selection as `app.ts` (P11).
    pub(super) fn load_compiled_packages(
        &mut self,
        target: Option<&str>,
        manifest: Option<&crate::Manifest>,
    ) -> Result<BTreeSet<String>, Vec<crate::CompileError>> {
        let scanned = exact_library_build::codegen_packages::scan_compiled_package_refs(
            self.app_root,
            exact_library_build::Host::for_target(target),
            manifest.or(self.sources.manifest.as_ref()).map(|m| &m.json),
        );
        let packages = scanned.keys().cloned().collect();
        let mut names = BTreeMap::new();
        for (pkg, mut ops) in scanned {
            if target == Some("watchos") {
                // A shared library can contain calls used only by the phone. Contract imports
                // are resolved separately and still require a provider for every named call.
                let supported = exact_module_schema::local::watchos_calls(&pkg);
                let whole = ops.is_empty();
                let before = ops.len();
                if whole {
                    ops.extend(supported.iter().map(|s| (*s).to_owned()));
                } else {
                    ops.retain(|name| supported.contains(&name.as_str()));
                }
                if ops.is_empty() || (!whole && ops.len() < before) {
                    eprintln!("warning: watchOS omits unsupported calls to {pkg} in shared app code. They return E_UNSUPPORTED.");
                }
                if ops.is_empty() {
                    continue;
                }
            }
            let imported = ImportedNames {
                all: ops.is_empty(),
                names: ops,
                compiled: true,
                ..Default::default()
            };
            names.insert((self.app_root.to_owned(), pkg), imported);
        }
        if let Some(Refused { error, .. }) = target.and_then(|host| refused_on(host, &names).next())
        {
            return Err(vec![error]);
        }
        self.load_packages(names, target)?;
        Ok(packages)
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
        self.load_packages(roots, None)
    }

    pub(super) fn load_implicit_packages(&mut self) -> Result<(), Vec<crate::CompileError>> {
        if self.sources.manifest.is_none() {
            let mut clipboard = false;
            if self.cx.page_target.as_deref() == Some("watchos") {
                if !self.app_root.join("watchos.ts").is_file() {
                    self.load_compiled_packages(Some("watchos"), None)?;
                }
            } else if self.root_given.ends_with("app.contract") {
                if let Ok((manifest, bytes)) =
                    crate::Manifest::read_with_source_in(self.app_root, self.cx.policy.as_mut())
                {
                    self.link_locals(&manifest)?;
                    clipboard = crate::preflight::lists_package(&manifest, "@exact/clipboard");
                    self.sources.manifest = Some(manifest);
                    self.sources.manifest_bytes = bytes;
                }
                if let Some(module) = ts_file(&self.app_root.join("app")) {
                    // What the host refuses is for the admission, which selects its program.
                    self.load_data_packages(&module, None, None)?;
                }
                self.load_compiled_packages(None, None)?;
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
            // Dependency tags are global. On a package view the box keeps its built-in
            // handlers even when the interface declares an event with the same name.
            if tags.contains(&tag) && !view.declared.events.is_empty() {
                let mut events = view.declared.events.clone();
                let host = |name: &String| contract_types::HANDLERS.contains(&name.as_str());
                if events.keys().any(host) {
                    std::sync::Arc::make_mut(&mut events).retain(|name, _| !host(name));
                }
                self.units[0].file.view_events.insert(tag.clone(), events);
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
                self.load_package(resolved, &name, None, step, None)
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
        target: Option<&str>,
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
                        Err(vec![imported.locate(
                            "",
                            super::name_error(id, message, Span::default()),
                        )]),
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
                        Err(vec![imported.locate(
                            "",
                            super::name_error(id, message, Span::default()),
                        )]),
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
            let linked = self.load_package(resolved, &name, Some(&imported), step, target);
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
        target: Option<&str>,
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
        let locate = |operation: &str, error| match imported {
            Some(bindings) => bindings.locate(operation, error),
            None => error,
        };
        let unit = self
            .load_resolved(resolved, step, &described, span)
            .map_err(|errors| {
                errors
                    .into_iter()
                    .map(|error| {
                        if error.file.is_none() && error.span == span {
                            locate("", error)
                        } else {
                            error
                        }
                    })
                    .collect::<Vec<_>>()
            })?;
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
        let file = &self.units[unit].file;
        if name.starts_with("local/") {
            if let Some(missing) = imported
                .into_iter()
                .flat_map(|bindings| &bindings.types)
                .find(|n| !file.shapes.iter().any(|s| s.name == **n))
            {
                return Err(vec![locate(
                    missing,
                    super::name_error(
                        "contract-use-unknown",
                        format!("{described}, exports no type named `{missing}`"),
                        span,
                    ),
                )]);
            }
            let modules = &file.modules;
            if let Some(missing) = names
                .iter()
                .find(|n| !modules.iter().any(|m| m.declared == **n))
            {
                return Err(vec![locate(
                    missing,
                    super::name_error(
                        "contract-use-unknown",
                        format!("{described}, exports no value named `{missing}`"),
                        span,
                    ),
                )]);
            }
        }
        // Compiled bindings have a typed entry for both resource reads and streams.
        let compiled = imported.is_some_and(|b| b.compiled);
        let reads = matches!(
            target,
            None | Some("ios" | "macos" | "android" | "linux" | "windows" | "web")
        );
        let contract_only = |m: &contract_syntax::ModuleDecl| {
            contract_only(m).filter(|_| !compiled && !(reads && streams(m)))
        };
        let members = imported.into_iter().flat_map(|bindings| &bindings.members);
        if let Some(member) = names.iter().chain(members).find(|n| {
            file.modules
                .iter()
                .any(|m| m.declared == **n && contract_only(m).is_some())
        }) {
            let stream = file
                .modules
                .iter()
                .any(|m| m.declared == *member && streams(m));
            let more = if stream {
                ", and read this stream only on iOS, macOS, Android, Linux, Windows and the web"
            } else {
                ""
            };
            return Err(vec![locate(member, super::name_error(
                "contract-module-kind",
                format!("Use `{member}` from `{name}` as a Contract resource. TypeScript can call only `async` operations{more}."),
                span,
            ))]);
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
        if !compiled {
            if let Some(m) = file
                .modules
                .iter()
                .find(|m| streams(m) && (read(&m.declared) || read(WHOLE)))
            {
                if imported.is_some_and(|b| b.refuse_stream) {
                    let host = if target == Some("macos") {
                        "macOS"
                    } else {
                        "iOS"
                    };
                    let message = format!("To read the stream `{}` from `{name}` in app.ts on {host}, use a device collection or an app without collections.", m.declared);
                    return Err(vec![locate(
                        &m.declared,
                        super::name_error("contract-module-kind", message, span),
                    )]);
                }
                self.sources.imports_module_stream = true;
            }
            if let Some(op) = presses.iter().find(|op| read(op)) {
                return Err(vec![locate(op, needs_press(op, name, "", span))]);
            }
        }
        let all = imported.is_some_and(|bindings| bindings.all);
        // Some host refuses these calls, so a whole-module import brings in only those it reads.
        let unread: BTreeSet<&str> = (declaration.iter())
            .flat_map(|d| {
                let ops = d["operations"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|op| {
                        Some((
                            op["name"].as_str()?,
                            op["slice"].as_str().unwrap_or_default(),
                        ))
                    });
                let streams =
                    d["streams"]
                        .as_object()
                        .into_iter()
                        .flatten()
                        .filter_map(|(k, st)| {
                            let name = st["name"].as_str().unwrap_or(k.as_str());
                            Some((name, st["slice"].as_str().unwrap_or_default()))
                        });
                ops.chain(streams)
                    .filter(move |&(_, slice)| !d["slices"][slice]["targetRefusals"].is_null())
            })
            .map(|(op, _)| op)
            .filter(|op| {
                let group = op.split_once('.').map_or(*op, |(group, _)| group);
                ![WHOLE, group, *op].into_iter().any(read)
            })
            .collect();
        let linked = self.sources.linked_locals.contains(name);
        for module in &mut self.units[unit].file.modules {
            if linked || !name.starts_with("local/") || !module.declared.contains('.') {
                // A whole-module import brings in only what TypeScript can call.
                let callable = linked
                    || module.kind != contract_syntax::ModuleKind::Event
                        && contract_only(module).is_none()
                        && !unread.contains(module.declared.as_str())
                        && (compiled || !presses.contains(module.declared.as_str()));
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

/// The target's refusal of something that TypeScript imports.
pub(super) struct Refused {
    pub(super) package: String,
    /// The operation that the target refuses, or the whole package.
    pub(super) operation: Option<String>,
    /// The file and the start of the one call that the target refuses, for its option.
    pub(super) call: Option<(PathBuf, u32)>,
    pub(super) error: crate::CompileError,
}

/// Whether the packages of `app.ts` are judged by the functions that this target's Contract calls.
pub(super) fn selects_scripts(target: Option<&str>) -> bool {
    matches!(target, Some("linux" | "windows"))
}

/// The refusals of the package `id` on this host, for each operation that its TypeScript
/// `reads` and can call only on other hosts.
fn refused_operations(
    host: &str,
    id: &str,
    used: &ImportedNames,
    whole: bool,
) -> Vec<(&'static str, crate::CompileError)> {
    let reads = |name| used.reads(if whole { WHOLE } else { name });
    let refusal = |name: &'static str, error| {
        let error = used.locate(if whole { WHOLE } else { name }, error);
        vec![(name, error)]
    };
    match id {
        // The desktop hosts only have the plain-text Contract command.
        "@exact/clipboard" if matches!(host, "linux" | "windows") && reads("writeText") => refusal("writeText", super::name_error(
            UNSUPPORTED,
            format!("On {host}, `writeText` from `@exact/clipboard` runs only as a Contract statement. Remove it from the TypeScript import and call it in an action."),
            Span::default(),
        )),
        // The Apple provider starts from the screen that holds the press for TypeScript;
        // native compiled code runs it directly without a press.
        "@exact/media"
            if !used.compiled && matches!(host, "ios" | "macos") && reads("startAudioRecording") =>
        {
            let on = format!("On {host}, ");
            refusal("startAudioRecording", needs_press("startAudioRecording", id, &on, Span::default()))
        }
        "@exact/notifications" if matches!(host, "linux" | "windows") => {
            let calls = ["setAppBadge", "clearAppBadge"];
            let calls = calls.into_iter().filter(|name| reads(name));
            calls.flat_map(|name| refusal(name, super::name_error(
                UNSUPPORTED,
                format!("On {host}, `{name}` from `@exact/notifications` runs only from Contract. Remove it from the TypeScript import and call it in an action."),
                Span::default(),
            ))).collect()
        }
        _ => Vec::new(),
    }
}

fn refused_on<'a>(
    host: &'a str,
    names: &'a BTreeMap<(PathBuf, String), ImportedNames>,
) -> impl Iterator<Item = Refused> + 'a {
    names.iter().flat_map(move |((_, id), used)| {
        let mut found = refused_operations(host, id, used, false);
        if found.is_empty() {
            found = refused_operations(host, id, used, true);
            for (_, error) in &mut found {
                error.message.push_str(
                    " This code uses the whole package as a value. Import the operations it calls by name.",
                );
            }
        }
        found.into_iter().map(|(operation, error)| Refused {
            package: id.clone(),
            operation: Some(operation.to_owned()),
            call: None,
            error,
        })
    })
}

#[cfg(feature = "ts-imports")]
mod page;
#[cfg(feature = "ts-imports")]
mod selection;
#[cfg(not(feature = "ts-imports"))]
pub(super) type Walked = ();

#[derive(Default)]
struct Imports {
    names: BTreeMap<(PathBuf, String), ImportedNames>,
    walked: Vec<Walked>,
    /// What the target refuses unless its Contract calls no function that reads it.
    refused: Vec<Refused>,
}

#[cfg(feature = "ts-imports")]
pub(super) struct Walked {
    file: PathBuf,
    script: Arc<Script>,
    /// Each local import specifier and the file it resolves to.
    local: Vec<(String, PathBuf)>,
}

#[cfg(feature = "ts-imports")]
fn with_program<T>(
    file: &Path,
    text: &str,
    inspect: impl for<'a> FnOnce(&'a oxc_ast::ast::Program<'a>) -> T,
) -> T {
    let source =
        oxc_span::SourceType::from_path(file).unwrap_or_else(|_| oxc_span::SourceType::ts());
    let arena = oxc_allocator::Allocator::default();
    let parsed = oxc_parser::Parser::new(&arena, text, source).parse();
    inspect(arena.alloc(parsed.program))
}

/// Check every literal name that reaches `exact:secrets`, directly or through a local
/// module that forwards it, and refuse the import on a host that cannot load it.
#[cfg(feature = "ts-imports")]
fn secret_refusal(
    module: &Path,
    walked: &[Walked],
    lines: &[String],
    reserved: &exact_js_admit::secrets::Reservations,
    host: Option<&str>,
    (collection, account): (bool, bool),
    actor: bool,
) -> Option<crate::CompileError> {
    use exact_js_admit::secrets::{self, Forwarded, Links};
    // `exact:secrets` is module 0, and the file at `i` is module `i + 1`.
    let numbers: BTreeMap<_, _> = (1..)
        .zip(walked)
        .map(|(number, w)| (w.file.as_path(), number))
        .collect();
    let files: Vec<BTreeMap<String, usize>> = walked
        .iter()
        .map(|w| {
            let rows = w.local.iter();
            rows.filter_map(|(spec, file)| Some((spec.clone(), *numbers.get(file.as_path())?)))
                .collect()
        })
        .collect();
    let mut modules = vec![Forwarded::new(); walked.len() + 1];
    modules[0] = secrets::functions();
    let reaches = |i: usize, modules: &[Forwarded]| {
        let mut local = files[i].values();
        walked[i].script.secrets.is_some() || local.any(|&number| !modules[number].is_empty())
    };
    // Each round but the last finds another name that a module forwards.
    let mut changed = true;
    while changed {
        changed = false;
        for (i, w) in walked.iter().enumerate() {
            if !reaches(i, &modules) {
                continue;
            }
            let links = Links {
                files: &files[i],
                modules: &modules,
            };
            let names = with_program(&w.file, &w.script.text, |p| secrets::forwarded(p, &links));
            for (name, value) in names {
                modules[i + 1].entry(name).or_insert_with(|| {
                    changed = true;
                    value
                });
            }
        }
    }
    let reached = walked.iter().enumerate();
    let reached = reached.filter(|(i, _)| reaches(*i, &modules));
    let calls = reached.flat_map(|(i, w)| {
        let links = Links {
            files: &files[i],
            modules: &modules,
        };
        let calls = with_program(&w.file, &w.script.text, |p| secrets::calls(p, &links));
        calls.into_iter().map(move |(name, at)| (name, (w, at)))
    });
    let site = walked.iter().find_map(|w| Some((w, w.script.secrets?)))?;
    let refuse = |id, message, (w, at): (&Walked, _)| {
        let mut error = super::name_error(id, message, line_span(&w.script.text, at));
        error.file = Some(w.file.clone().into());
        error
    };
    let kept = match reserved.admit(lines, site, calls) {
        Ok(kept) => kept,
        Err(refusal) => return Some(refuse(refusal.id, refusal.message, refusal.at)),
    };
    if module.file_name().is_some_and(|name| name != "app.ts") {
        let message = "`exact build` reads only `app.ts`, so it cannot load `exact:secrets` from \
                       this entry. Rename the entry to `app.ts`.";
        return Some(refuse(
            "contract-module-entry-unsupported",
            message.into(),
            site,
        ));
    }
    let host = host?;
    if matches!(host, "ios" | "macos" | "android") || host == "linux" && actor {
        let store = secrets::secret_store(host, collection);
        let message = secrets::unapplied_policy(store, &kept)?;
        return Some(refuse(UNSUPPORTED, message, site));
    }
    let message = if host == "web" {
        "The web cannot load `exact:secrets`, because every script of a page can read what the page \
         stores. Remove the import. Let your server keep the login in an HttpOnly cookie."
            .into()
    } else if host == "linux" && !account {
        WITHOUT_CLIENT.into()
    } else {
        format!("{host} cannot load `exact:secrets`. Remove the import from this target's entry.")
    };
    Some(refuse(UNSUPPORTED, message, site))
}

/// Linux's refusal of a secret in an app that shares no client, if `walked` imports one.
#[cfg(feature = "ts-imports")]
fn without_client(walked: &[Walked]) -> Option<Refused> {
    let (w, at) = walked.iter().find_map(|w| Some((w, w.script.secrets?)))?;
    Some(Refused {
        package: exact_js_admit::secrets::IMPORT.into(),
        operation: None,
        call: None,
        error: target_error(&w.file, &w.script.text, WITHOUT_CLIENT.into(), at),
    })
}

/// A diagnostic marks one line, so a range that spans lines ends at the first line's end.
#[cfg(feature = "ts-imports")]
pub(crate) fn line_span(text: &str, at: oxc_span::Span) -> Span {
    let before = &text[..at.start as usize];
    let line = before.matches('\n').count() as u32 + 1;
    let col = before.rsplit('\n').next().unwrap_or_default().len() as u32 + 1;
    let marked = &text[at.start as usize..at.end as usize];
    let width = marked.lines().next().unwrap_or_default().len() as u32;
    Span::at(line, col, col + width, 0)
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
    scripts: &mut super::scripts::Scripts,
) -> Result<Imports, Vec<crate::CompileError>> {
    use exact_js_admit::secrets::Reservations;
    let mut names = BTreeMap::<_, ImportedNames>::new();
    let mut exports = BTreeMap::new();
    let mut asked = Vec::new();
    let mut seen = BTreeSet::new();
    let mut secret_lines = Vec::new();
    let mut walked = Vec::<Walked>::new();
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
    let actor = manifest.is_some_and(|m| !m.data_actor().is_empty());
    let android_actor = actor && target == Some("android");
    let mut refused = Vec::new();
    let mut next = vec![module.to_path_buf()];
    scripts.walk();
    while let Some(file) = next.pop() {
        if !seen.insert(file.clone()) || file.components().any(|c| c.as_os_str() == "node_modules")
        {
            continue;
        }
        let Some(script) = scripts.get(&file) else {
            continue;
        };
        let text = &script.text;
        let dir = file.parent().unwrap_or(app);
        let mut own = Exports {
            script: Arc::clone(&script),
            files: Vec::new(),
            packages: Vec::new(),
        };
        let mut refusal = None;
        if let Some(export) = script.grants.as_ref().filter(|_| file == module) {
            secret_lines.clone_from(&export.secrets);
            *grants = crate::grants::FetchGrants::read(export, text);
        }
        if let Some(host) = target {
            let mut options = (script.options.iter()).filter_map(|(rule, present, at)| {
                Some((rule, (rule.refusal)(host, *present)?, *at))
            });
            if selects_scripts(target) {
                refused.extend(options.map(|(rule, message, at)| Refused {
                    package: rule.package.into(),
                    operation: Some(rule.operation.into()),
                    call: Some((file.clone(), at.start)),
                    error: target_error(&file, text, message, at),
                }));
            } else {
                refusal = options.next().map(|(_, message, at)| (message, at));
            }
        }
        if let Some(grants) = grants.as_mut().filter(|_| file == module) {
            grants.exports.clone_from(&script.exports);
        }
        if android_actor {
            if let Some((spec, _, at)) = script
                .imports
                .iter()
                .find(|(s, _, _)| matches!(s.as_str(), "exact:app" | "exact:table"))
            {
                refusal = Some((format!("Android dataActor cannot import {spec}. Remove the import from the TypeScript module or remove dataActor from app.json."), *at));
            }
        }
        if let Some((message, at)) = refusal {
            return Err(vec![target_error(&file, text, message, at)]);
        }
        let mut local = Vec::new();
        for (spec, bindings, at) in &script.imports {
            let site = (file.clone(), line_span(text, *at));
            if matches!(
                spec.as_str(),
                "exact:http" | "exact:fetch" | exact_js_admit::CONVEX_UPLOAD
            ) {
                *grants = None;
            } else if spec.starts_with('.') {
                let Some(target) = ts_file(&lexical(&dir.join(spec))) else {
                    continue;
                };
                local.push((spec.clone(), target.clone()));
                let read = bindings.names.iter().chain(&bindings.members);
                asked.extend(read.map(|name| (target.clone(), name.clone(), Some(site.clone()))));
                if bindings.star {
                    own.files.push(target.clone());
                }
                next.push(target);
            } else if !spec.starts_with("exact:")
                && !spec.starts_with("node:")
                && spec != exact_js_admit::CONVEX
                && spec != exact_js_admit::CONVEX_STORAGE
                && spec != exact_js_admit::CONVEX_COOKIE
            {
                let key = (dir.to_path_buf(), spec.clone());
                if bindings.star {
                    own.packages.push((key.clone(), site.clone()));
                }
                let package = names.entry(key).or_default();
                package
                    .sites
                    .entry(String::new())
                    .or_insert_with(|| site.clone());
                for name in bindings
                    .names
                    .iter()
                    .chain(&bindings.members)
                    .chain(&bindings.types)
                {
                    package
                        .sites
                        .entry(name.clone())
                        .or_insert_with(|| site.clone());
                }
                package.members.extend(bindings.members.iter().cloned());
                package.all |= bindings.all;
                package.names.extend(bindings.names.iter().cloned());
                package.types.extend(bindings.types.iter().cloned());
            }
        }
        exports.insert(file.clone(), own);
        walked.push(Walked {
            file,
            script,
            local,
        });
    }
    if walked.iter().any(|w| w.script.secrets.is_some()) {
        let host = target.or(loader.cx.page_target.as_deref());
        let mut collections = loader.units.iter().flat_map(|u| u.file.collections());
        let collection = collections.clone().next().is_some();
        let account = collections.any(|c| c.partition.is_some());
        if let Some(error) = secret_refusal(
            module,
            &walked,
            &secret_lines,
            &reserved,
            host,
            (collection, account),
            actor,
        ) {
            if error.id != UNSUPPORTED || !selects_scripts(host) {
                return Err(vec![error]);
            }
            refused.push(Refused {
                package: exact_js_admit::secrets::IMPORT.into(),
                operation: None,
                call: None,
                error,
            });
        }
    }
    if exports.values().any(|own| !own.packages.is_empty()) {
        asked.extend(
            loader
                .data_calls()
                .into_iter()
                .map(|name| (module.to_path_buf(), name, None)),
        );
    }
    for (file, name, by) in asked {
        let mut packages = Vec::new();
        if !exported(&exports, &file, &name, &mut BTreeSet::new(), &mut packages) {
            for (key, export) in packages {
                let package = names.entry(key).or_default();
                package
                    .sites
                    .entry(name.clone())
                    .or_insert_with(|| by.clone().unwrap_or(export));
                package.members.insert(name.clone());
            }
        }
    }
    Ok(Imports {
        names,
        walked,
        refused,
    })
}

const UNSUPPORTED: &str = "contract-module-target-unsupported";

#[cfg(feature = "ts-imports")]
const WITHOUT_CLIENT: &str =
    "linux loads `exact:secrets` only in an app with `dataActor`. Remove the import from this \
     target's entry, or name the sources that use the secret in `dataActor` in app.json.";

#[cfg(feature = "ts-imports")]
fn target_error(
    file: &Path,
    text: &str,
    message: String,
    at: oxc_span::Span,
) -> crate::CompileError {
    let mut error = super::name_error(UNSUPPORTED, message, line_span(text, at));
    error.file = Some(file.to_path_buf().into());
    error
}

#[cfg(feature = "ts-imports")]
type PackageExport = ((PathBuf, String), (PathBuf, Span));

/// What a TypeScript file exports by name and through `export *`.
#[cfg(feature = "ts-imports")]
struct Exports {
    script: Arc<Script>,
    files: Vec<PathBuf>,
    packages: Vec<PackageExport>,
}

/// Whether TypeScript or an installed package can export `name` from `file`.
/// If not, and always for [`WHOLE`], `packages` receives each package that `export *` reaches.
#[cfg(feature = "ts-imports")]
fn exported(
    exports: &BTreeMap<PathBuf, Exports>,
    file: &Path,
    name: &str,
    seen: &mut BTreeSet<PathBuf>,
    packages: &mut Vec<PackageExport>,
) -> bool {
    let Some(own) = exports.get(file).filter(|_| seen.insert(file.into())) else {
        return false;
    };
    packages.extend(own.packages.iter().cloned());
    own.script.exports.contains(name)
        || name != WHOLE
            && (own.packages.iter())
                .any(|((_, id), _)| !id.starts_with("local/") && !id.starts_with("@exact/"))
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
) -> Result<Imports, Vec<crate::CompileError>> {
    match std::fs::metadata(module) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Default::default()),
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
/// `.js` or `.mjs` name for the `.ts`, `.tsx` or `.mts` file it is emitted from.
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
    for (emitted, sources) in [
        (".mjs", &[".mts", ".ts", ".tsx"][..]),
        (".js", &[".ts", ".tsx"][..]),
    ] {
        if let Some(stem) = text.strip_suffix(emitted) {
            candidates.extend(sources.iter().map(|end| format!("{stem}{end}")));
        }
    }
    candidates
        .into_iter()
        .map(PathBuf::from)
        .find(|p| p.is_file())
}

/// The member that stands for every name, where code uses a namespace as a value.
pub(super) const WHOLE: &str = "*";

/// Runtime imports are expression and module nodes. TypeScript import types
/// use separate AST nodes, including when nested in a type query.
#[derive(Default)]
pub(super) struct ImportedNames {
    pub(super) all: bool,
    pub(super) names: BTreeSet<String>,
    pub(super) types: BTreeSet<String>,
    /// Names read from a namespace import or requested through `export *`, or [`WHOLE`].
    pub(super) members: BTreeSet<String>,
    /// True when scanned from compiled app code (`app.rs`/`app.c`) rather than `app.ts`.
    pub(super) compiled: bool,
    pub(super) refuse_stream: bool,
    #[cfg(feature = "ts-imports")]
    pub(super) star: bool,
    /// One package can be imported by several files in the same directory.
    pub(super) sites: BTreeMap<String, (PathBuf, Span)>,
}

impl ImportedNames {
    fn locate(&self, name: &str, mut error: crate::CompileError) -> crate::CompileError {
        let group = name.split_once('.').map_or(name, |(group, _)| group);
        if let Some((file, span)) = self
            .sites
            .get(name)
            .or_else(|| self.sites.get(group))
            .or_else(|| self.sites.get(""))
        {
            error.file = Some(file.clone().into());
            error.span = *span;
        }
        error
    }

    /// Whether TypeScript imports this value or reads it from a namespace.
    fn reads(&self, name: &str) -> bool {
        self.names.contains(name) || self.members.contains(name)
    }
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
