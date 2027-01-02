//! Admission and compilation share their loaded sources and import scopes.

use super::platform::Entry;
use super::{File, Loader, Origin, Refused, Sources};
use crate::preflight::{
    check_packages, source_diagnostic, unused_packages, Issues, PackageUse, PreflightDiagnostic,
};
use crate::{CompileError, Manifest, MODULE_TARGETS};
use contract_syntax::{BinOp, Expr, ModuleKind, Node, Span, TemplatePart};
use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::{platform::EntryCalls, read_entry_source, uses::ImportScopes, EntrySource};
use std::path::{Path, PathBuf};

pub(super) type Calls = BTreeMap<String, Span>;

pub(crate) type Loaded = Result<(File, Sources), Vec<CompileError>>;

pub(crate) fn load_admitted(
    cx: &mut crate::cx::CompileCx<'_>,
    path: &Path,
    source: &EntrySource,
    source_root: &Path,
    app: &Path,
    data_module: &Path,
    refused: &mut Refused,
    target: Option<&str>,
    captured: Option<crate::CapturedManifest<'_>>,
) -> Result<Loaded, Vec<PreflightDiagnostic>> {
    #[cfg(test)]
    super::LOADS.with(|loads| loads.set(loads.get() + 1));
    let _phase = contract_syntax::progress::phase("load", || []);
    let EntrySource { key, text } = source;
    if let Some(target) = target {
        cx.page_target = Some(target.to_owned());
    }
    let mut loader = Loader::new(cx, source_root, path, path.to_path_buf(), text, key);
    loader.manifest_root = app;
    loader.sources.admission_root = crate::module_targets::relative_source_root(app, source_root)
        .ok_or_else(|| {
        vec![source_diagnostic(
            super::name_error(
                "contract-use-path",
                "keep the app and its Contract source on the same filesystem path root".into(),
                Default::default(),
            ),
            path,
        )]
    })?;
    let diagnostics = loader.admit_document(
        app,
        key,
        Some(text),
        Some(data_module),
        target,
        Manifest::inspect_captured(app, captured),
        &[],
        true,
        true,
    );
    if has_manifest_refusal(&diagnostics) {
        loader.observe_paths();
        return Err(diagnostics);
    }
    Ok(finish_admission(loader, path, refused))
}

fn has_manifest_refusal(diagnostics: &[PreflightDiagnostic]) -> bool {
    diagnostics.iter().any(|issue| {
        !issue.pointer.is_empty()
            || issue.code.starts_with("manifest-")
            || issue.call_span().is_some()
    })
}

fn finish_admission(mut loader: Loader<'_, '_>, path: &Path, refused: &mut Refused) -> Loaded {
    let edge_errors = std::mem::take(&mut loader.edge_errors);
    *refused = std::mem::take(&mut loader.refused);
    if !edge_errors.is_empty() {
        loader.observe_paths();
        return Err(edge_errors);
    }
    // Preserve partial checking of syntax failures without a package refusal.
    let loaded = loader.finish(
        path,
        if refused.whole {
            Err(Vec::new())
        } else {
            Ok(())
        },
        None,
    );
    loader.observe_paths();
    let later = std::mem::take(&mut loader.refused);
    refused.errors.extend(later.errors);
    refused.hidden.extend(later.hidden);
    refused.whole |= later.whole;
    #[cfg(test)]
    {
        loader.sources.declaration_opens = loader.declaration_files.opens;
    }
    loaded.map(|file| (file, loader.sources))
}

pub(crate) fn preflight_entries(
    app: &Path,
    target: Option<&str>,
) -> Result<(), Vec<PreflightDiagnostic>> {
    with_admitted_entry(app, target, None, |mut loader| {
        // Only a scoped entry can resolve imported image choices and prop defaults.
        if target != Some("android")
            || !loader
                .units
                .iter()
                .any(|u| contract_lower::may_select_svg(&u.file))
        {
            return Ok(());
        }
        // Preflight reads the admitted Contract files only. Leave errors in
        // scoping or normalization to the build, which also loads the design.
        let Ok((mut file, mut scopes)) = loader.scope(false) else {
            return Ok(());
        };
        loader.sources.entry_names = std::mem::take(&mut scopes[0].names);
        let selected = loader.selected_entry(&file);
        if contract_syntax::normalize_merged(&mut file).is_err() {
            return Ok(());
        }
        let mut errors = loader.sources.check_android_snapshots(&mut file);
        if errors.is_empty() {
            if let Some(mut shown) = selected {
                if contract_syntax::normalize_selected(&mut shown).is_err() {
                    return Ok(());
                }
                file = shown;
            }
            errors = check_android_images(&file, loader.app_root, None);
        }
        if errors.is_empty() {
            return Ok(());
        }
        Err(errors
            .into_iter()
            .map(|e| source_diagnostic(loader.sources.resolve(e), &loader.root_given))
            .collect())
    })?
}

