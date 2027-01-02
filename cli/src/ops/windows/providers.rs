//! Compile a program for an app with Rust queries or modules (LLP 1271.008) or with the uniform
//! renderer (LLP 1172.023.007 D19).
use crate::ops::providers::{quoted, sdk_identity, uniform, Sdk, Stage, UNIFORM_FLAGS};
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

struct Msvc {
    clang: &'static str,
    component: &'static str,
}

fn msvc(arch: &str) -> Msvc {
    match arch {
        "aarch64" => Msvc {
            clang: "CC_aarch64_pc_windows_msvc",
            component: "Microsoft.VisualStudio.Component.VC.Tools.ARM64",
        },
        _ => Msvc {
            clang: "CC_x86_64_pc_windows_msvc",
            component: "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
        },
    }
}

/// Where the C++ compiler and the linker come from.
pub(in crate::ops) const CPP: &str = "\"Desktop development with C++\" (on Arm, include the ARM64 build tools) from https://visualstudio.microsoft.com/visual-cpp-build-tools/";

const PACKAGE: &str = r#"
pub mod api;
mod implementation;
use exact_windows_app::modules::Package;
pub fn package() -> Result<Package, String> {
    Package::linked(include_bytes!("schema.json"), || Box::new(api::Provider::default()))
}
"#;

const IMAGE: &str = "src/clipboard.json";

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
exact-windows-app = { path = HOSTPATH, features = ["modules", RUNNER] }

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
    stage(root, plan, app, false, false)
}

