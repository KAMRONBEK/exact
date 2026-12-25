//! Compile a program of its own for an app with native modules (LLP 1271.008).
use crate::ops::providers::{quoted, sdk_identity, Sdk, Stage};
use exact_module_schema::{codegen, local, Target};
use exact_plan::Plan;
use exact_windows_api as api;
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    process::Command,
};

/// The program's name in a build's report.
pub(super) const PROGRAM: &str = "exact-windows-provider";

/// Names the C compiler that the interpreter of app.ts needs.
const CLANG: &str = "CC_x86_64_pc_windows_msvc";

/// Where the C++ compiler and the linker come from.
pub(in crate::ops) const CPP: &str = "\"Desktop development with C++\" from https://visualstudio.microsoft.com/visual-cpp-build-tools/";

const PACKAGE: &str = r#"
pub mod api;
mod implementation;
use exact_windows_app::modules::Package;
pub fn package() -> Result<Package, String> {
    Package::linked(include_bytes!("schema.json"), || Box::new(api::Provider::default()))
}
"#;

const MANIFEST: &str = r#"
[workspace]
resolver = "2"

[package]
name = "exact-windows-provider"
version = "0.1.0"
edition = "2021"
publish = false
build = BUILDPATH

[dependencies]
exact-windows-app = { path = HOSTPATH, features = ["modules", "RUNNER"] }

[profile.dev]
debug = 0
panic = "unwind"
incremental = false

[profile.dev.package."*"]
opt-level = 2

[profile.release]
opt-level = 3
lto = "thin"
codegen-units = 1
panic = "unwind"
strip = true
"#;

/// Read the app's providers without compiling them, and name them in its package.
pub(super) fn collect(
    root: &Path,
    plan: &Plan,
    app: &mut api::App,
) -> Result<Option<Stage>, String> {
    // A page can link a module's view and call none of its functions.
    if plan.modules.is_empty() && plan.views.is_empty() {
        return Ok(None);
    }
    let release = local::inspect(root, plan, Target::Windows)?;
    let mut stage = Stage::default();
    for id in release.implementations.keys() {
        let schema = local::load(root, id, Target::Windows)?;
        let api = codegen::generate_windows(&schema)?;
        stage.add(root, &schema, Target::Windows, (PACKAGE, api))?;
    }
    let digest = stage.identity(&app.id);
    app.providers = Some(digest.iter().map(|b| format!("{b:02x}")).collect());
    Ok(Some(stage))
}

/// Cargo, once everything that compiles a program of this kind is here.
pub(super) fn cargo(runner: api::Runner) -> Result<PathBuf, String> {
    let cargo = crate::ops::release::windows::cargo_path();
    let mut missing = Vec::new();
    if cargo.is_none() {
        missing.push("Rust from https://rustup.rs");
    }
    if !linker() {
        missing.push(CPP);
    }
    let clang = || {
        let compiler = std::env::var_os(CLANG)?;
        let asked = Command::new(compiler).arg("--version").output().ok()?;
        asked.status.success().then_some(())
    };
    if runner == api::Runner::Script && clang().is_none() {
        missing.push("LLVM's clang-cl for app.ts, with CC_x86_64_pc_windows_msvc=clang-cl set");
    }
    let cargo = cargo.filter(|_| missing.is_empty()).ok_or_else(|| {
        format!(
            "An app with native modules is compiled on this computer. Install {}, then open a new terminal.",
            missing.join(" and ")
        )
    })?;
    source()?;
    Ok(cargo)
}

/// Whether Visual Studio or its build tools have the C++ compiler and linker.
pub(in crate::ops) fn linker() -> bool {
    // A developer prompt or a toolchain without an installer sets these.
    let set = |name| std::env::var_os(name).is_some();
    if !cfg!(windows) || set("VCINSTALLDIR") || set("LIB") {
        return true;
    }
    // Visual Studio's installer keeps this program at one address.
    let Some(programs) = std::env::var_os("ProgramFiles(x86)") else {
        return false;
    };
    let query = Path::new(&programs).join("Microsoft Visual Studio/Installer/vswhere.exe");
    let found = Command::new(query)
        .args(["-products", "*", "-property", "installationPath"])
        .args([
            "-requires",
            "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
        ])
        .output();
    found.is_ok_and(|found| found.status.success() && !found.stdout.is_empty())
}

/// The host's source: `windows-sdk` beside `exact`, or the checkout that built `exact`.
fn source() -> Result<PathBuf, String> {
    let installed = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name("windows-sdk");
    let sources = [installed.clone(), contract::root::checkout()];
    let whole = |source: &PathBuf| {
        let files = ["Cargo.lock", "host/windows/app/Cargo.toml"];
        files.iter().all(|file| source.join(file).is_file())
    };
    sources.into_iter().find(whole).ok_or_else(|| format!(
        "Native modules need the source of the Windows host. Put the Exact source of this version in {}.",
        installed.display()
    ))
}

/// The key of the builds that used `source`. Cargo compares the files of a checkout itself.
fn key(source: &Path) -> Result<[u8; 32], String> {
    if source == contract::root::checkout() {
        return Ok(Sha256::digest(source.as_os_str().as_encoded_bytes()).into());
    }
    sdk_identity(source).map_err(|e| format!("{}: {e}", source.display()))
}

/// Compile the staged providers into `output`.
pub(super) fn link(
    root: &Path,
    stage: &Stage,
    (app, runner): (&api::App, api::Runner),
    release: bool,
    cargo: &Path,
    output: &Path,
) -> Result<(), String> {
    let source = source()?;
    let lock = source.join("Cargo.lock");
    let lock = std::fs::read(&lock).map_err(|e| format!("{}: {e}", lock.display()))?;
    let (feature, variant) = match runner {
        api::Runner::Script => ("script", "Script"),
        _ => ("standard", "Standard"),
    };
    let manifest = MANIFEST
        .replace("RUNNER", feature)
        .replace(
            "BUILDPATH",
            &quoted(&source.join("host/windows/manifest.rs"))?,
        )
        .replace("HOSTPATH", &quoted(&source.join("host/windows/app"))?);
    let identity = app.providers.as_deref().unwrap_or_default();
    let (mut modules, mut packages) = (String::new(), String::new());
    for name in &stage.packages {
        modules.push_str(&format!("mod {name};\n"));
        packages.push_str(&format!("{name}::package()?, "));
    }
    let main = format!(
        "#![cfg_attr(windows, windows_subsystem = \"windows\")]
{modules}
fn main() {{
    use exact_windows_app::modules::{{main, Runner}};
    main(Runner::{variant}, {identity:?}, || Ok(vec![{packages}]));
}}
"
    );
    let mut stage = stage.clone();
    stage.files.insert("src/main.rs".into(), main.into_bytes());
    let sdk = Sdk {
        host: "Windows",
        root: &source,
        lock: &lock,
        manifest: &manifest,
        builds: &root.join("target/exact-windows/modules/v1"),
        key: key(&source)?,
    };
    sdk.build(&stage, cargo, release, (PROGRAM, output), |cargo| {
        // The program then runs on a computer without the C runtime's installer. Every crate
        // gets the flag, because some compile C or C++ for the same runtime.
        cargo.env("RUSTFLAGS", "-Ctarget-feature=+crt-static");
    })
}

#[cfg(test)]
mod tests;
