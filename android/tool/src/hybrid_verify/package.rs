use super::*;
use crate::activity::{manifest_link, write_manifest};
use crate::build::{align, io};
#[cfg(not(test))]
use crate::build::{development_key, sign_aligned};
use crate::sdk::tool_path;
use crate::windows_host::Features;
use exact_core_plan::presentation::literals::text_interface;
use exact_plan::Plan;
#[cfg(test)]
use tests::{development_key, sign_aligned};

#[cfg(windows)]
pub fn package_hybrid(stage: &Path, app: &Path) -> Result<HybridSizes> {
    package_hybrid_to(Some(stage), app, &stage.join("signed.apk"), None, None)
}

/// Without a pack, build the host for the checked plan from this checkout.
pub fn package_hybrid_to(
    stage: Option<&Path>,
    app: &Path,
    output: &Path,
    plan: Option<&Plan>,
    assets: Option<&Path>,
) -> Result<HybridSizes> {
    if stage.is_some() {
        crate::check_plain_app(app)?;
    }
    package(stage, app, output, plan, assets, false)
}

pub(crate) fn package(
    stage: Option<&Path>,
    app: &Path,
    output: &Path,
    plan: Option<&Plan>,
    assets: Option<&Path>,
    installed: bool,
) -> Result<HybridSizes> {
    let local = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_default();
    package_in(stage, app, output, plan, assets, installed, &local)
}

fn package_in(
    stage: Option<&Path>,
    app: &Path,
    output: &Path,
    plan: Option<&Plan>,
    assets: Option<&Path>,
    installed: bool,
    local: &Path,
) -> Result<HybridSizes> {
    let (ref sdk, _) = crate::hybrid_sdk(stage.is_none())?;
    let parent = output.parent().ok_or("Missing APK output directory")?;
    let scratch = io(tempfile::tempdir_in(parent), "create APK staging directory")?;
    let dir = &tool_path(scratch.path())?;
    let mut opts = HybridVerifyOptions {
        app_dir: Some(app.into()),
        host_dev: true,
        precompiled_host: stage.is_some(),
        unstripped_android: Some(dir.join("host.so")),
        ..HybridVerifyOptions::for_host_pack(plan)
    }
    .with_version_env()?;
    let expected = resolve_expectations(&opts)?;
    let features = match (stage, plan) {
        (None, Some(plan)) => Some(Features::for_app(plan, app)?),
        _ => None,
    };
    let features = features.as_ref();
    if assets.is_some() {
        let plan = plan.ok_or("Missing Android plan")?;
        check_resources(stage, plan, installed, features.map_or("", |f| &f.streams))?;
        link(sdk, dir, &expected, &opts, plan)?;
    } else {
        let pack = stage.ok_or("Missing Android stage")?;
        io(
            fs::copy(pack.join("unsigned.apk"), dir.join("unsigned.apk")),
            "copy linked resources",
        )?;
    }
    let from_host_jars = assemble(sdk, stage, dir, assets, features, expected.min_sdk)?;
    if stage.is_some() {
        let apk = io(fs::read(dir.join("aligned.apk")), "read aligned APK")?;
        let archive = hybrid_directory(Cursor::new(&apk), 4)?;
        let entries = archive.entries(&apk, None, INVALID_ZIP);
        let exports = sdk.dynamic_exports(&dir.join("payload").join(HYBRID_LIB), "read exports")?;
        crate::windows_host::check_host_api(entries, &exports, expected.min_sdk, from_host_jars)?;
    }
    opts.from_host_jars = from_host_jars;
    opts.apk = sign_test_apk(sdk, dir, local)?;
    let sizes = verify_hybrid_apk(&opts)?;
    if let (None, Some(export)) = (stage, std::env::var_os("EXACT_ANDROID_EXPORT")) {
        export_host(dir, Path::new(&export))?;
    }
    io(fs::rename(opts.apk, output), "publish verified APK")?;
    Ok(sizes)
}

const TEST_ALIAS: &str = "exact-android-test";

fn sign_test_apk(sdk: &Sdk, dir: &Path, local: &Path) -> Result<PathBuf> {
    with_test_key(
        local,
        |path| development_key(sdk, path, "10000", TEST_ALIAS),
        |path| sign_aligned(sdk, dir, path, Some(TEST_ALIAS)),
    )
}

// Hold each directory open while the signer uses the key by name.
fn key_directory(path: &Path) -> Result<fs::File> {
    if let Err(error) = fs::create_dir(path) {
        if error.kind() != std::io::ErrorKind::AlreadyExists {
            return Err(format!("create Android key directory: {error}"));
        }
    }
    #[cfg(windows)]
    {
        crate::build::key_access::directory(path)
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        io(
            fs::File::options()
                .read(true)
                .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
                .open(path),
            "use a directory without links for the Android test key",
        )
    }
}

