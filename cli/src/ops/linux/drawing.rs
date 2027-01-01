//! Build the declared GTK drawing profile (LLP 1231.000 D30).
use super::*;
use crate::ops::providers::{app_data, brought, data_inputs, select_reports};
use exact_engine_carrier::{app_patches, construct, Inputs, Supply};

const HOST: &str = r#"[workspace]
members=["data","projector"]
resolver="2"

[package]
name="exact-linux-drawing"
edition="2021"
version="0.1.0"
publish=false

[[bin]]
name="queries"
path="queries.rs"

[[bin]]
name="presenter"
path="presenter.rs"

[dependencies]
app-data={path="data"}
projector={path="projector",optional=true}
exact-linux={path="sdk/host/linux",features=["FEATURE"]}
exact-engine-carrier={path="sdk/engine/carrier"}

[profile.dev]
debug=0
incremental=false

[profile.release]
opt-level=2
strip=true
"#;

const DATA: &str = r#"[package]
name="app-data"
edition="2021"
version="0.1.0"

[dependencies]
exact-data-seam={path="sdk/data/seam"}
"#;

const PROJECTOR: &str = r#"[package]
name="projector"
edition="2021"
version="0.1.0"

[dependencies]
exact-linux={path="sdk/host/linux",features=["vulkan-canvas"]}
exact-core-engine={path="sdk/engine/core-engine",features=["canvas-draw"]}
exact-data-seam={path="sdk/data/seam"}
exact-scene={path="sdk/scene"}
"#;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Setting {
    drawers: Vec<String>,
    projector: Option<String>,
    artwork: Option<String>,
    page: Option<Vec<String>>,
    /// Type name in `data/src/lib.rs` implementing `DrawingSource + Default` when using compiled
    /// app code (`app.rs` / `app.c`) without `rust.module.package`. Defaults to `Drawing`.
    #[serde(default)]
    source: Option<String>,
}

pub(super) fn setting(root: &Path) -> Result<Option<Setting>, String> {
    use serde::Deserialize;
    contract::Manifest::read(root)?
        .json
        .pointer("/host/linux/drawing")
        .map(|value| Setting::deserialize(value).map_err(|e| format!("host.linux.drawing: {e}")))
        .transpose()
}

impl Setting {
    pub(super) fn prepare(
        self,
        root: &Path,
        plan: &exact_plan::Plan,
        name: &str,
        release: Option<api::delivery::Release<'_>>,
    ) -> Result<api::App, api::Refusals> {
        let selected = live::selection(root, name)?;
        live::refuse_grants(root)?;
        if !selected.drawing {
            return Err(
                "Add a matching exact_logic_abi::export_draw! to the Linux query module.".into(),
            );
        }
        let bind = |name: String| {
            let surface = plan
                .surfaces
                .iter()
                .find(|s| plan.str(s.name) == name)
                .ok_or_else(|| format!("No Contract canvas uses {name}."))?;
            Ok::<_, String>((name, surface.args.len as usize))
        };
        let roles = api::activity::Drawing {
            drawers: self
                .drawers
                .into_iter()
                .map(bind)
                .collect::<Result<_, _>>()?,
            projector: self.projector.map(bind).transpose()?,
            artwork: self.artwork.map(bind).transpose()?,
        };
        let app = match self.page {
            Some(names) => roles.product_with_page(
                root,
                plan,
                name,
                release,
                &names.iter().map(String::as_str).collect::<Vec<_>>(),
            )?,
            None => roles.product(root, plan, name, release)?,
        };
        files(root, &selected, roles.needs_projector_crate())?;
        Ok(app)
    }

