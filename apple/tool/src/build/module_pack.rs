//! Relocatable, app-independent Swift and core objects for local module development.
use super::*;
use exact_apple_stamp::host_manifest::{sha256_hex, HostPackManifest};
use std::{cell::RefCell, collections::BTreeSet, ffi::OsStr};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kit {
    Published,
    LocalApp,
    LocalPreview,
}

pub(super) const PREVIEW_HOST: &str = "ExactPreviewHost.o";

const FILES: &[&str] = &[
    "ExactHost.o",
    "libExactSession.a",
    "libExactModules.a",
    "libExactAppModules.a",
    "libExactVectors.a",
    "libExactClipboardAdapter.a",
    "ExactModules.swiftmodule",
    "ExactAppModules.swiftmodule",
    "ExactModules.swiftinterface",
    "ExactAppModules.swiftinterface",
];

#[derive(Serialize, Deserialize, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
struct Index {
    abi: u32,
    commit: String,
    target: String,
    files: BTreeMap<String, String>,
}

impl Index {
    fn host_object(&self, preview: bool) -> Result<&'static str> {
        Ok(if preview {
            reject_if!(!self.files.contains_key(PREVIEW_HOST) =>
                "For a preview with setup, install an iOS Simulator SDK with preview display support.");
            PREVIEW_HOST
        } else {
            reject_if!(!self.files.contains_key("ExactHost.o") =>
                "This module kit lacks ExactHost.o. Rebuild the kit for the app or install the full iOS Simulator SDK.");
            "ExactHost.o"
        })
    }

    fn read(dir: &Path, manifest: &HostPackManifest) -> Result<Self> {
        let mut files = BTreeMap::new();
        let preview = manifest.target == SdkTarget::Simulator.artifact_target()
            && dir.join(PREVIEW_HOST).is_file();
        for name in FILES.iter().copied().chain(preview.then_some(PREVIEW_HOST)) {
            let path = dir.join(name);
            if preview && name == "ExactHost.o" && !path.exists() {
                continue;
            }
            let bytes =
                exact_apple_stamp::fs_confined::read_no_follow(&path).map_err(|e| e.to_string())?;
            files.insert(name.to_string(), sha256_hex(&bytes));
        }
        Ok(Self {
            abi: 1,
            commit: manifest.commit.clone(),
            target: manifest.target.clone(),
            files,
        })
    }
}

pub(super) fn pack(out: &Path, host: &HostPackManifest, sim: bool, kit: Kit) -> Result<()> {
    let dir = out.join("apple/modules");
    // Exercise both directions of the registration ABI. The sample's providers,
    // registration, resources and plan are never part of the published kit.
    build_at(
        Options::release(sim),
        ("module-host", &root().join("apps/frame/app.contract")),
        true,
        false,
        None,
        match kit {
            Kit::LocalPreview => BuildAction::ModulePreview(&dir),
            Kit::LocalApp => BuildAction::ModuleHost(&dir, true),
            Kit::Published => BuildAction::ModuleHost(&dir, false),
        },
        None,
    )?;
    if kit == Kit::LocalPreview {
        fs::rename(dir.join("ExactHost.o"), dir.join(PREVIEW_HOST))?;
    }
    reject_if!(sim && kit != Kit::LocalApp && !dir.join(PREVIEW_HOST).is_file() =>
        "missing Simulator preview host");
    let index = Index::read(&dir, host)?;
    fs::write(dir.join("index.json"), serde_json::to_vec_pretty(&index)?)?;
    Ok(())
}

pub(super) fn export(out: &Path, session: &Path, dir: &Path) -> Result<()> {
    fs::create_dir_all(dir)?;
    for name in FILES {
        let destination = dir.join(name);
        if *name == "libExactSession.a" {
            // Keep the SDK inventory readable by earlier toolchains.
            run(
                "xcrun",
                &strings(&[
                    "libtool",
                    "-static",
                    "-o",
                    &destination.display().to_string(),
                    &session.display().to_string(),
                    &out.join("libExactTransport.a").display().to_string(),
                ]),
            )?;
        } else {
            let source = out.join(name);
            fs::copy(&source, destination).map_err(|e| format!("{}: {e}", source.display()))?;
        }
    }
    Ok(())
}

