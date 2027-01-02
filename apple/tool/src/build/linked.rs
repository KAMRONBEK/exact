//! Keep what the last link of a simulator development build wrote, for the next build of the
//! same app. Most edits change only the plan, `app.ibc` and the assets, which every build
//! writes anew before this step.
use super::*;
use crate::order_file::ORDER_FILE_ENV;
use exact_apple_stamp::fs_confined::{join_confined, read_no_follow};
use exact_module_schema::Target;
use prebuilt::digest;
use sha2::{Digest as _, Sha256};
use swift_link::SwiftLinkInputs;

const RECORD: &str = "linked.json";
type Digests = BTreeMap<String, String>;

/// One link: a digest of each thing that it read and of each file that it left in the bundle.
#[derive(Default, Deserialize, Serialize)]
struct Linked {
    inputs: Digests,
    files: Digests,
    map: String,
    #[cfg(target_os = "macos")]
    commands: Option<Vec<serde_json::Value>>,
}

#[derive(Default)]
pub(super) struct PackageInputs {
    files: Digests,
    _snapshot: Option<tempfile::TempDir>,
}

/// The app and checkout digests cover plain providers. For a Swift library, compile the
/// same files and evaluated manifests that the module host compares.
pub(super) fn packages(
    packages: &mut native_views::local::Packages,
    app: &Path,
    out: &Path,
    sdk: &str,
) -> Result<std::result::Result<PackageInputs, String>> {
    if !packages.has_swift_packages() {
        if packages.reads_only(&[app, &root()]) {
            return Ok(Ok(PackageInputs::default()));
        }
        return Ok(Err("the link reads a Rust module, a Metal shader, standalone Swift or a module outside the app and checkout".into()));
    }
    // SwiftPM sees a stable path. Only use a fresh directory, so a deleted source
    // cannot survive in the next build. The output lock covers its lifetime.
    let name = "swift-snapshot";
    if let Err(error) = fs::remove_dir_all(out.join(name)) {
        if error.kind() != std::io::ErrorKind::NotFound {
            return Err(error.into());
        }
    }
    let work = tempfile::Builder::new()
        .prefix(name)
        .rand_bytes(0)
        .tempdir_in(out)?;
    let files = packages.link_inputs(app, work.path(), sdk)?;
    Ok(files.map(|files| PackageInputs {
        files: files.into_iter().collect(),
        _snapshot: Some(work),
    }))
}

/// Link the app, or take the files of the last link from the published bundle when every input
/// is the same. An input that cannot be read asks for a link that leaves no record.
pub(super) fn compile_and_link(
    ctx: &SwiftLinkInputs<'_>,
    sources: Vec<PathBuf>,
    action: BuildAction<'_>,
    packages: Option<std::result::Result<PackageInputs, String>>,
) -> Result<Option<Product>> {
    let_or_return!(Some(packages) = packages => swift_link::compile_and_link(ctx, sources, action));
    let relinks = !matches!(action, BuildAction::LinkPhone { ready: None, .. });
    let slot = Slot {
        record: ctx.out.join(RECORD),
        map: ctx.out.join("link.map"),
        published: ctx.out.join(ctx.names.bundle_dir()),
        stage: ctx.bundle.to_owned(),
        #[cfg(target_os = "macos")]
        editor: ctx.own.packages.editor.clone(),
    };
    let staged = files(ctx.bundle, ctx.staged)?;
    let packages = match packages {
        Ok(inputs) => inputs,
        Err(why) => {
            reject_if!(!relinks => Failure::check(rebuild(&why)));
            eprintln!("exact (iOS): linking the app: {why}");
            return swift_link::compile_and_link(ctx, sources, action);
        }
    };
    let before = inputs(ctx, &sources, &packages);
    let (product, read) = if let Some(reason) = slot.restore(&before)? {
        reject_if!(!relinks => Failure::check(rebuild(&reason)));
        eprintln!("exact (iOS): linking the app: {reason}");
        let product = swift_link::compile_and_link(ctx, sources.clone(), action)?;
        // A file saved during the link can be in the executable and not in `before`.
        (product, unchanged(before, inputs(ctx, &sources, &packages)))
    } else {
        eprintln!("exact (iOS): the app keeps its linked executable");
        if ctx.options.simulator {
            native_views::sign_frameworks(ctx.bundle, "-", false)?;
            publication::sign_simulator(ctx.bundle)?;
        }
        if ctx.hooks.app_code_loaded {
            if let Some(code) = swift_link::app_code_build(ctx) {
                code.bundle(ctx.bundle).map_err(Failure::check)?;
            }
        }
        let (bundle, executable) = (ctx.bundle.to_owned(), ctx.executable.to_owned());
        let identifier = ctx.identifier.to_owned();
        let device = (!ctx.options.simulator).then(|| ctx.device_signing());
        let (out, staged) = (ctx.out, ctx.staged);
        let product =
            publication::record_product(out, bundle, executable, identifier, device, staged)?;
        (Some(product), before.ok())
    };
    // Signing writes the executable anew for each plan.
    if let Some(read) = read {
        slot.record(read, &staged, ctx.staged)?;
    }
    Ok(product)
}

