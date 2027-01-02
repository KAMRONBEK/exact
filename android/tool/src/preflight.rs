use std::path::Path;

mod sdk;
#[cfg(any(windows, test))]
#[path = "../../hybrid/compile/windows.rs"]
pub mod windows_host;

const MIN_SDK: u32 = 31;
pub type Result<T> = std::result::Result<T, String>;

/// Check the tools of the hybrid APK's builder and verifier. A source build also needs the
/// workspace's pinned Rust toolchain and Android target.
pub fn hybrid_preflight(from_source: bool, app: Option<&Path>) -> Result<()> {
    let _tools = hybrid_sdk(from_source)?;
    #[cfg(windows)]
    if let (sdk, Some(root)) = &_tools {
        windows_host::check_source(root, sdk, app)?;
    }
    #[cfg(unix)]
    check_builder()?;
    // The build bakes the shaders of an app's surfaces. On Linux it fetches the tool itself.
    let surfaces =
        |app| crate::surfaces::declared(&crate::hybrid_verify::app_config(app).ok()?).ok();
    let drawn = app.and_then(surfaces).is_some_and(|rows| !rows.is_empty());
    if drawn && !cfg!(target_os = "linux") {
        let tool = std::env::var_os("EXACT_SPIRV_VAL").unwrap_or_else(|| "spirv-val".into());
        exact_shader_build::SpirvValidator::open(tool)?;
    }
    Ok(())
}

#[cfg(unix)]
fn check_builder() -> Result<()> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    sdk::on_path(&std::env::split_paths(&path).collect::<Vec<_>>(), "python3")?;
    // Setup accepts the Kotlin installations that build.sh accepts by running its selection.
    let script = concat!(include_str!("../../hybrid/kotlin.sh"), "\nrequire_kotlin\n");
    let mut kotlin = std::process::Command::new("/bin/sh");
    let output = kotlin
        .args(["-euc", script])
        .output()
        .map_err(|e| e.to_string())?;
    if output.status.success() {
        return Ok(());
    }
    let message = String::from_utf8_lossy(&output.stderr);
    Err(message
        .lines()
        .last()
        .unwrap_or("The Kotlin check failed")
        .into())
}