pub(super) fn stage(
    root: &Path,
    plan: &Plan,
    app: &mut api::App,
    testing: bool,
    portable: bool,
) -> Result<Option<Stage>, String> {
    let uniform = uniform(root)?;
    let queries = queries(root, plan, app)?;
    let custom_sidebar = exact_core_link::plan_uses_custom_sidebar(plan);
    let share = exact_core_plan::share_required(plan);
    let pull_refresh = exact_core_link::plan_uses_refresh(plan);
    let modules = api::needs_modules(plan);
    let app_code_host = app.app_code.as_ref().is_some_and(|code| {
        portable
            || exact_core_link::reader::selected(plan)
            || !app.streams.is_empty()
            || !code.services.is_empty()
    });
    // The ready-made programs with the store and with the player of sounds run no code of the app.
    let beside =
        |own| app.app_code.is_some() || api::admit(plan, app).is_ok_and(|runner| runner != own);
    let keeps_pictures = app.picture_cache.is_some() && beside(api::Runner::PictureCache);
    let sounds = exact_core_plan::sounds_required(plan);
    let sounds_beside = sounds && (portable || beside(api::Runner::Sounds));
    let more = uniform
        || keeps_pictures
        || sounds_beside
        || custom_sidebar
        || testing
        || modules
        || !plan.surfaces.is_empty()
        || queries.is_some()
        || app_code_host;
    if !more && !share && !pull_refresh {
        return Ok(None);
    }
    let mut stage = Stage::default();
    stage.custom_sidebar = custom_sidebar;
    stage.share = share;
    stage.pull_refresh = pull_refresh;
    stage.keeps_pictures = keeps_pictures;
    stage.sounds = sounds;
    if modules {
        for id in local::provider_ids(plan) {
            if local::provider_interface(id) == local::app_icon::PACKAGE_ID {
                let schema = local::app_icon::desktop_provider(plan, id)?;
                schema.validate().map_err(|errors| errors[0].to_string())?;
                stage.app_icon(&schema, "exact_windows_app::modules")?;
            } else if local::provider_interface(id) == local::login_item::PACKAGE_ID {
                let schema = local::login_item::desktop_provider(plan, id)?;
                schema.validate().map_err(|errors| errors[0].to_string())?;
                let mut bindings = schema.clone();
                bindings.streams = local::login_item::schema().streams;
                let api = codegen::generate_windows(&bindings)?;
                let source =
                    include_bytes!("../../../../modules/packages/login-item/src/windows.rs");
                for (file, bytes) in [
                    (
                        "mod.rs",
                        format!("{PACKAGE}const APP_ID: &str = {:?};\n", app.id).into_bytes(),
                    ),
                    ("api.rs", api.into_bytes()),
                    ("implementation.rs", source.to_vec()),
                    (
                        "schema.json",
                        serde_json::to_vec(&schema).map_err(|e| e.to_string())?,
                    ),
                ] {
                    stage.files.insert(format!("src/login_item/{file}"), bytes);
                }
                stage.packages.push("login_item".into());
            } else if local::provider_interface(id) == exact_pkg_notifications::PACKAGE_ID {
                reminders(&mut stage, (root, plan, id), app, testing)?;
            } else if local::provider_interface(id) == local::clipboard::PACKAGE_ID {
                let schema = local::clipboard_provider(
                    plan,
                    id,
                    exact_pkg_clipboard::schema(),
                    Target::Windows,
                )?;
                schema.validate().map_err(|errors| errors[0].to_string())?;
                stage.clipboard_kinds = schema.slice(local::clipboard::KINDS).is_some();
                stage.clipboard_read_text = schema
                    .operations
                    .iter()
                    .any(|op| op.name == local::clipboard::READ_TEXT);
                stage.clipboard_rich = schema.operations.iter().any(|op| {
                    matches!(
                        op.name.as_str(),
                        local::clipboard::WRITE_HTML | local::clipboard::WRITE_URL
                    )
                });
                stage.clipboard_read_image = schema.slice(local::clipboard::PASTE).is_some();
                stage.clipboard_write_image = schema.slice(local::clipboard::IMAGE).is_some();
                stage.files.insert(
                    IMAGE.into(),
                    serde_json::to_vec(&schema).map_err(|e| e.to_string())?,
                );
            }
        }
        let release = local::inspect(root, plan, Target::Windows)?;
        for (id, digest) in &release.implementations {
            let schema = local::load(root, id, Target::Windows)?;
            let host = "exact_windows_app::modules";
            if testing && schema.package_id == "local/screen-capture" {
                local::install::check_display_fixture(&schema)?;
                stage.place(
                    &schema,
                    vec![
                        ("mod.rs", PACKAGE.as_bytes().to_vec()),
                        ("api.rs", codegen::generate_windows(&schema)?.into_bytes()),
                        (
                            "implementation.rs",
                            include_bytes!("display_fixture.rs").to_vec(),
                        ),
                    ],
                )?;
                continue;
            }
            if stage.load(&schema, Target::Windows, digest, host)? {
                continue;
            }
            let mut api = codegen::generate_windows(&schema)?;
            if schema.slices.iter().flat_map(|slice| &slice.grants).any(|grant| {
                matches!(grant, exact_module_schema::GrantSpec::Capability { name } if name == "clipboard.write")
            }) {
                stage.clipboard_rgba = true;
                api.push_str(&format!("pub use {host}::write_rgba;\n"));
            }
            if schema.package_id == "local/screenshots"
                && schema
                    .operations
                    .iter()
                    .any(|op| op.name == "saveScreenshot")
            {
                if !app.grants.iter().any(|g| g == "fs.write screenshots:/") {
                    return Err(
                        "Add `fs.write screenshots:/` to app.json grants to use saveScreenshot."
                            .into(),
                    );
                }
                let reads = app.preview_reads().collect::<Vec<_>>().join("\n");
                if reads.is_empty() {
                    return Err("Grant saveScreenshot its source in app.json, such as `fs.read app:/data/shot.png`.".into());
                }
                // The program identity covers these grants as well as the module's source.
                api.push_str(&format!(
                    "pub use {host}::copy_screenshot;\npub const READS: &str = {reads:?};\n"
                ));
            }
            stage.add(root, &schema, Target::Windows, (PACKAGE, api))?;
        }
    }
    let mut identity = app.id.clone();
    if let Some(selected) = queries {
        let names: Vec<String> = exact_core_plan::app_sources(plan)
            .into_iter()
            .filter(|name| {
                !app.app_code
                    .as_ref()
                    .is_some_and(|c| c.sources.iter().any(|s| s == name))
            })
            .collect();
        // An edit to the data crate replaces the program even when the plan stays the same.
        let hash = if selected.supply == exact_engine_carrier::Supply::Sdk {
            let mut hash = Sha256::new();
            for path in exact_engine_carrier::contents(&selected.data) {
                if path.is_file() {
                    let name = path.strip_prefix(&selected.data).unwrap();
                    hash.update(Sha256::digest(name.as_os_str().as_encoded_bytes()));
                    hash.update(digest(&path)?);
                }
            }
            hash.finalize().into()
        } else {
            crate::ops::providers::data_inputs(&selected)?.sources()?
        };
        identity.push_str(&format!(
            " {:?} {:?} {names:?} {}",
            selected.package,
            selected.constructor,
            exact_delivery::encode_hex(hash)
        ));
        stage.queries = Some((selected, names));
    }
    if app.app_code.is_some() {
        identity.push_str(" app-code");
    }
    if app.picture_cache.is_some() {
        identity.push_str(" pictures");
    }
    if sounds {
        identity.push_str(" sounds");
    }
    stage.provider_images = !stage.libraries.is_empty()
        && plan
            .nodes
            .iter()
            .any(|node| node.node_type == exact_core_plan::vocab::NodeType::Image as u8);
    if stage.provider_images {
        identity.push_str(" images");
    }
    let digest = match uniform {
        true => stage.identity(&format!("{identity} uniform")),
        false => stage.identity(&identity),
    };
    let mut stamp = exact_delivery::encode_hex(digest);
    if stage.queries.is_some() {
        stamp.insert_str(0, "queries:");
    }
    if !more {
        stamp.insert_str(0, api::WINDOW_ONLY);
    }
    app.providers = Some(stamp);
    Ok(Some(stage))
}