    pub(super) fn prepare_app_code(
        self,
        root: &Path,
        plan: &exact_plan::Plan,
        code: api::app_code::AppCode,
        release: Option<api::delivery::Release<'_>>,
    ) -> Result<api::App, api::Refusals> {
        let bind = |name: String| {
            let surface = plan
                .surfaces
                .iter()
                .find(|s| plan.str(s.name) == name)
                .ok_or_else(|| format!("No Contract canvas uses {name}."))?;
            Ok::<_, String>((name, surface.args.len as usize))
        };
        let roles = api::activity::Drawing {
            drawers: self
                .drawers
                .into_iter()
                .map(bind)
                .collect::<Result<_, _>>()?,
            projector: self.projector.map(bind).transpose()?,
            artwork: self.artwork.map(bind).transpose()?,
        };
        let source_name = self.source.unwrap_or_else(|| "Drawing".to_owned());
        if source_name.is_empty()
            || !source_name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | ':'))
        {
            return Err(
                "host.linux.drawing.source must name a Rust type in data/src/lib.rs.".into(),
            );
        }
        let page_refs = self
            .page
            .as_ref()
            .map(|names| names.iter().map(String::as_str).collect::<Vec<_>>());
        let app = roles.product_with_app_code(
            root,
            plan,
            &source_name,
            code,
            page_refs.as_deref(),
            release,
        )?;
        collect_local_files(root, roles.needs_projector_crate())?;
        Ok(app)
    }
}