use crate::run_in;
use exact_apple_stamp::{
    fs_confined::{join_confined, read_no_follow},
    stamp::LinkInput,
    SdkTarget, StampError,
};

fn checked_dir(root: &Path, host: &HostPackManifest) -> Result<(PathBuf, Index)> {
    let dir = join_confined(root, Path::new("apple/modules")).map_err(|e| e.to_string())?;
    let bytes = read_no_follow(&dir.join("index.json")).map_err(|_| {
        "this iOS development host has no module SDK; install a toolchain with local Swift module support"
    })?;
    let expected: Index = serde_json::from_slice(&bytes)?;
    reject_if!(Index::read(&dir, host)? != expected =>
        "module SDK target, revision, ABI or file digest differs from the selected host; reinstall the matching iOS part");
    for entry in fs::read_dir(&dir)? {
        let name = entry?.file_name();
        reject_if!(name != "index.json"
            && !expected.files.contains_key(name.to_string_lossy().as_ref()) =>
            "unexpected module SDK input {name:?}");
    }
    Ok((dir, expected))
}

/// Whether every file of a pack is the one that its index and manifest name.
pub(super) fn verify(root: &Path) -> Result<()> {
    checked_dir(root, &manifest(root)?)?;
    verify_hosts(root)
}

fn manifest(root: &Path) -> Result<HostPackManifest> {
    let path = root.join(exact_apple_stamp::host_manifest::HOST_MANIFEST_REL_PATH);
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

/// The same for a pack without a module SDK.
pub(super) fn verify_hosts(root: &Path) -> Result<()> {
    let manifest = manifest(root)?;
    for host in &manifest.hosts {
        let executable = root.join(&host.bundle_dir).join(&host.executable_name);
        reject_if!(sha256_hex(&fs::read(executable)?) != host.executable_sha256 =>
            "the executable of a kept host has changed");
    }
    Ok(())
}

type Inputs = Vec<(String, String)>;

fn changed_input<'a>(old: &'a Inputs, new: &'a Inputs) -> Option<&'a str> {
    let common = new.iter().zip(old).take_while(|(a, b)| a == b).count();
    let longer = if old.len() > new.len() { old } else { new };
    longer.get(common).map(|(name, _)| name.as_str())
}

/// Capture simulator frameworks and Swift runtime libraries before signing. The signer seals them again
/// on each restore. Providers copy their own resource bundles on every build.
fn package_resources(app: &Path, own: &BTreeSet<&OsStr>) -> Result<BTreeMap<PathBuf, Vec<u8>>> {
    let mut files = BTreeMap::new();
    let mut pending = vec![app.to_owned()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir)? {
            let path = entry?.path();
            let own = path.file_name().is_some_and(|name| own.contains(name));
            if dir == app
                && path.file_name() != Some(OsStr::new("Frameworks"))
                && !path.ends_with("Metadata.appintents")
                && !path.ends_with("PlugIns")
                && (own || path.extension().is_none_or(|e| e != "bundle"))
            {
                continue;
            }
            if path.is_dir() {
                pending.push(path);
            } else {
                let name = path.strip_prefix(app).map_err(|e| e.to_string())?;
                files.insert(name.to_owned(), fs::read(&path)?);
            }
        }
    }
    Ok(files)
}

/// The digest of a provider also covers its resources, which the link does not read.
/// `simulator_inputs` has every other file of it.
fn receipt_key(receipt: &[u8]) -> Result<String> {
    let mut receipt: serde_json::Value = serde_json::from_slice(receipt)?;
    receipt["implementations"].take();
    Ok(sha256_hex(receipt.to_string().as_bytes()))
}

/// What one link wrote to the app before signing.
struct Linked {
    inputs: Inputs,
    executable: Vec<u8>,
    resources: BTreeMap<PathBuf, Vec<u8>>,
}

/// A single link, private to one interactive launcher.
/// The launcher fixes the compiler options and environment for the run.
#[derive(Default)]
pub struct SimulatorLink {
    previous: RefCell<Option<Linked>>,
}