fn with_test_key(
    local: &Path,
    make: impl FnOnce(&Path) -> Result<()>,
    sign: impl FnOnce(&Path) -> Result<PathBuf>,
) -> Result<PathBuf> {
    if !local.is_absolute() {
        bail!("Set LOCALAPPDATA to your absolute local application data directory for the Android test key.");
    }
    #[cfg(windows)]
    let local = dunce::simplified(local);
    let exact = local.join("exact");
    let cache = exact.join("android");
    let key = cache.join("debug.keystore");
    let run = || {
        io(fs::create_dir_all(local), "open LOCALAPPDATA")?;
        let _exact = key_directory(&exact)?;
        let _android = key_directory(&cache)?;
        match key.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                crate::build::keep_key(&key, make)?;
            }
            Err(e) => return Err(e.to_string()),
            Ok(_) => {}
        }
        #[cfg(windows)]
        let _guard = crate::build::key_access::open(&key)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let meta = io(key.symlink_metadata(), "inspect Android key")?;
            if !meta.is_file() || meta.mode() & 0o077 != 0 {
                bail!("Expected a private regular file.");
            }
        }
        sign(&tool_path(&key)?)
    };
    run().map_err(|e| {
        format!(
            "Cannot sign with Android test key {}. Check the path or restore the original key. {e}",
            key.display()
        )
    })
}

/// Copies the unstripped libraries, as `package-apk.sh` does.
fn export_host(dir: &Path, dest: &Path) -> Result<()> {
    io(fs::create_dir(dest), "create Android export")?;
    let copy = |from: &str, to| {
        io(
            fs::copy(dir.join(from), dest.join(to)),
            "export verified host",
        )
    };
    copy("host.so", "libexact_android.so")?;
    if dir.join(crate::windows_host::SOUND).is_file() {
        copy(crate::windows_host::SOUND, "libexact_sound.so")?;
    }
    Ok(())
}

/// Return whether D8 compiled the payload so verification can check unshrunk classes.
fn assemble(
    sdk: &Sdk,
    stage: Option<&Path>,
    dir: &Path,
    assets: Option<&Path>,
    features: Option<&Features>,
    min_sdk: u32,
) -> Result<bool> {
    let payload = dir.join("payload");
    io(fs::create_dir(&payload), "stage hybrid APK inputs")?;
    let jars = prepare_host(sdk, stage, dir, assets, features, min_sdk)?;
    let from_host_jars = jars.is_some();
    if let Some(jars) = jars {
        run(
            sdk.dex(dir, min_sdk, "payload").args(jars),
            "compile Android host DEX",
        )?;
    } else {
        let pack = stage.ok_or("Missing Android DEX stage")?;
        io(copy_dex(&pack.join("dex"), &payload), "stage Android DEX")?;
    }
    // aapt -u keeps extra entries and can skip replacements based on timestamps.
    #[cfg(windows)]
    let aapt = || sdk.command(&sdk.zip);
    #[cfg(unix)]
    let aapt = || sdk.command(&sdk.aapt2.with_file_name("aapt"));
    let entries = run(
        aapt().current_dir(dir).args(["list", "unsigned.apk"]),
        "inspect linked resources",
    )?;
    for name in entries.lines() {
        if name.ends_with(".dex") || name.starts_with("lib/") {
            return Err(format!(
                "unsigned.apk contains {name}. Link only resources and assets."
            ));
        }
    }
    let library = payload.join(HYBRID_LIB);
    crate::build::strip_library(sdk, &dir.join("host.so"), &library)?;
    let sound = dir.join(crate::windows_host::SOUND);
    if sound.is_file() {
        crate::build::strip_library(sdk, &sound, &payload.join(sounds::LIB))?;
    }
    // Windows AAPT2 -A writes backslashes in nested asset names. Package mode uses slashes.
    run(
        aapt()
            .current_dir(dir)
            .args([
                "package", "-u", "-0", "dex", "-0", "so", "-0", "plan", "-0", "exls", "-0", "wav",
            ])
            // Staging already filtered the assets. AAPT defaults also drop _* and CVS directories.
            .args(["--ignore-assets", "!.git"])
            .args(["-F", "unsigned.apk", "payload"])
            .args(assets.map(tool_path).transpose()?),
        "store DEX and libraries",
    )?;
    check_hybrid_entries(&dir.join("unsigned.apk"))?;
    align(sdk, dir)?;
    Ok(from_host_jars)
}