fn collect_local_files(root: &Path, projector: bool) -> Result<Files, String> {
    fn collect(root: &Path, dir: &Path, files: &mut Files) -> std::io::Result<()> {
        for entry in fs::read_dir(root.join(dir))? {
            let entry = entry?;
            let rel = dir.join(entry.file_name());
            let ty = entry.file_type()?;
            if ty.is_dir() {
                collect(root, &rel, files)?;
            } else if ty.is_file() && rel.extension().is_some_and(|e| e == "rs") {
                files.insert(rel, fs::read(entry.path())?);
            } else {
                return Err(std::io::Error::other(format!(
                    "Expected local Rust sources under {}",
                    dir.display()
                )));
            }
        }
        Ok(())
    }
    let root = root.canonicalize().map_err(io)?;
    let mut out = Files::new();
    for part in ["data", "projector"] {
        if part == "projector" && !projector {
            continue;
        }
        let dir = Path::new(part).join("src");
        let path = root.join(&dir);
        if path.canonicalize().as_ref().ok() != Some(&path) || !path.join("lib.rs").is_file() {
            return Err(format!(
                "Provide a local {part}/src/lib.rs for the Linux drawing presenter."
            ));
        }
        if part == "projector"
            && (root.join("projector/build.rs").exists()
                || root.join("projector/Cargo.toml").exists())
        {
            return Err("The Linux SDK supplies the projector manifest. Keep only its Rust sources under projector/src.".into());
        }
        collect(&root, &dir, &mut out).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

type Files = std::collections::BTreeMap<PathBuf, Vec<u8>>;

#[derive(PartialEq, Eq)]
struct Sources {
    /// What the build copies.
    files: Files,
    /// The digest of a data crate that stays in its place.
    data: Option<[u8; 32]>,
}

/// The Rust files that the build copies. A data crate with inputs of its own stays in its place.
fn files(root: &Path, selected: &live::Selection, projector: bool) -> Result<Files, String> {
    fn collect(root: &Path, dir: &Path, files: &mut Files) -> std::io::Result<()> {
        for entry in fs::read_dir(root.join(dir))? {
            let entry = entry?;
            let rel = dir.join(entry.file_name());
            let ty = entry.file_type()?;
            if ty.is_dir() {
                collect(root, &rel, files)?;
            } else if ty.is_file() && rel.extension().is_some_and(|e| e == "rs") {
                files.insert(rel, fs::read(entry.path())?);
            } else {
                return Err(std::io::Error::other(format!(
                    "Expected local Rust sources under {}",
                    dir.display()
                )));
            }
        }
        Ok(())
    }
    let root = root.canonicalize().map_err(io)?;
    let mut files = Files::new();
    for part in ["data", "projector"] {
        if (part == "projector" && !projector)
            || (part == "data" && selected.supply == Supply::SdkAndApp)
        {
            continue;
        }
        let dir = Path::new(part).join("src");
        let path = root.join(&dir);
        if path.canonicalize().as_ref().ok() != Some(&path) || !path.join("lib.rs").is_file() {
            return Err(format!(
                "Provide a local {part}/src/lib.rs for the Linux drawing presenter."
            ));
        }
        if part == "projector"
            && (root.join("projector/build.rs").exists()
                || root.join("projector/Cargo.toml").exists())
        {
            return Err("The Linux SDK supplies the projector manifest. Keep only its Rust sources under projector/src.".into());
        }
        collect(&root, &dir, &mut files).map_err(|e| e.to_string())?;
    }
    Ok(files)
}

fn sources(root: &Path, selected: &live::Selection, projector: bool) -> Result<Sources, String> {
    let own = selected.supply == Supply::SdkAndApp;
    let data = own.then(|| data_inputs(selected)?.sources()).transpose()?;
    Ok(Sources {
        files: files(root, selected, projector)?,
        data,
    })
}

fn source_digest(inputs: &Sources, unit: &str) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    hash.update(Sha256::digest(unit.as_bytes()));
    for (path, bytes) in &inputs.files {
        hash.update(Sha256::digest(path.as_os_str().as_encoded_bytes()));
        hash.update(Sha256::digest(bytes));
    }
    if let Some(data) = inputs.data {
        hash.update(data);
    }
    hash.finalize().into()
}

pub(super) fn check_sources(
    root: &Path,
    app: &api::App,
    native: &api::delivery::linked::Native,
) -> Result<(), String> {
    let receipt = api::live::receipt(app).ok_or("Missing drawing worker")?;
    let (roles, _) = api::live::drawing(app).ok_or("Missing drawing roles")?;
    let selection = live::selection(root, &receipt.package)?;
    let inputs = sources(root, &selection, roles.needs_projector_crate())?;
    if source_digest(&inputs, &selection.constructor) != native.sources {
        return Err(
            "The Linux data or projector sources changed. Make a new native release.".into(),
        );
    }
    Ok(())
}

fn io(error: impl std::fmt::Display) -> String {
    format!("Linux drawing build: {error}")
}

pub(super) fn workspace(
    dir: &Path,
    sdk: &Path,
    selected: &live::Selection,
    files: &Files,
    feature: &str,
    projector: bool,
) -> Result<(), String> {
    let own = selected.supply == Supply::SdkAndApp;
    // Cargo takes two paths to one crate for two crates, so use the one in the app's manifest.
    let named = if own { &selected.sdk } else { sdk };
    let write = |path: &Path, bytes: &[u8]| {
        let file = dir.join(path);
        fs::create_dir_all(file.parent().unwrap()).map_err(io)?;
        fs::write(file, bytes).map_err(io)
    };
    for (path, bytes) in files {
        write(path, bytes)?;
    }
    if !projector {
        write(Path::new("projector/src/lib.rs"), b"")?;
    }
    for (name, template) in [
        ("Cargo.toml", HOST),
        ("data/Cargo.toml", DATA),
        ("projector/Cargo.toml", PROJECTOR),
    ] {
        if own && name == "data/Cargo.toml" {
            continue;
        }
        let mut manifest = template
            .replace("FEATURE", feature)
            .parse::<toml::Table>()
            .map_err(io)?;
        for (_, dep) in manifest["dependencies"].as_table_mut().unwrap().iter_mut() {
            if let Some(path) = dep["path"].as_str().unwrap().strip_prefix("sdk/") {
                dep["path"] = toml::Value::try_from(named.join(path)).map_err(io)?;
            }
        }
        let mut patches = String::new();
        if own && name == "Cargo.toml" {
            manifest["workspace"]["members"] = toml::Value::Array(vec!["projector".into()]);
            let dependencies = manifest["dependencies"].as_table_mut().unwrap();
            dependencies["app-data"] = app_data(selected)?;
            dependencies["projector"]["path"] =
                toml::Value::try_from(dir.join("projector")).map_err(io)?;
            patches = app_patches(&selected.data, sdk)?;
        }
        let manifest = toml::to_string(&manifest).map_err(io)?;
        write(Path::new(name), format!("{manifest}{patches}").as_bytes())?;
    }
    Ok(())
}

struct Build<'a> {
    sdk: &'a Path,
    dir: &'a Path,
    target: &'a Path,
    plan: &'a exact_plan::Plan,
    release: bool,
    projector: bool,
    /// What a data crate that stays in its place brings.
    app: Option<&'a Inputs>,
}