/// Link only the parts of the notification package the app calls.
fn reminders(
    stage: &mut Stage,
    (root, plan, id): (&Path, &Plan, &str),
    app: &api::App,
    testing: bool,
) -> Result<(), String> {
    let mut schema = local::reminder_provider(plan, id, exact_pkg_notifications::schema())?;
    local::finish_selection(id, &mut schema)?;
    stage.taskbar_badge = schema.slices.iter().any(|s| s.name == "badge");
    let asks = local::asks_permission(&schema);
    let posts = schema
        .slices
        .iter()
        .any(|s| matches!(&*s.name, "local" | "dismiss"));
    stage.toasts = asks || posts;
    stage.toast_identity = stage.toasts && !testing && !app.dev;
    stage.toast_activation = stage.toast_identity && schema.slice("local").is_some();
    let (parameter, activate) = if stage.toast_activation {
        (
            "active: exact_windows_app::modules::reminders::Activation",
            ".with_activation(active)",
        )
    } else {
        ("", "")
    };
    let mut source = String::from("use exact_windows_app::modules::Package;\n");
    let mut provider = "None".to_owned();
    let mut wraps = String::new();
    let mut setup = String::new();
    if stage.toasts {
        // Development sends its toasts apart from the built app's. An AppUserModelID has at most
        // 128 characters, as an app.id has.
        let sender = match app.dev {
            true => format!("{:.124}-dev", app.id),
            false => app.id.clone(),
        };
        source.push_str(&format!("const ID: &str = {sender:?};\n"));
    }
    if posts {
        source.push_str(&toasts(stage, root, app)?);
        provider = format!("Box::new(Reminders(Toasts::new(ID, NAME, ICON){activate}))");
        if stage.taskbar_badge {
            provider = format!("Some({provider})");
        }
        if local::timed_reminders(plan) {
            source.push_str("use exact_windows_app::modules::reminders::{Ahead, LocalTime};\n");
            let schedule = if stage.toast_activation {
                ".with_activation(active.clone())"
            } else {
                ""
            };
            setup = format!("    let ahead = Ahead(Toasts::new(ID, NAME, ICON){schedule});\n");
            wraps.push_str(".map(|package| package.with_times(ahead, LocalTime))");
        }
    }
    if asks {
        source.push_str("use exact_windows_app::modules::reminders::allowed;\n");
        wraps.push_str(".map(|package| package.with_permission(|_| allowed(ID)))");
    }
    if stage.taskbar_badge {
        source.push_str("use exact_windows_app::modules::badge;\n");
        provider = format!("Box::new(badge::Badges(badge::set, {provider}))");
    } else if !posts {
        // The permission read answers every call, so this provider hears none.
        source.push_str("use exact_windows_app::modules::badge;\n");
        provider = "Box::new(badge::Badges(|_: u32| Ok(()), None))".into();
    }
    source.push_str(&format!(
        r#"pub fn package({parameter}) -> Result<Package, String> {{
{setup}    Package::linked(include_bytes!("schema.json"), move || {provider}){wraps}
}}
"#
    ));
    let schema = serde_json::to_vec(&schema).map_err(|e| e.to_string())?;
    for (file, bytes) in [("mod.rs", source.into_bytes()), ("schema.json", schema)] {
        stage.files.insert(format!("src/reminders/{file}"), bytes);
    }
    stage.packages.push("reminders".into());
    Ok(())
}

