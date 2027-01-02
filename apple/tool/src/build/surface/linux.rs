//! The library that a Linux or Windows window loads for an app's surfaces, and a Linux window for its
//! games too (LLP 1231.000 D11). Its crate links the same rows as the world table of an Apple app.
use super::super::world::world_audit::{read_world_manifest, world_setting};
use super::super::world::{bake_worlds, linked, Linked};
use super::*;

const PACKAGE: &str = "exact-surface-library";

/// Bakes the shaders of the app's surfaces and games and links their crates under `out`. `models`
/// says whether the page loads models into its games. Answers the library, and the files of those
/// crates that it was built from.
pub fn library(
    root: &Path,
    app_dir: &Path,
    rows: &Rows,
    given: &Given,
    models: bool,
    out: &Path,
) -> Result<(PathBuf, BTreeSet<PathBuf>)> {
    let Linked {
        dirs,
        mut dependencies,
        engine,
        patches,
        lock,
    } = linked(root, app_dir, rows)?;
    let games: Vec<_> = rows
        .iter()
        .filter(|(_, row)| drawer(row).is_none())
        .collect();
    // The library and a game share the type of a hosted world.
    let linked = games
        .iter()
        .find_map(|(name, _)| engine_of(root, &dirs[*name], "exact-game-hosted", "game/hosted"));
    let engine = linked.unwrap_or(engine);
    let mut host = path_dependency(&engine.join("game/surface/linux"));
    let features = |sound: bool| -> toml::Value {
        let features = [
            (!games.is_empty()).then_some("games"),
            models.then_some("models"),
            sound.then_some("sound"),
        ];
        features.into_iter().flatten().collect::<Vec<_>>().into()
    };
    if !games.is_empty() {
        let fields = host.as_table_mut().expect("a table");
        fields.insert("features".into(), features(false));
    }
    dependencies.insert("exact-linux-surface".into(), host);
    let mut manifest = toml::toml! {
        [workspace]

        [package]
        name = PACKAGE
        version = "0.1.0"
        edition = "2021"
        publish = false

        [lib]
        path = "lib.rs"
        crate-type = ["cdylib"]

        [profile.release]
        overflow-checks = true
        panic = "unwind"
        codegen-units = 1
        strip = "debuginfo"
    };
    manifest.insert("dependencies".into(), dependencies.into());
    if !patches.is_empty() {
        manifest.insert("patch".into(), patches.into());
    }
    fs::create_dir_all(out)?;
    let out = &out.canonicalize()?;
    cargo(root)?;
    let pinned = || cargo(root).expect("the toolchain was just read");
    let (shaders, assets, _) = bake_worlds(root, rows, &dirs, ("vulkan", &pinned), out)?;
    let mut table = String::from("exact_linux_surface::surface_table! {\n");
    for (index, (name, path)) in rows.iter().enumerate() {
        if drawer(path).is_some() {
            let file = shader_file(index);
            writeln!(table, "    {name:?} => {path} => include_bytes!({file:?}),").unwrap();
        }
    }
    if !games.is_empty() {
        table.push_str("    games:\n");
    }
    for (name, package) in &games {
        let (shaders, assets) = (shaders.get(*name), assets.get(*name));
        let manifest = read_world_manifest(&dirs[*name], package)?;
        let capable = world_setting(&manifest, "capabilities").and_then(toml::Value::as_bool);
        let krate = crate_name(package).ok_or_else(|| {
            format!("worlds.{name} names {package}, which no Rust crate can have")
        })?;
        let bytes = |file: &String| format!("include_bytes!({file:?})");
        let with_assets = match assets.is_some() || capable == Some(true) {
            true => format!("Some({krate}::hosted_world_with_assets)"),
            false => "None".into(),
        };
        let assets = assets.map_or("None".into(), |file| format!("Some({})", bytes(file)));
        let reserves = world_setting(&manifest, "models").and_then(toml::Value::as_bool);
        let places = match (models, reserves == Some(true)) {
            (false, _) => String::new(),
            (true, false) => ", places: None".into(),
            (true, true) => format!(", places: Some({krate}::places)"),
        };
        let shaders = shaders.map_or("&[]".into(), bytes);
        writeln!(table, "    {name:?} => exact_linux_surface::games::Game {{ hosted: {krate}::hosted_world, hosted_with_assets: {with_assets}, assets: {assets}{places} }} => {shaders},").unwrap();
    }
    table.push_str("}\n");
    let written = toml::to_string(&manifest).map_err(|e| e.to_string())?;
    fs::write(out.join("Cargo.toml"), written)?;
    fs::write(out.join("lib.rs"), table)?;
    if let Some(lock) = &lock {
        refresh_lock(lock, out)?;
    }
    if !games.is_empty() && mixes_sound(root, &out.join("Cargo.toml"))? {
        manifest["dependencies"]["exact-linux-surface"]["features"] = features(true);
        let written = toml::to_string(&manifest).map_err(|e| e.to_string())?;
        fs::write(out.join("Cargo.toml"), written)?;
    }
    exact_surface_build::bake(
        root,
        (rows, &given.calls),
        &dirs,
        lock.as_deref(),
        Target::Vulkan,
        (out, &out.join("bake-target")),
    )?;
    let flags = crate::build::world::world_audit::merged_encoded_rustflags(
        std::env::var("CARGO_ENCODED_RUSTFLAGS").ok().as_deref(),
        std::env::var("RUSTFLAGS").ok().as_deref(),
        surface_flags(cfg!(windows)),
    );
    let output = cargo(root)?
        .args(["build", "--release"])
        .args([
            "--message-format=json-render-diagnostics",
            "--manifest-path",
        ])
        .arg(out.join("Cargo.toml"))
        .env("CARGO_TARGET_DIR", out.join("target"))
        .env_remove("CARGO_BUILD_TARGET")
        .env("CARGO_ENCODED_RUSTFLAGS", flags)
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| format!("cannot run cargo to build the app's surfaces: {e}"))?;
    reject_if!(!output.status.success() =>
        "The app's surfaces did not build for this computer. Cargo's output is above.");
    let extension = if cfg!(windows) { ".dll" } else { ".so" };
    let library = built(&output.stdout, PACKAGE, extension)
        .ok_or_else(|| Failure::Internal("Cargo reported no library of the surfaces".into()))?;
    let inputs = fs::read_to_string(library.with_extension("d"))?;
    let inputs = sources(&inputs).filter(|file| !file.starts_with(out));
    let bakers = games
        .iter()
        .map(|(name, _)| dirs[*name].join("examples/bake_shaders.rs"));
    let inputs = inputs.chain(bakers.filter(|file| file.is_file()));
    Ok((library, inputs.collect()))
}

