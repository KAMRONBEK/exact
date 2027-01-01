//! Two-stage, race-free, non-circular verification for Android hybrid and embedded-world APKs
//! (`LLP 1224.000` D3).
//!
//! Stage 1 audits private unstripped `.so` copies via demangled `llvm-nm` (`no_driver` plus zero
//! `naga::`/`4naga`/`libnaga` symbols on embedded world libraries). Stage 2 validates the staged
//! signed APK before atomic publication: ZIP32 layout (at most 16 core entries plus verified
//! SDK resources and allowlisted app assets, `4..=8192` total), stored uncompressed
//! Arm libraries with ABI-specific `PT_LOAD` alignment, platform-only `NEEDED` libs for the host's own,
//! approved digests for those of Android archives, zero WGSL payload
//! `extractNativeLibs=false`, release-not-debuggable, no default cleartext traffic, cryptographic
//! `apksigner verify`, and `ExactWorldSurface` DEX P9 zero-world isolation.

pub(crate) mod app_code;
pub(crate) mod assets;
mod collection;
pub(crate) mod delivery;
mod identity;
pub(crate) mod jni;
pub(crate) mod manifest;
pub(crate) mod native;
mod options;
pub(crate) mod sounds;
mod symbols;
pub(crate) mod uniform;
mod version;
pub(crate) mod widgets;
pub use identity::{app_package, check_secret_owner, SECRET_OWNER};
pub(crate) use identity::{hybrid_package, normalize_package};

use crate::build::linked_symbols;
use crate::game::{self, check_needed, check_platform_needed};
use crate::native_views::{self, library, protocol};
use crate::sdk::{run, Sdk};
use crate::verify::{self, elf, launchable, native_extraction, ApkTools};
use crate::world_table::{surfaces, Baker, WorldPackage};
use crate::{Result, TARGET_SDK};
use exact_module_schema::{local, GrantSpec, Target};
use manifest::playback_tree;
pub(crate) use manifest::{
    check_cleartext, check_vulkan, component_tree, rtl_locale, rtl_tree, television_tree, xml_file,
    PLAYBACK_PERMISSIONS, TV_BANNER, WINDOW_EXTENSIONS,
};
pub(crate) use options::{app_config, app_manifest, resolve_expectations, HybridExpectation};
pub use options::{minimum_sdk, parse_verify_hybrid_args, HybridVerifyOptions};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::{Cursor, Read, Seek};
use std::path::{Path, PathBuf};
use symbols::{check_dynamic_colour_symbols, exports, parse_nm_symbol_line};
pub(crate) use symbols::{no_naga_symbols, no_wgsl_payload};
pub(crate) use version::{adaptive_icon, stage_play_icons};
pub use version::{draws_uniformly, hybrid_settings, record_icons, stage_icon};

pub(crate) const HYBRID_LIB: &str = "lib/arm64-v8a/libexact_android.so";
const SURFACE_LIB: &str = "lib/arm64-v8a/libexact_surface.so";
pub(crate) const HYBRID_PLAN: &str = "assets/app.plan";
const INVENTORY: &str = "assets/ExactResources.json";
const MODULES: &str = "assets/ExactModules.json";
const KEEP: &str = "assets/ExactKeep.json";
const NOTICES: &str = "assets/ExactNotices.txt";
const HYBRID_ADMISSION: &str = "assets/app.plan.admission.json";
const HYBRID_VECTORS: &str = "assets/vectors.bin";
const HYBRID_IBC: &str = "assets/app.ibc";
const HYBRID_LAUNCH_EXLS: &str = "assets/launch.exls";
const HYBRID_FONT_STACKS: &str = "assets/font-stacks.json";
/// The rows of `event_streams` in `app.json`.
const STREAMS_ASSET: &str = "assets/event-streams";
const WORLD_NAME_ASSET: &str = "assets/world.name";
const BUNDLED_ASSET_PREFIX: &str = "assets/app_assets/";
/// Core entries include the inventory for SDK resources, which are checked individually.
const HYBRID_MAX_CORE_ENTRIES: usize = 16;
/// Maximum total ZIP entries in a hybrid APK, including resources and assets.
/// An app with Material Components has about 800.
const HYBRID_MAX_ENTRIES: usize = 8192;
const INVALID_ZIP: &str = "hybrid APK ZIP directory is malformed; rebuild the APK";
const BUNDLED_IMAGE_EXTS: [&str; 8] = [
    ".png", ".jpg", ".jpeg", ".webp", ".gif", ".bmp", ".heic", ".heif",
];
const BUNDLED_VIDEO_EXTS: [&str; 2] = [".mp4", ".m4v"];
/// The most MiB that one video can take, and all of them.
const VIDEO_MIB: [u64; 2] = [10, 32];
const BUNDLED_AUDIO_EXTS: [&str; 6] = [".mp3", ".m4a", ".aac", ".wav", ".flac", ".ogg"];
const BUNDLED_FONT_EXTS: [&str; 2] = [".ttf", ".otf"];
const MIB: u64 = 1024 * 1024;
/// A local-dev origin rewrite (`build.sh --origin`), admitted only with `--allow-cleartext`.
const ORIGIN_ASSET: &str = "assets/exact-origin.txt";
const WORLD_SURFACE_CLASS: &str = "dev.exact.shell.ExactWorldSurface";
const WORLD_GLYPHS_CLASS: &str = "dev.exact.shell.ExactWorldGlyphs";
const APP_SURFACE_CLASS: &str = "dev.exact.shell.ExactAppSurface";
const IBEX_NATIVE_CLASS: &str = "exact.android.IbexNative";
const IBEX_NATIVE_EXPORT_PREFIX: &str = "Java_exact_android_IbexNative_";
const IBEX_NATIVE_STANDALONE_EXPORT: &str = "Java_exact_android_IbexNative_createWithKeptAndIbc";
const KEPT_SECRETS_EXPORT: &str = "Java_exact_android_KeptSecretsNative_install";
const IBEX_NATIVE_IN_APP_EXPORT: &str = "Java_exact_android_IbexNative_createInAppWithIbc";
const NATIVE_IN_APP_EXPORT: &str = "Java_exact_android_Native_createInApp";
const DYNAMIC_PALETTE_NATIVE_CLASS: &str = "exact.android.DynamicPaletteNative";
const DYNAMIC_PALETTE_HELPER_CLASS: &str = "exact.android.ExactDynamicPalette";
const DYNAMIC_PALETTE_SYMBOL: &str = "Java_exact_android_DynamicPaletteNative_setDynamicPalette";
const NATIVE_VIEW_HOST_CLASS: &str = "exact.android.ExactNativeViewHost";
const NATIVE_VIEW_MODULE_CLASS: &str = "exact.android.ExactModule";
const NATIVE_VIEW_INSTANCE_CLASS: &str = "exact.android.ExactNativeInstance";
const NATIVE_VIEW_EVENTS_CLASS: &str = "exact.android.ExactNativeEvents";
const NATIVE_VIEW_CONTAINER_CLASS: &str = "exact.android.ExactNativeContainer";
/// The calls that start the modules, and the base class of the application that makes them.
const LAUNCH_CLASSES: [&str; 2] = [
    "exact.android.app.GeneratedLaunch",
    "exact.android.LaunchingApplication",
];
const NATIVE_VIEW_ENTRY_CLASS: &str = "exact.android.app.GeneratedExactModuleEntry";
const NATIVE_VIEW_CAPABILITY_SYMBOL: &str =
    "Java_exact_android_ExactNativeViewHost_nativeCapability";
pub(crate) const HYBRID_ACTIVITY: &str = "exact.android.ExactActivity";

// In-tree worlds whose symbols reveal a second world in the surface library.
const BUILT_IN_WORLDS: [&str; 5] = [
    "exact-game-plant-life",
    "exact-game-vector-swarm",
    "chronobounce",
    "exact-game-drift",
    "exact-game-greybox",
];

/// Verified byte breakdown of a signed hybrid or embedded-world APK.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HybridSizes {
    pub apk: u64,
    pub android_library: u64,
    pub surface_library: u64,
    /// Native libraries from Android archives.
    pub archive_libraries: u64,
    pub dex: u64,
    pub resources: u64,
    pub plan: u64,
    pub shaders: u64,
    pub signature: u64,
    pub zip_overhead: u64,
}

