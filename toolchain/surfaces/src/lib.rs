//! `surfaces` in `app.json`: canvases that an app's own Rust type draws (LLP 1009). The Apple and
//! the Android build share this reading of them and the bake of their shaders. A table has a row
//! for each, whose value is the type's path and so holds a `::`.
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub mod capture;
pub mod shader;

pub type Result<T> = std::result::Result<T, String>;
/// The Rust type, or the world's package, of each canvas surface.
pub type Rows = BTreeMap<String, String>;

pub use contract::surfaces::{crate_name, declare as declared, drawer};

/// A path dependency's directory, read from a Cargo manifest's table, with a
/// relative path taken from `base`.
fn path_of(entry: &toml::Value, base: &Path) -> Option<PathBuf> {
    let path = Path::new(entry.get("path")?.as_str()?);
    Some(base.join(path))
}

pub fn dependency(table: &toml::Value, base: &Path, name: &str) -> Option<PathBuf> {
    path_of(table.get("dependencies")?.get(name)?, base)
}

pub fn package_name(manifest: &toml::Value) -> Option<&str> {
    manifest.get("package")?.get("name")?.as_str()
}

/// The `Cargo.toml` in `dir`.
pub fn read_manifest(dir: &Path) -> Result<toml::Value> {
    let path = dir.join("Cargo.toml");
    let text =
        fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    toml::from_str(&text).map_err(|e| format!("cannot parse {}: {e}", path.display()))
}

/// The app's `[patch]` tables with each relative path taken from `app_dir`, for a crate that the
/// build writes in another folder.
pub fn patches(app: &toml::Value, app_dir: &Path) -> toml::map::Map<String, toml::Value> {
    let mut patches = toml::map::Map::new();
    for (registry, table) in app
        .get("patch")
        .and_then(|p| p.as_table())
        .into_iter()
        .flatten()
    {
        let mut rebased = toml::map::Map::new();
        for (name, patch) in table.as_table().into_iter().flatten() {
            let mut patch = patch.clone();
            if let (Some(dir), Some(fields)) = (path_of(&patch, app_dir), patch.as_table_mut()) {
                fields.insert("path".into(), dir.display().to_string().into());
            }
            rebased.insert(name.clone(), patch);
        }
        patches.insert(registry.clone(), toml::Value::Table(rebased));
    }
    patches
}

/// Whether an app's own type draws one of the rows.
pub fn has_drawer(rows: &Rows) -> bool {
    rows.values().any(|row| drawer(row).is_some())
}

const CANVAS: u8 = exact_schema::NodeType::Canvas as u8;

/// Whether a canvas has an action for what a surface sends.
pub fn hears_surfaces(plan: &exact_plan::Plan) -> bool {
    use exact_plan::EventKind::{Error, Message};
    [Error, Message].into_iter().any(|event| {
        exact_core_plan::native_tables::listeners(plan, event)
            .any(|(_, node)| node.node_type == CANVAS)
    })
}

/// Refuses each canvas that no row draws, `error=` on one that no surface draws, and arguments to
/// a game.
pub fn canvas_refusals(plan: &exact_plan::Plan, rows: &Rows) -> Vec<String> {
    let mut refusals = BTreeSet::new();
    let fails: BTreeSet<_> =
        exact_core_plan::native_tables::listeners(plan, exact_plan::EventKind::Error)
            .map(|(id, _)| id)
            .collect();
    let any = has_drawer(rows);
    let nodes = (0u32..).map(exact_plan::NodesId).zip(plan.nodes.iter());
    for (node, id) in nodes
        .filter(|(_, n)| n.node_type == CANVAS)
        .filter_map(|(node, n)| Some((node, n.surface?)))
    {
        let surface = plan.surface(id);
        let name = plan.str(surface.name);
        let row = rows.get(name).map(|row| drawer(row));
        if row == Some(None) && surface.args.len != 0 {
            refusals.insert(contract::surfaces::game_arguments(name));
        }
        let coloured = surface.args.iter().any(|arg| plan.is_surface_color(arg));
        match row {
            None if coloured => refusals.insert(contract::surfaces::takes_no_colour(name)),
            None if any => refusals.insert(contract::surfaces::undrawn(name)),
            None | Some(None) if fails.contains(&node) => refusals.insert(format!(
                "surface {name:?} raises no error. Remove error= from its canvas."
            )),
            _ => false,
        };
    }
    refusals.into_iter().collect()
}

