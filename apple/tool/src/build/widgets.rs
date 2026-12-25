//! One WidgetKit bundle for the app's recording button and Live Activity (LLP 1172.016 E10).
use super::*;
use exact_module_schema::local::{self, media};
use serde_json::{json, Value};
use swift_link::SwiftLinkInputs;

pub(super) const EXTENSION: &str = "PlugIns/ExactWidgets.appex";
const NAME: &str = "ExactWidgets";

pub(crate) fn check(
    manifest: &contract::Manifest,
    plan: &exact_plan::Plan,
    standalone_development: bool,
) -> std::result::Result<(), String> {
    return_if!(manifest.json.get("controls").is_none() => Ok(()));
    let refuse = |need: &str| {
        format!("Recording controls need {need}. Remove controls from app.json to build without the button.")
    };
    reject_if!(!standalone_development || publication::supports_multiple_scenes(plan) =>
        refuse("a single-window standalone iOS development build"));
    let ios = &manifest.json["host"]["ios"];
    reject_if!(ios.get("minimumOS").is_none() || exact_apple_stamp::plist::minimum_os(manifest, Some("18.0")).is_err() =>
        refuse("host.ios.minimumOS of 18.0 or later"));
    reject_if!(!local::requests_background_audio(&manifest.json) =>
        refuse("audio in host.ios.backgroundModes"));
    reject_if!(["widgets", "live_activities"].iter().any(|key| manifest.json[key].get(0).is_some()) =>
        refuse("the built-in Live Activity alone. Remove widgets and live_activities"));
    let calls = plan
        .modules
        .iter()
        .filter(|m| local::provider_interface(plan.str(m.package)) == media::PACKAGE_ID)
        .map(|m| plan.str(m.declared))
        .collect::<Vec<_>>();
    reject_if!(!calls.contains(&media::START) || !calls.contains(&media::STOP) ||
        calls.iter().any(|name| media::VIDEO_CALLS.contains(name)) =>
        refuse(&format!("{} and {} from {} without video capture", media::START, media::STOP, media::PACKAGE_ID)));
    Ok(())
}

fn intent(ctx: &SwiftLinkInputs<'_>) -> PathBuf {
    ctx.out.join("RecordingIntent.swift")
}

fn collect(ctx: &SwiftLinkInputs<'_>, args: &mut Vec<String>, target: &str) {
    args.extend(strings(&[
        "-Xfrontend",
        "-const-gather-protocols-file",
        "-Xfrontend",
        &ctx.out.join("protocols.json").display().to_string(),
        "-emit-const-values-path",
        &ctx.out
            .join(format!("{target}.swiftconstvalues"))
            .display()
            .to_string(),
    ]));
}

pub(super) fn link(
    ctx: &SwiftLinkInputs<'_>,
    sources: &mut Vec<PathBuf>,
    args: &mut Vec<String>,
) -> Result<()> {
    let_or_return!(Some(control) = ctx.manifest.json.pointer("/controls/0") => Ok(()));
    let title = control["title"].as_str().unwrap();
    let kind = control["kind"].as_str().unwrap();
    let symbol = control["symbol"].as_str().unwrap();
    let shared = include_str!("../../../widgets/RecordingIntent.swift");
    fs::write(
        intent(ctx),
        format!(
            r#"{shared}
extension RecordAudio {{ static let title: LocalizedStringResource = {title:?} }}
let recordingKind = "{id}.{kind}"
let recordingSymbol = "{symbol}"
"#,
            id = ctx.identifier
        ),
    )?;
    fs::write(
        ctx.out.join("protocols.json"),
        r#"["AppIntent", "AudioRecordingIntent", "LiveActivityIntent"]"#,
    )?;
    collect(ctx, args, "app");
    sources.push(intent(ctx));
    sources.push(root().join("apple/widgets/Start.swift"));
    #[cfg(test)]
    if ctx.app_dir == root().join("modules/packages/media/tests/record-control") {
        sources.push(ctx.app_dir.join("ControlTest.swift"));
    }
    Ok(())
}