/// A running phone keeps its executable, so a save that needs another one is refused.
fn rebuild(reason: &str) -> String {
    format!("{reason}. This edit requires a rebuild.")
}

/// The inputs of a link, if none changed while it ran.
fn unchanged(before: Result<Digests>, after: Result<Digests>) -> Option<Digests> {
    let after = after.ok()?;
    before.ok().filter(|before| *before == after)
}

/// Where the last link has its record and its published bundle, and the bundle being built.
struct Slot {
    record: PathBuf,
    map: PathBuf,
    published: PathBuf,
    stage: PathBuf,
    #[cfg(target_os = "macos")]
    editor: Option<PathBuf>,
}

impl Slot {
    /// Put the files of the last link into the new bundle, or answer why the app needs a link.
    fn restore(&self, inputs: &Result<Digests>) -> Result<Option<String>> {
        let now = match inputs {
            Ok(now) => now,
            Err(error) => return Ok(Some(error.to_string())),
        };
        let last = fs::read(&self.record).ok();
        let_or_return!(Some(last) = last.and_then(|b| serde_json::from_slice::<Linked>(&b).ok()) =>
            Ok(Some("no earlier link to keep".into())));
        let mut names = now.keys().chain(last.inputs.keys());
        if let Some(name) = names.find(|name| now.get(*name) != last.inputs.get(*name)) {
            return Ok(Some(format!("{name} changed")));
        }
        let copies: Vec<_> = last.files.keys().collect();
        for name in &copies {
            let same = file_digest(&self.published.join(name))
                .is_ok_and(|digest| digest == last.files[*name]);
            return_if!(!same || self.stage.join(name).exists() =>
                Ok(Some(format!("the last build has another {name}"))));
        }
        return_if!(file_digest(&self.map).ok().as_ref() != Some(&last.map) =>
            Ok(Some("the last build has another link.map".into())));
        #[cfg(target_os = "macos")]
        if let Some(dir) = &self.editor {
            let Some(commands) = last.commands else {
                return Ok(Some("the last link has no editor commands".into()));
            };
            native_views::local::publish_commands(dir, &commands)?;
        }
        for name in copies {
            let to = self.stage.join(name);
            fs::create_dir_all(to.parent().ok_or("missing bundle directory")?)?;
            fs::copy(self.published.join(name), to)?;
        }
        Ok(None)
    }

    /// Keep what the link added to the `staged` files. It may not have changed one of those,
    /// which a later build writes anew.
    fn record(
        &self,
        inputs: Digests,
        staged: &Digests,
        products: &extensions::Staged,
    ) -> Result<()> {
        let mut files = files(&self.stage, products)?;
        return_if!(staged.iter().any(|(name, digest)| files.get(name) != Some(digest)) => Ok(()));
        files.retain(|name, _| {
            !staged.contains_key(name)
                && !name.starts_with(SIGNATURE)
                && name != app_code::IOS_BUNDLED
        });
        let map = file_digest(&self.map)?;
        #[cfg(target_os = "macos")]
        let commands = self
            .editor
            .as_ref()
            .map(|dir| -> Result<_> {
                Ok(serde_json::from_slice(&fs::read(
                    dir.join("compile_commands.json"),
                )?)?)
            })
            .transpose()?;
        fs::write(
            &self.record,
            serde_json::to_vec(&Linked {
                inputs,
                files,
                map,
                #[cfg(target_os = "macos")]
                commands,
            })?,
        )?;
        Ok(())
    }
}