/// External tool interface for Stage 1 & Stage 2 verification (mocked in hostless W1 tests).
pub(crate) trait HybridTools {
    fn inspect(&self) -> Result<(String, String)>;
    /// The text of a compiled XML file in the APK.
    fn compiled_xml(&self, file: &str) -> Result<String>;
    fn resource_table(&self) -> Result<String>;
    fn needed(&self, entry_name: &str, library: &[u8]) -> Result<String>;
    fn exported(&self, entry_name: &str, library: &[u8]) -> Result<String>;
    fn dynamic_symbols(&self, entry_name: &str, library: &[u8]) -> Result<String>;
    fn unstripped_symbols(&self, label: &str, path: &Path) -> Result<String>;
    fn verify_shader_bundle(
        &self,
        world: &WorldPackage,
        entry_name: &str,
        bytes: &[u8],
        assets: Option<(&str, &[u8])>,
    ) -> Result<()>;
}

impl ApkTools<'_, Option<&Path>> {
    fn extract_hybrid(&self, name: &str, bytes: &[u8]) -> Result<PathBuf> {
        self.extract(name, bytes, &format!("extract hybrid APK entry {name}"))
    }
}

/// A library beside [`HYBRID_LIB`] exports the native methods of `classes`, in order, and no more.
fn check_host_library(
    name: &str,
    classes: &[(&str, &[&str])],
    library: &[u8],
    tools: &dyn HybridTools,
) -> Result<()> {
    let section = tools.needed(name, library)?;
    if name == uniform::LIB {
        let engine = "libexact_android.so";
        reject_if!(!game::needed(&section).any(|lib| lib == engine) =>
            "{name} needs {engine} for its fonts. Rebuild the APK.");
        let mut provided = native::PLATFORM.to_vec();
        provided.push(engine);
        check_needed(name, &section, &provided)?;
    } else {
        check_needed(name, &section, &native::PLATFORM)?;
    }
    let exports = tools.exported(name, library)?;
    let mut exports: Vec<_> = verify::export_names(&exports).collect();
    exports.sort_unstable();
    let named = |class, method| format!("Java_exact_android_{class}_{method}");
    let methods = classes
        .iter()
        .flat_map(|(class, methods)| methods.iter().map(move |method| named(class, method)));
    let methods: Vec<_> = methods.collect();
    reject_if!(exports != methods => "{name} exports {exports:?}, expected {methods:?}");
    Ok(())
}

fn dynamic_symbols(sdk: &Sdk, library: &Path) -> Result<String> {
    run(
        sdk.command(&sdk.nm)
            .args(["--dynamic", "--defined-only"])
            .arg(library),
        &format!("read {} dynamic symbols", library.display()),
    )
}

fn dex_files(source: &Path) -> std::io::Result<impl Iterator<Item = String>> {
    use std::io::Error;
    let mut dex = Vec::new();
    for file in fs::read_dir(source)? {
        let name = file?.file_name();
        if let Some(name) = name.to_str().filter(|n| n.ends_with(".dex")) {
            let index =
                dex_entry_index(name).ok_or_else(|| Error::other("invalid DEX filename"))?;
            dex.push((index, name.to_owned()));
        }
    }
    order_dex(&mut dex).map_err(Error::other)?;
    Ok(dex.into_iter().map(|(_, name)| name))
}

/// Play takes the staged plan, DEX and library before APK signing (LLP 1265.000 D1).
pub fn check_play_input(stage: &Path) -> Result<()> {
    use crate::build::io;
    let (sdk, _) = crate::hybrid_sdk(false)?;
    let plan = crate::read_plan(&stage.join(HYBRID_PLAN))?;
    let dir = stage.join("dex");
    let mut dex = HashSet::new();
    for name in io(dex_files(&dir), "list staged DEX")? {
        let bytes = io(fs::read(dir.join(name)), "read staged DEX")?;
        game::collect_dex_classes(&bytes, &mut dex)?;
    }
    reject_if!(dex.contains(crate::app_code::DEV_CLASS) =>
        "Play cannot take an app that loads edited code");
    check_play_providers(stage, &dex)?;
    library::check_stage(stage, &plan, &dex, |entry| {
        let library = stage.join(entry);
        Ok([
            sdk.dynamic_section(&library, &format!("read {entry} dynamic section"))?,
            sdk.dynamic_exports(&library, &format!("read {entry} dynamic exports"))?,
        ])
    })?;
    let receipt = stage.join(KEEP);
    let receipt = receipt
        .exists()
        .then(|| io(fs::read(&receipt), "read ExactKeep.json"))
        .transpose()?;
    assets::check_stage(stage, receipt.as_deref())?;
    native::check_stage(stage, receipt.as_deref(), |name, _| {
        sdk.dynamic_section(&stage.join(name), &format!("read {name} dynamic section"))
    })?;
    let hybrid_lib = if stage.join(HYBRID_LIB).is_file() {
        stage.join(HYBRID_LIB)
    } else {
        stage.join("lib/armeabi-v7a/libexact_android.so")
    };
    jni::product(&plan, false, &dex, &dynamic_symbols(&sdk, &hybrid_lib)?)
}

fn descriptor_entry(
    services: &mut native_views::Services,
    service: &str,
    data: &[u8],
) -> Result<()> {
    let text = std::str::from_utf8(data)
        .map_err(|_| format!("Invalid service descriptor {service}. Rebuild the app."))?;
    reject_if!(!text.ends_with('\n') || text.contains('\0') || service.contains(['/', '\0']) =>
        "Invalid service descriptor {service}. Rebuild the app.");
    services.insert(
        service.to_owned(),
        text.split_terminator('\n').map(String::from).collect(),
    );
    Ok(())
}

fn check_launch(dex: &HashSet<String>, release: Option<&local::Release>) -> Result<()> {
    let launches = release.is_some_and(|release| {
        release.grants.contains(&GrantSpec::Capability {
            name: local::LAUNCH.into(),
        })
    });
    reject_if!(LAUNCH_CLASSES.iter().any(|name| dex.contains(*name) != launches) =>
        "The modules that start with the app disagree with {MODULES}. Rebuild the app.");
    Ok(())
}

fn module_release(bytes: &[u8]) -> Result<local::Release> {
    serde_json::from_slice(bytes).map_err(|e| format!("{MODULES}: {e}"))
}

pub(crate) fn check_play_providers(stage: &Path, dex: &HashSet<String>) -> Result<()> {
    let mut services = native_views::Services::new();
    let dir = stage.join(native_views::SERVICES);
    if dir.try_exists().map_err(|e| e.to_string())? {
        for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
            let path = entry.map_err(|e| e.to_string())?.path();
            let service = path
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or("Invalid service name")?;
            let data = fs::read(&path).map_err(|e| e.to_string())?;
            descriptor_entry(&mut services, service, &data)?;
        }
    }
    let read = |name: &str| match fs::read(stage.join(name)) {
        Ok(data) => Ok(Some(data)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("Cannot read {name}: {e}")),
    };
    let components = read("component-digest")?
        .map(|data| {
            data.try_into()
                .map_err(|_| "Invalid Android component digest")
        })
        .transpose()?;
    let modules = read(MODULES)?;
    let release = modules.as_deref().map(module_release).transpose()?;
    check_launch(dex, release.as_ref())?;
    native_views::check_release_class(
        dex,
        modules.as_deref(),
        read(INVENTORY)?.as_deref(),
        read(NOTICES)?.map(|data| Sha256::digest(data).into()),
        components,
        &services,
        read(KEEP)?.as_deref(),
    )
}