impl SimulatorLink {
    pub fn link(&self, input: LinkInput<'_>) -> std::result::Result<(), StampError> {
        link_app(input, Some(self)).map_err(|e| StampError::new("stamp.module-link", e.to_string()))
    }

    fn restore(&self, inputs: &Inputs, bundle: &Path, name: &str) -> Result<bool> {
        let previous = self.previous.borrow();
        let Some(old) = previous.as_ref() else {
            eprintln!("exact dev (iOS): linking Swift modules without a cached executable");
            return Ok(false);
        };
        if let Some(name) = changed_input(&old.inputs, inputs) {
            eprintln!("exact dev (iOS): relinking because {name} changed");
            return Ok(false);
        }
        let write = |path: &Path, bytes: &[u8], executable| {
            exact_apple_stamp::fs_confined::write_file_mode(&bundle.join(path), bytes, executable)
                .map_err(|e| e.to_string())
        };
        write(Path::new(name), &old.executable, true)?;
        for (path, bytes) in &old.resources {
            let executable = path == &Path::new(widgets::EXTENSION).join("ExactWidgets")
                || (path.parent() == Some(Path::new("Frameworks"))
                    && path.extension() == Some(OsStr::new("dylib")))
                || path.starts_with("Frameworks")
                    && path.parent().is_some_and(|dir| {
                        dir.extension() == Some(OsStr::new("framework"))
                            && dir.file_stem() == path.file_name()
                    });
            write(path, bytes, executable)?;
        }
        eprintln!("exact dev (iOS): reusing the linked simulator executable");
        Ok(true)
    }
}

/// Compiles the app's TypeScript and Swift with the checkout's sources alone, so that
/// a mistake is reported before `pack_dev_sim` spends minutes on the module SDK.
pub fn check_sources(app: &Path) -> Result<()> {
    check_selection(app, None)
}

pub fn check_selection(app: &Path, preview: Option<&str>) -> Result<()> {
    let (plan, map) = origin::compile(
        &app.join("app.contract"),
        preview.map_or(origin::Target::Resident, origin::Target::Preview),
        |errors| contract::format_compile_errors(&errors).into(),
    )?;
    if preview.is_some() {
        actor::check_preview(app, &contract::Manifest::read(app)?, &plan)?;
    }
    if preview.is_none() || exact_core_plan::has_app_sources(&plan) {
        actor::check(&plan, &map)?;
    }
    let mut packages = native_views::local::ios(&plan, app)?;
    packages.preview_setup(app, &map)?;
    return_if!(!packages.can_reuse_host() => Ok(()));
    packages.enable_installed_abi();
    let manifest = if preview.is_some() {
        resident::preview_manifest(&map)?
    } else {
        contract::Manifest::read(app)?
    };
    let (triple, _) = swift_link::deployment_target(true, Some(&manifest))?;
    let (_, sdk_name, _) = catalogue::names(true);
    let out = tempfile::tempdir()?;
    let ctx = native_views::local::Build {
        out: out.path(),
        cache: &app
            .join(".exact/ios-cache")
            .join(SdkTarget::Simulator.as_str()),
        resources: out.path(),
        sdk: &run_in(
            app,
            "xcrun",
            &strings(&["--sdk", sdk_name, "--show-sdk-path"]),
        )?,
        sdk_name,
        triple: &triple,
        has_exact_modules: false,
    };
    packages.attach_development(&ctx, &mut Vec::new())?;
    Ok(())
}

pub fn link(input: LinkInput<'_>) -> std::result::Result<(), StampError> {
    link_app(input, None).map_err(|e| StampError::new("stamp.module-link", e.to_string()))
}

