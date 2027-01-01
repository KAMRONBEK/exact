//! Canonical `app.json` `worlds` parser and per-app Android world-table crate
//! generator (`LLP 1225.001` D2).
//!
//! Ensures an Android hybrid APK links only the single world crate declared by
//! `app.json`'s `"worlds": {"world": "<package>"}` (zero cross-world `drift` or
//! `greybox` leakage in `apps/plant-life`) and fails closed on missing `"world"`
//! keys, different packages, or malformed `worlds` declarations.

use crate::Result;
use std::fs;
use std::path::{Path, PathBuf};

pub mod surfaces;

/// Reserved crate name for the generated Android world table.
pub const TABLE_PACKAGE: &str = "exact-android-world-table";

/// Parsed single-world declaration from an app's `app.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorldSpec {
    /// Cargo package name declared in `app.json` (e.g. `"exact-game-plant-life"`).
    pub package: String,
    /// Canonical Android world stem and shader asset stem (e.g. `"plant-life"`).
    pub stem: String,
    /// Whether `app.json` names the surface in `multiTouchWorlds`.
    pub multi_touch: bool,
    pub gles_fallback: bool,
}

/// Generated per-app Android world-table crate location and resolved world spec.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GeneratedWorldTable {
    pub spec: WorldSpec,
    pub package_dir: PathBuf,
    pub manifest: PathBuf,
    pub baker: Baker,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Baker {
    Shaders,
    Assets,
    Standalone,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WorldPackage {
    pub spec: WorldSpec,
    pub dir: PathBuf,
    pub baker: Baker,
    pub dependencies: Vec<String>,
    capabilities: bool,
    models: bool,
}

impl WorldPackage {
    pub fn verify_command(
        &self,
        cmd: &mut std::process::Command,
        shaders: &Path,
        assets: Option<&Path>,
    ) {
        let target = if shaders.to_string_lossy().ends_with(".gles.shaders") {
            "gles"
        } else {
            "vulkan"
        };
        cmd.args(["run", "--offline", "--locked", "--manifest-path"])
            .arg(self.dir.join("Cargo.toml"))
            .args(["-p", &self.spec.package])
            .args(["--example", "bake_shaders", "--", "--verify", target])
            .arg(shaders);
        if let Some(path) = assets {
            cmd.arg("--assets").arg(path);
        }
    }
}

/// Derive the canonical Android world/shader stem from a Cargo package name:
/// strip the `exact-game-` prefix if present, otherwise keep the package name.
pub fn world_stem(package: &str) -> Result<String> {
    let trimmed = package.trim();
    if !valid_cargo_package(trimmed) {
        bail!("invalid world package name {package:?}; use an ASCII Cargo package name");
    }
    let stem = trimmed.strip_prefix("exact-game-").unwrap_or(trimmed);
    if stem.is_empty() {
        bail!("world package {package:?} produces an invalid shader/world stem {stem:?}");
    }
    Ok(stem.to_string())
}

fn valid_cargo_package(name: &str) -> bool {
    let mut bytes = name.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// An absent, null or empty `worlds` map selects no game.
/// A second canvas can run another instance of the same game.
pub fn parse_worlds_value(value: &serde_json::Value) -> Result<Option<WorldSpec>> {
    let gles_fallback = match value.pointer("/host/android/glesFallback") {
        None => false,
        Some(v) => v
            .as_bool()
            .ok_or("Set host.android.glesFallback to true or false.")?,
    };
    let worlds = &value["worlds"];
    reject_if!(gles_fallback && worlds.get("world").is_none() =>
        "host.android.glesFallback needs an embedded game. Declare worlds.world or remove glesFallback.");
    if worlds.is_null() {
        return Ok(None);
    }
    let Some(map) = worlds.as_object() else {
        bail!(
            "app.json `worlds` must be a JSON object mapping \"world\" to a package name, got {worlds}"
        );
    };
    if map.is_empty() {
        return Ok(None);
    }
    let Some(raw_val) = map.get("world") else {
        bail!(
            "Android needs a game under worlds.world. Found {:?}",
            map.keys().collect::<Vec<_>>()
        );
    };
    let Some(package) = raw_val.as_str() else {
        bail!("app.json `worlds.world` must be a package name string, got {raw_val}");
    };
    let trimmed = package.trim();
    if trimmed.is_empty() {
        return Err("app.json `worlds.world` must not be empty".into());
    }
    reject_if!(map.keys().any(|key| key.is_empty() || key.trim() != key) =>
        "Use a nonempty canvas name without leading or trailing whitespace in worlds.");
    reject_if!(map.len() > 2 || map.values().any(|v| v.as_str().map(str::trim) != Some(trimmed)) =>
        "Android supports world and one other named canvas running the same game. Use the same package for both.");
    let stem = world_stem(trimmed)?;
    let multi_touch = value["multiTouchWorlds"].as_array().is_some_and(|names| {
        names
            .iter()
            .filter_map(|name| name.as_str())
            .any(|name| map.contains_key(name))
    });
    Ok(Some(WorldSpec {
        package: trimmed.to_string(),
        stem,
        multi_touch,
        gles_fallback,
    }))
}

/// Read and parse `<app-dir>/app.json`'s `"worlds"` declaration.
pub fn parse_app_worlds(app_dir: &Path) -> Result<Option<WorldSpec>> {
    let app_json = app_dir.join("app.json");
    if !app_json.is_file() {
        return Ok(None);
    }
    parse_worlds_value(&read_app_json(&app_json)?)
}

pub(crate) fn read_app_json(path: &Path) -> Result<serde_json::Value> {
    let text = fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let mut json =
        serde_json::from_str(&text).map_err(|e| format!("parse {}: {e}", path.display()))?;
    contract::apply_variant(&mut json)?;
    Ok(json)
}

fn read_toml(path: &Path) -> Result<toml::Value> {
    let text = fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    toml::from_str(&text).map_err(|e| format!("parse {}: {e}", path.display()))
}

fn text<'a>(table: &'a toml::Value, key: &str) -> Option<&'a str> {
    table.get(key)?.as_str()
}