/// The name and the type of each argument that a canvas passes, by surface, as
/// `contract::SourceMap::surface_calls` answers them.
pub use contract::SurfaceCalls as Calls;

/// The package of the app's `Cargo.toml` that a type's path calls `krate`.
pub fn package(app: &toml::Value, krate: &str) -> String {
    let listed = app.get("dependencies").and_then(toml::Value::as_table);
    package_name(app)
        .into_iter()
        .chain(
            listed
                .into_iter()
                .flat_map(|t| t.keys().map(String::as_str)),
        )
        .find(|package| crate_name(package).as_deref() == Some(krate))
        .unwrap_or(krate)
        .into()
}

/// The checkout by the path that the crate in `dir` gives it, for Cargo takes two paths to
/// one crate as two crates.
pub fn engine(root: &Path, dir: &Path) -> Option<PathBuf> {
    engine_of(root, dir, "exact-gpu-surface", "gpu/surface")
}

/// As [`engine`], by the dependency on `package`, which the checkout has at `place`, two folders
/// down.
pub fn engine_of(root: &Path, dir: &Path, package: &str, place: &str) -> Option<PathBuf> {
    let manifest = read_manifest(dir).ok()?;
    let targets = manifest.get("target").and_then(toml::Value::as_table);
    let path = std::iter::once(&manifest)
        .chain(targets.into_iter().flat_map(|all| all.values()))
        .find_map(|table| dependency(table, dir, package))?;
    let own = root.join(place).canonicalize().ok()?;
    let same = path.ends_with(place) && path.canonicalize().ok()? == own;
    same.then(|| path.ancestors().nth(2).unwrap().into())
}

pub fn shader_file(index: usize) -> String {
    format!("surface-{index}.shaders")
}