/// Whether iOS will run the intent in the background, without unlocking, to record.
pub(super) fn records_in_background(data: &Value) -> bool {
    let action = &data["actions"]["RecordAudio"];
    let protocols = action["systemProtocols"].as_array();
    action["openAppWhenRun"] == false
        && action["authenticationPolicy"] == 0
        && action["isAuthPolExplicit"] == true
        && ["AudioRecording", "SessionStarting"].iter().all(|name| {
            let id = json!(format!("com.apple.link.systemProtocol.{name}"));
            protocols.is_some_and(|p| p.contains(&id))
        })
}

fn metadata(ctx: &SwiftLinkInputs<'_>, bundle: &Path, module: &str, target: &str) -> Result<()> {
    let compiler = run("xcrun", &strings(&["--find", "swiftc"]))?;
    let toolchain = Path::new(&compiler)
        .ancestors()
        .nth(3)
        .ok_or("missing toolchain directory")?;
    let version = run("xcodebuild", &strings(&["-version"]))?;
    let sources = ctx.out.join("intent-sources");
    let values = ctx.out.join("intent-values");
    fs::write(&sources, format!("{}\n", intent(ctx).display()))?;
    fs::write(
        &values,
        format!(
            "{}\n",
            ctx.out.join(format!("{target}.swiftconstvalues")).display()
        ),
    )?;
    run(
        "xcrun",
        &strings(&[
            "appintentsmetadataprocessor",
            "--force",
            "--module-name",
            module,
            "--output",
            &bundle.display().to_string(),
            "--toolchain-dir",
            &toolchain.display().to_string(),
            "--xcode-version",
            version
                .split_whitespace()
                .last()
                .ok_or("missing Xcode build number")?,
            "--sdk-root",
            ctx.sdk,
            "--platform-family",
            "iOS",
            "--deployment-target",
            ctx.minimum_os,
            "--target-triple",
            ctx.triple,
            "--source-file-list",
            &sources.display().to_string(),
            "--swift-const-vals-list",
            &values.display().to_string(),
        ]),
    )?;
    let data: Value = serde_json::from_slice(&fs::read(
        bundle.join("Metadata.appintents/extract.actionsdata"),
    )?)
    .map_err(|e| e.to_string())?;
    reject_if!(!records_in_background(&data) =>
        "Missing background recording intent metadata in {module}. Check the Xcode toolchain.");
    Ok(())
}

pub(super) fn package(
    ctx: &SwiftLinkInputs<'_>,
    opts: &mut exact_apple_stamp::plist::PlistOptions,
    app: &exact_apple_stamp::plist::Entitlements,
) -> Result<()> {
    return_if!(ctx.manifest.json.get("controls").is_none() => Ok(()));
    metadata(ctx, ctx.bundle, &opts.module_name, "app")?;
    opts.live_activities = true;
    let (args, sections) = link_arguments(ctx, opts, app)?;
    run_swift(&args, ctx.swift_cache_root)?;
    sections.remove()?;
    let bundle = ctx.bundle.join(EXTENSION);
    metadata(ctx, &bundle, NAME, "widget")?;
    publication::finish_extension(&bundle, &bundle.join(NAME), ctx.options.simulator)
}

pub(super) fn link_arguments(
    ctx: &SwiftLinkInputs<'_>,
    opts: &exact_apple_stamp::plist::PlistOptions,
    app: &exact_apple_stamp::plist::Entitlements,
) -> Result<(Vec<String>, swift_link::SimulatorEntitlements)> {
    let bundle = ctx.bundle.join(EXTENSION);
    let info = publication::extension_info(
        opts,
        NAME,
        "widgets",
        json!({
            "NSExtensionPointIdentifier": "com.apple.widgetkit-extension"
        }),
    );
    publication::prepare_extension(&bundle, &info)?;
    let executable = bundle.join(NAME);
    let mut args = strings(&["--sdk", ctx.sdk_name]);
    args.extend(swift_link::optimized_module(NAME, "6", ctx.sdk, ctx.triple));
    source_paths(&mut args, ctx.swift_cache_root, ctx.sdk);
    collect(ctx, &mut args, "widget");
    args.extend(strings(&[
        "-application-extension",
        "-emit-executable",
        &intent(ctx).display().to_string(),
        &root()
            .join("apple/widgets/Widgets.swift")
            .display()
            .to_string(),
        "-o",
        &executable.display().to_string(),
    ]));
    let sections = swift_link::entitle_simulator(
        &mut args,
        &bundle,
        ctx.options.simulator,
        &app.widget_extension(ctx.manifest),
    )?;
    Ok((args, sections))
}