impl HybridTools for ApkTools<'_, Option<&Path>> {
    fn inspect(&self) -> Result<(String, String)> {
        verify::inspect(self.sdk, self.apk)
    }

    fn compiled_xml(&self, file: &str) -> Result<String> {
        let mut dump = self.sdk.command(&self.sdk.aapt2);
        dump.args(["dump", "xmltree", "--file", file]).arg(self.apk);
        run(&mut dump, &format!("read {file}"))
    }

    fn resource_table(&self) -> Result<String> {
        let mut dump = self.sdk.command(&self.sdk.aapt2);
        run(
            dump.args(["dump", "resources"]).arg(self.apk),
            "read the resource table",
        )
    }

    fn needed(&self, entry_name: &str, library: &[u8]) -> Result<String> {
        let path = self.extract_hybrid(entry_name, library)?;
        self.sdk
            .dynamic_section(&path, &format!("read {entry_name} dynamic section"))
    }

    fn exported(&self, entry_name: &str, library: &[u8]) -> Result<String> {
        let path = self.extract_hybrid(entry_name, library)?;
        self.sdk
            .dynamic_exports(&path, &format!("read {entry_name} dynamic exports"))
    }

    fn dynamic_symbols(&self, entry_name: &str, library: &[u8]) -> Result<String> {
        let path = self.extract_hybrid(entry_name, library)?;
        dynamic_symbols(self.sdk, &path)
    }

    fn unstripped_symbols(&self, _label: &str, path: &Path) -> Result<String> {
        linked_symbols(self.sdk, path)
    }

    fn verify_shader_bundle(
        &self,
        world: &WorldPackage,
        entry_name: &str,
        bytes: &[u8],
        assets: Option<(&str, &[u8])>,
    ) -> Result<()> {
        let workspace = self
            .workspace
            .ok_or("world verification needs a source checkout")?;
        let path = self.extract_hybrid(entry_name, bytes)?;
        if world.baker == Baker::Standalone {
            return game::verify_bundles_with(workspace, self.sdk, &[path]);
        }
        let assets = assets
            .map(|(name, bytes)| self.extract_hybrid(name, bytes))
            .transpose()?;
        let mut cmd = crate::build::cargo(workspace, self.sdk);
        world.verify_command(&mut cmd, &path, assets.as_deref());
        run(&mut cmd, "verify the game shader bundle").map(drop)
    }
}

pub(crate) fn build_package() -> Result<String> {
    let raw = std::env::var("EXACT_ANDROID_PACKAGE").map_err(|_| "missing Android package")?;
    normalize_package(&raw)
}

