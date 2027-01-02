//! `use … by platform`: the target's own sibling of the named file is loaded in its
//! place, and answers to the declarations of the named file (LLP 1091). Admission also
//! leaves out what a condition on `page.platform` never runs (LLP 1258.003 D4).

use super::helpers::declarations;
use super::preflight::Calls;
use super::{described, name_error, use_error, Loader};
use crate::preflight::{selected_targets, PackageUse};
use crate::resolve::{resolve_reading_in, Origin, Refusal, ResolveInputs, Resolved, Unreadable};
use crate::{CompileError, Manifest, PreflightDiagnostic, RelatedLocation, MODULE_TARGETS};
use contract_syntax::ast::vnext::{RefinementKind, RefinementTarget};
use contract_syntax::members::{splice, Splice};
use contract_syntax::scope::Kind;
use contract_syntax::{Component, File, Node, Span, TypeExpr, UseDecl, UseName};
use std::collections::BTreeSet;
use std::path::Path;

/// The file a `use` line loads.
pub(super) struct Selected {
    pub(super) resolved: Resolved,
    /// The specifier that names it from the importing file.
    pub(super) specifier: String,
    /// The file the line names, when the target's sibling replaces it.
    pub(super) interface: Option<Resolved>,
}

/// One entry of the app, as admission loads it.
pub(super) struct Entry<'e> {
    pub(super) root: &'e Path,
    pub(super) path: &'e Path,
    pub(super) key: &'e Path,
    pub(super) src: &'e str,
    pub(super) roots: (bool, Vec<String>),
    pub(super) data_module: Option<&'e Path>,
}

/// The components of a file, and its members block.
pub(super) type Declared = (Vec<Component>, Option<Component>);

/// The package calls that the components of an entry reach.
#[derive(Default)]
pub(super) struct EntryCalls {
    /// Every arm's.
    pub(super) written: Calls,
    /// Those that the target runs, if conditions on its platform leave out an arm (LLP 1258.003
    /// D4).
    pub(super) run: Option<Calls>,
    pub(super) leaves_out_slots: bool,
}

impl EntryCalls {
    /// Whether the target never runs a call that is written.
    pub(super) fn leaves_out(&self) -> bool {
        let left = |run: &Calls| self.written.keys().any(|call| !run.contains_key(call));
        self.leaves_out_slots || self.run.as_ref().is_some_and(left)
    }
}

impl Loader<'_, '_> {
    pub(super) fn chooses_by_platform(&self) -> bool {
        let mut uses = self.units.iter().flat_map(|unit| &unit.file.uses);
        uses.any(|u| u.by_platform)
    }

    /// `file` with only what the target shows and runs, if that leaves out something.
    pub(super) fn selected_entry(&self, file: &File) -> Option<File> {
        // A session without a host or a target answers `exactPage().platform` as the web.
        let hostless = self.cx.hostless.then_some("web");
        let target = self.cx.page_target.as_deref().or(hostless)?;
        let manifest = self.sources.manifest.as_ref();
        let started = manifest.map_or_else(Vec::new, |m| m.started_actions());
        let known = &exact_plan::page::PLATFORMS;
        let mut selected = contract_syntax::select_platform(file, target, known, &started)?;
        // A desktop links a provider for each source of the plan, read or not.
        if super::data::selects_scripts(Some(target)) {
            contract_syntax::inline::drop_unread_pages(&mut selected);
        }
        Some(selected)
    }

    /// Remove from `unused` each package that `entry` uses on another target. Only
    /// sources are loaded. If the files of a target do not load, what they use is
    /// unknown, so no package stays: the check of that target reports the error.
    pub(super) fn keep_unused_everywhere(
        &mut self,
        entry: &Entry<'_>,
        manifest: &Manifest,
        unused: &mut BTreeSet<String>,
    ) {
        let target = self.cx.page_target.take();
        let named = std::iter::once(None);
        for other in named.chain(MODULE_TARGETS.iter().copied().map(Some)) {
            if unused.is_empty() {
                break;
            }
            if other == target.as_deref() {
                continue;
            }
            self.cx.page_target = other.map(str::to_owned);
            let mut files = std::mem::take(&mut self.declaration_files);
            let path = entry.path.to_path_buf();
            let mut loader =
                Loader::new(self.cx, entry.root, entry.path, path, entry.src, entry.key);
            let boundary = files.boundary.replace(entry.root.to_path_buf());
            loader.manifest_root = self.manifest_root;
            loader.declaration_files = files;
            // Refusals of the target itself do not change what its files use.
            let calls = loader.load_for_admission(
                entry.key,
                entry.src,
                entry.roots.clone(),
                entry.data_module,
                manifest,
                None,
            );
            if loader.complete() {
                for (_, package) in loader.packages(&calls) {
                    unused.remove(package.name);
                }
            } else {
                unused.clear();
            }
            loader.observe_paths();
            files = std::mem::take(&mut loader.declaration_files);
            files.boundary = boundary;
            self.declaration_files = files;
        }
        self.cx.page_target = target;
    }

