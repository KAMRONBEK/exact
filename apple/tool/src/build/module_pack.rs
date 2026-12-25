//! Relocatable, app-independent Swift and core objects for local module development.
use super::*;
use exact_apple_stamp::host_manifest::{sha256_hex, HostPackManifest};
use std::cell::RefCell;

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
    fn read(dir: &Path, manifest: &HostPackManifest) -> Result<Self> {
        let mut files = BTreeMap::new();
        for name in FILES {
            let path = dir.join(name);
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

pub(super) fn pack(out: &Path, manifest: &HostPackManifest, simulator: bool) -> Result<()> {
    let dir = out.join("apple/modules");
    // Exercise both directions of the registration ABI. The sample's providers,
    // registration, resources and plan are never part of the published kit.
    build_at(
        Options::release(simulator),
        ("module-host", &root().join("apps/frame/app.contract")),
        true,
        false,
        None,
        BuildAction::ModuleHost(&dir),
        None,
    )?;
    let index = Index::read(&dir, manifest)?;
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

type Inputs = Vec<(String, String)>;

fn changed_input<'a>(old: &'a Inputs, new: &'a Inputs) -> Option<&'a str> {
    let common = new.iter().zip(old).take_while(|(a, b)| a == b).count();
    let longer = if old.len() > new.len() { old } else { new };
    longer.get(common).map(|(name, _)| name.as_str())
}

/// A single pre-signing executable, private to one interactive launcher.
/// The launcher fixes the compiler options and environment for the run.
#[derive(Default)]
pub struct SimulatorLink {
    previous: RefCell<Option<(Inputs, Vec<u8>)>>,
}

impl SimulatorLink {
    pub fn link(&self, input: LinkInput<'_>) -> std::result::Result<(), StampError> {
        resident::check_unlinked(input.plan, false)
            .and_then(|()| link_app(input, Some(self)))
            .map_err(|e| StampError::new("stamp.module-link", e.to_string()))
    }

    fn restore(&self, inputs: &Inputs, executable: &Path) -> Result<bool> {
        let previous = self.previous.borrow();
        let Some((old, bytes)) = previous.as_ref() else {
            eprintln!("exact dev (iOS): linking Swift modules without a cached executable");
            return Ok(false);
        };
        if let Some(name) = changed_input(old, inputs) {
            eprintln!("exact dev (iOS): relinking because {name} changed");
            return Ok(false);
        }
        exact_apple_stamp::fs_confined::write_file_mode(executable, bytes, true)
            .map_err(|e| e.to_string())?;
        eprintln!("exact dev (iOS): reusing the linked simulator executable");
        Ok(true)
    }
}

pub fn link(input: LinkInput<'_>) -> std::result::Result<(), StampError> {
    link_app(input, None).map_err(|e| StampError::new("stamp.module-link", e.to_string()))
}

fn link_app(input: LinkInput<'_>, reuse: Option<&SimulatorLink>) -> Result<()> {
    let LinkInput {
        request,
        host,
        plan,
        manifest,
        bundle,
        plist,
        entitlements,
    } = input;
    let simulator = request.sdk == SdkTarget::Simulator;
    let app = request.app_dir;
    let (dir, index) = checked_dir(request.host_pack_dir, host)?;
    crate::admit::admit_ios_plan(plan, app, false).map_err(|errs| {
        errs.into_iter()
            .map(|e| e.message)
            .collect::<Vec<_>>()
            .join("\n")
    })?;
    reject_if!(crate::selection::needs_tier2_text(plan) =>
        "the installed module host cannot present Tier-2 text");
    let mut packages = native_views::local::ios(plan, app)?;
    if packages.receipt.is_none() {
        use exact_module_schema::{local, Target};
        let record = local::inspect(app, plan, Target::Ios)?;
        packages.receipt = Some(serde_json::to_vec_pretty(&record)?);
    }
    let (triple, minimum) = swift_link::deployment_target(simulator, Some(manifest))?;
    plist.minimum_os = minimum;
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
    let reuse = reuse.filter(|_| simulator);
    let mut pending = None;
    if let Some(cache) = reuse {
        if let Some(mut inputs) = packages.simulator_inputs(app, &work)? {
            let query = |args: &[&str]| {
                let mut command = strings(&["--sdk", sdk_name]);
                command.extend(strings(args));
                run_in(app, "xcrun", &command)
            };
            let linker = query(&["--find", "ld"])?;
            inputs.extend([
                ("app name".into(), plist.executable_name.clone()),
                ("iOS deployment target".into(), triple.clone()),
                ("simulator entitlements".into(), entitlements.plist(true)),
                (
                    "module receipt".into(),
                    sha256_hex(packages.receipt.as_ref().unwrap()),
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
            if cache.restore(&inputs, &executable)? {
                packages.write_receipt(&ctx)?;
                fs::remove_dir_all(&work)?;
                return Ok(());
            }
            pending = Some(inputs);
        } else {
            eprintln!("exact dev (iOS): relinking Swift modules with external inputs");
        }
    }
    let mut args = strings(&[
        "--sdk", sdk_name, "swiftc", "-sdk", &sdk, "-target", &triple,
    ]);
    let provider_args = packages
        .attach_installed(&ctx, &dir)
        .map_err(|error| source_paths(error, &work, app))?;
    args.extend(provider_args);
    for name in FILES
        .iter()
        .filter(|file| file.ends_with(".a") || file.ends_with(".o"))
    {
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
    run_in(app, "xcrun", &args)?;
    sections.remove()?;
    if !simulator && !exact_apple_stamp::icons::has_alternates(&manifest.json) {
        compile_icon(manifest, app, sdk_name, bundle, plist, false)?;
    }
    fs::remove_dir_all(&work)?;
    if let Some(cache) = reuse {
        cache.previous.replace(match pending {
            Some(inputs) => Some((inputs, fs::read(executable)?)),
            None => None,
        });
    }
    Ok(())
}

fn source_paths(mut error: String, work: &Path, app: &Path) -> String {
    let snapshot = work.join("inputs");
    let original = app.display().to_string();
    // SwiftPM resolves symlinks before it passes paths to the compiler.
    if let Ok(real) = snapshot.canonicalize() {
        error = error.replace(&real.display().to_string(), &original);
    }
    let error = error.replace(&snapshot.display().to_string(), &original);
    // The compiler command uses ./path and Swift drops ./ from file locations.
    if let Ok(relative) = snapshot.strip_prefix(std::env::current_dir().unwrap_or_default()) {
        return error
            .replace(&format!("./{}", relative.display()), &original)
            .replace(&relative.display().to_string(), &original);
    }
    error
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
    let launch = exact_apple_stamp::icons::launch_colour(&manifest.json);
    let sets = exact_apple_stamp::icons::catalog(app, &manifest.json, archive)?;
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
        "images":[{"filename":"Icon.png","idiom":"universal","platform":"ios","size":"1024x1024"}],
        "info":{"author":"xcode","version":1}
    });
    let mut args = icon_args(sdk, &plist.minimum_os, &plist.device_family);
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
    for file in fs::read_dir(compiled)? {
        let file = file?;
        let dest = bundle.join(file.file_name());
        reject_if!(dest.exists() => "app icon would replace {}", dest.display());
        fs::rename(file.path(), dest)?;
    }
    plist.asset_icon = app_icon.then(|| "AppIcon".into());
    Ok(())
}

fn icon_args(sdk_name: &str, minimum_os: &str, families: &[u8]) -> Vec<String> {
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
            if *family == 2 { "ipad" } else { "iphone" },
        ]));
    }
    args
}

/// Keep the .app and the AppDrop payload from the same staged publication.
pub fn archive(bundle: &Path, output: &Path) -> std::result::Result<(), StampError> {
    let folder = bundle
        .parent()
        .ok_or_else(|| StampError::new("stamp.archive", "missing staging directory"))?;
    let payload = folder.join("Payload");
    let staged = payload.join(bundle.file_name().unwrap());
    let io = |e: std::io::Error| StampError::new("stamp.archive", e.to_string());
    fs::create_dir(&payload).map_err(io)?;
    fs::rename(bundle, &staged).map_err(io)?;
    run_in(
        folder,
        "/usr/bin/ditto",
        &strings(&[
            "-c",
            "-k",
            "--norsrc",
            "--keepParent",
            "Payload",
            &output.display().to_string(),
        ]),
    )
    .map_err(|e| StampError::new("stamp.archive", e.to_string()))?;
    fs::rename(&staged, bundle).map_err(io)?;
    fs::remove_dir(payload).map_err(io)
}

#[cfg(test)]
#[path = "module_pack_tests.rs"]
mod tests;