fn link_app(input: LinkInput<'_>, reuse: Option<&SimulatorLink>) -> Result<()> {
    let LinkInput {
        request,
        host,
        plan,
        map,
        manifest,
        bundle,
        plist,
        entitlements,
    } = input;
    let simulator = request.sdk == SdkTarget::Simulator;
    let app = request.app_dir;
    let (dir, index) = checked_dir(request.host_pack_dir, host)?;
    let object = index.host_object(map.preview_launch().is_some())?;
    crate::admit::admit_ios_plan(plan, app, false).map_err(|errs| {
        errs.into_iter()
            .map(|e| e.message)
            .collect::<Vec<_>>()
            .join("\n")
    })?;
    if map.preview_launch().is_some() {
        actor::check_preview(app, &contract::Manifest::read(app)?, plan)?;
    }
    if map.preview_setup().is_none() || exact_core_plan::has_app_sources(plan) {
        if let Some(code) = app_bytecode::resolve(app, plan, map, true, false)? {
            fs::write(bundle.join("app.ibc"), code)?;
        }
    }
    let mut packages = native_views::local::ios(plan, app)?;
    packages.preview_setup(app, map)?;
    packages.warn_short_purposes();
    #[cfg(target_os = "macos")]
    if reuse.is_none() {
        packages.prepare_editor(app, exact_module_schema::Target::Ios)?;
    }
    if packages.receipt.is_none() {
        use exact_module_schema::{local, Target};
        let record = local::inspect(app, plan, Target::Ios)?;
        packages.receipt = Some(serde_json::to_vec_pretty(&record)?);
    }
    // The stamp holds the app to the oldest iOS that the code in the host pack runs on.
    let triple = swift_link::triple(simulator, &plist.minimum_os);
    packages.apply_plist(plist);
    let work = bundle
        .parent()
        .ok_or("missing staging directory")?
        .join("swift");
    let cache = app.join(".exact/ios-cache").join(request.sdk.as_str());
    let (_, sdk_name, _) = catalogue::names(simulator);
    let sdk = run_in(
        app,
        "xcrun",
        &strings(&["--sdk", sdk_name, "--show-sdk-path"]),
    )?;
    let ctx = native_views::local::Build {
        out: &work,
        cache: &cache,
        resources: bundle,
        sdk: &sdk,
        sdk_name,
        triple: &triple,
        has_exact_modules: exact_apple_stamp::clipboard_writer(plan, &manifest.json)?,
    };
    let executable = bundle.join(&plist.executable_name);
    let alarm = exact_module_schema::local::alarm_countdown(app, plan)?;
    let reuse = reuse.filter(|_| simulator);
    let mut pending = None;
    if let Some(cache) = reuse {
        let inputs = packages.link_inputs(app, &work, "iphonesimulator")?;
        if let Err(why) = &inputs {
            eprintln!("exact dev (iOS): linking Swift modules for each save because {why}");
        }
        if let Ok(mut inputs) = inputs {
            let query = |args: &[&str]| {
                let mut command = strings(&["--sdk", sdk_name]);
                command.extend(strings(args));
                run_in(app, "xcrun", &command)
            };
            let linker = query(&["--find", "ld"])?;
            inputs.extend([
                ("host object".into(), object.into()),
                ("app name".into(), plist.executable_name.clone()),
                ("iOS deployment target".into(), triple.clone()),
                ("simulator entitlements".into(), entitlements.plist(true)),
                (
                    "module receipt".into(),
                    receipt_key(packages.receipt.as_ref().unwrap())?,
                ),
                (
                    "module SDK".into(),
                    sha256_hex(&serde_json::to_vec(&index)?),
                ),
                ("simulator SDK".into(), sdk.clone()),
                ("SDK build".into(), query(&["--show-sdk-build-version"])?),
                ("Swift compiler".into(), query(&["--find", "swiftc"])?),
                ("Swift version".into(), query(&["swiftc", "--version"])?),
                (
                    "SDK settings".into(),
                    sha256_hex(&fs::read(Path::new(&sdk).join("SDKSettings.json"))?),
                ),
                ("linker".into(), sha256_hex(&fs::read(linker)?)),
            ]);
            if alarm {
                inputs.extend([
                    (
                        "countdown widget".into(),
                        widgets::extension_info(plist, true).to_string(),
                    ),
                    (
                        "countdown entitlements".into(),
                        entitlements.alarm_extension(manifest).plist(true),
                    ),
                ]);
            }
            if simulator
                && resident::Resident::live_server(map.preview_launch().is_some(), false).is_some()
            {
                fs::write(
                    bundle.join(actor::EDIT_LINK),
                    sha256_hex(&serde_json::to_vec(&inputs)?),
                )?;
            }
            if cache.restore(&inputs, bundle, &plist.executable_name)? {
                if alarm {
                    widgets::alarms::declare(plist);
                }
                packages.copy_bundles(bundle)?;
                packages.write_receipt(&ctx)?;
                fs::remove_dir_all(&work)?;
                return Ok(());
            }
            pending = Some(inputs);
        }
    }
    let mut args = strings(&[
        "--sdk", sdk_name, "swiftc", "-sdk", &sdk, "-target", &triple,
    ]);
    args.extend(packages.attach_installed(&ctx, &dir)?);
    if alarm {
        args.extend(strings(widgets::alarms::WEAK_LINK));
    }
    args.push(dir.join(object).display().to_string());
    for name in FILES.iter().filter(|file| file.ends_with(".a")) {
        args.push(dir.join(name).display().to_string());
    }
    args.extend(frameworks(false, true));
    args.push("-liconv".into());
    args.extend(swift_args(
        "-Xlinker",
        [
            "-dead_strip",
            "-unexported_symbol",
            "_exact_links_create_deferred",
        ],
    ));
    if simulator {
        args.extend(strings(&["-Xlinker", "-objc_stubs_small"]));
    }
    let sections = swift_link::entitle_simulator(&mut args, bundle, simulator, entitlements)?;
    args.extend(["-o".into(), executable.display().to_string()]);
    native_views::link_with_runtime(&mut args, &executable, |args| run_in(app, "xcrun", args))?;
    sections.remove()?;
    widgets::shortcuts(&packages, &ctx, &plist.minimum_os, &executable)?;
    if alarm {
        widgets::alarms::package(&ctx, plist, manifest, entitlements, simulator)?;
    }
    if !simulator && !exact_apple_stamp::icons::has_alternates(&manifest.json) {
        compile_icon(manifest, app, sdk_name, bundle, plist, false)?;
    }
    fs::remove_dir_all(&work)?;
    if let Some(cache) = reuse {
        cache.previous.replace(match pending {
            Some(inputs) => Some(Linked {
                inputs,
                executable: fs::read(executable)?,
                resources: package_resources(bundle, &packages.bundle_names())?,
            }),
            None => None,
        });
    }
    Ok(())
}