fn toasts(stage: &mut Stage, root: &Path, app: &api::App) -> Result<String, String> {
    let icon = contract::Manifest::read(root)?.square_png_icon(root)?;
    let picture = match icon {
        Some((_, bytes)) => {
            stage.files.insert("src/reminders/icon.png".into(), bytes);
            "Some(include_bytes!(\"icon.png\"))"
        }
        None => "None",
    };
    Ok(format!(
        "use exact_windows_app::modules::reminders::{{Reminders, Toasts}};\nconst NAME: &str = {:?};\nconst ICON: Option<&[u8]> = {picture};\n",
        app.name
    ))
}

fn queries(
    root: &Path,
    plan: &Plan,
    app: &mut api::App,
) -> Result<Option<exact_engine_carrier::live::Selection>, String> {
    use exact_engine_carrier::live;
    let remaining: Vec<String> = exact_core_plan::app_sources(plan)
        .into_iter()
        .filter(|name| {
            !app.app_code
                .as_ref()
                .is_some_and(|c| c.sources.iter().any(|s| s == name))
        })
        .collect();
    if remaining.is_empty() || !live::unanswered(root) {
        return Ok(None);
    }
    let manifest = contract::Manifest::read(root)?;
    let Some(package) = manifest
        .json
        .pointer("/rust/module/package")
        .and_then(|v| v.as_str())
    else {
        return Ok(None);
    };
    // Admission still checks the rest of the plan if this provider fails.
    // The author chose Rust, so a missing app.ts export is no further error.
    app.providers = Some("queries:".into());
    let names = remaining.join(", ");
    if !manifest.data_actor().is_empty() {
        return Err(format!(
            "Remove dataActor for rust.module.package `{package}` or export {names} from app.ts."
        ));
    }
    let grants = contract::data_grants(root)?;
    let mut selected = live::admit(root, package, false)
        .map_err(|why| format!("Windows cannot answer {names}. {why}"))?;
    selected.grants = grants;
    Ok(Some(selected))
}

/// Cargo, once everything that compiles a program of this kind is here.
pub(super) fn cargo(runner: api::Runner, script: bool) -> Result<PathBuf, String> {
    let cargo = crate::ops::release::windows::cargo_path();
    let clang_env = msvc(std::env::consts::ARCH).clang;
    let set_clang = format!("LLVM's clang-cl for app.ts, with {clang_env}=clang-cl set");
    let mut missing: Vec<&str> = Vec::new();
    if cargo.is_none() {
        missing.push("Rust from https://rustup.rs");
    }
    if !linker() {
        missing.push(CPP);
    }
    let clang = || {
        let compiler = std::env::var_os(clang_env)?;
        let asked = Command::new(compiler).arg("--version").output().ok()?;
        asked.status.success().then_some(())
    };
    if needs_clang(runner, script) && clang().is_none() {
        missing.push(&set_clang);
    }
    let cargo = cargo
        .filter(|_| missing.is_empty())
        .ok_or_else(|| missing_tools(&missing))?;
    source()?;
    Ok(cargo)
}

/// Whether the program has the engine of app.ts, whose C++ needs clang-cl.
fn needs_clang(runner: api::Runner, script: bool) -> bool {
    matches!(
        runner,
        api::Runner::Script
            | api::Runner::ScriptAppCode
            | api::Runner::ScriptAppCodeHttp
            | api::Runner::Video
    ) || (matches!(
        runner,
        api::Runner::Web | api::Runner::Streams | api::Runner::Sockets
    ) && script)
}

fn missing_tools(missing: &[&str]) -> String {
    format!(
            "Windows tests and apps with native modules, Rust queries, surfaces, `share`, `refresh`, `refreshing`, the uniform renderer, or a `pictureCache` or declared sounds beside app code, a stream, a web page or a video compile on this computer. Install {}, then open a new terminal.",
            missing.join(" and ")
        )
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
        .args(["-requires", msvc(std::env::consts::ARCH).component])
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
    sources
        .into_iter()
        .find(whole)
        .ok_or_else(|| missing_source(&installed))
}

