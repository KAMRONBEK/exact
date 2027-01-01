pub(crate) fn load_snapshot_entries(
    app: &Path,
    kind: Option<&str>,
    target: Option<&str>,
    manifest: Option<&Manifest>,
) -> Result<(Manifest, Loaded), Vec<PreflightDiagnostic>> {
    with_admitted_entry(app, target, Some((kind, manifest)), |loader| {
        let path = loader.root_given.clone();
        let manifest = loader
            .sources
            .manifest
            .as_ref()
            .expect("admission holds the manifest")
            .clone();
        let mut refused = Refused::default();
        let loaded = finish_admission(loader, &path, &mut refused);
        (manifest, refused.join(loaded))
    })
}

fn with_admitted_entry<T>(
    app: &Path,
    target: Option<&str>,
    snapshot: Option<(Option<&str>, Option<&Manifest>)>,
    accepted: impl FnOnce(Loader<'_, '_>) -> T,
) -> Result<T, Vec<PreflightDiagnostic>> {
    let root = app.canonicalize().map_err(|error| {
        vec![source_diagnostic(
            super::name_error(
                "contract-use-unreadable",
                format!("{}: {error}", app.display()),
                Default::default(),
            ),
            app,
        )]
    })?;
    let (kind, supplied_manifest) = snapshot.unwrap_or_default();
    let document = supplied_manifest.map_or_else(
        || Manifest::inspect(&root),
        |manifest| {
            (
                manifest.clone(),
                root.join("app.json"),
                Vec::new(),
                Vec::new(),
            )
        },
    );
    let manifest = &document.0;
    let watch = watch_source(manifest);
    let selected = match kind {
        Some(crate::manifest::WATCH_KIND) => watch.as_deref().unwrap_or("app.contract"),
        _ => "app.contract",
    };
    let entry = app.join(selected);
    let mut cx = crate::cx::CompileCx::empty();
    let (source, read_error) = match read_entry_source(&mut cx, &root, &entry) {
        Ok(source) => (source, None),
        Err(error) => (
            EntrySource {
                key: root.join(selected),
                text: String::new(),
            },
            Some(error),
        ),
    };
    let EntrySource { key, text } = source;
    let mut loader = Loader::new(&mut cx, &root, &entry, entry.clone(), &text, &key);
    let src = read_error.is_none().then_some(text.as_str());
    loader.edge_errors.extend(read_error);
    let diagnostics = loader.admit_document(
        &root,
        &key,
        src,
        Some(&root.join("app.ts")),
        target,
        document,
        &[],
        snapshot.is_some() && kind != Some(crate::manifest::WATCH_KIND),
        true,
    );
    if diagnostics.is_empty() || (snapshot.is_some() && !has_manifest_refusal(&diagnostics)) {
        Ok(accepted(loader))
    } else {
        Err(diagnostics)
    }
}

fn watch_source(manifest: &Manifest) -> Option<String> {
    manifest.watch().ok().flatten().map(|watch| watch.source)
}

fn snapshot_roots(manifest: &Manifest) -> impl Iterator<Item = String> {
    let widgets = manifest.widgets().unwrap_or_default();
    let activities = manifest.live_activities().unwrap_or_default();
    widgets
        .into_iter()
        .map(|w| w.component)
        .chain(activities.into_iter().map(|a| a.component))
}

impl Sources {
    pub(super) fn check_android_snapshots(&self, file: &mut File) -> Vec<CompileError> {
        let mut errors = Vec::new();
        let mut sites = BTreeSet::new();
        // The snapshot painter opens only original raster assets. A drawing
        // that the app bakes for its own image loader cannot serve it.
        for name in self.manifest.iter().flat_map(snapshot_roots) {
            let root = self.entry_name(super::Kind::Component, &name);
            let Some(index) = file.components.iter().position(|c| c.name == root) else {
                continue;
            };
            file.components.swap(0, index);
            contract_lower::visit_svg_images(file, |source, path, span, _| {
                if path.starts_with("assets/") && sites.insert((span, path.to_owned())) {
                    errors.push(super::name_error(
                        "android-svg-image",
                        format!("Android widgets and live activities cannot draw `{source}`. Use a PNG asset."),
                        span,
                    ));
                }
            });
            file.components.swap(0, index);
        }
        errors
    }
}

pub(crate) fn check_android_images(
    file: &File,
    root: &Path,
    plan: Option<&exact_plan::Plan>,
) -> Vec<CompileError> {
    let load_sizes = std::cell::LazyCell::new(|| {
        if let Some(plan) = plan {
            return exact_core_plan::load_sizes(plan);
        }
        // Preflight has no plan. Inline the mounted components and their action arguments.
        let (expanded, _) =
            contract_syntax::inline::expand_pruned(file, false, &Default::default(), false);
        contract_types::takes_image_load_size(&expanded.root)
    });
    let mut files = HashMap::new();
    let mut sites = BTreeSet::new();
    let mut errors = Vec::new();
    contract_lower::visit_svg_images(file, |source, path, span, _| {
        if !path.starts_with("assets/") || !sites.insert((span, path.to_owned())) {
            return;
        }
        let error = files
            .entry(path.to_owned())
            .or_insert_with(|| crate::android_svg(root, path, *load_sizes).err());
        if let Some(reason) = error {
            errors.push(super::name_error(
                "android-svg-image",
                format!("Android cannot draw `{source}` ({reason}). Add a readable static SVG under assets/ or use a PNG."),
                span,
            ));
        }
    });
    errors
}

// Only the header needs to be known. The payload may depend on the current row.
fn refused_data_header(prefix: &str) -> bool {
    use contract_types::url::{admit_url_scheme, UrlRefusal, UrlSink};
    prefix.find(',').is_some_and(|end| {
        admit_url_scheme(&prefix[..=end], UrlSink::ImageSrc, &[])
            == Err(UrlRefusal::DisallowedDataUrl)
    })
}

// Follow possible prefixes of the result, skipping conditions and payloads.
// Preflight runs before type checking, so a cycle of calls must terminate.
fn refused_image_data_url<'a>(
    unit: usize,
    src: &'a Expr,
    imports: Option<&ImportScopes>,
    body: impl Fn(&str) -> Option<(usize, &'a Expr)>,
) -> bool {
    let mut pending = vec![(unit, src)];
    let mut called = BTreeSet::new();
    while let Some((unit, expr)) = pending.pop() {
        match expr {
            Expr::Str(text, _) if refused_data_header(text) => return true,
            Expr::Template(parts, _) => match parts.first() {
                Some(TemplatePart::Text(text)) if refused_data_header(text) => return true,
                Some(TemplatePart::Expr(first)) => pending.push((unit, first)),
                _ => {}
            },
            Expr::Binary(BinOp::Add, first, _, _) | Expr::Let { body: first, .. } => {
                pending.push((unit, first));
            }
            Expr::Ternary(_, yes, no, _)
            | Expr::Match {
                some: yes,
                none: no,
                ..
            } => {
                pending.push((unit, yes));
                pending.push((unit, no));
            }
            Expr::EnumMatch { arms, .. } => {
                pending.extend(arms.iter().map(|arm| (unit, &arm.body)));
            }
            Expr::Call(name, _, _) => {
                let key = scoped(imports, unit, super::Kind::Call, name);
                if called.insert(key) {
                    pending.extend(body(key));
                }
            }
            _ => {}
        }
    }
    false
}