/// The SDK's compiler, for `RUSTUP_TOOLCHAIN`. The generated package is in a folder of its own,
/// where rustup finds no `rust-toolchain.toml`.
fn toolchain() -> Result<String, String> {
    let pinned = include_str!("../../../../rust-toolchain.toml")
        .parse::<toml::Table>()
        .map_err(io)?;
    Ok(pinned["toolchain"]["channel"].as_str().unwrap().into())
}

impl Build<'_> {
    /// Cargo on the generated package, with the SDK's crates alone.
    fn sdk_cargo(&self) -> Result<Command, String> {
        let mut cmd = Command::new("cargo");
        cmd.current_dir("/")
            .env_clear()
            .env("RUSTFLAGS", "--cfg exact_canvas_draw --cfg exact_app_calls")
            .env("CARGO_HOME", self.dir.join("cargo-home"))
            .env("RUSTUP_TOOLCHAIN", toolchain()?)
            .args([
                "build",
                "--frozen",
                "--quiet",
                "--config",
                "source.crates-io.replace-with='sdk'",
                "--config",
            ])
            .arg(format!(
                "source.sdk.directory={}",
                toml::Value::try_from(self.sdk.join("vendor")).map_err(io)?
            ))
            .arg("--manifest-path")
            .arg(self.dir.join("Cargo.toml"));
        Ok(cmd)
    }

    fn product(&self, bin: &str) -> PathBuf {
        let profile = if self.release { "release" } else { "debug" };
        self.target.join(profile).join(bin)
    }

    fn command(&self, bin: &str) -> Result<Command, String> {
        let Self {
            sdk,
            dir,
            target,
            plan,
            release,
            projector,
            app,
        } = *self;
        let mut cmd = match app {
            Some(inputs) => {
                let mut cmd = inputs.cargo("build", dir, target)?;
                inputs.configure(&mut cmd, &["exact_canvas_draw", "exact_app_calls"])?;
                cmd
            }
            None => self.sdk_cargo()?,
        };
        for key in [
            "HOME",
            "PATH",
            "TMPDIR",
            "RUSTUP_HOME",
            "LD_LIBRARY_PATH",
            "PKG_CONFIG",
            "PKG_CONFIG_PATH",
            "PKG_CONFIG_SYSROOT_DIR",
            "EXACT_SPIRV_VAL",
            "CARGO_BUILD_JOBS",
        ] {
            if let Some(value) = std::env::var_os(key) {
                cmd.env(key, value);
            }
        }
        select_reports(&mut cmd, plan);
        cmd.env(
            "EXACT_VULKAN_MANIFEST_SHA256",
            fs::read_to_string(sdk.join("canvas.sha256"))
                .map_err(io)?
                .trim(),
        )
        .arg("--target-dir")
        .arg(target)
        .args(["--bin", bin]);
        if release {
            cmd.arg("--release");
        }
        if projector {
            cmd.args(["--features", "projector"]);
        }
        Ok(cmd)
    }

    fn compile(&self, bin: &str, output_path: PathBuf) -> Result<(), String> {
        let output = self.command(bin)?.output().map_err(io)?;
        if !output.status.success() {
            return Err(io(String::from_utf8_lossy(&output.stderr)));
        }
        fs::copy(self.product(bin), output_path).map_err(io)?;
        Ok(())
    }
}

