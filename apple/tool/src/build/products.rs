use super::*;

#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub simulator: bool,
    pub development: bool,
    pub reference: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Product {
    pub bundle: PathBuf,
    pub executable: PathBuf,
    pub identifier: String,
    pub executable_bytes: u64,
    pub bundle_bytes: u64,
    pub ledger: BTreeMap<String, u64>,
}

pub(super) fn is_dialog_fixture(source: &Path) -> bool {
    let fixtures = root().join("apple/tool/tests/dialog_access");
    [
        "app.contract",
        "sheet.contract",
        "modal-popover.contract",
        "nested.contract",
        "list.contract",
    ]
    .iter()
    .any(|file| source == fixtures.join(file))
}

pub(super) fn app_source(app: &str) -> PathBuf {
    root().join(format!("apps/{app}/app.contract"))
}

impl Options {
    pub(super) fn link_standalone(
        self,
        app: &str,
        source: &Path,
        action: BuildAction<'_>,
    ) -> Result<Product> {
        app_product_at(self, (app, source), true, false, None, action, None)
    }
}

/// The archive is prebuilt separately. This operation runs only the compiler and SDK tools.
pub fn build(options: Options) -> Result<Product> {
    build_app(options, "hello")
}

pub(crate) fn build_preparing(
    options: Options,
    source: &Path,
    prebuild: fn(bool) -> Result<PathBuf>,
) -> Result<Product> {
    options.link_standalone("hello", source, BuildAction::PrepareAndLink(prebuild))
}

pub fn build_app(options: Options, app: &str) -> Result<Product> {
    build_app_from(options, app, &app_source(app))
}

pub fn build_resident(session: &str, out: &Path) -> Result<resident::Publication> {
    build_resident_from(session, out, &app_source("notes"))
}
pub fn build_resident_from(
    session: &str,
    out: &Path,
    source: &Path,
) -> Result<resident::Publication> {
    prebuilt::stamp(session, out, source)
}

/// Build an app source and the manifest beside it with the same selected archives.
pub fn build_app_from(options: Options, app: &str, source: &Path) -> Result<Product> {
    options.link_standalone(app, source, BuildAction::Link)
}

#[doc(hidden)]
pub fn build_image_field_probe(options: Options, app: &str, source: &Path) -> Result<Product> {
    options.link_standalone(app, source, BuildAction::LinkImageFieldProbe)
}

#[doc(hidden)]
pub fn product_directory(name: &str) -> PathBuf {
    let shared = format!("target/skelios/{name}");
    let declared = std::env::var("EXACT_HOURLY_SHARED_PRODUCTS")
        .is_ok_and(|names| names.split_whitespace().any(|path| path == shared));
    if let Some(private) = std::env::var_os("EXACT_HOURLY_PRODUCTS").filter(|_| !declared) {
        return PathBuf::from(private).join(name);
    }
    root().join(shared)
}

/// The folder that one build writes. A resident host brings its own.
pub(super) fn output_directory(
    name: &str,
    resident: Option<&Path>,
    compile_only: Option<&Path>,
    action: &BuildAction<'_>,
) -> PathBuf {
    #[cfg(test)]
    match action {
        BuildAction::OriginLinkSeed { out, .. } => return out.to_path_buf(),
        BuildAction::ListSwift(_, linked) => return linked.out.path().to_path_buf(),
        _ => {}
    }
    match (resident, compile_only, action) {
        (Some(out), ..) => out.to_path_buf(),
        (_, Some(root), _) => root.join(name),
        (
            _,
            _,
            BuildAction::LinkInteractive(out)
            | BuildAction::LinkPhone { out, .. }
            | BuildAction::LinkPath { out: Some(out), .. }
            | BuildAction::LinkPathWithDsym { out, .. }
            | BuildAction::LinkSigned { out, .. }
            | BuildAction::Embed { out, .. },
        ) => out.to_path_buf(),
        _ => product_directory(name),
    }
}

/// Compile the selected Swift and C sources with the target SDK, without linking an app.
pub fn compile_app(options: Options, app: &str) -> Result<()> {
    compile_app_from(options, app, &app_source(app))
}

/// Compile the selected Swift and C sources for `source` with the target SDK, without linking.
pub fn compile_app_from(options: Options, app: &str, source: &Path) -> Result<()> {
    let action = BuildAction::Compile;
    build_at(options, (app, source), true, false, None, action, None).map(drop)
}

pub(super) fn app_product(
    options: Options,
    app: &str,
    transport: bool,
    unused: bool,
) -> Result<Product> {
    let source = app_source(app);
    let action = BuildAction::Link;
    app_product_at(
        options,
        (app, &source),
        transport,
        unused,
        None,
        action,
        None,
    )
}

pub(super) fn app_product_at(
    options: Options,
    source: (&str, &Path),
    transport: bool,
    unused: bool,
    resident: Option<(&str, &Path, &prebuilt::Recipe)>,
    action: BuildAction<'_>,
    selected_canvas: Option<&canvas::CanvasProduct>,
) -> Result<Product> {
    build_at(
        options,
        source,
        transport,
        unused,
        resident,
        action,
        selected_canvas,
    )?
    .ok_or_else(|| "product build ended before linking".into())
}