fn missing_source(installed: &Path) -> String {
    format!(
        "Windows tests and apps with native modules, Rust queries, surfaces, `share`, `refresh`, `refreshing`, the uniform renderer, or a `pictureCache` or declared sounds beside app code, a stream, a web page or a video need the Windows host source. Put the Exact source of this version in {}.",
        installed.display()
    )
}

/// The key of the builds that used `source`. Cargo compares the files of a checkout itself.
fn key(source: &Path) -> Result<[u8; 32], String> {
    if source == contract::root::checkout() {
        return Ok(Sha256::digest(source.as_os_str().as_encoded_bytes()).into());
    }
    sdk_identity(source).map_err(|e| format!("{}: {e}", source.display()))
}

/// Cargo can add 160 characters below the module directory for an MSVC import
/// library or an rlib. The linker still refuses a path of 260 UTF-16 units.
fn module_builds(
    root: &Path,
    local: Option<&Path>,
) -> std::io::Result<(PathBuf, Option<std::fs::File>)> {
    let modules = root.join("target/exact-windows/modules");
    let units = |path: &Path| path.to_string_lossy().encode_utf16().count();
    let length = units(&modules);
    if length + 160 >= 260 {
        if let Some(local) = local.filter(|path| path.is_absolute()) {
            let cache = local.join("exact/windows");
            // A leased workspace adds a separator and 16 digits of the app's key.
            if units(&cache) + 17 < length {
                let key = Sha256::digest(root.as_os_str().as_encoded_bytes());
                let (path, lease) = exact_native_cache::workspace(&cache, key.into(), 4)?;
                return Ok((path, Some(lease)));
            }
        }
    }
    Ok((modules, None))
}

fn digest(path: &Path) -> Result<[u8; 32], String> {
    let mut library = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut hash = Sha256::new();
    std::io::copy(&mut library, &mut hash).map_err(|e| e.to_string())?;
    Ok(hash.finalize().into())
}

/// Compile the staged providers into `output`, with their libraries beside it.
pub(super) fn link(
    root: &Path,
    (stage, plan, surfaces): (&Stage, &Plan, Option<&super::Surfaces>),
    (app, runner, testing, embedded): (
        &api::App,
        api::Runner,
        bool,
        Option<(&[u8], Option<&Path>)>,
    ),
    release: bool,
    cargo: &Path,
    output: &Path,
) -> Result<super::SurfaceBuild, String> {
    let folder = output.parent().ok_or("the program needs a folder")?;
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let (builds, _lease) = module_builds(root, local.as_deref())
        .map_err(|e| format!("Windows module build directory: {e}"))?;
    let mut libraries = Vec::new();
    for (_, library) in &stage.libraries {
        let cache = builds.join("rust");
        library.build(root, &cache, exact_toolchain_api::TARGET, folder)?;
        let file = library.file();
        let path = folder.join(&file);
        let (hash, decoder) = if stage.provider_images {
            let bytes = std::fs::read(&path).map_err(|e| format!("{file}: {e}"))?;
            (Sha256::digest(&bytes).into(), library.image_decoder(&bytes))
        } else {
            (digest(&path)?, None)
        };
        libraries.push((file, hash, decoder));
    }
    let source = source()?;
    let lock = source.join("Cargo.lock");
    let lock = std::fs::read(&lock).map_err(|e| format!("{}: {e}", lock.display()))?;
    let mut built_surface = super::SurfaceBuild::default();
    if let Some(library) = surfaces {
        let out = root.join("target/exact-windows/surface");
        let file = folder.join("surface.dll");
        let read = library.write(&source, root, false, &out, &file)?;
        let digest = digest(&file)?;
        built_surface = super::SurfaceBuild {
            read,
            digest: Some(digest),
        };
    }
    if release {
        super::image::check_libraries(folder)?;
    }
    let uniform = uniform(root)?;
    let app_code = app
        .app_code
        .as_ref()
        .map(|code| (code.http, code.services.as_slice()));
    let (mut stage, manifest) = program_for(
        (stage, uniform, embedded.is_some(), app.script, app_code),
        &source,
        runner,
        app.providers.as_deref().unwrap_or_default(),
        &libraries,
        built_surface
            .digest
            .map(|digest| (digest, exact_core_plan::uses_canvas_capture(plan))),
    )?;
    if let Some((bytes, app_code_dll)) = embedded {
        stage.files.insert("src/app.exact".into(), bytes.to_vec());
        if let Some(dll) = app_code_dll {
            let bytes = std::fs::read(dll).map_err(|e| format!("{}: {e}", dll.display()))?;
            stage
                .files
                .insert(format!("src/{}", api::APP_CODE_FILE), bytes);
        }
        for name in libraries
            .iter()
            .map(|(name, ..)| name.as_str())
            .chain(surfaces.map(|_| "surface.dll"))
        {
            let bytes = std::fs::read(folder.join(name)).map_err(|e| format!("{name}: {e}"))?;
            stage.files.insert(format!("src/{name}"), bytes);
        }
    }
    let sdk = Sdk {
        host: "Windows",
        root: &source,
        lock: &lock,
        manifest: &manifest,
        plan,
        builds: &builds.join("v1"),
        key: key(&source)?,
    };
    sdk.build(
        &stage,
        cargo,
        release,
        (PROGRAM, output),
        |cargo, target, vendor| {
            if testing {
                cargo.args(["--features", "exact-windows-app/authored-tests"]);
            }
            configure(cargo, release, uniform, &source, target, vendor)
        },
    )?;
    if stage.queries.is_some() || !stage.libraries.is_empty() {
        verify_providers(root, plan, app, testing)?;
    }
    Ok(built_surface)
}

