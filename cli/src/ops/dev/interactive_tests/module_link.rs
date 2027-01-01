use super::*;

pub(super) fn with_countdown(app: &Path, module: &Path) -> impl Fn(u32) {
    for (path, contents) in exact_module_schema::local::install::files("alarms").unwrap() {
        let path = app.join("modules/alarms").join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    let manifest = app.join("app.json");
    let mut config: Value = serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    config["packages"] = json!(["local/meter", "local/alarms"]);
    config["grants"] = json!(["device.alarms"]);
    config["apple"] = json!({"permissions":{"NSAlarmKitUsageDescription":"Ring at the end."}});
    fs::write(manifest, config.to_string()).unwrap();
    let view = app.join("display.ios.contract");
    let body = fs::read_to_string(&view).unwrap().replace(
        "  view:",
        r#"  action enable:
    scheduleAlarm(tag="timer", title="Timer", duration=60000)
  view:"#,
    );
    fs::write(view, format!("use scheduleAlarm from \"local/alarms\"\n{body}      button \"Set alarm\" press=enable\n")).unwrap();

    let framework = module.join("ios/Frameworks/iphonesimulator/MeterKit.framework");
    fs::create_dir_all(&framework).unwrap();
    fs::write(framework.join("Info.plist"), r#"<plist version="1.0"><dict><key>CFBundleExecutable</key><string>MeterKit</string><key>CFBundleIdentifier</key><string>org.example.meterkit</string><key>CFBundlePackageType</key><string>FMWK</string><key>CFBundleVersion</key><string>1</string></dict></plist>"#).unwrap();
    // A C source beside app.contract would select the standalone host.
    let sources = tempfile::tempdir().unwrap();
    move |value| {
        fs::write(
            sources.path().join("meter.c"),
            format!("int meter(void) {{ return {value}; }}"),
        )
        .unwrap();
        let path = framework.join("MeterKit");
        exact_apple_tool::run_in(
            sources.path(),
            "xcrun",
            &[
                "--sdk",
                "iphonesimulator",
                "clang",
                "-dynamiclib",
                "-target",
                "arm64-apple-ios16.0-simulator",
                "-install_name",
                "@rpath/MeterKit.framework/MeterKit",
                "meter.c",
                "-o",
                path.to_str().unwrap(),
            ]
            .map(String::from),
        )
        .unwrap();
    }
}

#[cfg(target_os = "macos")]
fn serve_until(server: &mut DevServer, inputs: &mut InputWatch, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(60));
        server.collect_ios(inputs);
        server.advance_ios(true);
        thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(target_os = "macos")]
fn applied(runner: &mut IosRunner, revision: &str) -> bool {
    runner.report_live().is_some_and(|report| {
        assert_eq!(report.applied.as_deref(), Some(revision));
        assert_eq!(report.refused, None);
        true
    })
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires a disposable EXACT_SIM, EXACT_DEV_EMIT_IOS=on-demand and a free loopback EXACT_IOS_LIVE_SERVER origin"]
fn a_linked_host_without_routes_follows_an_external_launch() {
    let origin = std::env::var("EXACT_IOS_LIVE_SERVER").unwrap();
    let port = url::Url::parse(&origin).unwrap().port().unwrap();
    let sim = std::env::var("EXACT_SIM").unwrap();
    let app = tempfile::tempdir().unwrap();
    let dir = app.path();
    let module = dir.join("modules/meter");
    fs::create_dir_all(module.join("ios")).unwrap();
    let write = |path: &str, text: &str| fs::write(dir.join(path), text).unwrap();
    write(
        "app.json",
        r#"{"app":{"id":"org.example.oneview","name":"One View"},"packages":["local/meter"]}"#,
    );
    write(
        "modules/meter/module.contract",
        "module:\n  view meter-label:\n    prop caption: string\n",
    );
    write(
        "modules/meter/ios/Meter.swift",
        r#"import ExactAppModules
import UIKit
final class MeterModule: ExactModule {
  override class var views: [String: ExactNativeFactory] {
    [Label.tag: Label.factory { _, events in Label(events: events) }]
  }
}
private final class Label: LocalMeter_MeterLabel {
  let label = UILabel()
  override var view: UIView { label }
  override func update(_ props: Props) { label.text = props.caption }
}
"#,
    );
    let source = "use Display from \"./display.contract\" by platform\ncomponent App:\n  view:\n    Display(value=\"first\")\n";
    write("app.contract", source);
    write(
        "display.contract",
        "component Display(value: string):\n  view:\n    text value\n",
    );
    // Without a colour the host links GlyphInks but not Style.swift.
    write(
        "display.ios.contract",
        "use meter-label from \"local/meter\"\ncomponent Display(value: string):\n  view:\n    column:\n      text value text-wrap-style=\"balance\"\n      meter-label(caption=value, height=48)\n",
    );
    let mut server = DevServer::bind(dir.into(), Some(port), false, false).unwrap();
    let mut runner = IosRunner::new(dir.into());
    let host = runner.choose(Some(&sim), false, None).unwrap();
    assert!(matches!(host, Some(InteractiveHost::Standalone(_))));
    runner.stamp_and_launch(host).unwrap();
    let id = ios::bundle_id(dir, &runner.preflight(io::sink()).unwrap()).unwrap();
    let mut inputs = InputWatch::new(dir);
    let first = server.rebuild();
    assert!(first.passed, "{}", first.summary);
    serve_until(&mut server, &mut inputs, || {
        applied(&mut runner, &first.revision)
    });

    runner.toggle_logs().unwrap();
    let logs = runner.log_child.as_ref().unwrap().id();
    // The launcher has not approved this save when the app starts again.
    write("app.contract", &source.replace("first", "second"));
    let second = server.rebuild();
    assert!(second.passed, "{}", second.summary);
    let version = format!("{origin}/__exact_dev/ios/version");
    serve_until(&mut server, &mut inputs, || {
        exact_apple_tool::run_in(dir, "curl", &["-s".into(), version.clone()]).unwrap()
            == second.revision
    });
    let launched =
        exact_apple_tool::simulator::simctl(&["launch", "--terminate-running-process", &sim, &id])
            .unwrap();
    let status = runner.listener.as_ref().unwrap().path();
    let status = status.join("live.json.status");
    let start = Instant::now();
    while !status.is_file() {
        assert!(
            start.elapsed() < Duration::from_secs(25),
            "the external launch did not attach"
        );
        thread::sleep(Duration::from_millis(50));
    }
    runner.reload(None).unwrap();
    let pid = runner.launched_pid.unwrap();
    assert!(launched.trim().ends_with(&format!(" {pid}")), "{launched}");
    assert_ne!(runner.log_child.as_ref().unwrap().id(), logs);
    serve_until(&mut server, &mut inputs, || {
        applied(&mut runner, &second.revision)
    });
    runner.stop_logs();
    exact_apple_tool::simulator::simctl(&["uninstall", &sim, &id]).unwrap();
}