fn package_name(doc: &toml::Value) -> Option<&str> {
    text(doc.get("package")?, "name")
}

fn dependencies(doc: &toml::Value) -> impl Iterator<Item = (&str, &toml::Value)> {
    doc.get("dependencies")
        .and_then(toml::Value::as_table)
        .into_iter()
        .flatten()
        .map(|(key, entry)| (text(entry, "package").unwrap_or(key), entry))
}

fn package_dir(workspace: &Path, app: Option<&Path>, package: &str) -> Result<PathBuf> {
    if let Some(app) = app.filter(|dir| dir.join("Cargo.toml").is_file()) {
        let doc = read_toml(&app.join("Cargo.toml"))?;
        if package_name(&doc) == Some(package) {
            return Ok(app.to_owned());
        }
        for (name, entry) in dependencies(&doc) {
            if name == package {
                if let Some(path) = text(entry, "path") {
                    return Ok(app.join(path));
                }
            }
        }
    }
    let game = workspace.join("game");
    let doc = read_toml(&game.join("Cargo.toml"))?;
    let members = doc
        .get("workspace")
        .and_then(|w| w.get("members"))
        .and_then(toml::Value::as_array)
        .ok_or("missing workspace members in game/Cargo.toml")?;
    for path in members.iter().filter_map(toml::Value::as_str) {
        let dir = game.join(path);
        if read_toml(&dir.join("Cargo.toml")).is_ok_and(|d| package_name(&d) == Some(package)) {
            return Ok(dir);
        }
    }
    Err(format!(
        "world package {package:?} was not found in app Cargo.toml or game/Cargo.toml"
    ))
}

fn has_baker(dir: &Path, doc: &toml::Value) -> bool {
    let example = doc
        .get("example")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .find(|e| text(e, "name") == Some("bake_shaders"));
    if let Some(path) = example.and_then(|e| text(e, "path")) {
        return dir.join(path).is_file();
    }
    let auto = doc["package"]
        .get("autoexamples")
        .and_then(toml::Value::as_bool);
    (example.is_some() || auto != Some(false))
        && (dir.join("examples/bake_shaders.rs").is_file()
            || dir.join("examples/bake_shaders/main.rs").is_file())
}