/// Whether a game links the player of the engine's sounds. Only such a library links ALSA.
fn mixes_sound(root: &Path, manifest: &Path) -> Result<bool> {
    let output = cargo(root)?
        .args(["tree", "--edges=normal", "--prefix=none", "--format={p}"])
        .arg("--manifest-path")
        .arg(manifest)
        .env_remove("CARGO_BUILD_TARGET")
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| format!("cannot run cargo to read what the app's games link: {e}"))?;
    reject_if!(!output.status.success() =>
        "Cargo cannot resolve the crates of the app's games. Its output is above.");
    let crates = String::from_utf8_lossy(&output.stdout);
    Ok(crates
        .lines()
        .any(|line| line.starts_with("exact-game-audio-player ")))
}

fn surface_flags(windows: bool) -> &'static [&'static str] {
    if windows {
        &["--cfg=exact_baked_shaders", "-Ctarget-feature=+crt-static"]
    } else {
        &["--cfg=exact_baked_shaders"]
    }
}

#[test]
fn only_windows_surfaces_link_the_static_runtime() {
    assert_eq!(surface_flags(false), ["--cfg=exact_baked_shaders"]);
    assert_eq!(
        surface_flags(true),
        ["--cfg=exact_baked_shaders", "-Ctarget-feature=+crt-static"]
    );
}

/// A baker for another machine could not start here.
#[test]
fn a_build_for_another_machine_bakes_on_this_one() {
    let root = crate::root();
    let out = tempfile::tempdir().unwrap();
    let game = ("world".to_owned(), "exact-game-starter-2d".to_owned());
    let dirs = BTreeMap::from([(game.0.clone(), root.join("game/starter/2d"))]);
    // Stands in for Cargo: it writes the bundle that `--contract` names.
    let cargo = || {
        let mut cargo = Command::new("sh");
        let bake = r#"test -z "$CARGO_BUILD_TARGET" || exit 1
until [ "$1" = -- ]; do shift; done
[ "$2" != --contract ] || echo baked > "$4""#;
        cargo.args(["-c", bake]);
        cargo.env("CARGO_BUILD_TARGET", "aarch64-unknown-linux-gnu");
        cargo
    };
    let rows = BTreeMap::from([game]);
    let baked = bake_worlds(&root, &rows, &dirs, ("vulkan", &cargo), out.path()).unwrap();
    assert_eq!(baked.2, [b"baked\n"]);
}