fn file_digest(path: &Path) -> Result<String> {
    Ok(digest(&read_no_follow(path).map_err(|e| e.to_string())?))
}

/// Signing writes this directory for each build.
const SIGNATURE: &str = "_CodeSignature/";

fn drawing_inputs(worlds: bool, providers: bool, archive: Option<&Path>) -> Result<Digests> {
    if !worlds {
        return Ok(Digests::new());
    }
    let Some(archive) = archive.filter(|_| providers) else {
        return Err("an app with a canvas is linked for each build".into());
    };
    Ok(Digests::from([(
        "the Rust drawing".into(),
        file_digest(archive)?,
    )]))
}

fn inputs(
    ctx: &SwiftLinkInputs<'_>,
    sources: &[PathBuf],
    packages: &PackageInputs,
) -> Result<Digests> {
    // A new field stops this pattern: hash it, or refuse an app that has it.
    let SwiftLinkInputs {
        staged: _,
        share_code,
        shared_host,
        app,
        app_dir,
        manifest,
        out,
        bundle,
        executable,
        names,
        identifier,
        versions,
        sdk_name,
        sdk,
        triple,
        minimum_os,
        combined_simulator,
        jobs,
        swift_cache_root,
        archive_root,
        options,
        platform,
        flavor,
        compile_only,
        unused,
        observed,
        launch_marks,
        launch_link,
        multiple_scenes,
        resident,
        canvas_product,
        origin,
        probe,
        selected_inputs,
        app_worlds,
        world_archive,
        uniform,
        two_contacts,
        delivery_json,
        auth,
        own,
        flags,
        hooks,
        keyboard_host,
        session_archive,
        catalogue,
        piece,
    } = ctx;
    let further = Further {
        uniform: uniform.is_some(),
        canvas: canvas_product.is_some(),
        queries: own.config.queries.is_some(),
        served: origin.is_some() || auth.is_some() || !own.is_core(),
        share: share_code.is_some(),
        delivery: delivery_json.is_some(),
        ordered: std::env::var_os(ORDER_FILE_ENV).is_some(),
    };
    if let Some(part) = further.part(own, &manifest.json) {
        return Err(format!("an app with {part} is linked for each build").into());
    }
    let mut inputs = drawing_inputs(
        !app_worlds.is_empty(),
        own.packages.selected(),
        world_archive.as_deref(),
    )?;
    let settings = (
        (
            app, app_dir, out, bundle, executable, names, identifier, versions,
        ),
        (sdk_name, sdk, triple, minimum_os, options, platform, flavor),
        (
            combined_simulator,
            jobs.is_some(),
            swift_cache_root,
            archive_root,
        ),
        (
            shared_host,
            compile_only,
            unused,
            observed,
            resident.is_some(),
            probe.is_some(),
        ),
        (
            launch_marks,
            launch_link,
            multiple_scenes,
            keyboard_host,
            two_contacts,
        ),
        (own, flags, hooks),
        (selected_inputs, session_archive, catalogue, piece),
    );
    let mut features = format!("{settings:?}").into_bytes();
    for path in [&out.join("Links.h"), &out.join("Scene.h")]
        .into_iter()
        .chain(sources)
    {
        features.extend(file_digest(path)?.into_bytes());
    }
    inputs.insert("what the app uses".into(), digest(&features));
    app_files(app_dir, &mut inputs)?;
    for (name, digest) in &packages.files {
        // A save between staging a provider and walking the app can give two
        // versions of the same path. Neither qualifies a later build for reuse.
        let previous = inputs.insert(name.clone(), digest.clone());
        reject_if!(previous.as_ref().is_some_and(|old| old != digest) =>
            "{name} changed while copying the package");
    }
    named_files(app_dir, &manifest.json, &mut inputs)?;
    widget_inputs(app_dir, manifest, &mut inputs)?;
    if let Some(code) = swift_link::app_code_build(ctx).filter(|_| !hooks.app_code_loaded) {
        let name = app_code::file_name_in(app_dir).to_owned();
        inputs.insert(name, app_code_digest(&code)?);
    }
    inputs.extend(tools(&[app_dir.canonicalize()?], sdk_name)?);
    Ok(inputs)
}