// Both binaries compile the same immutable snapshot. Only the launcher uses
// the projector. The worker speaks the ordinary query carrier protocol. The result has the files
// outside the app's crates that the build read.
pub(super) fn link(
    root: &Path,
    app: &api::App,
    plan: &exact_plan::Plan,
    release: bool,
    out: &Path,
    updates: Option<(&mut updates::Package, &str)>,
) -> Result<BTreeSet<PathBuf>, String> {
    if app.app_code.is_some() {
        return link_app_code(root, app, plan, release, out);
    }
    let receipt = api::live::receipt(app).ok_or("Missing drawing worker")?;
    let (roles, page) = api::live::drawing(app).ok_or("Missing drawing roles")?;
    let selected = live::selection(root, &receipt.package)?;
    if !selected.drawing {
        return Err("Restore the declared drawing export.".into());
    }
    let projector = roles.needs_projector_crate();
    let inputs = sources(root, &selected, projector)?;
    let sdk = selected.sdk.canonicalize().map_err(io)?;
    let (lock, feature, launch) = if page {
        (
            "DrawingPage.lock",
            "page-activities",
            "installed_vulkan_page",
        )
    } else {
        ("Drawing.lock", "vulkan-canvas", "installed_vulkan")
    };
    let (lock, feature, launch) = if let Some((update, _)) = &updates {
        let features = if update.live() {
            format!(r#"{feature}","signed-network","signed-live"#)
        } else {
            format!(r#"{feature}","signed-network"#)
        };
        (
            lock.replace(".lock", "Updates.lock"),
            features,
            "updated_vulkan",
        )
    } else {
        (lock.to_owned(), feature.to_owned(), launch)
    };
    let lock = fs::read(sdk.join(&lock))
        .map_err(|e| format!("Install a matching Linux SDK with {lock}: {e}"))?;
    if fs::read(sdk.join("rust-toolchain.toml")).map_err(io)?
        != include_bytes!("../../../../rust-toolchain.toml")
    {
        return Err("Linux drawing SDK requires a different Rust toolchain.".into());
    }
    let sdk_id = crate::ops::providers::sdk_identity(&sdk).map_err(io)?;
    let target = root
        .join("target/exact-linux/drawing")
        .join(exact_delivery::encode_hex(sdk_id));
    fs::create_dir_all(&target).map_err(io)?;
    let target = target.canonicalize().map_err(io)?;
    let guard = fs::File::create(target.join("build.lock")).map_err(io)?;
    guard.lock().map_err(io)?;
    let tmp = tempfile::tempdir().map_err(io)?;
    let dir = tmp.path();
    workspace(dir, &sdk, &selected, &inputs.files, &feature, projector)?;
    let own = if selected.supply == Supply::SdkAndApp {
        let manifest = fs::read_to_string(dir.join("Cargo.toml")).map_err(io)?;
        let own = brought(&selected, manifest, String::from_utf8(lock).map_err(io)?)?;
        own.lock(dir, &target)?;
        Some(own)
    } else {
        fs::write(dir.join("Cargo.lock"), lock).map_err(io)?;
        None
    };
    let unit = &selected.constructor;
    let source = if selected.stateful {
        construct(unit)
    } else {
        format!("app_data::{unit}")
    };
    let queries = format!("fn main() {{ exact_engine_carrier::serve({source}); }}");
    fs::write(dir.join("queries.rs"), queries).map_err(io)?;
    let projection = if roles.projector.is_some() {
        "Some(Box::new(projector::Projection))"
    } else {
        "None"
    };
    let (launch, hosts) = if roles.artwork.is_some() {
        let hosts = format!(
            "canvas::Hosts{{projector:{projection},artwork:Some(Box::new(projector::Composition))}}"
        );
        (format!("{launch}_with_hosts"), hosts)
    } else {
        (launch.to_owned(), projection.to_owned())
    };
    let checksum = if updates.is_some() {
        ""
    } else {
        r#"include_bytes!("checksum.bin"),"#
    };
    let launcher = format!(
        r#"
use exact_linux::desktop::canvas;
fn main()->Result<(),String>{{
    canvas::{launch}::<_,canvas::Motion>({checksum}canvas::BackingScale::Window,||{{
        ({source},{hosts})
    }})
}}
"#
    );
    fs::write(dir.join("presenter.rs"), launcher).map_err(io)?;

    let build = Build {
        sdk: &sdk,
        dir,
        target: &target,
        plan,
        release,
        projector,
        app: own.as_ref(),
    };
    build.compile("queries", out.join(api::live::FILE))?;
    if updates.is_none() {
        let mut bound = app.clone();
        api::live::seal(&mut bound, plan, &out.join(api::live::FILE))?;
        let bytes = api::encode(&bound, plan)?;
        fs::write(dir.join("checksum.bin"), &bytes[..32]).map_err(io)?;
        fs::write(out.join("app.exact"), bytes).map_err(io)?;
    }
    build.compile("presenter", out.join("app"))?;
    if own.is_some() && updates.is_some() {
        // A later content build compares the sources without building them.
        let data = data_inputs(&selected)?;
        for bin in ["queries", "presenter"] {
            let mut uncovered = data.uncovered(&build.product(bin), [dir, &target])?;
            // The SDK's shader build reads this tool.
            if let Some(tool) = std::env::var_os("EXACT_SPIRV_VAL") {
                uncovered.remove(Path::new(&tool));
            }
            if let Some(file) = uncovered.first() {
                return Err(format!(
                    "The data crate reads {}. An app with signed updates needs that file inside data/ or another local crate.",
                    file.display()
                ));
            }
        }
    }
    if let Some((package, version)) = updates {
        use api::delivery::linked::{measure, Native};
        package.bind(
            out,
            app,
            plan,
            Native {
                sources: source_digest(&inputs, unit),
                version: version.to_owned(),
                presenter: measure(fs::File::open(out.join("app")).map_err(io)?)?,
                worker: measure(fs::File::open(out.join(api::live::FILE)).map_err(io)?)?,
            },
        )?;
    }
    if live::selection(root, &receipt.package)? != selected
        || sources(root, &selected, projector)? != inputs
        || crate::ops::providers::sdk_identity(&sdk).map_err(io)? != sdk_id
    {
        return Err("Drawing inputs changed during the build. Build again.".into());
    }
    live::check_lock(root, app)?;
    let probe = Command::new(out.join("app"))
        .arg("--protocol")
        .output()
        .map_err(io)?;
    if !probe.status.success()
        || String::from_utf8_lossy(&probe.stdout).trim()
            != api::Provider::DrawingActivities.protocol()
    {
        return Err("The drawing SDK and CLI protocols do not match.".into());
    }
    let others = |own: &Inputs| own.others(&build.product("presenter"), [dir, &target]);
    Ok(own.as_ref().map(others).transpose()?.unwrap_or_default())
}

/// Cargo on the presenter of an app with compiled app code.
fn app_code_cargo(
    sdk: &Path,
    dir: &Path,
    target: &Path,
    plan: &exact_plan::Plan,
    release: bool,
    projector: bool,
) -> Result<Command, String> {
    let mut cmd = Command::new("cargo");
    cmd.current_dir(dir)
        .env("RUSTUP_TOOLCHAIN", toolchain()?)
        .env("RUSTFLAGS", "--cfg exact_canvas_draw --cfg exact_app_calls")
        .args(["build", "--offline", "--quiet", "--manifest-path"])
        .arg(dir.join("Cargo.toml"))
        .arg("--target-dir")
        .arg(target)
        .args(["--bin", "presenter"]);
    select_reports(&mut cmd, plan);
    if release {
        cmd.arg("--release");
    }
    if projector {
        cmd.args(["--features", "projector"]);
    }
    if let Ok(digest) = fs::read_to_string(sdk.join("canvas.sha256")) {
        cmd.env("EXACT_VULKAN_MANIFEST_SHA256", digest.trim());
    }
    Ok(cmd)
}

fn link_app_code(
    root: &Path,
    app: &api::App,
    plan: &exact_plan::Plan,
    release: bool,
    out: &Path,
) -> Result<BTreeSet<PathBuf>, String> {
    let receipt = api::live::receipt(app).ok_or("Missing drawing source")?;
    let (roles, page) = api::live::drawing(app).ok_or("Missing drawing roles")?;
    let projector = roles.needs_projector_crate();
    let files = collect_local_files(root, projector)?;
    let sdk = providers::sdk_root()?;
    let sdk = sdk.canonicalize().map_err(io)?;
    if fs::read(sdk.join("rust-toolchain.toml")).map_err(io)?
        != include_bytes!("../../../../rust-toolchain.toml")
    {
        return Err("Linux drawing SDK requires a different Rust toolchain.".into());
    }
    let lib_path = out.join(api::app_code::FILE);
    let read = stage::build_app_code(
        root,
        &root.join("target/exact-linux/app-code"),
        exact_library_build::Host::Linux,
        plan,
        release,
        &lib_path,
    )?;
    let mut bound = app.clone();
    let http = if let Some(code) = &mut bound.app_code {
        code.seal(&lib_path)?;
        code.http
    } else {
        false
    };
    let bytes = api::encode(&bound, plan)?;
    fs::write(out.join("app.exact"), &bytes).map_err(io)?;

    let sdk_id = if sdk == contract::root::checkout() {
        use sha2::{Digest, Sha256};
        Sha256::digest(sdk.as_os_str().as_encoded_bytes()).into()
    } else {
        crate::ops::providers::sdk_identity(&sdk).map_err(io)?
    };
    let target = root
        .join("target/exact-linux/drawing")
        .join(exact_delivery::encode_hex(sdk_id));
    fs::create_dir_all(&target).map_err(io)?;
    let target = target.canonicalize().map_err(io)?;
    let guard = fs::File::create(target.join("build.lock")).map_err(io)?;
    guard.lock().map_err(io)?;
    let tmp = tempfile::tempdir().map_err(io)?;
    let dir = tmp.path();

    let write = |path: &Path, data: &[u8]| {
        let file = dir.join(path);
        fs::create_dir_all(file.parent().unwrap()).map_err(io)?;
        fs::write(file, data).map_err(io)
    };
    for (path, data) in &files {
        write(path, data)?;
    }
    if !projector {
        write(Path::new("projector/src/lib.rs"), b"")?;
    }
    let base_feature = if page {
        "page-activities"
    } else {
        "vulkan-canvas"
    };
    let app_code_feature = if http { "app-code-http" } else { "app-code" };
    let mut features = format!(r#"{base_feature}", "{app_code_feature}"#);
    if let Some(code) = &bound.app_code {
        for svc in &code.services {
            match svc.as_str() {
                "timers" => features.push_str(r#"", "app-code-timers"#),
                "life" => features.push_str(r#"", "app-code-life"#),
                "secrets" => features.push_str(r#"", "app-code-secrets"#),
                "files" => features.push_str(r#"", "app-code-files"#),
                "background" => features.push_str(r#"", "app-code-background"#),
                _ => {}
            }
        }
    }
    for (name, template) in [
        ("Cargo.toml", HOST),
        ("data/Cargo.toml", DATA),
        ("projector/Cargo.toml", PROJECTOR),
    ] {
        let mut manifest = template
            .replace("FEATURE", &features)
            .parse::<toml::Table>()
            .map_err(io)?;
        for (_, dep) in manifest["dependencies"].as_table_mut().unwrap().iter_mut() {
            if let Some(path) = dep["path"].as_str().unwrap().strip_prefix("sdk/") {
                dep["path"] = toml::Value::try_from(sdk.join(path)).map_err(io)?;
            }
        }
        if name == "Cargo.toml" {
            if let Some(bins) = manifest.get_mut("bin").and_then(|v| v.as_array_mut()) {
                bins.retain(|b| b.get("name").and_then(|n| n.as_str()) != Some("queries"));
            }
        }
        let manifest = toml::to_string(&manifest).map_err(io)?;
        write(Path::new(name), manifest.as_bytes())?;
    }
    fs::write(dir.join("checksum.bin"), &bytes[..32]).map_err(io)?;
    fs::copy(sdk.join("Cargo.lock"), dir.join("Cargo.lock")).map_err(io)?;

    let projection = if roles.projector.is_some() {
        "Some(Box::new(projector::Projection))"
    } else {
        "None"
    };
    let launch_base = if page {
        "installed_vulkan_page_app_code"
    } else {
        "installed_vulkan_app_code"
    };
    let (launch, hosts) = if roles.artwork.is_some() {
        let hosts = format!(
            "canvas::Hosts{{projector:{projection},artwork:Some(Box::new(projector::Composition))}}"
        );
        (format!("{launch_base}_with_hosts"), hosts)
    } else {
        (launch_base.to_owned(), projection.to_owned())
    };
    let source = format!("app_data::{}::default()", receipt.package);
    let launcher = format!(
        r#"
use exact_linux::desktop::canvas;
fn main()->Result<(),String>{{
    canvas::{launch}::<_,canvas::Motion>(include_bytes!("checksum.bin"),canvas::BackingScale::Window,||{{
        ({source},{hosts})
    }})
}}
"#
    );
    fs::write(dir.join("presenter.rs"), launcher).map_err(io)?;

    let mut cmd = app_code_cargo(&sdk, dir, &target, plan, release, projector)?;
    let output = cmd.output().map_err(io)?;
    if !output.status.success() {
        return Err(io(String::from_utf8_lossy(&output.stderr)));
    }
    let profile = if release { "release" } else { "debug" };
    fs::copy(target.join(profile).join("presenter"), out.join("app")).map_err(io)?;

    let probe = Command::new(out.join("app"))
        .arg("--protocol")
        .output()
        .map_err(io)?;
    if !probe.status.success()
        || String::from_utf8_lossy(&probe.stdout).trim()
            != api::Provider::DrawingActivities.protocol()
    {
        return Err("The drawing SDK and CLI protocols do not match.".into());
    }
    Ok(read)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drawing_presenter_links_only_the_reports_a_close_guard_can_read() {
        let source = r#"component App:
  collect:
    dirty: bool = any
  action leave:
    if dirty:
      preventDefault()
  view:
    column beforeunload=leave:
      Draft()
component Draft:
  report:
    dirty = true
  view:
    text "Draft"
"#;
        let sdk = tempfile::tempdir().unwrap();
        fs::write(sdk.path().join("canvas.sha256"), "").unwrap();
        let dir = Path::new("/app");
        let check = |source: &str, expected: &str| {
            let plan = contract::compile(source).unwrap();
            let build = Build {
                sdk: sdk.path(),
                dir,
                target: dir,
                plan: &plan,
                release: true,
                projector: false,
                app: None,
            };
            for cmd in [
                build.command("presenter").unwrap(),
                app_code_cargo(sdk.path(), dir, dir, &plan, true, false).unwrap(),
            ] {
                let mut vars = cmd.get_envs();
                let reports = vars.find(|(name, _)| *name == "EXACT_DESKTOP_REPORTS");
                let value = reports.and_then(|(_, value)| value);
                assert_eq!(value, Some(expected.as_ref()), "{cmd:?}");
            }
        };
        check(source, "1");
        check(&source.replace("  report:\n    dirty = true\n", ""), "0");
        let open = source.replace(" beforeunload=leave", "");
        check(&open.replace("if dirty:", "if false:"), "0");
    }

    #[test]
    fn both_links_run_cargo_with_the_compiler_of_the_sdk() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().unwrap();
        let (dir, bin) = (temp.path(), temp.path().join("bin"));
        fs::create_dir(&bin).unwrap();
        fs::write(dir.join("canvas.sha256"), "").unwrap();
        // It records what it was started with.
        let script = "#!/bin/sh\nprintf '%s\\n' \"$RUSTUP_TOOLCHAIN\" \"$@\"\n";
        fs::write(bin.join("cargo"), script).unwrap();
        fs::set_permissions(bin.join("cargo"), fs::Permissions::from_mode(0o755)).unwrap();
        let plan = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
        let build = Build {
            sdk: dir,
            dir,
            target: dir,
            plan: &plan,
            release: false,
            projector: false,
            app: None,
        };
        let pinned = include_str!("../../../../rust-toolchain.toml");
        for mut cmd in [
            build.command("presenter").unwrap(),
            app_code_cargo(dir, dir, dir, &plan, false, false).unwrap(),
        ] {
            let output = cmd.env("PATH", &bin).output().unwrap();
            let said = String::from_utf8(output.stdout).unwrap();
            let lines: Vec<_> = said.lines().collect();
            let compiler = lines[0];
            assert!(!compiler.is_empty(), "no compiler is named: {said}");
            assert!(
                pinned.contains(&format!("channel = \"{compiler}\"")),
                "{said}"
            );
            assert_eq!(lines[1], "build", "{said}");
        }
    }
}
