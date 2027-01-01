//! Links a program of the Linux host for one app, with the parts that the app needs.
use super::providers::{sdk_key, sdk_root};
use crate::ops::providers::{quoted, uniform, Sdk, Stage, UNIFORM_FLAGS};
use std::{fs, path::Path};

/// The scene has the platform's facts for each node, a page's title and the scheme of a part of it.
const NATIVE_FLAGS: &str = "--cfg exact_native --cfg exact_scene_admission";

/// Links the installed program `runner` for one app, with the Cargo features `parts`.
pub(super) fn link_runner(
    root: &Path,
    plan: &exact_plan::Plan,
    runner: &str,
    parts: impl Iterator<Item = &'static str>,
    release: bool,
    output: &Path,
) -> Result<(), String> {
    let host = sdk_root()?.join("host/linux");
    let read = |file: &str| {
        let path = host.join(file);
        fs::read_to_string(&path).map_err(|e| format!("Linux SDK {}: {e}", path.display()))
    };
    let manifest: toml::Value = toml::from_str(&read("Cargo.toml")?).map_err(|e| e.to_string())?;
    let mut programs = manifest["bin"].as_array().into_iter().flatten();
    let program = programs
        .find(|bin| bin["name"].as_str() == Some(runner))
        .ok_or_else(|| format!("The Linux SDK has no {runner}"))?;
    let needs = program["required-features"].as_array();
    let needs = needs.into_iter().flatten().filter_map(|f| f.as_str());
    let mut features: Vec<&str> = needs.collect();
    parts.for_each(|part| features.push(part));
    let main = read(program["path"].as_str().unwrap_or_default())?;
    link_window(root, plan, features, main.into(), release, output)
}

/// Compiles a window of the host whose program is `main` alone.
pub(super) fn link_window(
    root: &Path,
    plan: &exact_plan::Plan,
    mut features: Vec<&str>,
    main: Vec<u8>,
    release: bool,
    output: &Path,
) -> Result<(), String> {
    let sdk = sdk_root()?;
    let renderer = uniform(root)?.then(|| Renderer::of(&sdk)).transpose()?;
    if renderer.is_some() {
        features.push("uniform");
    }
    let features = serde_json::to_string(&features).map_err(|e| e.to_string())?;
    let host = sdk.join("host/linux");
    let manifest = format!(
        "[workspace]\nresolver = \"2\"\n\n\
         [package]\nname = \"exact-linux-provider\"\nversion = \"0.1.0\"\nedition = \"2021\"\npublish = false\n\n\
         [dependencies]\nexact-linux = {{ path = {}, features = {features} }}\nexact-linux-api = {{ path = {} }}\n\n\
         [profile.dev]\ndebug = 0\npanic = \"unwind\"\nincremental = false\n\n\
         [profile.release]\nopt-level = 2\npanic = \"unwind\"\nstrip = true\n",
        quoted(&host)?,
        quoted(&host.join("api"))?
    );
    let mut stage = Stage::default();
    stage.files.insert("src/main.rs".into(), main);
    let lock_path = sdk.join("Cargo.lock");
    let lock =
        fs::read(&lock_path).map_err(|e| format!("Linux SDK {}: {e}", lock_path.display()))?;
    let sdk_build = Sdk {
        host: "Linux",
        root: &sdk,
        lock: &lock,
        manifest: &manifest,
        plan,
        builds: &root.join("target/exact-linux/modules/v1"),
        key: sdk_key(&sdk)?,
    };
    sdk_build.build(
        &stage,
        "cargo".as_ref(),
        release,
        ("exact-linux-provider", &output.join("app")),
        |cargo, _, _| {
            if let Some(renderer) = renderer {
                renderer.configure(cargo);
            }
            Ok(())
        },
    )
}

/// What a program with the uniform renderer is compiled with.
pub(super) struct Renderer {
    shaders: String,
}

impl Renderer {
    pub(super) fn of(sdk: &Path) -> Result<Self, String> {
        let path = sdk.join("uniform/checks/tests/vulkan.sha256");
        let shaders = fs::read_to_string(&path);
        let shaders = shaders.map_err(|e| format!("Linux SDK {}: {e}", path.display()))?;
        Ok(Self { shaders })
    }

    pub(super) fn configure(self, cargo: &mut std::process::Command) {
        cargo.env("RUSTFLAGS", format!("{UNIFORM_FLAGS} {NATIVE_FLAGS}"));
        cargo.env("EXACT_VULKAN_MANIFEST_SHA256", self.shaders.trim());
    }
}