/// Parts of an app whose link can read files that `inputs` does not name.
#[derive(Default)]
struct Further {
    uniform: bool,
    canvas: bool,
    queries: bool,
    served: bool,
    share: bool,
    delivery: bool,
    ordered: bool,
}

impl Further {
    fn part(
        &self,
        own: &core_product::Selected,
        manifest: &serde_json::Value,
    ) -> Option<&'static str> {
        let declared = |key| manifest.get(key).is_some();
        let parts = [
            ("a canvas", self.canvas),
            ("a Rust query crate", self.queries),
            ("the uniform renderer", self.uniform),
            ("a watch app", own.watch.is_some()),
            ("a share target", self.share || declared("share_target")),
            ("a control", declared("controls")),
            ("delivery.json", self.delivery),
            (ORDER_FILE_ENV, self.ordered),
            // Only a core product has an archive of its own, built from the checkout.
            ("a collection or an account", self.served),
        ];
        parts
            .into_iter()
            .find(|(_, used)| *used)
            .map(|(part, _)| part)
    }
}

/// What a build reads beside the `skipped` folders.
fn tools(skipped: &[PathBuf], sdk_name: &str) -> Result<[(String, String); 3]> {
    Ok([
        ("the Exact checkout".into(), checkout(&root(), skipped)?),
        (
            "Xcode, Rust or the environment".into(),
            toolchain(sdk_name)?,
        ),
        ("the exact program".into(), program()?),
    ])
}

/// The apps that a module SDK is built from: the prebuilt host's, and the one that exercises
/// the registration ABI.
const PACKED: [&str; 2] = ["hello", "frame"];

/// One digest of what a module SDK of this checkout is built from. Another app, `app` among
/// them, is no part of it.
pub(super) fn checkout_key(app: &Path) -> Result<String> {
    let apps = root().join("apps");
    let packed = PACKED.map(|name| apps.join(name));
    let mut skipped = vec![app.canonicalize()?];
    for entry in fs::read_dir(&apps)? {
        skipped.push(entry?.path());
    }
    skipped.retain(|dir| !packed.iter().any(|packed| dir.starts_with(packed)));
    pack_key(&skipped, catalogue::names(true).1)
}

// The standalone template supplies its own placeholder, so no sample is a build input.
fn phone_inputs(root: &Path, app: &Path, simulator: bool) -> Result<([PathBuf; 2], &'static str)> {
    Ok((
        [root.join("apps"), app.canonicalize()?],
        catalogue::names(simulator).1,
    ))
}

pub(super) fn phone_key(app: &Path, simulator: bool) -> Result<String> {
    let (skipped, sdk) = phone_inputs(&root(), app, simulator)?;
    pack_key(&skipped, sdk)
}

fn pack_key(skipped: &[PathBuf], sdk: &str) -> Result<String> {
    let tools = tools(skipped, sdk)?;
    Ok(digest(format!("{tools:?}").as_bytes()))
}

/// The files of a bundle by path. A bundle with a symbolic link leaves no record.
fn files(bundle: &Path, products: &extensions::Staged) -> Result<Digests> {
    let mut files = Digests::new();
    // Extension resources are copied and hashed separately on every assembly.
    tree(
        bundle,
        Path::new(""),
        &|path, _| !products.contains_key(path),
        &mut files,
    )?;
    Ok(files)
}

/// A phone loads no library after its launch, so the executable holds the compiled app code.
fn app_code_digest(code: &app_code::Build<'_>) -> Result<String> {
    let linked = code.objects_with_assets(false).map_err(Failure::check)?;
    reject_if!(!linked.resource_bundles.is_empty() || !linked.frameworks.is_empty() =>
        "an app whose compiled code has resources or frameworks is linked for each build");
    let mut bytes = format!("{:?}", linked.link_flags).into_bytes();
    for object in &linked.objects {
        bytes.extend(file_digest(object)?.into_bytes());
    }
    Ok(digest(&bytes))
}