fn verify_providers(root: &Path, plan: &Plan, app: &api::App, testing: bool) -> Result<(), String> {
    let mut now = app.clone();
    now.providers = None;
    stage(root, plan, &mut now, testing, false)?;
    if now.providers != app.providers {
        return Err("A Rust provider changed during the build. Build again.".into());
    }
    Ok(())
}

fn configure(
    cargo: &mut Command,
    release: bool,
    uniform: bool,
    source: &Path,
    target: &Path,
    vendor: Option<&Path>,
) -> Result<(), String> {
    // Every crate, including those that compile C or C++, needs the same static runtime.
    let mut flags = vec!["-Ctarget-feature=+crt-static".to_owned()];
    if uniform {
        flags.extend(UNIFORM_FLAGS.split_whitespace().map(str::to_owned));
    }
    if release {
        use local::rust::build::{remap_paths, variables};
        let cwd = cargo.get_current_dir().expect("SDK workspace");
        let mut roots = vec![
            (target.to_owned(), "target"),
            (sysroot(cwd)?, "rust"),
            (source.to_owned(), "exact"),
        ];
        if let Some(vendor) = vendor {
            roots.push((vendor.to_owned(), "cargo"));
        }
        let env = variables(std::env::vars_os(), cfg!(windows));
        flags.push(remap_paths(cwd, &env, roots));
    }
    cargo.env("CARGO_ENCODED_RUSTFLAGS", flags.join("\u{1f}"));
    Ok(())
}

/// Ask in the staged workspace, where the SDK pins Cargo's toolchain.
fn sysroot(cwd: &Path) -> Result<PathBuf, String> {
    let compiler = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let rust = Command::new(compiler)
        .current_dir(cwd)
        .env_remove("RUSTUP_TOOLCHAIN")
        .args(["--print", "sysroot"])
        .output()
        .map_err(|e| format!("Cannot run rustc --print sysroot: {e}"))?;
    let root = std::str::from_utf8(&rust.stdout)
        .unwrap_or_default()
        .trim_end();
    if !rust.status.success() || !Path::new(root).is_absolute() {
        return Err(format!(
            "Cannot locate the Rust toolchain. Run rustc --print sysroot. {}",
            String::from_utf8_lossy(&rust.stderr)
        ));
    }
    Ok(root.into())
}

#[cfg(test)]
fn program(
    (stage, uniform, portable): (&Stage, bool, bool),
    source: &Path,
    runner: api::Runner,
    identity: &str,
    libraries: &[(String, [u8; 32], Option<&str>)],
    surface: Option<([u8; 32], bool)>,
) -> Result<(Stage, String), String> {
    program_for(
        (stage, uniform, portable, false, None),
        source,
        runner,
        identity,
        libraries,
        surface,
    )
}