pub(crate) fn resolve_world(
    workspace: &Path,
    app: Option<&Path>,
    spec: WorldSpec,
) -> Result<WorldPackage> {
    let package = &spec.package;
    if package == TABLE_PACKAGE {
        bail!("world package name {package:?} is reserved for the generated Android world table");
    }
    let source = package_dir(workspace, app, package)?;
    let dir = source
        .canonicalize()
        .map_err(|e| format!("resolve world {package} at {}: {e}", source.display()))?;
    let doc = read_toml(&dir.join("Cargo.toml")).map_err(|e| format!("world {package}: {e}"))?;
    if package_name(&doc) != Some(package) {
        bail!(
            "{} must declare package {package}",
            dir.join("Cargo.toml").display()
        );
    }
    let world = doc["package"]
        .get("metadata")
        .and_then(|m| m.get("exact"))
        .and_then(|m| m.get("world"));
    let flag = |key: &str| match world.and_then(|w| w.get(key)) {
        None => Ok(false),
        Some(toml::Value::Boolean(b)) => Ok(*b),
        Some(_) => Err(format!(
            "world {package} needs a boolean for [package.metadata.exact.world].{key}"
        )),
    };
    // Drift's specification lives in the standalone Android host.
    let baker = if world.is_none() && dir == workspace.join("game/fixtures/drift") {
        reject_if!(spec.gles_fallback =>
            "The standalone Drift baker supports only Vulkan. Remove host.android.glesFallback or choose a world with its own bake_shaders example.");
        Baker::Standalone
    } else {
        let renderer = world.and_then(|w| text(w, "renderer"));
        if renderer != Some("baked") {
            bail!(
                "Android world {package} requires renderer = \"baked\" in [package.metadata.exact.world]"
            );
        }
        if !has_baker(&dir, &doc) {
            bail!(
                "world {package} needs a bake_shaders example. Add examples/bake_shaders.rs using exact-game-bake"
            );
        }
        if flag("assets")? {
            Baker::Assets
        } else {
            Baker::Shaders
        }
    };
    let dependencies = dependencies(&doc)
        .filter(|(_, dep)| dep.get("optional").and_then(toml::Value::as_bool) != Some(true))
        .map(|(name, _)| name.to_owned())
        .collect();
    let capabilities = flag("capabilities")?;
    let models = flag("models")?;
    Ok(WorldPackage {
        spec,
        dir,
        baker,
        dependencies,
        capabilities,
        models,
    })
}

/// Refuses the declared world or surfaces that the build would. An installed
/// toolchain has no `game` workspace to look in, so only a checkout is checked.
pub(crate) fn check_world(app_dir: &Path, plan: &exact_plan::Plan) -> Result<()> {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let source = workspace.join("game/Cargo.toml").is_file();
    surfaces::check(source.then_some(&*workspace), app_dir, plan)?;
    let spec = parse_app_worlds(app_dir)?.filter(|_| source);
    spec.map_or(Ok(()), |spec| {
        let world = resolve_world(&valid_workspace(&workspace)?, Some(app_dir), spec)?;
        check_models(&world, sends_models(plan)?)
    })
}

fn valid_workspace(workspace: &Path) -> Result<PathBuf> {
    workspace
        .canonicalize()
        .map_err(|e| format!("canonicalize workspace {}: {e}", workspace.display()))
}

pub(crate) fn sends_models(plan: &exact_plan::Plan) -> Result<bool> {
    Ok(model_call(plan, None)?.is_some())
}

pub(crate) fn downloads_models(plan: &exact_plan::Plan) -> Result<bool> {
    Ok(model_call(plan, None)? == Some(exact_plan::LOAD_MODEL_SEND))
}