    /// Without a target, the packages are judged for each host that app.json lists, with every arm
    /// of a condition on the platform. If one of these hosts never runs a call, give the refusals as
    /// the hosts have them (LLP 1258.003 D4). A host that refuses a call for another reason first
    /// can be silent about what the call needs, so the others stay as they are.
    pub(super) fn keep_refusals_of_hosts(
        &mut self,
        entry: &Entry<'_>,
        app: &Path,
        (manifest, path, bytes): (&Manifest, &Path, &[u8]),
        check_watch: bool,
        diagnostics: &mut Vec<PreflightDiagnostic>,
    ) {
        let of_manifest = |issue: &PreflightDiagnostic| {
            !issue.pointer.is_empty()
                || issue.code == "contract-module-target-unsupported" && issue.call_span().is_some()
        };
        let hosts = selected_targets(&manifest.json, None);
        if hosts.is_empty() || !diagnostics.iter().any(of_manifest) {
            return;
        }
        let (mut refused, mut leaves_out_calls) = (Vec::new(), false);
        for host in hosts {
            self.cx.page_target = Some(host.to_owned());
            let file = entry.path.to_path_buf();
            let mut loader =
                Loader::new(self.cx, entry.root, entry.path, file, entry.src, entry.key);
            loader.manifest_root = self.manifest_root;
            let found = loader.admit_document(
                app,
                entry.key,
                Some(entry.src),
                entry.data_module,
                Some(host),
                (manifest.clone(), path.into(), Vec::new(), bytes.into()),
                &[],
                false,
                check_watch,
            );
            leaves_out_calls |= loader.leaves_out_calls;
            loader.observe_paths();
            refused.extend(found);
        }
        self.cx.page_target = None;
        if !leaves_out_calls {
            return;
        }
        refused.retain(|issue| {
            // A page refuses a package at its import, in place of app.json.
            let same = |other: &PreflightDiagnostic| {
                (&issue.code, &issue.name) == (&other.code, &other.name)
                    && (issue.call_span().is_some() || issue.pointer == other.pointer)
            };
            of_manifest(issue) && diagnostics.iter().any(same)
        });
        diagnostics.retain(|issue| !of_manifest(issue));
        diagnostics.append(&mut refused);
    }

    /// The components and the members blocks of each file with only what `target` shows and runs, if
    /// a condition on its platform leaves out something (LLP 1258.003 D4). Those in `whole` stay as
    /// they are, and app.json runs the `started` actions.
    pub(super) fn selected_components(
        &self,
        target: &str,
        whole: &BTreeSet<(usize, usize)>,
        started: &[&str],
        scopes: &[contract_syntax::scope::Scope],
    ) -> Option<Vec<Declared>> {
        let known = &exact_plan::page::PLATFORMS;
        let files: Vec<_> = self.units.iter().map(|unit| &unit.file).collect();
        if !contract_syntax::compares_platform(&files, target, known) {
            return None;
        }
        let mut files: Vec<_> = files.into_iter().cloned().collect();
        let parts: Vec<_> = (self.units.iter().enumerate())
            .flat_map(|(host, unit)| unit.parts.iter().map(move |part| (host, part)))
            .collect();
        for (host, part) in &parts {
            if let Some(block) = files[part.unit].members.clone() {
                let owner = &mut files[*host].components[part.component];
                splice(owner, Splice::after(owner), block);
            }
        }
        if !contract_syntax::select_platform_scoped(&mut files, target, known, started, scopes) {
            return None;
        }
        // Each block calls by the names of its own file.
        for (host, part) in parts {
            let owner = &mut files[host].components[part.component];
            let within = |span: Span| span.source_id as usize == part.unit;
            owner.resources.retain(|resource| !within(resource.span));
            let actions = owner.actions.extract_if(.., |a| within(a.span)).collect();
            let provides = owner.provides.extract_if(.., |b| within(b.span)).collect();
            if let Some(members) = &mut files[part.unit].members {
                members.actions = actions;
                members.provides = provides;
            }
        }
        for &(unit, index) in whole {
            let written = &self.units[unit];
            files[unit].components[index] = written.file.components[index].clone();
            for part in written.parts.iter().filter(|p| p.component == index) {
                files[part.unit].members = self.units[part.unit].file.members.clone();
            }
        }
        let declared = files
            .into_iter()
            .map(|file| (file.components, file.members));
        Some(declared.collect())
    }