pub fn stamp_icons(
    request: &exact_apple_stamp::stamp::StampRequest,
    manifest: &contract::Manifest,
    bundle: &Path,
    plist: &mut exact_apple_stamp::plist::PlistOptions,
) -> std::result::Result<(), StampError> {
    let (_, sdk, _) = catalogue::names(request.sdk == SdkTarget::Simulator);
    compile_host_icons(manifest, request.app_dir, sdk, bundle, plist)
        .map_err(|e| StampError::new("stamp.icons", e.to_string()))
}

/// Compile named icons and the launch colour. A prebuilt host shows a lone icon from its PNG.
pub(super) fn compile_host_icons(
    manifest: &contract::Manifest,
    app: &Path,
    sdk: &str,
    bundle: &Path,
    plist: &mut exact_apple_stamp::plist::PlistOptions,
) -> Result<()> {
    let mut manifest = manifest.clone();
    if !exact_apple_stamp::icons::has_alternates(&manifest.json) {
        manifest.json["icons"].take();
    }
    compile_icon(&manifest, app, sdk, bundle, plist, false)
}

pub(super) fn compile_icon(
    manifest: &contract::Manifest,
    app: &Path,
    sdk: &str,
    bundle: &Path,
    plist: &mut exact_apple_stamp::plist::PlistOptions,
    archive: bool,
) -> Result<()> {
    let watch = matches!(sdk, "watchos" | "watchsimulator");
    let launch = if watch {
        None
    } else {
        exact_apple_stamp::icons::launch_colour(&manifest.json)
    };
    let sets = if watch {
        exact_apple_stamp::icons::watch_catalog(app, &manifest.json)?
    } else {
        exact_apple_stamp::icons::catalog(app, &manifest.json, archive)?
    };
    if sets.is_empty() && launch.is_none() {
        return Ok(());
    }
    let staging = tempfile::tempdir_in(bundle.parent().ok_or("missing staging directory")?)?;
    let catalog = if archive {
        PathBuf::from(
            std::env::var_os("EXACT_DEVICE_ICON_CATALOG")
                .ok_or("Build this app's icons and launch colour with the iOS archive worker.")?,
        )
    } else {
        staging.path().join("Assets.xcassets")
    };
    fs::create_dir(&catalog)?;
    let metadata = serde_json::json!({
        "images":[{"filename":"Icon.png","idiom":"universal","platform":if watch { "watchos" } else { "ios" },"size":"1024x1024"}],
        "info":{"author":"xcode","version":1}
    });
    let mut args = icon_args(sdk, &plist.minimum_os, &plist.device_family);
    let mut inputs = format!("{args:?}{launch:?}");
    if let Some(colours) = &launch {
        let name = exact_apple_stamp::icons::LAUNCH_COLOUR;
        let set = catalog.join(format!("{name}.colorset"));
        fs::create_dir(&set)?;
        fs::write(set.join("Contents.json"), colours.to_string())?;
        plist.launch_colour = true;
    }
    let mut app_icon = false;
    for (name, png) in sets {
        if name == "AppIcon" {
            args.extend(strings(&["--app-icon", name]));
            app_icon = true;
        } else {
            args.extend(strings(&["--alternate-app-icon", name]));
            plist.alternate_icons.push(name.into());
        }
        inputs += &format!("{name}{}", sha256_hex(&png));
        let icons = catalog.join(format!("{name}.appiconset"));
        fs::create_dir(&icons)?;
        fs::write(icons.join("Icon.png"), png)?;
        fs::write(icons.join("Contents.json"), metadata.to_string())?;
    }
    if archive {
        return Ok(());
    }
    let compiled = staging.path().join("compiled");
    fs::create_dir(&compiled)?;
    args.extend(strings(&[
        &catalog.display().to_string(),
        "--compile",
        &compiled.display().to_string(),
        "--output-partial-info-plist",
        &staging.path().join("icons.plist").display().to_string(),
    ]));
    run_in(app, "xcrun", &args)?;
    reject_if!(!compiled.join("Assets.car").is_file() =>
        "asset compiler did not produce an app icon or launch colour catalogue");
    if sdk == "iphonesimulator" {
        keep_first(app, &compiled.join("Assets.car"), &inputs)?;
    }
    for file in fs::read_dir(compiled)? {
        let file = file?;
        let dest = bundle.join(file.file_name());
        reject_if!(dest.exists() => "app icon would replace {}", dest.display());
        fs::rename(file.path(), dest)?;
    }
    plist.asset_icon = app_icon.then(|| "AppIcon".into());
    Ok(())
}

/// `actool` can write different bytes for the same catalog. `exact dev ios` compares bundles,
/// so a catalog that did not change keeps the bytes of its first build.
fn keep_first(app: &Path, car: &Path, inputs: &str) -> Result<()> {
    let dir = app.join(".exact/ios-cache/icons");
    let kept = dir.join(sha256_hex(inputs.as_bytes()));
    if !kept.is_file() {
        fs::create_dir_all(&dir)?;
        let staged = tempfile::NamedTempFile::new_in(&dir)?;
        fs::copy(car, staged.path())?;
        staged.persist(&kept).map_err(|e| e.error)?;
    }
    fs::copy(kept, car)?;
    Ok(())
}

pub(super) fn icon_args(sdk_name: &str, minimum_os: &str, families: &[u8]) -> Vec<String> {
    let mut args = strings(&[
        "actool",
        "--compress-pngs",
        "--platform",
        sdk_name,
        "--minimum-deployment-target",
        minimum_os,
    ]);
    for family in families {
        args.extend(strings(&[
            "--target-device",
            match family {
                4 => "watch",
                2 => "ipad",
                _ => "iphone",
            },
        ]));
    }
    args
}

#[cfg(test)]
#[path = "module_pack_tests.rs"]
mod tests;