/// Check every reachable target. A load takes precedence because it needs network access.
fn model_call<'a>(
    plan: &'a exact_plan::Plan,
    app: Option<&serde_json::Value>,
) -> Result<Option<&'a str>> {
    use exact_plan::{
        bytecode::instructions_of, Opcode, StrId, LOAD_MODEL_SEND, UNLOAD_MODEL_SEND,
    };
    use exact_plan_analysis::arguments::{forward, stack_effect};
    use exact_plan_analysis::page::skips_command;
    let model = |name| matches!(name, LOAD_MODEL_SEND | UNLOAD_MODEL_SEND);
    if !plan
        .sources
        .iter()
        .any(|source| model(plan.str(source.name)))
    {
        return Ok(None);
    }
    let mut call = None;
    for action in plan.actions.iter() {
        let ops: Vec<_> = instructions_of(plan.code_at(action.body))
            .flatten()
            .collect();
        let mut calls = ops
            .iter()
            .enumerate()
            .filter(|(at, op)| {
                op.op == Opcode::Send
                    && model(plan.str(StrId(op.args[1] as u32)))
                    && !skips_command(plan, &ops, *at, "android")
            })
            .peekable();
        if calls.peek().is_none() {
            continue;
        }
        // Place and URL expressions can branch. Preserve a literal only when
        // both arms leave the same string at that stack position.
        type Stack = Vec<Option<StrId>>;
        let join = |stack: &mut Stack, other: Stack| {
            (stack.len() == other.len()).then_some(())?;
            for (value, incoming) in stack.iter_mut().zip(other) {
                if *value != incoming {
                    *value = None;
                }
            }
            Some(())
        };
        let mut refusal = None;
        let checked = forward(ops.iter().copied().map(Some), join, |stack, op| {
            let (taken, left) = stack_effect(plan, op)?;
            let first = stack.len().checked_sub(taken)?;
            if calls.next_if(|(_, send)| send.pc == op.pc).is_some() {
                let send = plan.str(StrId(op.args[1] as u32));
                if call.is_none() || send == LOAD_MODEL_SEND {
                    call = Some(send);
                }
                let name = &send[1..];
                let target = plan.str((*stack.get(first)?)?);
                if app.is_some_and(|app| app["worlds"].get(target).is_none()) {
                    refusal = Some(format!(
                        r#"Android cannot send {name} to {target:?}. Declare {target:?} under worlds in app.json with the same package as worlds.world."#
                    ));
                    return None;
                }
            }
            stack.truncate(first);
            stack.extend(left.then(|| (op.op == Opcode::Str).then(|| StrId(op.args[0] as u32))));
            Some(())
        });
        if let Some(why) = refusal {
            return Err(why);
        }
        reject_if!(checked != Some(true) || calls.next().is_some() =>
            "Use a literal canvas name for Android loadModel and unloadModel calls.");
    }
    Ok(call)
}

fn check_models(world: &WorldPackage, requested: bool) -> Result<()> {
    reject_if!(requested && !world.models =>
        "World {} has no model places for loadModel or unloadModel. Export places and set models = true in [package.metadata.exact.world], or remove the sends.", world.spec.package);
    Ok(())
}

/// Generate the per-app surface library for a world without Contract sends.
pub fn generate_world_table(
    workspace: &Path,
    app_dir: &Path,
    out_dir: &Path,
) -> Result<Option<GeneratedWorldTable>> {
    generate(workspace, app_dir, out_dir, false)
}