/// The environment that gives `build.sh` the JDK that setup accepts, whatever `java` is on PATH.
#[cfg(unix)]
pub fn builder_java() -> Result<[(&'static str, std::ffi::OsString); 2]> {
    let home = sdk::java_home()?;
    let mut path = home.join("bin").into_os_string();
    path.push(":");
    path.push(std::env::var_os("PATH").unwrap_or_default());
    Ok([("JAVA_HOME", home.into()), ("PATH", path)])
}

/// Rules for a range of R8 versions make their reader start R8, which needs the same JDK. A reader
/// without one names what to install.
pub(crate) fn rules_java(_reader: &mut std::process::Command) {
    #[cfg(unix)]
    if let Ok(java) = builder_java() {
        _reader.envs(java);
    }
}

pub(crate) const NO_SURFACES: &str =
    "Android builds on Windows do not draw app surfaces yet. Build this app on macOS or Linux.";

/// What no Android build on Windows supports.
pub(crate) fn check_contract_app(app: &Path) -> Result<()> {
    crate::app_code_aars::check_inputs(app, true)?;
    if app.join("app.ts").try_exists().map_err(|e| e.to_string())? {
        return Err("Windows Android builds do not support TypeScript.".into());
    }
    if crate::parse_app_worlds(app)?.is_some() {
        return Err("Windows Android builds do not support embedded worlds.".into());
    }
    let config = crate::hybrid_verify::app_config(app)?;
    if !crate::surfaces::declared(&config)?.is_empty() {
        return Err(NO_SURFACES.into());
    }
    Ok(())
}

/// An app that a prepared Android host can serve.
pub fn check_plain_app(app: &Path) -> Result<()> {
    check_contract_app(app)?;
    let config = crate::hybrid_verify::app_config(app)?;
    if config.pointer("/host/android/pictureCache").is_some() {
        return Err("A prebuilt Android host has no store for host.android.pictureCache. Build the app from source on macOS or Linux in an Exact checkout without --host-pack.".into());
    }
    if config.get("event_streams").is_some() {
        return Err("An Android host pack has no reader for event_streams. Build the app with an Exact checkout and without --host-pack.".into());
    }
    if !contract::Manifest::read(app)?.data_actor().is_empty() {
        return Err("An Android host pack has no worker for dataActor. Build the app with an Exact checkout and without --host-pack.".into());
    }
    Ok(())
}

const STAGED_HOST: &str = "unstripped/libexact_android.so";

const HOST_JARS: [&str; 2] = ["app-classes.jar", "kotlin-stdlib.jar"];

enum HostCode {
    Dex,
    Jars,
    Kotlin(std::path::PathBuf),
}

fn host_code(dir: &Path) -> Result<HostCode> {
    let absent = |name: &str| {
        dir.join(name)
            .symlink_metadata()
            .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
    };
    // Never fall back to another input when a higher priority set is incomplete.
    if !cfg!(windows) || !absent("dex") {
        return Ok(HostCode::Dex);
    }
    if !absent(HOST_JARS[0]) || !absent(HOST_JARS[1]) || absent("kotlin") {
        return Ok(HostCode::Jars);
    }
    kotlin_lib(&dir.join("kotlin")).map(HostCode::Kotlin)
}

fn kotlin_lib(dir: &Path) -> Result<std::path::PathBuf> {
    if !dir.join("ExactActivity.kt").is_file() {
        return Err(format!("Missing ExactActivity.kt in {}.", dir.display()));
    }
    let lib = std::env::var_os("KOTLIN_HOME")
        .map(std::path::PathBuf::from)
        .filter(|home| home.is_absolute())
        .map(|home| home.join("lib"))
        .filter(|lib| {
            ["kotlin-compiler.jar", "kotlin-stdlib.jar"]
                .iter()
                .all(|jar| lib.join(jar).is_file())
        })
        .ok_or("Set KOTLIN_HOME to the absolute path of a Kotlin compiler distribution.")?;
    sdk::executable(sdk::java_home()?.join("bin/jar"), "set JAVA_HOME to a JDK")?;
    Ok(lib)
}

/// Inspect a trusted stage without invoking any tools or opening an output.
pub fn check_stage(dir: &Path) -> Result<()> {
    let code: &[&str] = match host_code(dir)? {
        HostCode::Dex => &["dex/classes.dex"],
        HostCode::Jars => &HOST_JARS,
        HostCode::Kotlin(_lib) => &[],
    };
    for file in ["unsigned.apk"].iter().chain(code).chain([&STAGED_HOST]) {
        if !dir.join(file).is_file() {
            return Err(format!("Missing {file} in the Android host pack."));
        }
    }
    Ok(())
}

fn hybrid_sdk(needs_rust: bool) -> Result<(sdk::Sdk, Option<std::path::PathBuf>)> {
    let root = needs_rust.then(workspace).transpose()?;
    Ok((sdk::Sdk::for_verification(root.as_deref())?, root))
}

fn workspace() -> Result<std::path::PathBuf> {
    for var in ["EXACT_ROOT", "EXACT_TOOLCHAIN_ROOT"] {
        if let Some(root) = std::env::var_os(var).map(std::path::PathBuf::from) {
            if root.join("app-library/sdk/Cargo.toml").is_file() {
                return root
                    .canonicalize()
                    .map_err(|e| format!("{var} {}: {e}", root.display()));
            }
        }
    }
    let root = contract::root::checkout();
    let fix = format!("restore {} or build this program again", root.display());
    root.canonicalize().map_err(|e| format!("{fix}: {e}"))
}

/// Validate the same public client for Android admission and the APK.
pub fn account_provider(app: &Path) -> Result<contract::AuthManifest> {
    let auth = contract::Manifest::read(app)?
        .auth_on("android")?
        .ok_or("Android sign-in requires auth in app.json")?;
    let user_info = auth
        .user_info_endpoint
        .as_deref()
        .ok_or("Android sign-in requires auth.userInfoEndpoint")?;
    if [
        &auth.issuer,
        &auth.token_endpoint,
        &auth.authorization_endpoint,
        user_info,
    ]
    .iter()
    .any(|url| !url.starts_with("https://"))
        || auth.callback.contains('?')
    {
        return Err(
            "Android sign-in needs HTTPS endpoints and a private scheme callback without a query"
                .into(),
        );
    }
    Ok(auth)
}