pub(crate) fn hybrid_manifest(min_sdk: u32, target: u32) -> String {
    include_str!("../../hybrid/app/src/main/AndroidManifest.xml")
        .replace(
            r#"android:minSdkVersion="29""#,
            &format!(r#"android:minSdkVersion="{min_sdk}""#),
        )
        .replace(
            r#"android:targetSdkVersion="36""#,
            &format!(r#"android:targetSdkVersion="{target}""#),
        )
}

pub(crate) fn with_rtl(manifest: &str) -> String {
    manifest.replacen(
        "<application",
        r#"<application android:supportsRtl="true""#,
        1,
    )
}

/// Delivery-mode refusal guards in `exact_game_core::development` (LLP 1183.012 V12) that
/// intentionally ship in release game surfaces to reject `exact.dev/` commands.
const SURFACE_DEV_GUARDS: [&str; 5] = [
    "exact_game_core::development::topic_reserved",
    "exact_game_core::development::reserved",
    "exact_game_core::development::capsule_input",
    "exact_game_core::development::delivery",
    "exact_game_core::development::recording",
];

/// Verify that an app-specific `libexact_surface.so` does not leak unrelated in-tree
/// worlds or `exact_apple_world` (LLP 1225.001 D1/D2).
pub(crate) fn check_surface_world_isolation(
    package: &str,
    dependencies: &[String],
    symbols: &str,
) -> Result<()> {
    reject_if!(symbols.contains("exact_apple_world::") =>
        "libexact_surface.so leaked exact_apple_world symbols into an Android build (LLP 1225.001 D1)");
    // A wrapper can re-export one directly linked world's hosted_world.
    let mut can_wrap = !BUILT_IN_WORLDS.contains(&package);
    for name in BUILT_IN_WORLDS {
        let prefix = format!("{}::", name.replace('-', "_"));
        if name != package && symbols.contains(&prefix) {
            if can_wrap && dependencies.iter().any(|dep| dep == name) {
                can_wrap = false;
                continue;
            }
            bail!(
                "libexact_surface.so for {package} leaked unrelated world symbol prefix {prefix} (LLP 1225.001 D2)"
            );
        }
    }
    Ok(())
}

pub(crate) fn dex_entry_index(name: &str) -> Option<usize> {
    if name == "classes.dex" {
        return Some(1);
    }
    let digits = name.strip_prefix("classes")?.strip_suffix(".dex")?;
    if digits.is_empty() || digits.starts_with('0') || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let idx = digits.parse::<usize>().ok()?;
    (idx >= 2).then_some(idx)
}

#[cfg(any(windows, test))]
pub fn bundled_image(name: &str) -> bool {
    valid_asset_path(name, &BUNDLED_IMAGE_EXTS)
}

fn is_bundled_asset(name: &str, extensions: &[&str]) -> bool {
    name.strip_prefix(BUNDLED_ASSET_PREFIX)
        .is_some_and(|rel| valid_asset_path(rel, extensions))
}

fn valid_asset_path(rel: &str, extensions: &[&str]) -> bool {
    let Some(dot) = rel.rfind('.') else {
        return false;
    };
    extensions
        .iter()
        .any(|ext| rel[dot..].eq_ignore_ascii_case(ext))
        && !rel.contains('\\')
        && rel
            .split('/')
            .all(|part| !part.is_empty() && !part.starts_with('.'))
}

#[cfg(any(windows, test))]
pub(crate) mod package;

/// Sign a plain hybrid stage with the user's test key and publish only after verification.
#[cfg(windows)]
pub use package::{check_resource_plan, package_hybrid, package_hybrid_to};

pub(crate) fn order_dex<T>(dex: &mut [(usize, T)]) -> Result<()> {
    dex.sort_by_key(|item| item.0);
    reject_if!(dex.is_empty() || dex.iter().enumerate().any(|(i, item)| item.0 != i + 1) =>
        "hybrid APK DEX entries must be canonical contiguous classes.dex, classes2.dex, ...");
    Ok(())
}

/// Check the assembled APK before alignment and signing without reading the payload.
pub fn check_hybrid_entries(apk: &Path) -> Result<()> {
    let file = fs::File::open(apk).map_err(|e| format!("open APK {}: {e}", apk.display()))?;
    hybrid_directory(file, 4).map(drop)
}

/// The directory of an APK, or of the compiled resources that go into one.
pub(crate) fn hybrid_directory(apk: impl Read + Seek, least: usize) -> Result<verify::Directory> {
    let dir = verify::zip_directory(apk)
        .filter(|dir| dir.count >= least)
        .ok_or(INVALID_ZIP)?;
    let count = dir.count;
    reject_if!(count > HYBRID_MAX_ENTRIES =>
        "hybrid APK has {count} entries. The limit is {HYBRID_MAX_ENTRIES} total entries. Reduce the number of bundled files.");
    Ok(dir)
}

/// Verify a hybrid or embedded-world APK end to end using live SDK tools.
pub fn verify_hybrid_apk(options: &HybridVerifyOptions) -> Result<HybridSizes> {
    let expected = resolve_expectations(options)?;
    let (sdk, workspace) = crate::hybrid_sdk(expected.world.is_some())?;
    let bytes = fs::read(&options.apk)
        .map_err(|e| format!("read staged APK {}: {e}", options.apk.display()))?;
    let scratch = tempfile::tempdir().map_err(|e| format!("create verify scratch dir: {e}"))?;
    let tools = ApkTools {
        sdk: &sdk,
        workspace: workspace.as_deref(),
        apk: &options.apk,
        scratch,
    };
    verify_hybrid_with(&bytes, options, &expected, &tools)
}

#[path = "abis.rs"]
pub(crate) mod abis;
pub(crate) use abis::verify_hybrid_with;
pub use abis::{android_abis, validate_abis};

const DESCRIPTOR: &str =
    "hybrid APK ZIP data descriptors are unsupported; rebuild with the SDK pipeline";

/// The first shader canvas of the packed plan. The checks of the package refuse a damaged plan.
fn first_shader(apk: &[u8]) -> Option<String> {
    let plan = verify::zip_directory(Cursor::new(apk)).and_then(|dir| {
        let mut entries = dir.entries(apk, None, INVALID_ZIP).flatten();
        let plan = entries.find(|item| item.name == HYBRID_PLAN && item.method == 0)?;
        exact_plan::Plan::decode(plan.data).ok()
    })?;
    surfaces::first_shader(&plan).map(Into::into)
}

fn verify_folder(
    bytes: &[u8],
    options: &HybridVerifyOptions,
    expected: &HybridExpectation,
    tools: &dyn HybridTools,
    arm32: bool,
    inspection: &std::cell::OnceCell<Result<(String, String)>>,
) -> Result<HybridSizes> {
    // Stage 1: pre-strip symbol audit on private unstripped .so copies.
    let mut unstripped_has_views = None;
    let mut unstripped_has_ibex = None;
    if let Some(unstripped_android) = &options.unstripped_android {
        let symbols = tools.unstripped_symbols(HYBRID_LIB, unstripped_android)?;
        verify::no_driver(&symbols)?;
        check_dynamic_colour_symbols(options.expect_dynamic_colours, &symbols)?;
        unstripped_has_views = Some(symbols.contains("exact_android::native_views::"));
        unstripped_has_ibex = Some(
            symbols.contains("ibex_vm::")
                || symbols.contains("ibex_bc::")
                || symbols.contains("ibex_heap::"),
        );
    }
    let shader = first_shader(bytes);
    if let (Some(_), Some(name)) = (&expected.world, &shader) {
        return Err(surfaces::world_and_shader(name));
    }
    let surfaces = expected.surfaces || shader.is_some();
    let draws = expected.world.is_some() || surfaces;
    if draws {
        if let Some(unstripped_surface) = &options.unstripped_surface {
            let symbols = tools.unstripped_symbols(SURFACE_LIB, unstripped_surface)?;
            for line in symbols.lines() {
                let name = line.split_whitespace().last();
                if name.is_some_and(|name| !SURFACE_DEV_GUARDS.contains(&name)) {
                    verify::no_driver(line)?;
                }
            }
            no_naga_symbols(&symbols)?;
            let (package, dependencies) = match &expected.world {
                Some(world) => (&*world.spec.package, &*world.dependencies),
                None => ("the app's surfaces", &[][..]),
            };
            check_surface_world_isolation(package, dependencies, &symbols)?;
        }
    } else if options.unstripped_surface.is_some() {
        return Err(
            "non-world hybrid app supplied an unstripped libexact_surface.so; omit world artifacts (P9)".into(),
        );
    }

    // Stage 2: staged signed APK ZIP/ELF/DEX/shader/manifest/signature verification.
    let dir = hybrid_directory(Cursor::new(bytes), 4)?;
    let block = dir
        .signature(bytes)
        .ok_or("hybrid APK signature block is missing or malformed; sign with apksigner")?;

    let mut listed = match (&expected.manifest, &options.app_dir) {
        (Some(manifest), Some(app)) => manifest.assets(app, "android")?,
        _ => Default::default(),
    };
    let allow_app_code_assets = match (&expected.manifest, &options.app_dir) {
        (Some(manifest), Some(app)) => {
            crate::app_code::present(app)
                && exact_library_build::services_need(app, &manifest.json).files
        }
        _ => false,
    };
    let mut entries = HashMap::with_capacity(dir.count);
    let mut contents = HashMap::new();
    let mut core_entries = 0usize;
    let mut media_bytes = [0u64; 3];
    let mut sizes = HybridSizes {
        apk: bytes.len() as u64,
        signature: block as u64,
        ..HybridSizes::default()
    };
    let mut dex_entries = Vec::new();
    let mut resources = native_views::resources::Receipt::default();
    let mut notices = None;
    let mut stream_rows = None;
    let mut records = None;
    let mut services = native_views::Services::new();
    let mut natives = BTreeMap::new();
    let mut library_assets = BTreeMap::new();
    let fallback = expected
        .world
        .as_ref()
        .is_some_and(|w| w.spec.gles_fallback);
    let mut gles_entry = None;
    let mut shader_entry = None;
    let mut asset_entry = None;
    // Keep real paths in the signed content index. The host checks use one set of keys per ABI.
    for item in dir.entries(bytes, Some((block, DESCRIPTOR)), INVALID_ZIP) {
        let mut item = item?;
        if options.expect_delivery {
            contents.insert(item.name, delivery::content(&item)?);
        }
        let Some(name) = abis::entry_name(item.name, arm32)? else {
            continue;
        };
        item.name = name;
        reject_if!(entries.insert(item.name, item.data).is_some() =>
            "duplicate hybrid APK entry {}", item.name);
        let len = item.data.len() as u64;
        match item.name {
            "AndroidManifest.xml" => sizes.resources += len,
            "resources.arsc" => {
                reject_if!(item.method != 0 => "resources.arsc must be stored uncompressed");
                resources.record(&item)?;
                sizes.resources += len;
            }
            INVENTORY => {
                reject_if!(item.method != 0 => "ExactResources.json must be uncompressed");
                sizes.resources += len;
            }
            name if name.starts_with("res/") => {
                resources.record(&item)?;
                sizes.resources += len;
                continue;
            }
            KEEP | crate::app_code_aars::RECEIPT_ASSET => {
                item.stored_asset("aapt2 -0 .json")?;
                sizes.resources += len;
                continue;
            }
            name if name.starts_with(native_views::SERVICES) => {
                descriptor_entry(
                    &mut services,
                    &name[native_views::SERVICES.len()..],
                    item.stored_asset("zip -0")?,
                )?;
                sizes.resources += len;
                continue;
            }
            NOTICES => {
                notices = Some(item);
                sizes.resources += len;
                continue;
            }
            HYBRID_PLAN => {
                item.stored_asset("aapt2 -0 .plan")?;
                sizes.plan += len;
            }
            HYBRID_ADMISSION => sizes.plan += len,
            name if name.starts_with(widgets::PLANS) => {
                item.stored_asset("aapt2 -0 .plan")?;
                sizes.plan += len;
                continue;
            }
            STREAMS_ASSET => {
                stream_rows = Some(item);
                sizes.plan += len;
            }
            collection::ASSET => {
                let mut bytes = Vec::new();
                item.extract(&mut bytes)?;
                records = Some(bytes);
                sizes.plan += len;
            }
            HYBRID_VECTORS => {
                item.stored_asset("aapt2 -0 .bin")?;
                sizes.resources += len;
            }
            MODULES => {
                reject_if!(item.method != 0 || item.data.is_empty() =>
                    "{MODULES} must be nonempty and stored uncompressed");
                sizes.plan += len;
            }
            HYBRID_IBC => {
                let ibc = item.stored_asset("aapt2 -0 .ibc")?;
                exact_js_ibex::verify_ibc_bytes(ibc)
                    .map_err(|e| format!("{HYBRID_IBC} verification failed: {e}"))?;
                sizes.plan += len;
            }
            HYBRID_LAUNCH_EXLS => {
                item.require_stored("aapt2 -0 .exls")?;
                reject_if!(item.data.is_empty() => "{HYBRID_LAUNCH_EXLS} is empty (violates P9)");
                sizes.plan += len;
            }
            HYBRID_FONT_STACKS => {
                let stacks = item.stored_asset("aapt2 -0 .json")?;
                let parsed: serde_json::Value = serde_json::from_slice(stacks)
                    .map_err(|e| format!("{HYBRID_FONT_STACKS} is not valid JSON: {e}"))?;
                reject_if!(!parsed.is_object() => "{HYBRID_FONT_STACKS} must be a JSON object");
                sizes.resources += len;
            }
            ORIGIN_ASSET => {
                reject_if!(!expected.allow_cleartext =>
                    "release hybrid APK carries the local-dev origin rewrite {ORIGIN_ASSET}; omit --origin or pass --allow-cleartext for local dev");
                sizes.plan += len;
            }
            name if let Some(index) = dex_entry_index(name) => {
                item.require_stored("zip -0")?;
                sizes.dex += len;
                dex_entries.push((index, item.data));
            }
            name if (name == SURFACE_LIB && !draws)
                || (name == WORLD_NAME_ASSET && expected.world.is_none()) =>
            {
                bail!(
                    "non-world APK leaked {} (violates P9 zero-world isolation)",
                    item.name
                );
            }
            delivery::BOOTSTRAP | delivery::EMBEDDED | delivery::LIB
                if !options.expect_delivery =>
            {
                bail!("APK without delivery.json has {} (violates P9)", item.name);
            }
            delivery::BOOTSTRAP | delivery::EMBEDDED => {
                item.stored_asset("aapt2 -0 .json")?;
                sizes.plan += len;
                continue;
            }
            name if [
                uniform::LIB,
                delivery::LIB,
                sounds::LIB,
                widgets::LIB,
                crate::app_code::LIB,
            ]
            .contains(&name)
                || library::is_library(name) =>
            {
                item.require_stored("zip -0")?;
                verify::arm_elf(item.data, arm32)?;
                sizes.android_library += len;
                continue;
            }
            HYBRID_LIB | SURFACE_LIB => {
                item.require_stored("zip -0")?;
                let _headers = verify::arm_elf(item.data, arm32)?;
                #[cfg(any(windows, test))]
                if options.precompiled_host && item.name == HYBRID_LIB {
                    crate::windows_host::check_native_api(item.data, _headers, expected.min_sdk)?;
                }
                if item.name == SURFACE_LIB {
                    no_wgsl_payload(item.data)?;
                    sizes.surface_library = len;
                } else {
                    sizes.android_library += len;
                }
            }
            name if let Some(library) = name.strip_prefix(native::DIR) => {
                natives.insert(library, item.stored_asset("zip -0")?);
                sizes.archive_libraries += len;
                continue;
            }
            WORLD_NAME_ASSET => {
                reject_if!(item.method != 0 => "{WORLD_NAME_ASSET} must be stored uncompressed");
                sizes.plan += len;
            }
            // `assets/app_assets/word.wav` is the app's `assets/word.wav`.
            name if name
                .strip_prefix("assets/app_")
                .is_some_and(|n| listed.remove(n)) =>
            {
                sizes.resources += len;
                continue;
            }
            name if name.starts_with("assets/")
                && (name.ends_with(".shaders") || name.ends_with(".assets")) =>
            {
                let (kind, ext, slot) = if fallback && name.ends_with(".gles.shaders") {
                    ("OpenGL ES shader", "gles.shaders", &mut gles_entry)
                } else if name.ends_with(".shaders") {
                    ("shader", "shaders", &mut shader_entry)
                } else {
                    ("asset", "assets", &mut asset_entry)
                };
                let path = expected
                    .world
                    .as_ref()
                    .map(|w| format!("assets/{}.{ext}", w.spec.stem));
                reject_if!(path.as_deref() != Some(name) =>
                    "unexpected {kind} bundle entry {name} (expected {path:?})");
                item.require_stored(&format!("aapt2 -0 .{ext}"))?;
                *slot = Some((name, item.data));
                sizes.shaders += len;
            }
            name if name.starts_with("assets/") && !assets::is_host_asset(name) => {
                library_assets.insert(name, item);
                sizes.resources += len;
                continue;
            }
            name if allow_app_code_assets
                && name.starts_with(BUNDLED_ASSET_PREFIX)
                && !name.contains("..") =>
            {
                sizes.resources += len;
                continue;
            }
            _ => {
                assets::check_media(&item, &mut media_bytes)?;
                sizes.resources += len;
                continue;
            }
        }
        core_entries += 1;
        reject_if!(core_entries > HYBRID_MAX_CORE_ENTRIES =>
            "hybrid APK has more than {HYBRID_MAX_CORE_ENTRIES} non-image entries; rebuild the APK");
    }
    reject_if!(!listed.is_empty() => "hybrid APK lacks files that app.json lists: {listed:?}");
    // Delivery binds the uncompressed declaration, just as it binds the plan.
    if let Some(bytes) = records.as_deref() {
        entries.insert(collection::ASSET, bytes);
    }
    let payload = |name: &str| entries.get(name).copied();
    let missing = "required hybrid APK entries are missing";
    payload("AndroidManifest.xml").ok_or(missing)?;
    payload("resources.arsc").ok_or(missing)?;
    let raw_plan = payload(HYBRID_PLAN).ok_or(missing)?;
    dex_entries.first().ok_or(missing)?;
    let android_lib = payload(HYBRID_LIB).ok_or(missing)?;
    let modules = payload(MODULES);
    let resource_inventory = payload(INVENTORY);
    let vectors_bytes = payload(HYBRID_VECTORS);
    let ibc_bytes = payload(HYBRID_IBC);

    // Validate canonical contiguous DEX numbering (classes.dex, classes2.dex, ...) and every DEX
    // entry up front, collecting all defined classes (P13 fail-closed).
    order_dex(&mut dex_entries)?;
    let mut dex_classes = HashSet::new();
    for &(_, dex) in &dex_entries {
        game::collect_dex_classes(dex, &mut dex_classes)?;
    }
    let kotlin_aars = crate::app_code_aars::parse_and_verify_resources(
        payload(crate::app_code_aars::RECEIPT_ASSET),
        options.app_dir.as_deref(),
        &dex_classes,
        resources,
        resource_inventory,
        modules,
    )?;

    #[cfg(any(windows, test))]
    if options.precompiled_host || options.from_host_jars {
        crate::windows_host::check_host_dex(
            &dex_classes,
            &dex_entries,
            expected.min_sdk,
            options.from_host_jars,
        )?;
    }

    let notice_digest = if let Some(item) = notices {
        reject_if!(modules.is_none() => "{NOTICES} without Android providers. Rebuild the app.");
        let mut hash = Sha256::new();
        item.extract(&mut hash)
            .map_err(|e| format!("{e} Rebuild the app."))?;
        Some(hash.finalize().into())
    } else {
        None
    };

    // Fail-closed app.plan / app.ibc / IbexNative DEX & ELF P9 parity.
    let android_exports_raw = tools.exported(HYBRID_LIB, android_lib)?;
    let android_exports: HashSet<_> = verify::export_names(&android_exports_raw).collect();
    if let Some(vb) = vectors_bytes {
        validate_vectors_bin(vb)?;
    }
    #[cfg(any(windows, test))]
    reject_if!(matches!(&options.expected_plan, Some(plan) if plan != raw_plan) =>
        "Stale Android host pack. Rebuild the full stage for this app revision to update app.plan.");
    let decoded_plan = exact_plan::Plan::decode(raw_plan)
        .map_err(|e| format!("{HYBRID_PLAN} decode failed: {e}"))?;
    crate::plan::check_scene_wire(&decoded_plan, &dex_classes, &android_exports_raw)?;
    let local_ids = library::app_modules(&decoded_plan);
    library::check_libraries(&local_ids, entries.keys().copied(), &dex_classes, |entry| {
        let library = entries[entry];
        Ok([
            tools.needed(entry, library)?,
            tools.exported(entry, library)?,
        ])
    })?;
    let mut recorded = native_views::push::recorded(&decoded_plan);
    if dex_classes.contains(native_views::sharing::TARGET_CLASS) {
        recorded.insert(native_views::sharing::TARGET_ID);
    }
    // Without app.json the APK's release record identifies the optional provider.
    let google = local::uses_sign_in(&decoded_plan, "google");
    if let Some(app) = options.app_dir.as_deref() {
        if google && local::legacy_google(&app_config(app)?)? {
            recorded.insert(local::SIGN_IN);
        }
    }
    let mut routes = BTreeMap::new();
    let mut local_calls = false;
    let mut local_views = false;
    if let Some(bytes) = modules {
        let release = module_release(bytes)?;
        check_launch(&dex_classes, Some(&release))?;
        if google
            && options.app_dir.is_none()
            && release.implementations.contains_key(local::SIGN_IN)
        {
            recorded.insert(local::SIGN_IN);
        }
        let ids = release.implementations.keys().map(String::as_str);
        for entry in &release.surface.entries {
            match entry.symbol_kind.as_str() {
                "operation" | "published-value" | "stream" => local_calls = true,
                "view" => {
                    local_views |= native_views::shows_views(&decoded_plan, &entry.package_id);
                    local_calls |= !entry.view_commands.is_empty();
                }
                _ => bail!("unsupported symbol in {MODULES}"),
            }
        }
        reject_if!(recorded.is_empty() || !ids.eq(recorded) || release.target != Target::Android =>
            "{MODULES} disagrees with the linked Android providers");
        if let Some(app) = options.app_dir.as_deref() {
            let now = native_views::push::record(app, &decoded_plan)?;
            reject_if!(now.as_deref() != Some(bytes) =>
                "{} changed while the app was built. Build again, and edit its files after the build has ended",
                native_views::push::changed(&release, now.as_deref()));
        }
        routes = release.protocol_routes;
    } else {
        reject_if!(!recorded.is_empty() => "missing {MODULES} for app-owned providers");
        check_launch(&dex_classes, None)?;
        if let Some(app) = options.app_dir.as_deref() {
            routes = local::protocol_routes(app)?;
        }
    }
    let web = match options.app_dir.as_deref() {
        Some(app) => protocol::web_links(app)?,
        None => Vec::new(),
    };
    let document = protocol::validate(&decoded_plan, &routes, &web)?;
    reject_if!(dex_classes.contains(protocol::DOCUMENT) != document =>
        "Android protocol routes and windows disagree with the document activity in DEX");
    let pushes = native_views::push::used(&decoded_plan);
    if pushes || !(routes.is_empty() && web.is_empty()) {
        for required in [
            "Java_exact_android_Native_appCreate",
            NATIVE_IN_APP_EXPORT,
            "Java_exact_android_Native_open",
        ] {
            reject_if!(!android_exports.contains(required) =>
                "Android protocol routes and push need {required} in {HYBRID_LIB}");
        }
    }
    let rust = dex_classes.contains("exact.android.RustSources");
    let folders = dex_classes.contains("exact.android.QueryFolders");
    reject_if!(dex_classes.contains("exact.android.QueryFoldersStubKt") =>
        "DEX leaked the compile-only QueryFoldersStubKt class");
    reject_if!(folders && !rust => "DEX contains QueryFolders without RustSources");
    {
        let plan = &decoded_plan;
        let needs_vectors = exact_core_link::plan_uses_vectors(plan);
        if needs_vectors {
            let Some(vb) = vectors_bytes else {
                bail!("plan declares inline <svg> but {HYBRID_VECTORS} is missing");
            };
            let baked = exact_vector::bake_android(plan)
                .map_err(|e| format!("bake vectors check failed: {e}"))?;
            reject_if!(vb != baked.as_slice() =>
                "{HYBRID_VECTORS} does not match canonical bake of {HYBRID_PLAN}");
        } else if vectors_bytes.is_some() {
            bail!("{HYBRID_VECTORS} present on non-vector plan (violates P9)");
        }
        let app_code_sources = app_code::check(
            options,
            plan,
            &entries,
            &dex_classes,
            &android_exports,
            tools,
        )?;
        let needs_ibc = match &app_code_sources {
            Some(sources) if options.app_dir.is_some() => exact_core_plan::app_source_names(plan)
                .any(|name| !sources.iter().any(|own| own == name)),
            Some(_) => ibc_bytes.is_some(),
            None => crate::queries::needs_bytecode(
                plan,
                &dex_classes,
                &android_exports,
                ibc_bytes.is_some(),
            )?,
        };
        let has_ibex_native_class = dex_classes.contains(IBEX_NATIVE_CLASS);
        if needs_ibc {
            let Some(ibc) = ibc_bytes else {
                bail!("plan declares app sources but {HYBRID_IBC} is missing");
            };
            let keeps = !exact_js_ibex::secret_grants(ibc)
                .map_err(|e| format!("{HYBRID_IBC} grants: {e}"))?
                .is_empty();
            let native_sources = app_code_sources.as_deref().unwrap_or(&[]);
            let parity = if app_code_sources.is_some() {
                exact_js_ibex::IbexAppCarrier::verify_sending_with_direct(
                    plan,
                    ibc,
                    native_sources,
                    keeps,
                )
            } else if keeps {
                exact_js_ibex::IbexAppCarrier::verify_sending_and_keeping(plan, ibc, native_sources)
            } else {
                exact_js_ibex::IbexAppCarrier::verify_sending(plan, ibc, native_sources)
            };
            parity.map_err(|e| format!("{HYBRID_IBC} export parity failed: {e}"))?;
            // The bytecode and the Keystore store must agree on secret grants (P9).
            reject_if!(keeps != android_exports.contains(KEPT_SECRETS_EXPORT) =>
                "{HYBRID_IBC} {} secrets but {HYBRID_LIB} {} JNI export {KEPT_SECRETS_EXPORT}",
                if keeps { "keeps" } else { "keeps no" },
                if keeps { "is missing" } else { "has" });
            reject_if!(!has_ibex_native_class =>
                "{HYBRID_IBC} is present but DEX is missing {IBEX_NATIVE_CLASS}");
            reject_if!(!android_exports.contains(IBEX_NATIVE_STANDALONE_EXPORT) =>
                "{HYBRID_IBC} is present but {HYBRID_LIB} is missing JNI export {IBEX_NATIVE_STANDALONE_EXPORT}");
            reject_if!(android_exports.contains(NATIVE_IN_APP_EXPORT)
                && !android_exports.contains(IBEX_NATIVE_IN_APP_EXPORT) =>
                "{HYBRID_IBC} is present in a multi-window build but {HYBRID_LIB} is missing JNI export {IBEX_NATIVE_IN_APP_EXPORT}");
        } else {
            reject_if!(ibc_bytes.is_some() =>
                "{HYBRID_IBC} present on plan with no app sources (violates P9)");
            reject_if!(has_ibex_native_class =>
                "non-ibc APK DEX leaked {IBEX_NATIVE_CLASS} (violates P9)");
            let installed = android_exports.contains(KEPT_SECRETS_EXPORT);
            if let Some(app) = options.app_dir.as_deref().filter(|_| rust) {
                let grants = contract::data_grants(app)?;
                let keeps = grants.lines().any(|line| line.starts_with("secret.keep "));
                let files = grants.lines().any(|line| line.starts_with("fs."));
                reject_if!(files != folders =>
                    "Rust file grants and QueryFolders must ship together");
                reject_if!(keeps != installed =>
                    "Rust secret.keep grants and {KEPT_SECRETS_EXPORT} must ship together");
            }
            if let Some(leaked) = android_exports.iter().find(|&&sym| {
                (!rust && sym == KEPT_SECRETS_EXPORT)
                    || (!options.all_features && sym.starts_with(IBEX_NATIVE_EXPORT_PREFIX))
            }) {
                bail!("non-ibc APK {HYBRID_LIB} leaked JNI export {leaked} (violates P9)");
            }
            reject_if!(!options.all_features && unstripped_has_ibex == Some(true) =>
                "non-ibc {HYBRID_LIB} linked JavaScript engine symbols (violates P9)");
        }
    }

    for class in [
        "exact.android.KeptSecretsNative",
        "exact.android.KeptSecretsCipher",
    ] {
        reject_if!(dex_classes.contains(class) != android_exports.contains(KEPT_SECRETS_EXPORT) =>
            "DEX class {class} must ship exactly with JNI export {KEPT_SECRETS_EXPORT}");
    }
    reject_if!(dex_classes.contains("exact.android.KeptSecretsStubKt") =>
        "DEX leaked the compile-only KeptSecretsStubKt class");

    // The host treats absence as proof that no requests can start early.
    let rows = exact_plan::launch_set::LaunchSet::<String>::derive(&decoded_plan)
        .rows
        .len();
    if let Some(exls) = payload(HYBRID_LAUNCH_EXLS) {
        let manifest = exact_loader::exls::decode(exls, Some(raw_plan), expected.allow_cleartext)
            .map_err(|e| format!("{HYBRID_LAUNCH_EXLS} validation failed: {e}"))?;
        reject_if!(rows == 0 || (manifest.pre_url_rows.is_empty() && !manifest.has_route_dependent()) =>
            "{HYBRID_LAUNCH_EXLS} has zero launch rows (violates P9 zero-cost isolation)");
        reject_if!(!manifest.has_route_dependent() && manifest.pre_url_rows.len() != rows =>
            "{HYBRID_LAUNCH_EXLS} is missing launch rows. Rebuild the manifest for this plan.");
    } else if rows != 0 {
        bail!("missing {HYBRID_LAUNCH_EXLS}. Rebuild the manifest for this plan.");
    }

    // Dynamic NEEDED and packaged `.dynsym` JNI export checks on stored ELF libraries.
    let android_dyn = tools.needed(HYBRID_LIB, android_lib)?;
    check_platform_needed(HYBRID_LIB, &android_dyn)?;
    let kaars_assets = kotlin_aars.as_ref().map(|k| &k.assets);
    let kaars_natives = kotlin_aars.as_ref().map(|k| &k.natives);
    assets::check_with_extra(library_assets, payload(KEEP), kaars_assets, |item, hash| {
        item.extract(hash)
    })?;
    native::check_with_extra(&natives, payload(KEEP), kaars_natives, |name, data| {
        tools.needed(name, data)
    })?;
    let android_dynsym = tools.dynamic_symbols(HYBRID_LIB, android_lib)?;
    check_dynamic_colour_symbols(options.expect_dynamic_colours, &android_dynsym)?;
    // Strict fail-closed DEX class-definition P9 isolation / presence checks.
    let defined = |class: &&str| dex_classes.contains(*class);
    if options.expect_dynamic_colours {
        reject_if!(!dex_classes.contains(DYNAMIC_PALETTE_NATIVE_CLASS) =>
            "dynamic-colour APK DEX is missing {DYNAMIC_PALETTE_NATIVE_CLASS}");
    } else if let Some(leaked) = [DYNAMIC_PALETTE_NATIVE_CLASS, DYNAMIC_PALETTE_HELPER_CLASS]
        .into_iter()
        .find(defined)
    {
        bail!("non-dynamic-colour APK DEX leaked {leaked} (violates P9 zero-cost isolation)");
    }

    let uses_calls = local_calls
        || decoded_plan.account_call().is_some()
        || decoded_plan
            .modules
            .iter()
            .any(|row| decoded_plan.str(row.package).starts_with("local/"));
    jni::product(
        &decoded_plan,
        options.host_dev,
        &dex_classes,
        &android_dynsym,
    )?;
    jni::bridges(
        &decoded_plan,
        &widgets::plans(&entries)?,
        uses_calls,
        options.all_features,
        &dex_classes,
        &android_dynsym,
    )?;
    if let Some(manifest) = &expected.manifest {
        let shown = crate::native_views::activities::used(&decoded_plan, &manifest.json);
        reject_if!(dex_classes.contains(jni::LIVE_UPDATES) != shown =>
            "{} in DEX disagrees with the live_activities of app.json. Rebuild the APK.", jni::LIVE_UPDATES);
    }
    let streams = (expected.manifest.as_ref())
        .map(|manifest| manifest.android_streams(&decoded_plan, true))
        .transpose()?;
    jni::streams(
        stream_rows.as_ref(),
        streams.as_deref(),
        &dex_classes,
        &android_dynsym,
    )?;
    collection::check(
        records.as_deref(),
        raw_plan,
        &dex_classes,
        &android_dynsym,
        options.all_features,
    )?;
    // Native-view P9 isolation / presence check (LLP 1024).
    let uses_native_views = local_views || exact_core_link::plan_uses_native_views(&decoded_plan);
    if let Some(expected_nv) = options.expect_native_views {
        reject_if!(uses_native_views != expected_nv =>
            "plan native-view usage ({uses_native_views}) disagrees with verify-hybrid expectation ({expected_nv})");
    }
    const OVERFLOW_INDEX: &str = "exact.android.SceneOverflowIndex";
    let overflow = uses_native_views || exact_core_link::plan_uses_android_overflow(&decoded_plan);
    reject_if!(overflow && !dex_classes.contains(OVERFLOW_INDEX) =>
        "Scrolling or native views require DEX class {OVERFLOW_INDEX}");
    let nv_required_classes = [
        NATIVE_VIEW_HOST_CLASS,
        NATIVE_VIEW_MODULE_CLASS,
        NATIVE_VIEW_INSTANCE_CLASS,
        NATIVE_VIEW_EVENTS_CLASS,
        NATIVE_VIEW_CONTAINER_CLASS,
        "exact.android.ExactModuleEntry",
        NATIVE_VIEW_ENTRY_CLASS,
    ];
    let mut symbols = android_dynsym.lines().filter_map(parse_nm_symbol_line);
    if uses_native_views {
        for required in nv_required_classes {
            reject_if!(!dex_classes.contains(required) =>
                "native-view APK DEX is missing {required}");
        }
        reject_if!(!symbols.any(exports(NATIVE_VIEW_CAPABILITY_SYMBOL)) =>
            "native-view {HYBRID_LIB} is missing dynamic export {NATIVE_VIEW_CAPABILITY_SYMBOL}; rebuild with --cfg exact_native_views");
    } else {
        let leaked = dex_classes.iter().find(|c| {
            let outer = c.split_once('$').map_or(c.as_str(), |(name, _)| name);
            match outer {
                OVERFLOW_INDEX | "exact.android.SceneOverflowKt" => {
                    !overflow && !options.all_features
                }
                // Call-only Kotlin libraries share the module API with native views.
                NATIVE_VIEW_MODULE_CLASS
                | NATIVE_VIEW_INSTANCE_CLASS
                | NATIVE_VIEW_EVENTS_CLASS
                | "exact.android.ExactModuleEntry"
                | "exact.android.ExactModuleContext"
                | "exact.android.ExactMicrophone"
                | "exact.android.ExactTicket"
                | "exact.android.ExactFrameTick"
                | "exact.android.ExactCallFailure"
                | "exact.android.ExactPermissionDenied"
                | "exact.android.ExactNativeFactory"
                | "exact.android.ExactNativeApiKt" => !uses_calls,
                NATIVE_VIEW_HOST_CLASS
                | NATIVE_VIEW_CONTAINER_CLASS
                | NATIVE_VIEW_ENTRY_CLASS
                | "exact.android.ExactNativeViewHostStubKt"
                | "exact.android.ExactNativeViewHostKt"
                | "exact.android.ExactNativeViewWireKt"
                | "exact.android.NativeViewGeometryKt"
                | "exact.android.NativeViewBackdropKt"
                | "exact.android.NativeViewSpec"
                | "exact.android.SharedNativeModuleState"
                | "exact.android.NativeViewProjection"
                | "exact.android.ParsedNativeViewTail"
                | "exact.android.NativeColours"
                | "exact.android.NativeAffine2D"
                | "exact.android.NativeContainerAxMode"
                | "exact.android.BackdropClipOutScratch"
                | "exact.android.SceneOverflowStubKt"
                | "exact.android.OcclusionSyncCache"
                | "exact.android.OcclusionSyncCacheKt" => true,
                _ => false,
            }
        });
        if let Some(leaked) = leaked {
            bail!(
                "non-native-view APK DEX leaked {leaked} (violates P9 zero-native-view isolation)"
            );
        }
        if let Some((_, leaked_sym)) =
            symbols.find(|(_, sym)| sym.starts_with("Java_exact_android_ExactNativeViewHost_"))
        {
            bail!(
                "non-native-view {HYBRID_LIB} leaked dynamic symbol {leaked_sym} (violates P9 zero-native-view isolation)"
            );
        }
    }
    if unstripped_has_views.is_some_and(|present| present != uses_native_views) {
        let error = if uses_native_views {
            "native-view libexact_android.so is missing exact_android::native_views symbols; rebuild with --cfg exact_native_views"
        } else {
            "non-native-view libexact_android.so leaked exact_android::native_views symbols (violates P9 zero-native-view isolation)"
        };
        return Err(error.into());
    }

    if draws {
        let library = payload(SURFACE_LIB)
            .ok_or_else(|| format!("{} is missing {SURFACE_LIB}", expected.package))?;
        check_platform_needed(SURFACE_LIB, &tools.needed(SURFACE_LIB, library)?)?;
        reject_if!(!dex_classes.contains(WORLD_SURFACE_CLASS) =>
            "{}: DEX is missing {WORLD_SURFACE_CLASS}", expected.package);
    }
    jni::surfaces(surfaces, &decoded_plan, &dex_classes, &android_dynsym)?;
    if let Some(source) = &expected.world {
        let world = &source.spec.stem;
        let package = &source.spec.package;
        let raw_name = payload(WORLD_NAME_ASSET)
            .ok_or_else(|| format!("world app {world:?} is missing {WORLD_NAME_ASSET}"))?;
        let actual_world = std::str::from_utf8(raw_name)
            .map_err(|_| format!("{WORLD_NAME_ASSET} is not valid UTF-8"))?
            .trim();
        reject_if!(actual_world != world =>
            "{WORLD_NAME_ASSET} contains {actual_world:?}, expected {world:?}");
        let (shader_name, shader_bytes) =
            shader_entry.ok_or_else(|| format!("{package} is missing assets/{world}.shaders"))?;
        game::shader_bundle(shader_name, shader_bytes).map_err(|e| format!("{package}: {e}"))?;
        reject_if!((source.baker == Baker::Assets) != asset_entry.is_some() =>
            "{package}: assets/{world}.assets must match [package.metadata.exact.world].assets");
        if let Some((asset_name, asset_bytes)) = asset_entry {
            game::asset_bundle(asset_name, asset_bytes)?;
        }
        tools
            .verify_shader_bundle(source, shader_name, shader_bytes, asset_entry)
            .map_err(|e| format!("{package}: {e}"))?;
        if fallback {
            let (name, bytes) = gles_entry
                .ok_or_else(|| format!("{package} is missing assets/{world}.gles.shaders"))?;
            game::shader_bundle(name, bytes).map_err(|e| format!("{package}: {e}"))?;
            tools
                .verify_shader_bundle(source, name, bytes, asset_entry)
                .map_err(|e| format!("{package} OpenGL ES: {e}"))?;
        }
    } else if let Some(leaked) = [WORLD_SURFACE_CLASS, WORLD_GLYPHS_CLASS]
        .into_iter()
        .find(|class| !surfaces && defined(class))
    {
        bail!("non-world APK DEX leaked {leaked} (violates P9 zero-world isolation)");
    }

    // Cryptographic signature, alignment, badging, extractNativeLibs, and cleartext policy.
    let (badge, tree) = inspection.get_or_init(|| tools.inspect()).clone()?;
    let icons = match (&expected.manifest, &options.app_dir) {
        (Some(manifest), Some(app)) => Some(manifest.launcher_icons(app)?),
        _ => None,
    };
    let aliased = native_views::app_icon::check(&tree, icons.as_ref(), &entries, &dex_classes)?;
    let activity = aliased.is_none().then_some(HYBRID_ACTIVITY);
    let tree = aliased.unwrap_or(tree);
    launchable(
        &badge,
        &expected.package,
        expected.min_sdk,
        expected.manifest.as_ref().map_or(Ok(TARGET_SDK), |m| {
            contract::Manifest::android_target(&m.json)
        })?,
        activity,
    )?;
    verify::debuggable(&badge, options.expect_app_code_dev)?;
    if let Some(manifest) = &expected.manifest {
        options.apk_version(manifest)?.verify(&tree)?;
    }
    native_extraction(&tree)?;
    if draws {
        // An app whose library draws only shaders runs without Vulkan too.
        check_vulkan(
            &tree,
            (expected.world.is_some() && !fallback) || expected.surfaces,
        )?;
    }
    manifest::check_languages(
        &decoded_plan,
        &tree,
        entries.contains_key(crate::activity::LOCALES),
        tools,
    )?;
    let manifest = expected.manifest.as_ref();
    native_views::backup::verify(&tree, &entries, manifest, options.app_dir.as_deref(), tools)?;
    native_views::wear::verify(&tree, manifest)?;
    let messaging = native_views::car::verify(
        &tree,
        entries.contains_key(native_views::car::FILE),
        resource_inventory.is_some(),
        manifest,
        || {
            Ok((
                tools.resource_table()?,
                tools.compiled_xml(native_views::car::FILE)?,
            ))
        },
    )?;
    reject_if!(dex_classes.contains(native_views::car::MESSAGING) != messaging.is_some() =>
        "The Android Auto messaging service must match the DEX. Rebuild the APK.");
    let tree = if modules.is_none() {
        messaging.unwrap_or(tree)
    } else {
        tree
    };
    let app_code_plain_http = match (options.app_dir.as_deref(), manifest) {
        (Some(app), Some(manifest)) => crate::app_code::plain_http(app, &manifest.json)?,
        _ => exact_grants::PlainHttp::NONE,
    };
    crate::app_code_aars::verify_cleartext_and_network(
        &tree,
        &entries,
        ibc_bytes,
        &native_views::network::with_video(
            app_code_plain_http,
            exact_core_plan::native_tables::video_start(&decoded_plan),
        ),
        expected.allow_cleartext,
        options.app_dir.as_deref(),
        kotlin_aars.as_ref(),
        |file| tools.compiled_xml(file),
    )?;
    let apk = delivery::Apk {
        expected: options.expect_delivery,
        refusals: exact_core_plan::host_facts::reads_delivery_refusal(&decoded_plan),
        all_features: options.all_features,
        allow_cleartext: expected.allow_cleartext,
        entries: &entries,
        contents: &contents,
        app_dir: options.app_dir.as_deref(),
        dex: &dex_classes,
        tree: &tree,
    };
    delivery::check(&apk, tools)?;
    uniform::check(manifest, &entries, &android_exports, tools)?;
    if !options.all_features || exact_core_plan::sounds_required(&decoded_plan) {
        sounds::check(&decoded_plan, &entries, tools)?;
    }
    crate::activity::verify_orientation(&tree, HYBRID_ACTIVITY, options.app_dir.as_deref())?;
    let tree = television_tree(&tree, &badge, manifest.map(|m| m.television()))?;
    let service = dex_classes.contains("exact.android.PlaybackService");
    let background = |session| exact_core_link::android_background_playback(&decoded_plan, session);
    let playback = background(match manifest {
        Some(manifest) => manifest.json["audio_session"].as_str(),
        // Only the app's folder tells the session. Without it, a plan that works without a service may lack one.
        None => (service || background(None).is_err()).then_some("playback"),
    })?;
    reject_if!(service != playback =>
        "PlaybackService in DEX disagrees with the background playback of the plan. Rebuild the APK.");
    let tree = if playback {
        playback_tree(&tree)?
    } else {
        tree
    };
    let tree = app_code::check_services(
        tree,
        &dex_classes,
        manifest.map(|manifest| &manifest.json),
        options.app_dir.as_deref(),
    )?;
    let tree = if rtl_locale(&decoded_plan) {
        rtl_tree(&tree)?
    } else {
        tree
    };
    let tree = widgets::check(&tree, &entries, &dex_classes, manifest, tools)?;
    let (components, host, aliases) = component_tree(&tree);
    reject_if!(aliases != usize::from(local::notification_clicks(&decoded_plan)) =>
        "The private reminder tap entry must match notificationclick. Rebuild the APK.");
    crate::app_code_aars::verify_components_and_services(
        &dex_classes,
        modules,
        resource_inventory,
        notice_digest,
        components,
        &services,
        payload(KEEP),
        kotlin_aars.as_ref(),
    )?;
    protocol::verify(&host, HYBRID_ACTIVITY, &routes, &web, document, pushes)?;

    let accounted = sizes.android_library
        + sizes.surface_library
        + sizes.archive_libraries
        + sizes.dex
        + sizes.resources
        + sizes.plan
        + sizes.shaders
        + sizes.signature;
    sizes.zip_overhead = sizes.apk.checked_sub(accounted).ok_or(INVALID_ZIP)?;
    Ok(sizes)
}

fn validate_vectors_bin(bytes: &[u8]) -> Result<()> {
    let mut input = bytes;
    let truncated = || format!("{HYBRID_VECTORS} is truncated");
    let count = verify::take_word(&mut input).ok_or_else(truncated)?;
    reject_if!(count == 0 => "{HYBRID_VECTORS} has zero records (violates P9)");
    let mut sites = HashSet::new();
    for _ in 0..count {
        let site = verify::take_word(&mut input).ok_or_else(truncated)?;
        let len = verify::take_word(&mut input).ok_or_else(truncated)?;
        if len == 0 {
            let alias = verify::take_word(&mut input)
                .ok_or_else(|| format!("{HYBRID_VECTORS} alias is truncated"))?;
            reject_if!(!sites.contains(&alias) =>
                "{HYBRID_VECTORS} has unresolved alias {site} -> {alias}");
        } else if input.split_off(..len as usize).is_none() {
            bail!("{HYBRID_VECTORS} record is truncated");
        }
        reject_if!(!sites.insert(site) => "duplicate site {site} in {HYBRID_VECTORS}");
    }
    reject_if!(!input.is_empty() => "{HYBRID_VECTORS} has trailing bytes");
    Ok(())
}
