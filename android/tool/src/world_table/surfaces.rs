//! The Android library of an app's canvases: `surfaces` in `app.json` (LLP 1009) and the canvases
//! of `@exact/shader` in its Contract (LLP 1181).
use super::{package_dir, read_app_json, valid_workspace, TABLE_PACKAGE};
use crate::Result;
use exact_plan::{NodesId, Plan};
use exact_shader_build::{read_from_two_places, Canvas, ONE_PLACE};
use exact_surface_build as shared;
use sha2::{Digest, Sha256};
use shared::shader::{shader_canvases, shaders, Shaders, SHADERS, SHADERS_PACKAGE};
use shared::Rows;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// The surfaces that `app.json` declares. Android draws them or a game's world.
pub(crate) fn declared(app: &serde_json::Value) -> Result<Rows> {
    drawn(app, None)
}

/// The surfaces that `app.json` declares, and a row for each shader canvas of the plan.
fn drawn(app: &serde_json::Value, plan: Option<&Plan>) -> Result<Rows> {
    if let Some(plan) = plan {
        let has_game = super::parse_worlds_value(app)?.is_some();
        if let Some(call) = super::model_call(plan, has_game.then_some(app))? {
            let call = &call[1..];
            reject_if!(!has_game =>
                "Android {call} needs a game. Declare worlds.world in app.json or remove the call.");
        }
    }
    let mut rows = Rows::new();
    shared::declared(app, &mut rows)?;
    let only = rows.is_empty();
    for (index, (name, _)) in plan.map(shaders).into_iter().flatten().enumerate() {
        rows.insert(name.into(), format!("{SHADERS}::Shader{index}"));
    }
    let worlds = app["worlds"]
        .as_object()
        .is_some_and(|rows| !rows.is_empty());
    if worlds && !rows.is_empty() {
        let shader = rows.keys().next().filter(|_| only);
        return Err(shader.map_or(BOTH.into(), |name| world_and_shader(name)));
    }
    Ok(rows)
}

pub(crate) fn world_and_shader(name: &str) -> String {
    format!("Android draws a world or the shader canvas {name:?}, not both yet. Take \"worlds\" out of app.json, or remove the canvas.")
}

const BOTH: &str = "Android draws \"worlds\" or \"surfaces\", not both yet. Keep one of them in app.json, or build this app for iOS or macOS.";

/// Whether the library of an app that has one holds only shader canvases, which leave their
/// background on a device without Vulkan 1.1.
pub fn only_shaders(app: &Path) -> Result<bool> {
    Ok(declared(&crate::hybrid_verify::app_config(app)?)?.is_empty())
}

/// The name of the plan's first shader canvas.
pub(crate) fn first_shader(plan: &Plan) -> Option<&str> {
    Some(shader_canvases(plan).next()?.0)
}

/// Why the build refuses the shader canvases of the plan, each with its node.
pub fn shader_refusals(plan: &Plan, app: &Path) -> Vec<(NodesId, String)> {
    let refusals = shader_canvases(plan).filter_map(|(name, node)| {
        let surface = plan.node(node).surface?;
        let why = if read_from_two_places(plan, node.0 as usize, name) {
            ONE_PLACE.into()
        } else {
            Canvas::read(plan, surface, app).err()?
        };
        Some((node, format!("shader: {why}")))
    });
    refusals.collect()
}

struct Resolved {
    /// The app's directory, absolute, because Cargo reads a path from the crate written elsewhere.
    app: PathBuf,
    manifest: toml::Value,
    /// The directory of the crate that draws each surface.
    dirs: BTreeMap<String, PathBuf>,
    packages: BTreeMap<String, PathBuf>,
}

fn resolve(workspace: &Path, app: &Path, rows: &Rows) -> Result<Resolved> {
    let app = std::path::absolute(app).map_err(|e| format!("{}: {e}", app.display()))?;
    let manifest = if app.join("Cargo.toml").is_file() {
        shared::read_manifest(&app)?
    } else {
        toml::Value::Table(Default::default())
    };
    let (mut dirs, mut packages) = (BTreeMap::new(), BTreeMap::new());
    for (name, path) in rows {
        let (krate, _) = shared::drawer(path).expect("a declared surface names its crate");
        if krate == SHADERS {
            continue;
        }
        let package = shared::package(&manifest, krate);
        let dir = package_dir(workspace, Some(&app), &package).map_err(|_| {
            format!(
                "surfaces.{name} names {package}, which the app's Cargo.toml does not list. Add {package} with its path to its [dependencies]."
            )
        })?;
        dirs.insert(name.clone(), dir.clone());
        packages.insert(package, dir);
    }
    Ok(Resolved {
        app,
        manifest,
        dirs,
        packages,
    })
}