/// The native library and the DEX inputs must come from the same host.
fn prepare_host(
    sdk: &Sdk,
    stage: Option<&Path>,
    dir: &Path,
    assets: Option<&Path>,
    features: Option<&Features>,
    min_sdk: u32,
) -> Result<Option<[PathBuf; 2]>> {
    use crate::windows_host::{compile_rust, KOTLIN};
    use crate::{host_code, kotlin_lib, HostCode, HOST_JARS, STAGED_HOST};
    let staged = Features::default();
    let (src, lib, features) = if let Some(pack) = stage {
        io(
            fs::copy(pack.join(STAGED_HOST), dir.join("host.so")),
            "stage Android library",
        )?;
        let absolute = || tool_path(&io(std::path::absolute(pack), "resolve Android host pack")?);
        match host_code(pack)? {
            HostCode::Dex => return Ok(None),
            HostCode::Jars => {
                let pack = absolute()?;
                return Ok(Some(HOST_JARS.map(|name| pack.join(name))));
            }
            HostCode::Kotlin(lib) => (absolute()?.join("kotlin"), lib, &staged),
        }
    } else {
        let root = contract::root::checkout();
        let src = tool_path(&root.join(KOTLIN))?;
        let lib = kotlin_lib(&src)?;
        let features = features.ok_or("Missing Android plan")?;
        let input = assets
            .ok_or("Missing Android assets")?
            .join("assets/app.plan");
        compile_rust(&root, sdk, dir, &input, features, min_sdk)?;
        (src, lib, features)
    };
    compile_kotlin(sdk, &src, dir, &tool_path(&lib)?, features).map(Some)
}

fn compile_kotlin(
    sdk: &Sdk,
    src: &Path,
    dir: &Path,
    lib: &Path,
    features: &Features,
) -> Result<[PathBuf; 2]> {
    let sources = features.kotlin_sources(src, dir)?;
    let runtime = lib.join("kotlin-stdlib.jar");
    let cp = std::env::join_paths([&sdk.jar, &runtime]).map_err(|e| e.to_string())?;
    let compiler = std::env::join_paths([lib.join("*")]).map_err(|e| e.to_string())?;
    let jdk = |tool| {
        sdk.javac
            .with_file_name(format!("{tool}{}", std::env::consts::EXE_SUFFIX))
    };
    run(
        sdk.command(&jdk("java"))
            .current_dir(dir)
            .arg("-cp")
            .arg(compiler)
            .args([
                "org.jetbrains.kotlin.cli.jvm.K2JVMCompiler",
                "-jvm-target",
                "17",
                "-no-stdlib",
                "-no-reflect",
                "-classpath",
            ])
            .arg(cp)
            .args(["-d", "classes"])
            .args(sources),
        "compile Android host Kotlin",
    )?;
    let classes = dir.join("classes/exact/android");
    for name in compile_only_classes(src) {
        let file = classes.join(format!("{name}.class"));
        if io(file.try_exists(), "check Kotlin stub")? {
            io(fs::remove_file(file), "remove Kotlin stub")?;
        }
    }
    run(
        sdk.command(&jdk("jar")).current_dir(dir).args([
            "cf",
            "app-classes.jar",
            "-C",
            "classes",
            ".",
        ]),
        "archive Android host classes",
    )?;
    Ok(["app-classes.jar".into(), runtime])
}

fn compile_only_classes(src: &Path) -> impl Iterator<Item = &'static str> {
    let placement = src.join("PlacementStub.kt").is_file();
    let commands =
        src.join("FieldCommandsStub.kt").is_file() && src.join("ListRevealsStub.kt").is_file();
    include_str!("../../../hybrid/compile/compile-only.txt")
        .lines()
        .map(|path| {
            path.strip_suffix(".class")
                .expect("compile-only class path")
        })
        .chain([
            "images/ImageSizesStubKt",
            "images/ImageSizesStub",
            "ExactFrameHostStubKt",
            "PlacementStubKt",
            "ExactNativeViewHostStubKt",
        ])
        .chain(
            src.join("ExactFrameHostStub.kt")
                .is_file()
                .then_some("ExactFrameHost"),
        )
        .chain(placement.then_some("PlacementStub"))
        .chain(placement.then_some("PlacementNative"))
        .chain(commands.then_some("SceneCommandsKt"))
}

fn copy_dex(source: &Path, payload: &Path) -> std::io::Result<()> {
    for name in dex_files(source)? {
        fs::copy(source.join(&name), payload.join(name))?;
    }
    Ok(())
}