/// What a surface's shaders are baked for.
#[derive(Clone, Copy)]
pub enum Target {
    /// A variant of `exact_gpu_manifest::MetalTarget`.
    Metal(&'static str),
    /// SPIR-V, which the pinned `spirv-val` checks.
    Vulkan,
    Web,
}

/// The lock that [`refresh_lock`] last copied, as its owner wrote it.
pub const APP_LOCK: &str = "app.lock";

/// Gives the crate that a build writes in `dir` the versions of `lock`. Cargo adds the crate's own
/// packages to its `Cargo.lock`, which stays as it is until `lock` changes.
pub fn refresh_lock(lock: &Path, dir: &Path) -> std::io::Result<()> {
    let (own, copied) = (dir.join("Cargo.lock"), dir.join(APP_LOCK));
    let current = fs::read(lock)?;
    if own.is_file() && fs::read(&copied).is_ok_and(|last| last == current) {
        return Ok(());
    }
    fs::write(own, &current)?;
    fs::write(copied, current)
}

/// Compiles the pipelines that each surface declares into `crate_dir`, which holds the table, and
/// answers their bundles. The program that does it links the surface's crate, so the crate must
/// build here. `lock` is the app's, or its [`APP_LOCK`]. `built` keeps what Cargo builds for it.
pub fn bake(
    root: &Path,
    (rows, calls): (&Rows, &Calls),
    dirs: &BTreeMap<String, PathBuf>,
    lock: Option<&Path>,
    target: Target,
    (crate_dir, built): (&Path, &Path),
) -> Result<Vec<Vec<u8>>> {
    let mut crates = BTreeMap::<&str, Vec<(usize, &str, &str)>>::new();
    for (index, (name, row)) in rows.iter().enumerate() {
        if let Some((krate, path)) = drawer(row) {
            crates.entry(krate).or_default().push((index, name, path));
        }
    }
    let platform = match target {
        Target::Web => String::new(),
        Target::Metal(platform) => format!("exact_gpu_manifest::MetalTarget::{platform}"),
        Target::Vulkan => {
            let tool = std::env::var("EXACT_SPIRV_VAL").unwrap_or_else(|_| "spirv-val".into());
            format!("exact_gpu_bake::Spirv({tool:?})")
        }
    };
    let table = read_manifest(crate_dir)?;
    let mut bundles = Vec::new();
    for (krate, surfaces) in crates {
        let dir = &dirs[surfaces[0].1];
        let engine = engine(root, dir).unwrap_or_else(|| root.into());
        let mut dependencies = toml::map::Map::new();
        for (name, path) in [
            ("exact-gpu-bake", engine.join("gpu/bake")),
            ("exact-gpu-manifest", engine.join("gpu/manifest")),
        ] {
            dependencies.insert(name.into(), path_dependency(&path));
        }
        if let Target::Vulkan = target {
            let baker = dependencies["exact-gpu-bake"].as_table_mut();
            let features = vec!["vulkan"].into();
            baker.expect("a table").insert("features".into(), features);
        }
        let mut package = path_dependency(dir);
        let fields = package.as_table_mut().expect("a table");
        let own = read_manifest(dir)?;
        fields.insert("package".into(), package_name(&own).unwrap_or(krate).into());
        dependencies.insert(krate.into(), package);
        let mut manifest = toml::toml! {
            [workspace]

            [package]
            name = "exact-surface-bake"
            version = "0.1.0"
            edition = "2021"
            publish = false

            [[bin]]
            name = "exact-surface-bake"
            path = "main.rs"
        };
        manifest.insert("dependencies".into(), dependencies.into());
        if let Some(patches) = table.get("patch") {
            manifest.insert("patch".into(), patches.clone());
        }
        let mut source = String::from(
            "fn main() -> std::process::ExitCode {\n    exact_gpu_bake::write_surfaces([\n",
        );
        let files: Vec<_> = surfaces
            .iter()
            .map(|(index, ..)| crate_dir.join(shader_file(*index)))
            .collect();
        for ((_, name, path), file) in surfaces.iter().zip(&files) {
            let calls: String = calls
                .get(*name)
                .into_iter()
                .flatten()
                .map(|call| format!("&{call:?}, "))
                .collect();
            if matches!(target, Target::Web) {
                writeln!(source, "        ({file:?}, exact_gpu_bake::check_surface::<{path}>({name:?}, {krate:?}, &[{calls}]).map(|()| Vec::new())),").unwrap();
                continue;
            }
            writeln!(source, "        ({file:?}, exact_gpu_bake::bake_surface::<{path}>({name:?}, {krate:?}, {platform}, &[{calls}])),").unwrap();
        }
        source.push_str("    ])\n}\n");
        let program = crate_dir.join(format!("bake-{krate}"));
        let written = toml::to_string(&manifest).map_err(|e| e.to_string())?;
        let write = || {
            fs::create_dir_all(&program)?;
            fs::write(program.join("Cargo.toml"), written)?;
            fs::write(program.join("main.rs"), source)?;
            lock.map_or(Ok(()), |lock| refresh_lock(lock, &program))
        };
        write().map_err(|e| format!("cannot write {}: {e}", program.display()))?;
        let output = cargo(root)?
            .args(["run", "--quiet", "--manifest-path"])
            .arg(program.join("Cargo.toml"))
            .env("CARGO_TARGET_DIR", built)
            // The caller's flags are for the device's build, which holds no WGSL.
            .env_remove("CARGO_ENCODED_RUSTFLAGS")
            .env_remove("RUSTFLAGS")
            .env_remove("CARGO_BUILD_TARGET")
            .stderr(Stdio::inherit())
            .output()
            .map_err(|e| format!("cannot run cargo to bake {krate}: {e}"))?;
        // `exact_gpu_bake::REFUSED`: the program printed what the author can fix.
        if output.status.code() == Some(3) {
            return Err(String::from_utf8_lossy(&output.stdout).trim().into());
        }
        if !output.status.success() {
            return Err(format!("{krate} must also build on this machine, which bakes its shaders. Move device-only dependencies under [target.…dependencies]."));
        }
        for file in files {
            bundles
                .push(fs::read(&file).map_err(|e| format!("cannot read {}: {e}", file.display()))?);
        }
    }
    Ok(bundles)
}

/// Cargo with the Rust version of Exact, whose crates a surface links. The app can be in a folder
/// where another version is the default.
pub fn cargo(root: &Path) -> Result<Command> {
    let mut cargo = Command::new("cargo");
    if std::env::var_os("RUSTUP_TOOLCHAIN").is_none() {
        let path = root.join("rust-toolchain.toml");
        let pin = fs::read_to_string(&path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let pin: toml::Value = toml::from_str(&pin).map_err(|e| e.to_string())?;
        if let Some(channel) = pin["toolchain"]["channel"].as_str() {
            cargo.env("RUSTUP_TOOLCHAIN", channel);
        }
    }
    Ok(cargo)
}

pub fn path_dependency(path: &Path) -> toml::Value {
    let mut table = toml::map::Map::new();
    table.insert("path".into(), path.display().to_string().into());
    toml::Value::Table(table)
}