    pub(super) fn exchange(&mut self, declared: &mut [Declared]) {
        for (unit, (components, members)) in self.units.iter_mut().zip(declared) {
            std::mem::swap(&mut unit.file.components, components);
            std::mem::swap(&mut unit.file.members, members);
        }
    }

    /// The packages of the target's program, without those that only arms of other platforms call.
    pub(super) fn packages<'a>(&'a self, calls: &EntryCalls) -> Vec<(usize, PackageUse<'a>)> {
        let written = self.called_packages(&calls.written);
        let Some(run) = &calls.run else {
            return written;
        };
        let run = self.called_packages(run).into_iter().zip(written);
        let run = run.filter(|((_, run), (_, written))| {
            !run.operations.is_empty() || written.operations.is_empty()
        });
        run.map(|(run, _)| run).collect()
    }

    /// The packages that only arms of other platforms use.
    pub(super) fn packages_elsewhere(&self, calls: &EntryCalls) -> BTreeSet<String> {
        if calls.run.is_none() {
            return BTreeSet::new();
        }
        let run = self.packages(calls);
        let run: BTreeSet<_> = run.iter().map(|(index, _)| *index).collect();
        let written = self.called_packages(&calls.written).into_iter();
        let elsewhere = written.filter(|(index, _)| !run.contains(index));
        elsewhere
            .map(|(_, package)| package.name.to_owned())
            .collect()
    }

    fn resolve_line(
        &mut self,
        spec: &str,
        dir: &Path,
        from: &Origin,
        unreadable: &mut Option<Unreadable>,
    ) -> Result<Resolved, Refusal> {
        let bounded = self.declaration_files.boundary.is_some();
        let key = (dir.to_path_buf(), spec.to_owned(), from.clone(), bounded);
        if let Some(resolved) = self.resolved_uses.get(&key) {
            return Ok(resolved.clone());
        }
        #[cfg(test)]
        {
            self.sources.resolve_misses += 1;
        }
        let resolved = resolve_reading_in(
            ResolveInputs {
                policy: self.cx.policy.as_mut(),
                contract_overlays: Some(&self.cx.contract_overlays),
            },
            spec,
            dir,
            from,
            self.app_root,
            &mut self.sources.consulted,
            bounded,
            unreadable,
        )?;
        self.resolved_uses.insert(key, resolved.clone());
        Ok(resolved)
    }

    /// Resolve the file `u` names, then its sibling for this target. Only a
    /// sibling that does not exist leaves the named file selected.
    pub(super) fn select(
        &mut self,
        u: &UseDecl,
        dir: &Path,
        from: &Origin,
    ) -> Result<Selected, Vec<CompileError>> {
        let mut unreadable = None;
        let refuse = |loader: &Self, (id, message): Refusal, unreadable| {
            let error = use_error(id, format!("{}: {message}", described(u)), u);
            loader.reference_error(error, from, unreadable)
        };
        let named = match self.resolve_line(&u.path, dir, from, &mut unreadable) {
            Ok(resolved) => resolved,
            Err(refusal) => return Err(refuse(self, refusal, unreadable)),
        };
        let target = self.cx.page_target.as_deref();
        let sibling = target
            .filter(|target| u.by_platform && MODULE_TARGETS.contains(target))
            .zip(u.path.strip_suffix(".contract"))
            .map(|(target, stem)| format!("{stem}.{target}.contract"));
        let Some(sibling) = sibling else {
            return Ok(Selected {
                resolved: named,
                specifier: u.path.clone(),
                interface: None,
            });
        };
        match self.resolve_line(&sibling, dir, from, &mut unreadable) {
            Ok(resolved) => Ok(Selected {
                resolved,
                specifier: sibling,
                interface: Some(named),
            }),
            Err(("contract-use-unreadable", _))
                if crate::cx::missing_file_key(&dir.join(&sibling)).is_some() =>
            {
                Ok(Selected {
                    resolved: named,
                    specifier: u.path.clone(),
                    interface: None,
                })
            }
            Err(refusal) => Err(refuse(self, refusal, unreadable)),
        }
    }

    /// Refuse a `by platform` line of unit `index` whose selected unit `used` a
    /// caller of the named file could not use alike. The named file's own `use`
    /// lines are not loaded.
    pub(super) fn check_selected(
        &mut self,
        u: &UseDecl,
        index: usize,
        used: usize,
        interface: Option<Resolved>,
    ) -> Result<(), Vec<CompileError>> {
        let Some(interface) = interface else {
            return Ok(());
        };
        // A file that did not parse whole already has its refusals.
        if !self.refused.errors.is_empty() {
            return Ok(());
        }
        let expected = &self.parse_interface(u, &interface)?;
        let actual = &self.units[used].file;
        let shown = self.shown(used);
        let mut errors = Vec::new();
        for name in &u.names {
            let of = |file: &File| file.components.iter().position(|c| c.name == name.name);
            let of_name = |d: &(Kind, &str)| d.1 == name.name;
            let mut wanted = declarations(expected).filter(of_name).peekable();
            if wanted.peek().is_none() {
                errors.push(name_error(
                    "contract-use-interface",
                    format!(
                        "`by platform` needs `{}` to declare every name of the line, and it declares no `{}`: declare it there, or `use` it from the file that does",
                        u.path, name.name
                    ),
                    name.span,
                ));
                continue;
            }
            let caller = &self.units[index].file;
            let called = |prop: Option<&str>| call_site(caller, UseName::local(name), prop);
            let mut refuse = |message: String, at: Option<Span>, declared: Span| {
                let at = at.unwrap_or(name.span);
                let mut error = name_error("contract-use-interface", message, at);
                error.related = Box::new([RelatedLocation {
                    span: declared,
                    file: None,
                    note: format!("the `{}` this target selects", name.name),
                }]);
                errors.push(error);
            };
            for (kind, _) in wanted.filter(|(kind, _)| *kind != Kind::Component) {
                let want = signature(expected, kind, &name.name);
                if !declarations(actual).any(|d| d == (kind, &name.name)) {
                    // A signature starts with the word that declares it.
                    let what = want.as_ref().and_then(|(text, _)| text.split(' ').next());
                    let message = format!(
                        "`{shown}` declares no {} `{}`, which `{}` does: declare it in both files",
                        what.unwrap_or(kind.what()),
                        name.name,
                        u.path
                    );
                    refuse(message, None, Span::at(1, 1, 1, used as u32));
                    continue;
                }
                let have = signature(actual, kind, &name.name);
                if let (Some((want, _)), Some((have, at))) = (want, have) {
                    if want != have {
                        let message = format!(
                            "`{shown}` declares `{have}`, and `{}` declares `{want}`: both need the same parameters, result, fields or values",
                            u.path
                        );
                        refuse(message, None, at);
                    }
                }
            }
            let Some(want) = of(expected) else { continue };
            let Some(have) = of(actual) else {
                let message = format!(
                    "`{shown}` declares no component `{}`, which `{}` does: declare it with the same props and slot",
                    name.name, u.path
                );
                refuse(message, called(None), Span::at(1, 1, 1, used as u32));
                continue;
            };
            let have = (actual, &actual.components[have]);
            for (message, prop, declared) in
                differences((expected, &expected.components[want]), have)
            {
                let message = format!(
                    "`{}` in `{shown}` {message}: match the props, callbacks and slot that `{}` declares",
                    name.name, u.path
                );
                refuse(message, called(prop.as_deref()), declared);
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    fn parse_interface(
        &mut self,
        u: &UseDecl,
        interface: &Resolved,
    ) -> Result<File, Vec<CompileError>> {
        let refuse = |id: &str, message: String| {
            vec![use_error(id, format!("{}: {message}", described(u)), u)]
        };
        let text = match self.cx.held_contract_text(&interface.key) {
            Some(text) => text,
            None => interface
                .read_in(self.cx.policy.as_mut(), self.app_root)
                .map_err(|error| refuse("contract-use-unreadable", error.to_string()))?,
        };
        // Its text is an input of this program: a link's target is watched too.
        self.sources.consulted.push(interface.key.clone());
        let parsed = match self
            .cx
            .try_parse_cached(&mut self.file_load, &interface.key, &text, 0)
        {
            Some(parsed) => parsed.map(|(file, _)| file),
            None => contract_syntax::parse_source_partial_raw(&text, 0),
        };
        parsed.map_err(|partial| {
            let first = partial.errors.first().map_or_else(String::new, |e| {
                format!(" at {}:{}: {}", e.span.line, e.span.col, e.message)
            });
            refuse(
                "contract-use-interface",
                format!("the file does not parse{first}"),
            )
        })
    }
}

/// The `where` that `file` declares at `target`.
fn refinement(file: &File, target: RefinementTarget) -> Option<&RefinementKind> {
    let mut all = file.names.vnext().into_iter().flat_map(|v| &v.refinements);
    all.find(|r| r.target == target).map(|r| &r.kind)
}

/// `kind` as written after a type.
fn written(kind: Option<&RefinementKind>) -> String {
    match kind {
        Some(RefinementKind::Range { min, max }) => format!(" where {min}..{max}"),
        Some(RefinementKind::NonEmpty) => " where !isEmpty".to_owned(),
        None => String::new(),
    }
}

/// Whether `have` accepts every value that `want` does.
fn accepts(have: Option<&RefinementKind>, want: Option<&RefinementKind>) -> bool {
    use RefinementKind::Range;
    match (have, want) {
        (None, _) => true,
        (
            Some(Range { min, max }),
            Some(Range {
                min: low,
                max: high,
            }),
        ) => min <= low && high <= max,
        _ => have == want,
    }
}

/// What callers of the style, `fn`, type or `data` that `file` declares as `name`
/// rely on, as written, and where it is declared.
fn signature(file: &File, kind: Kind, name: &str) -> Option<(String, Span)> {
    let vnext = file.names.vnext();
    let bound = |target| written(refinement(file, target));
    let row = |name: &str, ty: Option<&TypeExpr>| match ty {
        Some(ty) => format!("{name}: {ty}"),
        None => name.to_owned(),
    };
    let list = |rows: Vec<String>, by: &str| rows.join(by);
    if kind == Kind::Style {
        let style = file.styles.iter().find(|s| s.name == name)?;
        let of = match &*style.params {
            [] => String::new(),
            of => {
                let rows = of.iter().map(|p| row(&p.name, p.ty.as_ref()));
                format!("({})", list(rows.collect(), ", "))
            }
        };
        return Some((format!("style {name}{of}"), style.span));
    }
    if kind != Kind::Call {
        return None;
    }
    if let Some(f) = file.fns.iter().find(|f| f.name == name) {
        let func = || name.to_owned();
        let params = f.params.iter().map(|p| {
            let param = p.name.clone();
            let bound = bound(RefinementTarget::FnParam {
                func: func(),
                param,
            });
            row(&p.name, p.ty.as_ref()) + &bound
        });
        let params = list(params.collect(), ", ");
        let bound = bound(RefinementTarget::FnRet { func: func() });
        return Some((format!("fn {name}({params}) -> {}{bound}", f.ret), f.span));
    }
    if let Some(s) = file.shapes.iter().find(|s| s.name == name) {
        // A caller can leave out a field that has a default. The default itself can differ.
        let fields = s.fields.iter().map(|f| {
            let of = (name.to_owned(), f.name.clone());
            let default = vnext.is_some_and(|v| v.field_defaults.contains_key(&of));
            let (shape, field) = of;
            let bound = bound(RefinementTarget::ShapeField { shape, field });
            row(&f.name, Some(&f.ty)) + &bound + if default { " = …" } else { "" }
        });
        let fields = list(fields.collect(), ", ");
        return Some((format!("type {name} = {{ {fields} }}"), s.span));
    }
    if let Some(e) = file.enums.iter().find(|e| e.name == name) {
        let of = e.variants.iter().map(|v| match &*v.fields {
            [] => v.name.clone(),
            of => {
                let rows = of.iter().map(|f| row(&f.name, Some(&f.ty)));
                format!("{}({})", v.name, list(rows.collect(), ", "))
            }
        });
        return Some((
            format!("enum {name} = {}", list(of.collect(), " | ")),
            e.span,
        ));
    }
    if let Some(d) = file.data_decls().iter().find(|d| d.name == name) {
        let bound = bound(RefinementTarget::Data { name: name.into() });
        return Some((format!("data {name}: {}{bound}", d.ty), d.span));
    }
    let of = vnext?.enum_vocabs.get(name)?;
    let values = of.values.iter().map(|v| format!("{v:?}"));
    Some((
        format!("enum {name} = {}", list(values.collect(), " | ")),
        of.span,
    ))
}

/// Where `file` first gives `component` the argument `prop`, or uses it at all.
fn call_site(file: &File, component: &str, prop: Option<&str>) -> Option<Span> {
    let uses = || {
        let nodes = file.components.iter().flat_map(|c| Node::walk(&c.view));
        nodes.filter_map(|node| match node {
            Node::Use {
                name, args, span, ..
            } if name == component => Some((args, *span)),
            _ => None,
        })
    };
    let given = |name: &str| {
        uses().find_map(|(args, _)| args.iter().find(|a| a.name == name).map(|a| a.span))
    };
    prop.and_then(given)
        .or_else(|| uses().next().map(|(_, span)| span))
}

/// How `have` refuses a use that `want` admits: what differs, the prop it
/// concerns and where `have` declares it.
fn differences(
    (wanted, want): (&File, &Component),
    (having, have): (&File, &Component),
) -> Vec<(String, Option<String>, Span)> {
    let mut found = Vec::new();
    let ty = |p: &contract_syntax::Param| p.ty.as_ref().map(ToString::to_string);
    let optional =
        |file: &File, c: &Component, prop: &str| file.prop_default(&c.name, prop).is_some();
    for prop in &want.props {
        let name = &prop.name;
        let bound = |file, c: &Component| {
            let (component, prop) = (c.name.clone(), name.clone());
            refinement(file, RefinementTarget::Prop { component, prop })
        };
        let (wants, has) = (bound(wanted, want), bound(having, have));
        let message = match have.props.iter().find(|p| p.name == *name) {
            None => Some((format!("has no prop `{name}`"), have.span)),
            Some(p) if ty(p) != ty(prop) => {
                let ty = ty(p).unwrap_or_default();
                Some((format!("declares `{name}` as `{ty}`"), p.span))
            }
            Some(p) if optional(wanted, want, name) && !optional(having, have, name) => {
                Some((format!("gives `{name}` no default"), p.span))
            }
            Some(p) if !accepts(has, wants) => {
                let ty = ty(p).unwrap_or_default() + &written(has);
                Some((format!("declares `{name}` as `{ty}`"), p.span))
            }
            Some(_) => None,
        };
        found.extend(message.map(|(message, span)| (message, Some(name.clone()), span)));
    }
    for prop in &have.props {
        if !want.props.iter().any(|p| p.name == prop.name) && !optional(having, have, &prop.name) {
            found.push((format!("needs `{}`", prop.name), None, prop.span));
        }
    }
    let pair = |c: &Component| {
        let pair = c.binding.as_ref()?;
        Some((
            c.props[pair.value].name.clone(),
            c.props[pair.edit].name.clone(),
        ))
    };
    if want.binding.is_some() && pair(want) != pair(have) {
        found.push(("declares another `bind` pair".into(), None, have.span));
    }
    if want.unnamed_slot && !have.unnamed_slot {
        found.push(("takes no such slot".into(), None, have.span));
    }
    let slots = having.named_slots(&have.name);
    for slot in wanted.named_slots(&want.name) {
        if !slots.iter().any(|s| s.name == slot.name) {
            found.push((format!("has no slot `@{}`", slot.name), None, have.span));
        }
    }
    for slot in slots.iter().filter(|s| s.required) {
        let mut shared = wanted.named_slots(&want.name).iter();
        if !shared.any(|s| s.name == slot.name && s.required) {
            found.push((format!("needs `@{}`", slot.name), None, have.span));
        }
    }
    for exposed in &want.exposes {
        if !have.exposes.iter().any(|e| e.name == exposed.name) {
            let message = format!("does not give its slot `{}`", exposed.name);
            found.push((message, None, have.span));
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use std::fs;

    #[test]
    fn a_selected_provide_uses_the_imports_of_its_members_file() {
        use contract_syntax::Expr;

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let path = root.join("app.contract");
        let source = r#"type Page = { platform: string }
component App:
  resource page = exactPage() as shape Page
  members "./more.contract"
  view:
    Child()
component Child:
  inject:
    title: string
  view:
    text title
"#;
        fs::write(&path, source).unwrap();
        fs::write(
            root.join("label.contract"),
            "fn label() -> string = \"Phone only\"\n",
        )
        .unwrap();
        fs::write(
            root.join("more.contract"),
            r#"use label from "./label.contract"
members App:
  provide:
    title = page.platform == "ios" ? label() : "Web only"
"#,
        )
        .unwrap();
        let mut cx = crate::cx::CompileCx::empty();
        let mut loader = super::super::load::read_units(&mut cx, &path, source, &root);
        let (_, scopes) = loader.import_scopes().unwrap();
        for target in ["ios", "web"] {
            let built =
                crate::compile_path_for_build(&path, contract_lower::Profile::Web, Some(target))
                    .unwrap();
            let (plan, _) = built.compiled.0.unwrap();
            let has = |text: &str| plan.strings.iter().any(|s| s == text);
            assert_eq!(has("Phone only"), target == "ios");
            assert_eq!(has("Web only"), target == "web");

            // Admission visits each file separately before the compiler joins them.
            let files = loader
                .selected_components(target, &Default::default(), &[], &scopes)
                .unwrap();
            assert!(files[0].0[0].provides.is_empty());
            let block = files.iter().find_map(|(_, block)| block.as_ref()).unwrap();
            let expr = &block.provides[0].expr;
            match target {
                "ios" => assert!(matches!(expr, Expr::Call(name, ..) if name == "label")),
                _ => assert!(matches!(expr, Expr::Str(text, _) if text == "Web only")),
            }
        }
    }

    #[test]
    fn repeated_use_specifiers_in_same_directory_resolve_once() {
        let root = std::env::temp_dir().join(format!("exact-resolve-cache-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let write = |path: &str, text: &str| {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        let card = |title: &str| format!("component Card:\n  view:\n    text \"{title}\"\n");
        write("node_modules/ui/package.json", r#"{"name":"ui"}"#);
        write("node_modules/ui/index.contract", &card("outer"));
        write("nested/node_modules/ui/package.json", r#"{"name":"ui"}"#);
        write("nested/node_modules/ui/index.contract", &card("nested"));
        for (path, name) in [("a", "A"), ("b", "B"), ("nested/c", "C")] {
            write(
                &format!("{path}.contract"),
                &format!("use Card from \"ui\"\ncomponent {name}:\n  view:\n    Card()\n"),
            );
        }
        write(
            "app.contract",
            "use A from \"./a.contract\"\nuse B from \"./b.contract\"\nuse C from \"./nested/c.contract\"\ncomponent App:\n  view:\n    column:\n      A()\n      B()\n      C()\n",
        );
        let built = crate::compile_path_for_build(
            &root.join("app.contract"),
            contract_lower::Profile::Web,
            None,
        )
        .unwrap();
        let (_, map) = built.compiled.0.unwrap();
        let (_, sources) = map.as_ref().unwrap().parts();
        // Six `use` lines: only `ui` from the app's directory repeats, and the
        // same name leads to another install from `nested`.
        assert_eq!(sources.resolve_misses, 5);
        let root_key = root.canonicalize().unwrap();
        for install in ["node_modules/ui", "nested/node_modules/ui"] {
            let install = root_key.join(install);
            assert!(sources.paths.contains(&install.join("index.contract")));
            assert!(sources.consulted.contains(&install.join("package.json")));
        }
        let _ = fs::remove_dir_all(&root);
    }
}