// Carried entries supply their retained operations. A declared watch that
// is not carried still participates in the source roster check.
pub(crate) fn preflight_saved(
    root: &Path,
    document: crate::manifest::Inspected,
    target: &str,
    saved: &[PackageUse<'_>],
    carried_watch: bool,
) -> Result<Manifest, Vec<PreflightDiagnostic>> {
    let entry = root.join("app.contract");
    let mut cx = crate::cx::CompileCx::empty();
    let mut loader = Loader::new(&mut cx, root, &entry, entry.clone(), "", &entry);
    let diagnostics = loader.admit_document(
        root,
        &entry,
        None,
        None,
        Some(target),
        document,
        saved,
        false,
        !carried_watch,
    );
    if diagnostics.is_empty() {
        Ok(loader
            .sources
            .manifest
            .expect("admission holds the manifest"))
    } else {
        Err(diagnostics)
    }
}

pub(crate) fn load_snapshot_entry(
    app: &Path,
    kind: &str,
    target: Option<&str>,
) -> Result<(Manifest, Loaded), Vec<PreflightDiagnostic>> {
    load_snapshot_entries(app, Some(kind), target, None)
}

include!("preflight_snapshot.rs");

fn needs_standalone(issues: &mut Issues<'_>, call: &str, package: &str, host: &str, feature: &str) {
    issues.named(
        "contract-module-target-unsupported",
        "/packages",
        package,
        format!("Use {call} from {package} on {host} in a standalone app without {feature}."),
    );
}

impl Loader<'_, '_> {
    pub(super) fn admit_document(
        &mut self,
        app_root: &Path,
        key: &Path,
        src: Option<&str>,
        data_module: Option<&Path>,
        target: Option<&str>,
        document: crate::manifest::Inspected,
        saved: &[PackageUse<'_>],
        capture_watch: bool,
        check_watch: bool,
    ) -> Vec<PreflightDiagnostic> {
        let (manifest, path, mut diagnostics, bytes) = document;
        let inspected = diagnostics.len();
        let mut issues = Issues::new(&path, &mut diagnostics);
        if let Some(target) = target.filter(|target| !MODULE_TARGETS.contains(target)) {
            issues.named(
                "manifest-target-unknown",
                "",
                target,
                format!(
                    "Choose a target from {} instead of `{target}`.",
                    MODULE_TARGETS.join(", ")
                ),
            );
        }
        if let Err(reason) = manifest.admit_data_actor(
            matches!(
                target,
                None | Some("android" | "ios" | "linux" | "macos" | "web")
            ),
            true,
        ) {
            issues.add("contract-module-target-unsupported", "/dataActor", reason);
        }
        if matches!(target, Some("android" | "ios" | "macos"))
            && !manifest.data_actor().is_empty()
            && crate::delivery_file(app_root).exists()
        {
            issues.add(
                "contract-module-target-unsupported",
                "/dataActor",
                "Remove delivery.json or dataActor. Updates cannot change the shared sources or WebSocket transport linked into the app.",
            );
        }
        if let Some(host) =
            target.filter(|h| *h != "ios" && manifest.json.get("controls").is_some())
        {
            issues.add(
                "contract-module-target-unsupported",
                "/controls",
                format!("Remove controls for {host}. Recording controls require a standalone iOS development build."),
            );
        }
        if let Some(host) = target.filter(|host| *host == "tvos") {
            if manifest.json["alternate_icons"]
                .as_array()
                .is_some_and(|sets| !sets.is_empty())
            {
                issues.add(
                    "contract-module-target-unsupported",
                    "/alternate_icons",
                    format!("Remove alternate_icons for {host} or build for iOS or Android."),
                );
            }
        }
        if let Some(host) = target.filter(|_| manifest.frame_health_core()) {
            let minimum = manifest.json["host"]["ios"]["minimumOS"]
                .as_str()
                .and_then(|version| version.split('.').next()?.parse::<u32>().ok());
            if host != "ios" || minimum.is_none_or(|major| major < 18) {
                issues.add(
                    "contract-module-target-unsupported",
                    "/frame_health/mode",
                    format!("Cannot collect frame_health on {host} with this manifest. Set frame_health.mode to \"off\" or build for iOS with host.ios.minimumOS of 18.0 or later."),
                );
            }
        }
        if let (Some("ios"), Some(parts)) = (target, manifest.json["launch"].as_array()) {
            for (index, part) in parts.iter().enumerate() {
                let Some(name) = part.as_str() else { continue };
                issues.named(
                    "contract-module-target-unsupported",
                    format!("/launch/{index}"),
                    name,
                    format!(
                        "iOS cannot run the `{name}` launch module or read `moduleConfig.{name}`. \
                         Move `{name}` from `launch` to `host.macos.launch` in app.json, which iOS does not read."
                    ),
                );
            }
        }
        self.declaration_files.boundary = Some(self.app_root.to_path_buf());
        let app = app_root.join("app.contract");
        let watch = check_watch
            .then(|| manifest.watch().ok().flatten())
            .flatten();
        let watch_path = watch.as_ref().map(|watch| app_root.join(&watch.source));
        let app_roots: Vec<_> = snapshot_roots(&manifest).collect();
        let app_key = app.canonicalize().unwrap_or_else(|_| app.clone());
        let watch_key = watch_path
            .as_ref()
            .map(|path| path.canonicalize().unwrap_or_else(|_| path.clone()));
        let roots = |entry: &Path| {
            let wrist = watch
                .as_ref()
                .filter(|_| watch_key.as_deref() == Some(entry));
            let primary = entry == app_key || (entry == key && wrist.is_none());
            let mut names = if primary {
                app_roots.clone()
            } else {
                Vec::new()
            };
            names.extend(wrist.map(|watch| watch.component.clone()));
            (primary || wrist.is_none(), names)
        };
        let entry_target = |path: &Path| {
            if watch_key.as_deref() == Some(path) {
                Some("watchos")
            } else {
                target
            }
        };
        self.cx.page_target = entry_target(key).map(str::to_owned);
        let calls = src.map_or_else(EntryCalls::default, |src| {
            self.load_for_admission(
                key,
                src,
                roots(key),
                data_module,
                &manifest,
                entry_target(key),
            )
        });
        let mut other_results = Vec::new();
        let mut provider_lookups = self.cx.observed_paths.as_ref().map(|_| Vec::new());
        let mut roster_complete = self.complete();
        let mut by_platform = self.chooses_by_platform();
        self.sources.platform = entry_target(key).filter(|_| by_platform).map(str::to_owned);
        let mut used_elsewhere = self.packages_elsewhere(&calls);
        let mut leaves_out_calls = calls.leaves_out();
        let mut other_entries = Vec::new();
        let mut entry_paths = BTreeSet::new();
        if src.is_some() && watch_key.as_deref() == Some(key) {
            entry_paths.insert(app.clone());
        }
        entry_paths.extend(watch_path.iter().cloned());
        let admitted = src.map_or(app_key.as_path(), |_| key);
        for entry in entry_paths {
            let other_key = entry.canonicalize().unwrap_or_else(|_| entry.clone());
            if other_key == admitted {
                continue;
            }
            match read_entry_source(self.cx, app_root, &entry) {
                Ok(EntrySource {
                    key: other_key,
                    text: src,
                }) => {
                    let previous = std::mem::replace(
                        &mut self.cx.page_target,
                        entry_target(&other_key).map(str::to_owned),
                    );
                    let mut decl_files = std::mem::take(&mut self.declaration_files);
                    let (
                        pkgs,
                        providers,
                        admitted_watch,
                        edge_errors,
                        refused_errors,
                        decl_diags,
                        complete,
                        platform_files,
                        elsewhere,
                    ) = {
                        let preview = self.cx.preview.take();
                        let mut loader =
                            Loader::new(self.cx, app_root, &entry, entry.clone(), &src, &other_key);
                        std::mem::swap(&mut loader.declaration_files, &mut decl_files);
                        let boundary = loader
                            .declaration_files
                            .boundary
                            .replace(app_root.to_path_buf());
                        let calls = loader.load_for_admission(
                            &other_key,
                            &src,
                            roots(&other_key),
                            Some(&app_root.join("app.ts")),
                            &manifest,
                            entry_target(&other_key),
                        );
                        let complete = loader.complete();
                        let platform_files = loader.chooses_by_platform();
                        let elsewhere = loader.packages_elsewhere(&calls);
                        leaves_out_calls |= calls.leaves_out();
                        let borrowed_pkgs = loader.packages(&calls);
                        let providers = crate::module_targets::source_web_providers(
                            app_root,
                            &manifest,
                            &loader.sources,
                            borrowed_pkgs.iter().map(|(index, _)| *index),
                            provider_lookups.as_mut(),
                        );
                        let pkgs: Vec<(
                            usize,
                            String,
                            BTreeMap<String, Option<(PathBuf, Span)>>,
                            Option<crate::preflight::PackageRequirements>,
                        )> = borrowed_pkgs
                            .iter()
                            .map(|(idx, p)| {
                                (
                                    *idx,
                                    p.name.to_owned(),
                                    p.operations
                                        .iter()
                                        .map(|(&name, site)| {
                                            (
                                                name.to_owned(),
                                                site.map(|(file, at)| (file.to_owned(), at)),
                                            )
                                        })
                                        .collect(),
                                    p.metadata.cloned(),
                                )
                            })
                            .collect();
                        let admitted_watch = if capture_watch
                            && watch_path.as_ref() == Some(&loader.root_given)
                            && complete
                        {
                            loader.sources.package_admission =
                                loader.package_records(&borrowed_pkgs, &providers);
                            loader.sources.admission_importer = loader.sources.paths[0]
                                .canonicalize()
                                .ok()
                                .and_then(|path| {
                                    path.parent()?
                                        .strip_prefix(app_root)
                                        .ok()
                                        .map(Path::to_path_buf)
                                })
                                .unwrap_or_default();
                            loader.sources.manifest = Some(manifest.clone());
                            let path = loader.root_given.clone();
                            let loaded = loader.finish(&path, Ok(()), None);
                            let refused = std::mem::take(&mut loader.refused);
                            Some(Box::new(
                                refused.join(loaded).map(|file| (file, loader.sources)),
                            ))
                        } else {
                            None
                        };
                        loader.cx.preview = preview;
                        loader.declaration_files.boundary = boundary;
                        std::mem::swap(&mut loader.declaration_files, &mut decl_files);
                        (
                            pkgs,
                            providers,
                            admitted_watch,
                            loader.edge_errors,
                            loader.refused.errors,
                            loader.declaration_diagnostics,
                            complete,
                            platform_files,
                            elsewhere,
                        )
                    };
                    self.cx.page_target = previous;
                    self.declaration_files = decl_files;
                    roster_complete &= complete;
                    by_platform |= platform_files;
                    used_elsewhere.extend(elsewhere);
                    if let Some(watch_loaded) = admitted_watch {
                        self.sources.admitted_watch = Some(watch_loaded);
                    }
                    self.edge_errors.extend(edge_errors);
                    self.edge_errors.extend(refused_errors);
                    self.declaration_diagnostics.extend(decl_diags);
                    other_results.push((pkgs, providers));
                    other_entries.push((entry, other_key, src));
                }
                Err(mut error) => {
                    roster_complete = false;
                    error.file = Some(entry.into_boxed_path());
                    self.edge_errors.push(error);
                }
            }
        }
        self.check_local_tags(&manifest);
        let mut unused = BTreeSet::new();
        if roster_complete {
            let own = self.packages(&calls);
            let own = own.iter().map(|(_, package)| package.name);
            let others = other_results.iter().flat_map(|(packages, _)| packages);
            let used = own
                .chain(others.map(|(_, name, ..)| name.as_str()))
                .chain(used_elsewhere.iter().map(String::as_str))
                .chain(saved.iter().map(|package| package.name))
                .collect();
            unused = unused_packages(&manifest, &used);
        }
        if by_platform && !unused.is_empty() {
            let listed = unused.clone();
            let (root, path) = (self.app_root, self.root_given.clone());
            let own = src.map(|src| Entry {
                root,
                path: &path,
                key,
                src,
                roots: roots(key),
                data_module,
            });
            let module = app_root.join("app.ts");
            let others = other_entries.iter().map(|(path, key, src)| Entry {
                root: app_root,
                path,
                key,
                src,
                roots: roots(key),
                data_module: Some(&module),
            });
            for entry in own.into_iter().chain(others) {
                self.keep_unused_everywhere(&entry, &manifest, &mut unused);
            }
            used_elsewhere.extend(&listed - &unused);
        }
        self.sources.used_elsewhere = used_elsewhere;
        self.leaves_out_calls = by_platform || leaves_out_calls;
        let own = self.packages(&calls);
        if let Some(host) = target.filter(|host| *host != "web") {
            if self.units.iter().any(|u| !u.file.collections().is_empty()) {
                self.refuse_calls_beside_collection(&own, host, &mut issues);
            }
        }
        // Each loaded interface's web provider is selected once: admission
        // checks its requirements and the package record keeps the same one.
        let own_providers = crate::module_targets::source_web_providers(
            app_root,
            &manifest,
            &self.sources,
            own.iter().map(|(index, _)| *index),
            provider_lookups.as_mut(),
        );
        let admission = self.package_records(&own, &own_providers);
        // The sources of another entry come after those of this one.
        let after = self.units.len() as u32;
        let others: Vec<Vec<(usize, PackageUse<'_>)>> = other_results
            .iter()
            .map(|(pkgs, _)| {
                pkgs.iter()
                    .map(|(idx, name, ops, meta)| {
                        (
                            *idx,
                            PackageUse {
                                name: name.as_str(),
                                metadata: meta.as_ref(),
                                operations: ops
                                    .iter()
                                    .map(|(name, site)| {
                                        (
                                            name.as_str(),
                                            site.as_ref().map(|(file, at)| {
                                                let mut at = *at;
                                                at.source_id += after;
                                                (file.as_path(), at)
                                            }),
                                        )
                                    })
                                    .collect(),
                            },
                        )
                    })
                    .collect()
            })
            .collect();
        // The provider's requirements apply to what the interface reaches
        // wherever web is among the targets the requirements are checked for.
        let targets = crate::preflight::selected_targets(&manifest.json, target);
        let web = targets.is_empty() || targets.contains(&"web");
        let providers: Vec<_> = std::iter::once((&own, &own_providers))
            .chain(
                others
                    .iter()
                    .zip(other_results.iter().map(|(_, provs)| provs)),
            )
            .filter(|_| web)
            .flat_map(|(packages, selected)| {
                packages.iter().filter_map(|(index, package)| {
                    let selected = selected.get(index)?.clone();
                    let requirements = selected.and_then(|provider| provider.requirements());
                    Some((package.name, package.operations.clone(), requirements))
                })
            })
            .collect();
        let mut selected: Vec<_> = own
            .into_iter()
            .chain(others.iter().flat_map(|packages| packages.iter().cloned()))
            .map(|(_, package)| package)
            .collect();
        for (name, operations, provider) in &providers {
            match provider {
                Ok(requirements) => selected.push(PackageUse {
                    name,
                    metadata: Some(requirements),
                    operations: operations.clone(),
                }),
                Err(message) => {
                    let (code, remedy) = message
                        .split_once(": ")
                        .unwrap_or(("bake-implementation-missing", message));
                    issues.named(
                        code,
                        format!("/implementations/{}/web", crate::preflight::segment(name)),
                        name,
                        remedy.to_owned(),
                    );
                }
            }
        }
        // app.json lists a package for every host.
        let elsewhere = self.sources.used_elsewhere.iter();
        selected.extend(elsewhere.map(|name| PackageUse {
            name,
            metadata: None,
            operations: BTreeMap::new(),
        }));
        check_packages(
            app_root,
            &mut issues,
            &manifest,
            target,
            &selected,
            saved,
            &unused,
        );
        issues.diagnostics.append(&mut self.declaration_diagnostics);
        issues.diagnostics.extend(
            self.refused
                .errors
                .iter()
                .chain(&self.edge_errors)
                .cloned()
                .map(|error| source_diagnostic(error, &self.root_given)),
        );
        let mut judged = diagnostics.split_off(inspected);
        if let (None, Some(src)) = (target, src) {
            let entry = Entry {
                root: self.app_root,
                path: &self.root_given.clone(),
                key,
                src,
                roots: roots(key),
                data_module,
            };
            let document = (&manifest, path.as_path(), bytes.as_slice());
            self.keep_refusals_of_hosts(&entry, app_root, document, check_watch, &mut judged);
        }
        diagnostics.append(&mut judged);
        diagnostics.sort_unstable();
        diagnostics.dedup();
        if let (Some(paths), Some(lookups)) = (&mut self.cx.observed_paths, provider_lookups) {
            paths.extend(lookups);
        }
        self.sources.package_admission = admission;
        self.sources.admission_importer = key
            .parent()
            .and_then(|dir| dir.strip_prefix(self.app_root).ok())
            .unwrap_or_else(|| Path::new(""))
            .to_path_buf();
        let mut manifest = manifest;
        if self.cx.preview.is_some() {
            crate::previews::isolate(&mut manifest);
        }
        self.sources.manifest = Some(manifest);
        self.sources.manifest_bytes = bytes;
        diagnostics
    }

    pub(super) fn complete(&self) -> bool {
        self.edge_errors.is_empty()
            && self.refused.errors.is_empty()
            && self.declaration_diagnostics.is_empty()
    }

    pub(super) fn load_for_admission(
        &mut self,
        key: &Path,
        src: &str,
        (primary, names): (bool, Vec<String>),
        data_module: Option<&Path>,
        manifest: &Manifest,
        target: Option<&str>,
    ) -> EntryCalls {
        let clipboard = crate::preflight::lists_package(manifest, "@exact/clipboard");
        self.keep_going = true;
        if let Err(errors) = self.load_root(key, src) {
            self.edge_errors.extend(errors);
        }
        if self.units.is_empty() {
            self.keep_going = false;
            return EntryCalls::default();
        }
        if let Err(errors) = self.prepare_members() {
            self.edge_errors.extend(errors);
        }
        if primary {
            if let Err(errors) = self.link_locals(manifest) {
                self.edge_errors.extend(errors);
            }
        }
        let (mut scripts, mut refused) = (Vec::new(), Vec::new());
        if let Some(module) = data_module.filter(|_| primary) {
            match self.load_data_packages(module, target, Some(manifest)) {
                Ok(found) => (scripts, refused) = found,
                Err(errors) => self.edge_errors.extend(errors),
            }
        }
        let mut compiled = BTreeSet::new();
        if primary {
            match self.load_compiled_packages(target, Some(manifest)) {
                Ok(packages) => compiled = packages,
                Err(errors) => self.edge_errors.extend(errors),
            }
        }
        let mut imports = self.admission_scopes();
        let selected = target.and_then(|target| {
            // Widgets and live activities keep both arms. The watch has its own target.
            let whole = if target == "watchos" {
                BTreeSet::new()
            } else {
                self.reached(imports.as_ref(), false, &names).1
            };
            let scopes = imports
                .as_ref()
                .map_or(&[][..], |(_, scopes)| scopes.as_slice());
            self.selected_components(target, &whole, &manifest.started_actions(), scopes)
        });
        // The whole program needs the declarations of every arm.
        let judged = target.filter(|_| selected.is_none());
        let select_scripts =
            super::data::selects_scripts(target) && selected.is_some() && !scripts.is_empty();
        let (mut written, mut placements) = self.calls(
            &mut imports,
            primary,
            &names,
            clipboard,
            select_scripts,
            judged,
        );
        let mut leaves_out_slots = false;
        #[cfg_attr(not(feature = "ts-imports"), allow(unused_mut))]
        let mut run = selected.map(|mut selected| {
            self.exchange(&mut selected);
            let (run, placed) = self.calls(
                &mut imports,
                primary,
                &names,
                clipboard,
                select_scripts,
                target,
            );
            leaves_out_slots = placed != placements;
            placements = placed;
            self.exchange(&mut selected);
            run
        });
        self.imports = imports;
        #[cfg(feature = "ts-imports")]
        if let Some(run) = run.as_ref().filter(|_| select_scripts) {
            let client = manifest.data_actor();
            self.select_script(
                &scripts,
                &compiled,
                &mut written,
                run,
                &mut refused,
                &client,
            );
        }
        let refused = refused.into_iter().next();
        self.edge_errors
            .extend(refused.map(|refused| refused.error));
        #[cfg(feature = "ts-imports")]
        if target == Some("web") && !scripts.is_empty() {
            self.select_page_script(&scripts, &compiled, &manifest.json, &mut written, &mut run);
        }
        self.keep_going = false;
        let sources = &self.sources;
        for error in &mut self.edge_errors {
            if error.file.is_none() {
                *error = sources.resolve(error.clone());
            }
        }
        for (tag, (name, span)) in placements {
            let Some(view) = self.sources.views.get(&tag).filter(|v| v.declared.slot) else {
                continue;
            };
            for host in crate::preflight::selected_targets(&manifest.json, target) {
                if !matches!(host, "android" | "ios" | "macos") {
                    self.declaration_diagnostics
                        .push(PreflightDiagnostic::unsupported_slot(
                            self.sources.path(span),
                            span,
                            &name,
                            &view.package,
                            host,
                        ));
                }
            }
        }
        EntryCalls {
            written,
            run,
            leaves_out_slots,
        }
    }

    /// The package calls that the entry's components reach, with the declarations of the views and
    /// of the clipboard writer that they use loaded. A `target` judges the images too.
    fn calls(
        &mut self,
        imports: &mut Option<ImportScopes>,
        primary: bool,
        names: &[String],
        clipboard: bool,
        select_scripts: bool,
        target: Option<&str>,
    ) -> (Calls, BTreeMap<String, (String, Span)>) {
        let (roots, reached) = self.reached(imports.as_ref(), primary, names);
        let mut tags = Calls::new();
        let mut placements = BTreeMap::new();
        let functions = std::cell::LazyCell::new(|| {
            let mut bodies = HashMap::new();
            for (unit, source) in self.units.iter().enumerate() {
                for f in &source.file.fns {
                    let key = scoped(imports.as_ref(), unit, super::Kind::Call, &f.name);
                    bodies.insert(key, (unit, &f.body));
                }
            }
            bodies
        });
        for &(unit, index) in &reached {
            let file = &self.units[unit].file;
            let component = &file.components[index];
            for node in Node::walk(&component.view) {
                let Node::Element {
                    tag,
                    positional,
                    children,
                    span,
                    ..
                } = node
                else {
                    continue;
                };
                let view = scoped(imports.as_ref(), unit, super::Kind::Component, tag);
                // `map` has no hyphen, and is the package's view only with its `use`.
                if contract_lower::is_module_tag(tag) || self.sources.views.contains_key(view) {
                    tags.entry(view.to_owned()).or_insert(*span);
                    if !children.is_empty() {
                        placements
                            .entry(view.to_owned())
                            .or_insert_with(|| (tag.clone(), *span));
                    }
                }
                if !primary || tag != "image" {
                    continue;
                }
                let Some(src) = positional.first() else {
                    continue;
                };
                match target {
                    Some("ios")
                        if refused_image_data_url(unit, src, imports.as_ref(), |name| {
                            functions.get(name).copied()
                        }) =>
                    {
                        self.edge_errors.push(super::name_error(
                            "ios-image-data-url",
                            "iOS cannot load this image data URL. For SVG, bind `d` and `fill` on a `path` inside an inline `svg`. For raster images, use a PNG asset.".into(),
                            src.span(),
                        ));
                    }
                    _ => {}
                }
            }
        }
        let before = self.units.len();
        if let Err(errors) = self.load_view_packages(&tags.keys().cloned().collect()) {
            self.edge_errors.extend(errors);
        }
        if self.units.len() != before {
            *imports = self.admission_scopes();
        }
        let (mut calls, writes_clipboard) =
            if clipboard || select_scripts || !self.package_metadata.is_empty() {
                self.operations(imports.as_ref(), &roots, &reached, clipboard, target)
            } else {
                (Calls::new(), false)
            };
        if writes_clipboard {
            let before = self.units.len();
            match self.load_clipboard_writer() {
                Ok(unit) => {
                    if self.units.len() != before {
                        *imports = self.admission_scopes();
                        calls = self
                            .operations(imports.as_ref(), &roots, &reached, false, target)
                            .0;
                    }
                    if let Some((unique, _)) = imports {
                        match unique[unit].get(&(super::Kind::Call, "writeText".into())) {
                            Some(name) => { calls.entry(name.clone()).or_default(); }
                            None => self.edge_errors.push(super::name_error("contract-use-declaration",
                                "The installed clipboard declaration has no `writeText` operation. Restore the SDK declaration.".into(), Default::default())),
                        }
                    }
                }
                Err(errors) => self.edge_errors.extend(errors),
            }
        }
        let linked = self
            .sources
            .views
            .values()
            .filter(|view| self.sources.linked_locals.contains(&view.package))
            .map(|view| (view.tag.clone(), Span::default()));
        for (tag, span) in tags.into_iter().chain(linked) {
            calls.entry(tag).or_insert(span);
        }
        (calls, placements)
    }

    // Match admission's reachable, unshadowed copyText and copyImage calls before allocating plan names.
    pub(super) fn load_implicit_clipboard(&mut self) -> Result<(), Vec<CompileError>> {
        let imports = (self.units.len() > 1)
            .then(|| self.import_scopes())
            .transpose()?;
        let (roots, reached) = self.reached(imports.as_ref(), true, &[]);
        let (_, writes) = self.operations(imports.as_ref(), &roots, &reached, true, None);
        if writes {
            self.load_clipboard_writer()?;
        }
        Ok(())
    }

    /// The built-in command uses the SDK writer even without a named Contract import.
    fn load_clipboard_writer(&mut self) -> Result<usize, Vec<CompileError>> {
        let name = "@exact/clipboard";
        let span = Default::default();
        let resolved = crate::resolve::resolve_within_in(
            self.cx.policy.as_mut(),
            name,
            self.app_root,
            &Origin::App,
            self.app_root,
            &mut self.sources.consulted,
            true,
        )
        .map_err(|(id, message)| vec![super::name_error(id, message, span)])?;
        if !matches!(resolved.origin, Origin::Pinned(_)) {
            return Err(vec![super::name_error("contract-use-declaration",
                "`copyText` and `copyImage` require the SDK clipboard writer. Import the installed package's write operation to use it.".into(), span)]);
        }
        self.load_resolved(
            resolved,
            crate::module_targets::PackageStep::data(name, String::new()),
            "the clipboard writer used by `copyText` and `copyImage`",
            span,
        )
    }

    fn admission_scopes(&mut self) -> Option<ImportScopes> {
        if self.units.len() <= 1 {
            return None;
        }
        match self.import_scopes() {
            Ok(imports) => Some(imports),
            Err(errors) => {
                self.edge_errors.extend(errors);
                None
            }
        }
    }

    // The merged program starts with the first component in source load order.
    pub(super) fn primary_component_unit(&self) -> Option<usize> {
        self.primary_component().map(|(unit, _)| unit)
    }

    fn primary_component(&self) -> Option<(usize, usize)> {
        let first = |file: &File| file.components.iter().position(|c| !c.stores.declared);
        let mut units = self.units.iter().enumerate();
        units.find_map(|(at, unit)| Some((at, first(&unit.file)?)))
    }

    fn reached(
        &self,
        imports: Option<&ImportScopes>,
        primary: bool,
        names: &[String],
    ) -> (BTreeSet<(usize, usize)>, BTreeSet<(usize, usize)>) {
        let components: HashMap<_, _> = self
            .units
            .iter()
            .enumerate()
            .flat_map(|(unit, file)| {
                file.file
                    .components
                    .iter()
                    .enumerate()
                    .map(move |(index, c)| {
                        let key = imports
                            .and_then(|(unique, _)| {
                                unique[unit].get(&(super::Kind::Component, c.name.clone()))
                            })
                            .unwrap_or(&c.name);
                        (key.as_str(), (unit, index))
                    })
            })
            .collect();
        let mut roots: BTreeSet<_> = names
            .iter()
            .filter_map(|name| {
                components
                    .get(scoped(imports, 0, super::Kind::Component, name))
                    .copied()
            })
            .collect();
        if primary {
            roots.extend(self.primary_component());
        }
        let mut pending: Vec<_> = roots.iter().copied().collect();
        let mut reached = BTreeSet::new();
        while let Some((unit, index)) = pending.pop() {
            if !reached.insert((unit, index)) {
                continue;
            }
            let component = &self.units[unit].file.components[index];
            let named = |unit, name: &str| {
                let key = scoped(imports, unit, super::Kind::Component, name);
                components.get(key).copied()
            };
            // The actions and the requests of a store are its owner's.
            pending.extend((component.stores.lines()).filter_map(|used| named(unit, &used.store)));
            for node in Node::walk(&component.view) {
                match node {
                    Node::Use { name, .. } => pending.extend(named(unit, name)),
                    // An outlet draws the pages of the entry's routes.
                    Node::Element { tag, .. } if tag == "outlet" => pending.extend(
                        (self.units[0].file.routes.iter())
                            .flat_map(|routes| routes.components())
                            .filter_map(|(name, _)| named(0, name)),
                    ),
                    _ => {}
                }
            }
        }
        (roots, reached)
    }

    fn operations(
        &mut self,
        imports: Option<&ImportScopes>,
        roots: &BTreeSet<(usize, usize)>,
        reached: &BTreeSet<(usize, usize)>,
        clipboard: bool,
        target: Option<&str>,
    ) -> (Calls, bool) {
        let mut writes_clipboard = false;
        let mut calls = Calls::new();
        let Some(entry) = self.units.first_mut() else {
            return (calls, false);
        };
        let mut routing = File {
            routes: entry.file.routes.take(),
            ..File::default()
        };
        let source = |unit, (name, span): (String, Span)| {
            let key = scoped(imports, unit, super::Kind::Call, &name);
            (key.to_owned(), span)
        };
        first(
            &mut calls,
            contract_syntax::scope::source_sites(&mut routing)
                .into_iter()
                .map(|site| source(0, site)),
        );
        entry.file.routes = routing.routes;
        let events: BTreeSet<_> = self
            .units
            .iter()
            .enumerate()
            .flat_map(|(unit, loaded)| {
                loaded
                    .file
                    .modules
                    .iter()
                    .filter(|m| m.kind == contract_syntax::ModuleKind::Event)
                    .map(move |m| scoped(imports, unit, super::Kind::Call, &m.name).to_owned())
            })
            .collect();
        let writers = ["copyText", exact_core_plan::COPY_IMAGE];
        let clipboard_aliases: BTreeSet<_> = (0..self.units.len())
            .filter(|_| clipboard)
            .flat_map(|unit| writers.map(|name| (unit, name)))
            .filter(|&(unit, name)| self.names_module(unit, name))
            .collect();
        for &(unit, index) in reached {
            let loaded = &mut self.units[unit];
            let component = &mut loaded.file.components[index];
            let mut names = |unit: usize, component: &mut contract_syntax::Component| {
                let shadowed = writers.map(|writer| {
                    clipboard_aliases.contains(&(unit, writer))
                        || component.actions.iter().any(|a| a.name == writer)
                });
                contract_syntax::scope::component_source_sites(component, |name| {
                    let writer = writers.iter().position(|&writer| writer == name);
                    writes_clipboard |= clipboard && writer.is_some_and(|i| !shadowed[i]);
                })
                .into_iter()
                .map(move |site| source(unit, site))
            };
            first(&mut calls, names(unit, component));
            // These attributes call a package without a send or resource declaration.
            for node in Node::walk(&component.view) {
                let Node::Element { tag, attrs, .. } = node else {
                    continue;
                };
                let attribute = match tag.as_str() {
                    "canvas" => "surface",
                    // Other hosts refuse the attribute itself before they need a provider.
                    "iframe" if matches!(target, None | Some("macos")) => "fetch",
                    _ => continue,
                };
                for attr in attrs.iter().filter(|a| a.name == attribute) {
                    if let Expr::Call(name, _, span) = &attr.value {
                        let name = scoped(imports, unit, super::Kind::Call, name);
                        if tag == "iframe" || name == exact_plan_analysis::surface_record::SHADER {
                            calls.entry(name.to_owned()).or_insert(*span);
                        }
                    }
                }
            }
            if roots.contains(&(unit, index)) && !events.is_empty() {
                first(
                    &mut calls,
                    crate::module_events::outer_attributes(component)
                        .map(|attr| {
                            let name = scoped(imports, unit, super::Kind::Call, &attr.name);
                            (name, attr.span)
                        })
                        .filter(|(name, _)| events.contains(*name))
                        .map(|(name, span)| (name.to_owned(), span)),
                );
            }
            let members: Vec<_> = loaded
                .parts
                .iter()
                .filter(|part| part.component == index)
                .map(|part| part.unit)
                .collect();
            for member in members {
                if let Some(component) = &mut self.units[member].file.members {
                    first(&mut calls, names(member, component));
                }
            }
        }
        (calls, writes_clipboard)
    }

    fn package_records(
        &self,
        packages: &[(usize, PackageUse<'_>)],
        providers: &BTreeMap<usize, Result<crate::module_targets::WebProvider, String>>,
    ) -> Vec<crate::module_targets::SavedPackage> {
        let mut packages: Vec<_> = packages.iter().collect();
        packages.sort_by_key(|(index, _)| *index);
        packages
            .into_iter()
            .map(|(index, package)| crate::module_targets::SavedPackage {
                name: package.name.to_owned(),
                digest: self.sources.digests[*index].clone(),
                operations: package
                    .operations
                    .keys()
                    .map(|name| (*name).to_owned())
                    .collect(),
                events: self.units[*index]
                    .file
                    .modules
                    .iter()
                    .filter(|module| {
                        module.kind == contract_syntax::ModuleKind::Event
                            && package.operations.contains_key(module.declared.as_str())
                    })
                    .map(|module| (module.package.clone(), module.declared.clone()))
                    .collect(),
                path: self.package_path(*index),
                implementations: self
                    .sources
                    .endorsed
                    .get(index)
                    .into_iter()
                    .flatten()
                    .map(|implementation| {
                        (
                            implementation.subpath.clone(),
                            implementation.digest.clone(),
                        )
                    })
                    .collect(),
                web_provider: providers
                    .get(index)
                    .and_then(|provider| provider.as_ref().ok())
                    .map(crate::module_targets::WebProvider::identity),
                selected_provider: providers.get(index).cloned(),
                owner: self.units[*index]
                    .file
                    .modules
                    .iter()
                    .find_map(|module| crate::module_targets::operation_owner(&module.substitute)),
            })
            .collect()
    }

    fn check_local_tags(&mut self, manifest: &Manifest) {
        let Some((_, scopes)) = &self.imports else {
            return;
        };
        if !self
            .sources
            .views
            .values()
            .any(|v| v.package.starts_with("local/"))
        {
            return;
        }
        let legacy = crate::native::roster(manifest).unwrap_or_default();
        for (unit, scope) in self.units.iter().zip(scopes) {
            for (tag, span) in contract_lower::module_tags(&unit.file) {
                let binding = scope.names.get(&(super::Kind::Component, tag.clone()));
                let bound = binding.unwrap_or(&tag);
                if self
                    .sources
                    .views
                    .get(bound)
                    .is_some_and(|v| v.package.starts_with("local/"))
                {
                    let why = if binding.is_none() {
                        format!("`{tag}` is a generated tag. Import the view by its declared name.")
                    } else if legacy.contains(&tag)
                        || (tag != *bound && self.sources.views.contains_key(&tag))
                    {
                        format!("`{tag}` already names another view. Rename the import with `as`.")
                    } else {
                        continue;
                    };
                    self.edge_errors
                        .push(self.sources.resolve(super::name_error(
                            "contract-use-view-tag",
                            why,
                            span,
                        )));
                }
            }
        }
    }

    /// Check the providers linked by the collection's own engine.
    fn refuse_calls_beside_collection(
        &self,
        own: &[(usize, PackageUse<'_>)],
        host: &str,
        issues: &mut Issues<'_>,
    ) {
        use exact_module_schema::local;
        for (index, reader) in own {
            for m in &self.units[*index].file.modules {
                let name = m.declared.as_str();
                let Some(slice) = local::request_slice(&m.request) else {
                    continue;
                };
                let linked = local::links_call(reader.name, slice, name, host);
                let refused = reader.metadata.is_some_and(|m| m.refuses(slice, host));
                if m.kind == ModuleKind::Surface
                    || !crate::answers_in_tests(reader.name, name, &m.request)
                    || !reader.operations.contains_key(name)
                    || refused
                    || linked
                        && (host == "linux" || local::runs_beside_collection(reader.name, host))
                    || crate::module_targets::call_refusal(reader.name, name, host).is_some()
                    // The other hosts hear a click only in an app without a collection.
                    || (host, reader.name, name)
                        == ("linux", local::NOTIFICATIONS, local::NOTIFICATION_CLICK)
                {
                    continue;
                }
                let message = match (host, reader.name, name) {
                    ("macos", local::NOTIFICATIONS, local::NOTIFICATION_CLICK) =>
                        "Remove notificationclick from the macOS collection app. Pass tapUrl to scheduleLocal to open a route in a local collection.".to_owned(),
                    ("macos", local::NOTIFICATIONS, local::NOTIFICATION_SHOW) =>
                        "Remove notificationshow from the macOS collection app or use a standalone app without collections.".to_owned(),
                    ("ios", local::NOTIFICATIONS, local::PUSH_MESSAGE) =>
                        "An iOS collection cannot track HTTP requests from pushmessage before a window opens. Remove pushmessage or use a standalone iOS app with one window.".to_owned(),
                    _ if linked => {
                        needs_standalone(issues, name, reader.name, host, "collections");
                        continue;
                    }
                    _ => format!("Remove {name} from {} for `{host}` or choose a supported target. Contract cannot call it on {host}.", reader.name),
                };
                issues.named(
                    "contract-module-target-unsupported",
                    "/packages",
                    reader.name,
                    message,
                );
            }
        }
    }

    pub(super) fn called_packages<'a>(&'a self, calls: &Calls) -> Vec<(usize, PackageUse<'a>)> {
        self.package_metadata
            .iter()
            .filter_map(|(&index, metadata)| {
                let name = match &self.sources.origins[index] {
                    Origin::Pinned(name) | Origin::Package { name, .. } => name,
                    _ => return None,
                };
                let place = |at: &Span| {
                    let unit = self
                        .units
                        .get(at.source_id as usize)
                        .filter(|_| at.line != 0)?;
                    let written = unit.file.names.sources.get(at).unwrap_or(at);
                    Some((self.sources.path(*at), *written))
                };
                let mut operations: BTreeMap<_, _> = self.units[index]
                    .file
                    .modules
                    .iter()
                    .filter_map(|m| {
                        let site = self.imports.as_ref().and_then(|(unique, _)| {
                            let key = unique[index].get(&(super::Kind::Call, m.name.clone()))?;
                            calls.get(key)
                        });
                        if !m.imported && site.is_none() {
                            return None;
                        }
                        Some((m.declared.as_str(), site.and_then(place)))
                    })
                    .collect();
                if let Some((unique, _)) = &self.imports {
                    operations.extend(unique[index].iter().filter_map(
                        |((kind, declared), tag)| {
                            let site = calls.get(tag).filter(|_| {
                                *kind == super::Kind::Component
                                    && crate::preflight::admits_source(name, "views", declared)
                            })?;
                            Some((declared.as_str(), place(site)))
                        },
                    ));
                }
                Some((
                    index,
                    PackageUse {
                        name,
                        metadata: metadata.as_ref(),
                        operations,
                    },
                ))
            })
            .collect()
    }
}

/// Keep the first place of each call.
fn first(calls: &mut Calls, sites: impl IntoIterator<Item = (String, Span)>) {
    for (name, span) in sites {
        calls.entry(name).or_insert(span);
    }
}

fn scoped<'a>(
    imports: Option<&'a ImportScopes>,
    unit: usize,
    kind: super::Kind,
    name: &'a str,
) -> &'a str {
    imports
        .and_then(|(_, scopes)| scopes[unit].names.get(&(kind, name.to_owned())))
        .map_or(name, String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read_source;
    use std::time::Instant;

    #[test]
    fn published_builds_open_only_each_named_declaration() {
        let sdk = crate::root::sdk_root();
        for (fixture, expected) in [
            ("apps/hello", 0),
            ("contract/cli/tests/fixtures/preflight", 3),
        ] {
            let path = sdk.join(fixture).join("app.contract");
            let start = Instant::now();
            let built =
                crate::compile_path_for_build(&path, contract_lower::Profile::Web, Some("ios"))
                    .unwrap();
            let (_, map) = built.compiled.0.unwrap();
            let (_, sources) = map.as_ref().unwrap().parts();
            assert_eq!(sources.declaration_opens, expected);
            println!(
                "{fixture}: {expected} declaration opens, {:?}",
                start.elapsed()
            );
        }
    }

    #[test]
    fn admitting_named_declarations_refuses_a_seeded_extra_open() {
        const IMPORTS: [(&str, &str); 8] = [
            ("readText", "clipboard"),
            ("startAudioRecording", "media"),
            ("getInfo", "device"),
            ("dismiss", "keyboard"),
            ("pickMedia", "photos"),
            ("authenticate", "local-auth"),
            ("scheduleLocal", "notifications"),
            ("deletePartition", "webview"),
        ];
        let root = crate::root::sdk_root()
            .join("apps/hello")
            .canonicalize()
            .unwrap();
        let path = root.join("app.contract");
        let hello = read_source(&path).unwrap();
        let bound = |opens, named| (opens <= named).then_some(()).ok_or((opens, named));
        for named in [0, 1, 8] {
            let mut source = String::new();
            for (operation, package) in &IMPORTS[..named] {
                source.push_str(&format!("use {operation} from \"@exact/{package}\"\n"));
            }
            source.push_str(&hello);
            let start = Instant::now();
            let mut cx = crate::cx::CompileCx::empty();
            let mut loader = Loader::new(&mut cx, &root, &path, path.clone(), &source, &path);
            assert_eq!(
                loader
                    .admit_document(
                        &root,
                        &path,
                        Some(&source),
                        Some(&root.join("app.ts")),
                        Some("ios"),
                        Manifest::inspect(&root),
                        &[],
                        false,
                        true
                    )
                    .len(),
                named
            );
            let opens = loader.declaration_files.opens;
            assert_eq!(opens, named);
            assert!(bound(opens, named).is_ok());
            println!("{named} names, {opens} opens, {:?}", start.elapsed());
            let registry = crate::resolve::pinned_declarations();
            loader
                .declaration_files
                .read_at(&registry, &registry.join("background.json"))
                .unwrap();
            assert_eq!(
                bound(loader.declaration_files.opens, named),
                Err((named + 1, named))
            );
        }
    }
}