/// List the app on a TV's home screen, with its banner, and require no touchscreen
/// (<https://developer.android.com/training/tv/get-started/create>).
pub(crate) fn with_television(manifest: &str) -> String {
    const LAUNCHER: &str = r#"<category android:name="android.intent.category.LAUNCHER" />"#;
    let leanback = LAUNCHER.replace("LAUNCHER", "LEANBACK_LAUNCHER");
    manifest
        .replacen(
            "<application",
            r#"<uses-feature android:name="android.hardware.touchscreen" android:required="false" />
    <uses-feature android:name="android.software.leanback" android:required="false" />
    <application android:banner="@drawable/exact_tv_banner""#,
            1,
        )
        .replacen(LAUNCHER, &format!("{LAUNCHER}{leanback}"), 1)
}

fn link(
    sdk: &Sdk,
    dir: &Path,
    expected: &HybridExpectation,
    opts: &HybridVerifyOptions,
    plan: &Plan,
) -> Result<()> {
    let manifest = expected
        .manifest
        .as_ref()
        .ok_or("Missing Android app directory")?;
    let version = opts.apk_version(manifest)?;
    let label = manifest
        .name
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('"', "&quot;");
    let mut xml = hybrid_manifest(
        expected.min_sdk,
        contract::Manifest::android_target(&manifest.json)?,
    )
    .replace("EXACT_PACKAGE", &expected.package)
    .replace("EXACT_APP_NAME", &label);
    if rtl_locale(plan) {
        xml = with_rtl(&xml);
    }
    let app = opts.app_dir.as_deref();
    let icon = stage_icon(
        app.ok_or("Missing Android app directory")?,
        &dir.join("icon"),
    )?;
    if manifest.television() {
        xml = with_television(&xml);
    }
    if icon {
        let named = r#"<application android:icon="@mipmap/exact_app_icon""#;
        xml = xml.replacen("<application", named, 1);
    }
    crate::activity::stage_languages(plan, &dir.join("icon"), &mut xml)?;
    let resources = icon || manifest.television() || plan.locales.len() > 1;
    if resources {
        let mut compile = sdk.command(&sdk.aapt2);
        compile.current_dir(dir).args(["compile", "--dir", "icon"]);
        run(compile.args(["-o", "icon.zip"]), "compile the app icon")?;
    }
    write_manifest(dir, &xml)?;
    let mut command = manifest_link(sdk, dir);
    command.args(resources.then_some("icon.zip"));
    if let Some(code) = version.code {
        command.arg("--version-code").arg(code);
    }
    if let Some(name) = version.name {
        command.arg("--version-name").arg(name);
    }
    run(&mut command, "link Android resources").map(drop)
}

pub fn check_resource_plan(stage: Option<&Path>, plan: &Plan) -> Result<()> {
    check_resources(stage, plan, false, "")
}

/// `streams` has the rows of `event_streams` for a build without a stage.
pub(crate) fn check_resources(
    stage: Option<&Path>,
    plan: &Plan,
    installed: bool,
    streams: &str,
) -> Result<()> {
    let Some(stage) = stage else {
        return exact_core_link::check_android_source_plan(plan, streams);
    };
    let archive = stage.join("unsigned.apk");
    let bytes = io(fs::read(archive), "read Android host pack")?;
    check_plan(&bytes, plan, installed)
}

fn check_plan(bytes: &[u8], plan: &Plan, installed: bool) -> Result<()> {
    let dir = verify::zip_directory(Cursor::new(bytes)).ok_or(INVALID_ZIP)?;
    let mut stored = None;
    for item in dir.entries(bytes, None, INVALID_ZIP) {
        let item = item?;
        match item.name {
            HYBRID_PLAN if stored.is_none() && item.method == 0 => stored = Some(item.data),
            "AndroidManifest.xml"
            | "resources.arsc"
            | crate::activity::LOCALES
            | HYBRID_ADMISSION
            | HYBRID_LAUNCH_EXLS => {}
            name if is_bundled_asset(name, &BUNDLED_IMAGE_EXTS) || assets::is_drawing(name) => {}
            name => return Err(format!("Cannot relink Android host entry {name}")),
        }
    }
    let bytes = stored.ok_or("Missing stored app.plan in Android host pack.")?;
    let mut old = Plan::decode(bytes).map_err(|e| e.to_string())?;
    // Only the installed template is shared across apps. Keep the output plan intact.
    if installed {
        old.app_id.clone_from(&plan.app_id);
    }
    if old.code != plan.code || text_interface(&old)? != text_interface(plan)? {
        return Err("Restage the Android host after a plan change.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests;