/// Every file of the app that the link could read, which `app.json` names or one of these
/// folders holds. An earlier step compiles the Contract and TypeScript files, and the receipt of
/// the packages covers each resource of a module. `modules/<slug>/web` and its like are for the
/// builds of other platforms.
fn app_files(app: &Path, inputs: &mut Digests) -> Result<()> {
    let read = |path: &Path, dir: bool| {
        let name = &*path.file_name().unwrap_or_default().to_string_lossy();
        let provider = path.starts_with("modules") && path.components().count() == 3;
        let other = |target: &Target| *target != Target::Ios && target.as_str() == name;
        let compiled =
            ["contract", "ts", "md", "log"].map(|end| name.ends_with(&format!(".{end}")));
        !name.starts_with('.')
            && if dir {
                !matches!(name, "node_modules" | "target")
                    && !(provider && Target::ALL.iter().any(other))
            } else {
                !compiled.contains(&true)
            }
    };
    for folder in ["assets", "modules"] {
        let path = app.join(folder);
        reject_if!(path.is_symlink() => "{folder} is a symbolic link");
        if path.is_dir() {
            tree(app, Path::new(folder), &read, inputs)?;
        }
    }
    Ok(())
}

/// The link packages either the supplied extension or the plans of the declared widgets.
fn widget_inputs(app: &Path, manifest: &contract::Manifest, inputs: &mut Digests) -> Result<()> {
    if let Some(name) = widgets::own::folder(manifest) {
        join_confined(app, name).map_err(|e| e.to_string())?;
        return tree(app, Path::new(name), &|_, _| true, inputs);
    }
    for (kind, entry) in widgets::declared::entries(app, manifest)? {
        inputs.insert(format!("the widget {kind}"), digest(&entry.plan.encode()));
    }
    Ok(())
}

/// The files that `app.json` names, such as an icon. One can be in a folder that `app_files` skips.
fn named_files(app: &Path, value: &serde_json::Value, inputs: &mut Digests) -> Result<()> {
    inputs.insert("app.json".into(), digest(&serde_json::to_vec(value)?));
    let resources = &value["host"]["ios"]["resources"];
    let mut directory = |source: &serde_json::Value| -> Result<()> {
        if let Some(name) = source.as_str() {
            let path = join_confined(app, name).map_err(|e| e.to_string())?;
            if path.is_dir() {
                tree(app, Path::new(name), &|_, _| true, inputs)?;
            }
        }
        Ok(())
    };
    if let Some(items) = resources.as_array() {
        for item in items {
            directory(&item["from"])?;
        }
    } else if let Some(map) = resources.as_object() {
        for source in map.values() {
            directory(source)?;
        }
    }
    named_values(app, value, inputs)
}

fn named_values(app: &Path, value: &serde_json::Value, inputs: &mut Digests) -> Result<()> {
    match value {
        serde_json::Value::String(name) => {
            if app.join(name).is_file() {
                let path = join_confined(app, name).map_err(|e| e.to_string())?;
                inputs.insert(name.clone(), file_digest(&path)?);
            }
        }
        serde_json::Value::Array(values) => {
            values
                .iter()
                .try_for_each(|value| named_values(app, value, inputs))?;
        }
        serde_json::Value::Object(values) => {
            values
                .values()
                .try_for_each(|value| named_values(app, value, inputs))?;
        }
        _ => {}
    }
    Ok(())
}

fn tree(
    root: &Path,
    dir: &Path,
    read: &impl Fn(&Path, bool) -> bool,
    files: &mut Digests,
) -> Result<()> {
    for entry in fs::read_dir(root.join(dir))? {
        let entry = entry?;
        let (path, kind) = (dir.join(entry.file_name()), entry.file_type()?);
        let name = path.to_str().ok_or("a file name is not UTF-8")?;
        if !read(&path, kind.is_dir()) {
            continue;
        }
        reject_if!(kind.is_symlink() => "{name} is a symbolic link");
        if kind.is_dir() {
            tree(root, &path, read, files)?;
        } else {
            files.insert(name.into(), digest(&fs::read(root.join(&path))?));
        }
    }
    Ok(())
}