fn program_for(
    (stage, uniform, portable, script, app_code): (
        &Stage,
        bool,
        bool,
        bool,
        Option<(bool, &[String])>,
    ),
    source: &Path,
    runner: api::Runner,
    identity: &str,
    libraries: &[(String, [u8; 32], Option<&str>)],
    surface: Option<([u8; 32], bool)>,
) -> Result<(Stage, String), String> {
    let (feature, variant) = match runner {
        api::Runner::Plain => ("standard", "Plain"),
        api::Runner::AppCode => ("app-code", "AppCode"),
        api::Runner::AppCodeHttp => ("app-code-http", "AppCodeHttp"),
        api::Runner::Script => ("script", "Script"),
        api::Runner::ScriptAppCode => ("script-app-code", "ScriptAppCode"),
        api::Runner::ScriptAppCodeHttp => ("script-app-code-http", "ScriptAppCodeHttp"),
        api::Runner::Web if !script => ("web-only", "Web"),
        api::Runner::Web => ("web", "Web"),
        api::Runner::Streams if !script => ("streams-only", "Streams"),
        api::Runner::Streams => ("streams", "Streams"),
        api::Runner::Sockets if !script => ("sockets-only", "Sockets"),
        api::Runner::Sockets => ("sockets", "Sockets"),
        api::Runner::Video => ("video", "Video"),
        api::Runner::Standard => ("standard", "Standard"),
        api::Runner::PictureCache => ("picture-cache", "PictureCache"),
        api::Runner::Sounds => ("sounds", "Sounds"),
    };
    let mut extra_args = String::new();
    let mut feature = format!("{feature:?}");
    if stage.custom_sidebar {
        feature.push_str(r#", "custom-sidebar""#);
    }
    if stage.pull_refresh {
        feature.push_str(r#", "pull-refresh""#);
    }
    if stage.share {
        feature.push_str(r#", "share""#);
    }
    if stage.keeps_pictures && runner != api::Runner::PictureCache {
        feature.push_str(r#", "picture-cache""#);
    }
    if stage.sounds && runner != api::Runner::Sounds {
        feature.push_str(r#", "sounds""#);
    }
    if let Some((http, services)) = app_code {
        if !matches!(
            runner,
            api::Runner::AppCode
                | api::Runner::AppCodeHttp
                | api::Runner::ScriptAppCode
                | api::Runner::ScriptAppCodeHttp
        ) {
            let extra = match (script, http) {
                (true, true) => r#", "script-app-code-http""#,
                (true, false) => r#", "script-app-code""#,
                (false, true) => r#", "app-code-http""#,
                (false, false) => r#", "app-code""#,
            };
            feature.push_str(extra);
        }
        for svc in services {
            match svc.as_str() {
                "timers" => feature.push_str(r#", "app-code-timers""#),
                "life" => feature.push_str(r#", "app-code-life""#),
                "secrets" => feature.push_str(r#", "app-code-secrets""#),
                "files" => feature.push_str(r#", "app-code-files""#),
                "background" => feature.push_str(r#", "app-code-background""#),
                _ => {}
            }
        }
    }
    let mut lookup = String::new();
    if portable {
        feature.push_str(r#", "portable""#);
        extra_args.push_str(r#", include_bytes!("app.exact")"#);
        if app_code.is_some() {
            extra_args.push_str(&format!(r#", include_bytes!({:?})"#, api::APP_CODE_FILE));
        }
    }
    let decoders: Vec<_> = libraries.iter().filter_map(|(_, _, slug)| *slug).collect();
    if let Some(name) = &stage.decoder_for {
        if decoders.is_empty() {
            return Err(format!("Windows needs a decoder for `{name}`. Set IMAGE_DECODER in a Rust provider or package a PNG, JPEG or WebP."));
        }
    }
    if stage.provider_images && !decoders.is_empty() {
        feature.push_str(r#", "provider-images""#);
        extra_args.push_str(&format!(", &{decoders:?}"));
    }
    let libraries: Vec<_> = libraries
        .iter()
        .map(|(name, hash, _)| (name, hash))
        .collect();
    if portable {
        for (i, (name, digest)) in libraries.iter().enumerate() {
            lookup.push_str(&format!(
                "    let library{i} = exact_windows_app::modules::shared_library(|| exact_windows_app::modules::library({name:?}, {digest:?}, include_bytes!({name:?})));\n"
            ));
        }
    }
    if let Some((digest, capture)) = surface {
        extra_args.push_str(&format!(", {digest:?}"));
        if portable {
            extra_args.push_str(r#", include_bytes!("surface.dll")"#);
        }
        feature.push_str(r#", "surfaces""#);
        if capture {
            feature.push_str(r#", "canvas-capture""#);
        }
    }
    if uniform {
        feature.push_str(r#", "uniform""#);
    }
    if stage.files.contains_key("src/login_item/mod.rs") {
        feature.push_str(r#", "login-item""#);
    }
    if stage.taskbar_badge {
        feature.push_str(r#", "taskbar-badge""#);
    }
    if stage.toasts {
        feature.push_str(r#", "reminders""#);
    }
    if stage.toast_identity && !stage.toast_activation {
        feature.push_str(r#", "toast-identity""#);
    }
    let activation = if stage.toast_activation {
        feature.push_str(r#", "toast-activation""#);
        "active"
    } else {
        ""
    };
    if stage.clipboard_rgba {
        feature.push_str(r#", "clipboard-rgba""#);
    }
    if stage.files.contains_key(IMAGE) {
        if stage.clipboard_kinds {
            feature.push_str(r#", "clipboard-kinds""#);
        }
        if stage.clipboard_read_text {
            feature.push_str(r#", "clipboard-read-text""#);
        }
        if stage.clipboard_rich {
            feature.push_str(r#", "clipboard-rich""#);
        }
        if stage.clipboard_read_image {
            feature.push_str(r#", "clipboard-read-image""#);
        }
        if stage.clipboard_write_image {
            feature.push_str(r#", "clipboard-image""#);
        }
        extra_args.push_str(r#", include_bytes!("clipboard.json")"#);
    }
    let mut dependencies = String::new();
    if let Some((query, names)) = &stage.queries {
        if query.sdk.canonicalize().ok() != source.canonicalize().ok() {
            return Err("Build with the Windows CLI from the same checkout as exact-data-seam and exact-logic-abi.".into());
        }
        feature.push_str(r#", "queries""#);
        let make = exact_engine_carrier::construct(&query.constructor);
        let grants = &query.grants;
        let mut host = "exact_engine_carrier::Nothing".to_owned();
        if query.keeps_secrets() {
            feature.push_str(r#", "query-secrets""#);
            host = format!("exact_windows_app::modules::query_secrets(app, {grants:?})");
        }
        if query.keeps_files() {
            feature.push_str(r#", "query-files""#);
            host = format!("exact_windows_app::modules::query_files(app, {grants:?}, {host})");
        }
        extra_args.push_str(&format!(
            ", &{names:?}, |app| exact_windows_app::modules::Queries::linked_with(|| {make}, {host})"
        ));
        dependencies = format!(
            "app-data = {}\nexact-engine-carrier = {{ path = {} }}\n",
            crate::ops::providers::app_data(query)?,
            quoted(&source.join("engine/carrier"))?
        );
    }
    let manifest = MANIFEST
        .replace("RUNNER", &feature)
        .replace(
            "BUILDPATH",
            &quoted(&source.join("host/windows/manifest.rs"))?,
        )
        .replace("HOSTPATH", &quoted(&source.join("host/windows/app"))?)
        .replace("[dependencies]", &format!("[dependencies]\n{dependencies}"));
    let manifest = match &stage.queries {
        Some((query, _)) => manifest + &exact_engine_carrier::app_patches(&query.data, source)?,
        None => manifest,
    };
    let (mut modules, mut packages) = (String::new(), String::new());
    stage.link_icon(&mut modules, &mut packages);
    for name in &stage.packages {
        modules.push_str(&format!("mod {name};\n"));
        let argument = if let Some(i) = stage
            .libraries
            .iter()
            .position(|(module, _)| module == name)
        {
            if portable {
                format!("&library{i}()?")
            } else {
                format!("std::path::Path::new({:?})", stage.libraries[i].1.file())
            }
        } else if name == "reminders" {
            activation.to_owned()
        } else {
            String::new()
        };
        packages.push_str(&format!("{name}::package({argument})?, "));
    }
    let main = format!(
        "#![cfg_attr(windows, windows_subsystem = \"windows\")]
{modules}
fn main() {{
{lookup}
    use exact_windows_app::modules::{{main, Runner}};
    main(Runner::{variant}, {identity:?}, |{activation}| Ok(vec![{packages}]), &{libraries:?}{extra_args});
}}
"
    );
    let mut stage = stage.clone();
    stage.files.insert("src/main.rs".into(), main.into_bytes());
    Ok((stage, manifest))
}

#[cfg(test)]
mod tests;