/// Checks the manifest and the plan. The bake links the Rust crate to check its argument types.
pub(crate) fn check(workspace: Option<&Path>, app: &Path, plan: &Plan) -> Result<()> {
    let rows = admit(&crate::hybrid_verify::app_config(app)?, plan)?;
    if rows.is_empty() {
        return Ok(());
    }
    let path = contract::delivery_file(app);
    if path.is_file() {
        let delivery = std::fs::read(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
        let config = serde_json::from_slice::<serde_json::Value>(&delivery).unwrap_or_default();
        if config["target"]
            .as_str()
            .is_none_or(|target| target == "android-arm64")
        {
            return Err(format!(
                "Android cannot update an app with surfaces yet. Remove {} to build it without signed updates.",
                path.display()
            ));
        }
    }
    workspace.map_or(Ok(()), |root| resolve(root, app, &rows).map(drop))
}

/// Every canvas that the library draws, once the plan's canvases agree with `app.json`.
pub(crate) fn admit(app: &serde_json::Value, plan: &Plan) -> Result<Rows> {
    let rows = drawn(app, Some(plan))?;
    let mut known = rows.clone();
    let games = app["worlds"].as_object().into_iter().flatten();
    known.extend(games.filter_map(|(name, row)| Some((name.clone(), row.as_str()?.into()))));
    if let Some(why) = shared::canvas_refusals(plan, &known).into_iter().next() {
        return Err(why);
    }
    if !rows.is_empty() {
        use exact_core_plan::{ancestor_nodes, literal_text, vocab::PropId};
        for node in plan.nodes.iter() {
            let Some(id) = node.surface else { continue };
            if ancestor_nodes(plan, node.parent, node.arm)
                .into_iter()
                .any(|parent| {
                    literal_text(plan, &plan.node(parent), PropId::SemanticTag) == Some("dialog")
                })
            {
                let name = plan.str(plan.surface(id).name);
                bail!("Android cannot draw surface {name:?} in a dialog or sheet. Move its canvas to the main page.");
            }
        }
    }
    Ok(rows)
}

fn rows(app: &Path, plan: &Plan) -> Result<Rows> {
    let path = app.join("app.json");
    let config = match path.is_file() {
        true => read_app_json(&path)?,
        false => serde_json::Value::Null,
    };
    drawn(&config, Some(plan))
}

fn read_plan(path: &Path) -> Result<Plan> {
    let bytes = std::fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    Plan::decode(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// Writes the crate of the app's surface library, and answers whether the app has any surface.
pub fn generate(workspace: &Path, app: &Path, plan: &Path, out: &Path) -> Result<bool> {
    generate_from_plan(workspace, app, &read_plan(plan)?, out)
}

pub(crate) fn generate_from_plan(
    workspace: &Path,
    app: &Path,
    plan: &Plan,
    out: &Path,
) -> Result<bool> {
    let rows = rows(app, plan)?;
    if rows.is_empty() {
        return Ok(false);
    }
    if let Some((_, why)) = shader_refusals(plan, app).into_iter().next() {
        return Err(why);
    }
    let root = valid_workspace(workspace)?;
    let resolved = resolve(&root, app, &rows)?;
    let engine = resolved
        .dirs
        .values()
        .find_map(|dir| shared::engine(&root, dir));
    let engine = engine.unwrap_or(root.clone());
    let mut dependencies = toml::map::Map::new();
    for (name, dir, features) in [
        ("exact-game-android", "game/android", &["surfaces"][..]),
        (
            "exact-game-android-surface-ffi",
            "game/android/surface-ffi",
            &["surfaces"],
        ),
        ("exact-gpu-vulkan", "gpu/vulkan", &["frame-pacing"]),
    ] {
        let mut dependency = shared::path_dependency(&engine.join(dir));
        let fields = dependency.as_table_mut().expect("a table");
        fields.insert("features".into(), features.to_vec().into());
        dependencies.insert(name.into(), dependency);
    }
    for (package, dir) in &resolved.packages {
        dependencies.insert(package.clone(), shared::path_dependency(dir));
    }
    let shaders = shaders(plan);
    if !shaders.is_empty() {
        Shaders::read(plan, &resolved.app, |_, _| Ok(()))?.write(&engine, &out.join(SHADERS))?;
        let dependency = shared::path_dependency(Path::new(SHADERS));
        dependencies.insert(SHADERS_PACKAGE.into(), dependency);
    }
    let mut manifest = toml::toml! {
        [workspace]

        [package]
        name = TABLE_PACKAGE
        version = "0.1.0"
        edition = "2021"
        publish = false

        [lib]
        name = "exact_surface"
        crate-type = ["cdylib"]

        [profile.release]
        overflow-checks = true
        codegen-units = 1
        panic = "unwind"
    };
    manifest.insert("dependencies".into(), dependencies.into());
    let patches = shared::patches(&resolved.manifest, &resolved.app);
    if !patches.is_empty() {
        manifest.insert("patch".into(), patches.into());
    }
    let mut table = String::new();
    for (index, (name, path)) in rows.iter().enumerate() {
        let file = format!("../{}", shared::shader_file(index));
        writeln!(
            table,
            "        Drawn {{\n            name: {name:?},\n            make: |name, wake, link| make::<{path}>(name, include_bytes!({file:?}), wake, link),\n        }},"
        )
        .unwrap();
    }
    let source = LIBRARY.replace("        // ROWS\n", &table);
    let manifest = toml::to_string(&manifest).map_err(|e| e.to_string())?;
    let lock = [
        resolved.app.join("Cargo.lock"),
        root.join("game/Cargo.lock"),
    ];
    let write = || {
        std::fs::create_dir_all(out.join("src"))?;
        std::fs::write(out.join("Cargo.toml"), manifest)?;
        std::fs::write(out.join("src/lib.rs"), source)?;
        let lock = lock.iter().find(|path| path.is_file());
        lock.map_or(Ok(()), |lock| shared::refresh_lock(lock, out))
    };
    write().map_err(|e| format!("write {}: {e}", out.display()))?;
    Ok(true)
}

const LIBRARY: &str = r#"//! The app's surfaces, written by the Android build.
#![deny(unsafe_code)]
#![cfg(target_os = "android")]

use exact_game_android::{make, Drawn, Owner, Surfaces};
use exact_game_android_surface_ffi::{android_window, api_level, surfaces_on_load, RawJavaVm};
use exact_gpu_vulkan::AndroidWindow;
use std::ffi::c_void;

struct AppSurfaces;

impl Surfaces for AppSurfaces {
    const SURFACES: &'static [Drawn] = &[
        // ROWS
    ];

    fn window(owner: &Owner) -> AndroidWindow {
        android_window(owner)
    }

    fn api_level() -> u32 {
        api_level()
    }
}

/// # Safety
/// The platform loader calls `JNI_OnLoad` once with its live `JavaVM`.
#[unsafe(no_mangle)]
#[allow(unsafe_code)]
pub unsafe extern "system" fn JNI_OnLoad(vm: *mut RawJavaVm, _: *mut c_void) -> i32 {
    // SAFETY: the loader passes its live virtual machine on the loading thread.
    unsafe { surfaces_on_load::<AppSurfaces>(vm) }
}
"#;

/// Bakes the shaders of the table that [`generate`] wrote in `table`, and holds the arguments of
/// the plan's canvases to what each type declares. `built` keeps what Cargo builds for it.
/// Answers the digests that `EXACT_VULKAN_MANIFEST_SHA256` names, so that the library's renderer
/// admits these shaders.
pub fn bake(
    workspace: &Path,
    app: &Path,
    plan: &Path,
    table: &Path,
    built: &Path,
) -> Result<String> {
    let rows = rows(app, &read_plan(plan)?)?;
    let calls = contract::saved_surface_calls(plan)?;
    let root = valid_workspace(workspace)?;
    let mut resolved = resolve(&root, app, &rows)?;
    for (name, path) in &rows {
        if shared::drawer(path).is_some_and(|(krate, _)| krate == SHADERS) {
            resolved.dirs.insert(name.clone(), table.join(SHADERS));
        }
    }
    let lock = table.join(shared::APP_LOCK);
    let lock = lock.is_file().then_some(lock.as_path());
    let bundles = shared::bake(
        &root,
        (&rows, &calls),
        &resolved.dirs,
        lock,
        shared::Target::Vulkan,
        (table, built),
    )?;
    let pins: Vec<_> = bundles.iter().map(|bundle| pin(bundle)).collect();
    Ok(pins.join(" "))
}

/// The digest of the manifest that follows the keys in an `exact_gpu_surface::Bundle`.
fn pin(bundle: &[u8]) -> String {
    let (keys, rest) = bundle
        .split_first_chunk()
        .expect("a bundle counts its keys");
    let manifest = &rest[u32::from_le_bytes(*keys) as usize * 32..];
    exact_delivery::encode_hex(Sha256::digest(manifest).into())
}