/// The checkout's files, as Git lists and compares them, without the prose, which no build
/// reads, and the `skipped` folders.
fn checkout(root: &Path, skipped: &[PathBuf]) -> Result<String> {
    let mut only = strings(&["--", ".", ":(exclude)docs", ":(exclude)llp"]);
    let inside = skipped.iter().filter_map(|dir| dir.strip_prefix(root).ok());
    only.extend(inside.map(|dir| format!(":(exclude,literal){}", dir.display())));
    let git = |args: &[&str]| crate::run_in(root, "git", &[&strings(args), &only[..]].concat());
    let mut hash = Sha256::new();
    catalogue::frame(&mut hash, git(&["ls-files", "--stage", "-z"])?.as_bytes());
    let edited = git(&["diff", "--name-only", "--no-ext-diff", "--no-renames", "-z"])?;
    let new = git(&["ls-files", "--others", "--exclude-standard", "-z"])?;
    for name in edited
        .split_terminator('\0')
        .chain(new.split_terminator('\0'))
    {
        catalogue::frame(&mut hash, name.as_bytes());
        let path = root.join(name);
        match fs::read(&path) {
            Ok(bytes) => catalogue::frame(&mut hash, digest(&bytes).as_bytes()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => catalogue::frame(&mut hash, b""),
            // Git does not look into another checkout or a linked `target`, so its name must do.
            Err(_) if path.is_dir() => catalogue::frame(&mut hash, b"folder"),
            Err(e) => return Err(format!("{name}: {e}").into()),
        }
    }
    Ok(format!("{:x}", hash.finalize()))
}

fn toolchain(sdk_name: &str) -> Result<String> {
    let mut hash = Sha256::new();
    prebuilt::hash_toolchain(&mut hash, &root(), sdk_name, |file| fs::read(file))?;
    let env: BTreeMap<_, _> = std::env::vars_os().collect();
    let read = |name: &str| match name {
        "DEVELOPER_DIR" | "SDKROOT" | "TOOLCHAINS" => true,
        // These choose where the app opens.
        "EXACT_SIM"
        | "EXACT_SHOW_SIMULATOR"
        | "EXACT_NON_INTERACTIVE"
        | "EXACT_IOS_DEV_ADDRESS"
        | "EXACT_PHONE_SIMULATOR" => false,
        _ => name.starts_with("EXACT_"),
    };
    for (name, value) in env {
        if name.to_str().is_some_and(read) {
            catalogue::frame(&mut hash, name.as_encoded_bytes());
            catalogue::frame(&mut hash, value.as_encoded_bytes());
        }
    }
    Ok(format!("{:x}", hash.finalize()))
}

/// The UUID that the linker gave the running program. A program built later at the same path
/// does not change it.
#[cfg(target_os = "macos")]
fn program() -> Result<String> {
    const HEADER_BYTES: usize = 32;
    const LC_UUID: u32 = 0x1b;
    extern "C" {
        fn _dyld_get_image_header(image: u32) -> *const u32;
    }
    // SAFETY: image 0 is this program. Its header and the load commands that the header counts
    // stay mapped, each command at a multiple of eight bytes.
    unsafe {
        let header = _dyld_get_image_header(0);
        let mut command = header.byte_add(HEADER_BYTES);
        for _ in 0..*header.add(4) {
            if *command == LC_UUID {
                let uuid = command.add(2).cast::<[u8; 16]>().read_unaligned();
                return Ok(uuid.map(|byte| format!("{byte:02x}")).concat());
            }
            command = command.byte_add(*command.add(1) as usize);
        }
    }
    Err("the exact program has no UUID".into())
}

#[cfg(not(target_os = "macos"))]
fn program() -> Result<String> {
    Err("only macOS links an iOS app".into())
}

#[cfg(test)]
#[path = "linked_tests.rs"]
mod tests;