pub(crate) fn generate(
    workspace: &Path,
    app_dir: &Path,
    out_dir: &Path,
    models: bool,
) -> Result<Option<GeneratedWorldTable>> {
    let Some(spec) = parse_app_worlds(app_dir)? else {
        return Ok(None);
    };
    let ws_canon = valid_workspace(workspace)?;
    let world = resolve_world(&ws_canon, Some(app_dir), spec)?;
    check_models(&world, models)?;
    let WorldPackage {
        spec,
        dir: package_dir,
        baker,
        capabilities,
        ..
    } = world;
    let crate_ident = spec.package.replace('-', "_");
    let stem_lit =
        serde_json::to_string(&spec.stem).map_err(|e| format!("format stem literal: {e}"))?;

    let src_dir = out_dir.join("src");
    fs::create_dir_all(&src_dir).map_err(|e| format!("create {}: {e}", src_dir.display()))?;

    let dependency = |path: &str| ws_canon.join(path).display().to_string();
    let (features, fallback) = if spec.gles_fallback {
        (
            r#", features = ["gles-fallback"]"#,
            r#"
    const GLES: Option<(Option<&'static str>, fn(&str))> = {
        #[cfg(exact_baked_shaders)]
        let pin = Some(env!("EXACT_GLES_BUNDLE_SHA256"));
        #[cfg(not(exact_baked_shaders))]
        let pin = option_env!("EXACT_GLES_BUNDLE_SHA256");
        Some((pin, exact_game_android_surface_ffi::log_renderer))
    };
"#,
        )
    } else {
        ("", "")
    };
    let (android_features, places) = if models {
        let enabled = if spec.gles_fallback {
            r#", features = ["gles-fallback", "models"]"#
        } else {
            r#", features = ["models"]"#
        };
        (enabled, format!("\n    const PLACES: Option<exact_game_android::Places> = Some({crate_ident}::places);"))
    } else {
        (features, String::new())
    };
    let cargo_toml = format!(
        r#"[workspace]

[package]
name = "{TABLE_PACKAGE}"
version = "0.1.0"
edition = "2021"
publish = false

[lib]
name = "exact_surface"
crate-type = ["cdylib"]

[dependencies]
exact-game-android = {{ path = {game_android:?}{android_features} }}
exact-game-android-surface-ffi = {{ path = {surface_ffi:?}{features} }}
exact-game-host = {{ path = {game_host:?} }}
exact-gpu-vulkan = {{ path = {gpu_vulkan:?}, features = ["frame-pacing"] }}
{pkg} = {{ path = {pkg_dir:?} }}

[lints.rust]
unexpected_cfgs = {{ level = "warn", check-cfg = ['cfg(exact_baked_shaders)'] }}

[profile.release]
overflow-checks = true
codegen-units = 1
panic = "unwind"
"#,
        game_android = dependency("game/android"),
        surface_ffi = dependency("game/android/surface-ffi"),
        game_host = dependency("game/host"),
        gpu_vulkan = dependency("gpu/vulkan"),
        pkg = spec.package,
        pkg_dir = package_dir.display().to_string(),
    );

    let hosted_with_assets_expr = if baker == Baker::Assets || capabilities {
        format!("Some({crate_ident}::hosted_world_with_assets)")
    } else {
        "None".to_string()
    };

    let lib_rs = format!(
        r#"//! Generated per-app Android world table for `{pkg}` (LLP 1225.001 D2, LLP 1226.001 D3).
#![deny(unsafe_code)]
#![cfg(target_os = "android")]

use exact_game_android::{{Library, Owner, Registered}};
use exact_game_android_surface_ffi::{{
    android_window, api_level, jni_on_load, open_aaudio_stream, RawJavaVm,
}};
use exact_game_host::{{AudioPull, MobileAudioStream, Refusal}};
use exact_gpu_vulkan::AndroidWindow;
use std::ffi::c_void;
use std::sync::Arc;

#[cfg(exact_baked_shaders)]
const BUNDLE_SHA256: Option<&'static str> = Some(env!("EXACT_VULKAN_BUNDLE_SHA256"));
#[cfg(not(exact_baked_shaders))]
const BUNDLE_SHA256: Option<&'static str> = option_env!("EXACT_VULKAN_BUNDLE_SHA256");

pub struct AppWorld;

impl Library for AppWorld {{{fallback}{places}
    const GAMES: &'static [Registered] = &[Registered {{
        name: {stem_lit},
        hosted: {crate_ident}::hosted_world,
        bundle_sha256: BUNDLE_SHA256,
        hosted_with_assets: {hosted_with_assets_expr},
    }}];

    fn window(owner: &Owner) -> AndroidWindow {{
        android_window(owner)
    }}

    fn api_level() -> u32 {{
        api_level()
    }}

    fn open_audio(
        pull: Arc<dyn AudioPull>,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Option<Box<dyn MobileAudioStream>>, Refusal> {{
        open_aaudio_stream(pull, wake).map(Some)
    }}
}}

/// Registers the shell's native methods for this app's sole world.
///
/// # Safety
/// The platform loader calls `JNI_OnLoad` once with its live `JavaVM`.
#[unsafe(no_mangle)]
#[allow(unsafe_code)]
pub unsafe extern "system" fn JNI_OnLoad(vm: *mut RawJavaVm, _: *mut c_void) -> i32 {{
    // SAFETY: the loader passes its live virtual machine on the loading thread.
    unsafe {{ jni_on_load::<AppWorld>(vm) }}
}}
"#,
        pkg = spec.package,
    );

    let manifest = out_dir.join("Cargo.toml");
    fs::write(&manifest, cargo_toml).map_err(|e| format!("write {}: {e}", manifest.display()))?;
    fs::write(src_dir.join("lib.rs"), lib_rs)
        .map_err(|e| format!("write {}: {e}", src_dir.join("lib.rs").display()))?;

    // Copy lockfile from app directory if present, otherwise from `game/Cargo.lock`
    // so offline builds resolve dependencies reproducibly.
    let app_lock = app_dir.join("Cargo.lock");
    let game_lock = ws_canon.join("game/Cargo.lock");
    if let Some(src) = [app_lock, game_lock]
        .into_iter()
        .find(|path| path.is_file())
    {
        exact_surface_build::refresh_lock(&src, out_dir)
            .map_err(|e| format!("copy {} -> Cargo.lock: {e}", src.display()))?;
    }

    Ok(Some(GeneratedWorldTable {
        spec,
        package_dir,
        baker,
        manifest,
    }))
}

#[cfg(test)]
mod tests;
