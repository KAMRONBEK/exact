use super::*;

const SWIFT: &str = "modules/meter/ios/Meter.swift";

/// An app with its own Swift view and `app.ts`. The view appends each caption that it shows to
/// the returned file.
fn fixture() -> (TempDir, PathBuf) {
    let app = tempfile::tempdir().unwrap();
    let dir = app.path();
    let shown = dir.join("shown.log");
    fs::create_dir_all(dir.join("modules/meter/ios")).unwrap();
    let write = |file: &str, text: &str| fs::write(dir.join(file), text).unwrap();
    write(
        "app.json",
        r#"{"app":{"id":"org.example.phone","name":"Phone Trial"},"start_url":"/sheet","packages":["local/meter"]}"#,
    );
    write(
        "modules/meter/module.contract",
        "module:\n  view meter-label:\n    prop caption: string\n",
    );
    let swift = r#"import ExactAppModules
import UIKit
final class MeterModule: ExactModule {
  override class var views: [String: ExactNativeFactory] {
    [Label.tag: Label.factory { _, events in Label(events: events) }]
  }
}
private final class VisibleLabel: UILabel {
  override func didMoveToWindow() {
    super.didMoveToWindow()
    record()
  }
  func record() {
    guard window != nil, let text, let log = fopen("OUTPUT", "a") else { return }
    fputs(text + "\n", log)
    fclose(log)
  }
}
private final class Label: LocalMeter_MeterLabel {
  let label = VisibleLabel()
  override var view: UIView { label }
  override func update(_ props: Props) {
    label.text = props.caption
    label.record()
  }
}
"#;
    write(SWIFT, &swift.replace("OUTPUT", shown.to_str().unwrap()));
    write(
        "app.contract",
        r#"use meter-label from "local/meter"
routes nav:
  home "/" Home:
    sheet "/sheet" modal Sheet
component App:
  view:
    main width="100%" height="100%":
      outlet
component Home(visitId: string):
  view:
    text "Home"
component Sheet(visitId: string):
  resource word = words() as shape string
  view:
    meter-label(caption=`${word}: label`, height=48)
"#,
    );
    write("app.ts", "export const words = (): string => \"first\";\n");
    (app, shown)
}

fn edit(dir: &Path, file: &str, from: &str, to: &str) {
    let text = fs::read_to_string(dir.join(file)).unwrap();
    assert!(text.contains(from), "{file}: {from}");
    fs::write(dir.join(file), text.replace(from, to)).unwrap();
}

fn request(dir: &Path, more: &str) -> Request {
    let line = format!(
        "dev ios --phone --device probe --sign-identity cert --provisioning-profile profile {more}"
    );
    let args: Vec<_> = line.split_whitespace().map(String::from).collect();
    let (_, request) = crate::parse::parse(&crate::grammar(), &args, dir).unwrap();
    check(&request).unwrap();
    request
}

#[test]
fn an_app_with_its_own_swift_view_is_linked_whole() {
    let (app, _) = fixture();
    assert!(!runs_template(&request(app.path(), "")).unwrap());
    assert!(runs_template(&request(Path::new("../apps/hello"), "")).unwrap());
    let pair = pair::Pair::bind(Ipv4Addr::LOCALHOST).unwrap();
    let request = request(app.path(), "--bundle-id org.example.other");
    let refusal = Whole::launch(
        &request,
        SdkTarget::Device,
        app.path(),
        &pair,
        sign::development_driver,
    );
    let refusal = refusal.err().unwrap().to_string();
    assert!(refusal.contains("Omit --bundle-id"), "{refusal}");
}

#[cfg(target_os = "macos")]
fn refused_launch(dir: &Path) -> String {
    let pair = pair::Pair::bind(Ipv4Addr::LOCALHOST).unwrap();
    let work = tempfile::tempdir().unwrap();
    let request = request(dir, "");
    let whole = Whole::launch(&request, SdkTarget::Device, work.path(), &pair, accepts);
    whole.err().unwrap().to_string()
}

#[cfg(target_os = "macos")]
#[test]
fn a_launch_needs_an_app_id_to_sign() {
    let app = tempfile::tempdir().unwrap();
    let write = |file: &str, text: &str| fs::write(app.path().join(file), text).unwrap();
    write(
        "app.contract",
        "component App:\n  resource word = words() as shape string\n  view:\n    text word\n",
    );
    write("app.ts", "export const words = (): string => \"first\";\n");
    let refusal = refused_launch(app.path());
    assert!(refusal.contains("Set app.id"), "{refusal}");
}

#[cfg(target_os = "macos")]
#[test]
fn a_watch_app_is_refused_before_the_link() {
    let (app, _) = fixture();
    let dir = app.path();
    let watch = r#""watch":{"source":"watch.contract","component":"Wrist"},"start_url""#;
    edit(dir, "app.json", r#""start_url""#, watch);
    let source = "component Wrist:\n  view:\n    text \"Watch\"\n";
    fs::write(dir.join("watch.contract"), source).unwrap();
    let refusal = refused_launch(dir);
    assert!(refusal.contains("embeds a watch app"), "{refusal}");
}

/// Accepts every signing input, so that the checks of the unsigned bundle run without one.
#[cfg(target_os = "macos")]
fn accepts() -> Command {
    let mut command = Command::new("/usr/bin/python3");
    let answer = "import json, sys; print(json.dumps('bundle' in json.load(sys.stdin)))";
    command.args(["-I", "-S", "-c", answer]);
    command
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "links an app from the checkout and needs a booted, disposable EXACT_PHONE_SIMULATOR"]
fn a_whole_app_takes_paired_revisions_and_keeps_its_page_on_a_refusal() {
    let sim = std::env::var("EXACT_PHONE_SIMULATOR").unwrap();
    let simctl = |args: &[&str]| exact_apple_tool::simulator::simctl(args).unwrap();
    let (app, log) = fixture();
    let dir = app.path();
    let request = request(dir, "");
    let start = || {
        let phone = Phone::build(&request, SdkTarget::Simulator, Ipv4Addr::LOCALHOST).unwrap();
        assert!(matches!(phone.host, Host::Whole(_)));
        simctl(&["install", &sim, phone.bundle.to_str().unwrap()]);
        let launched = simctl(&[
            "launch",
            "--terminate-running-process",
            &sim,
            &phone.identifier,
        ]);
        let pid: u32 = launched.trim().rsplit(' ').next().unwrap().parse().unwrap();
        drop(phone.pair.connect(30).unwrap());
        (phone, pid)
    };
    let captions = || {
        let text = fs::read_to_string(&log).unwrap_or_default();
        text.lines().map(str::to_owned).collect::<Vec<_>>()
    };
    let shows = |expected: &str| {
        let until = Instant::now() + Duration::from_secs(30);
        while captions().last().map(String::as_str) != Some(expected) {
            assert!(Instant::now() < until, "{expected}: {:?}", captions());
            thread::sleep(Duration::from_millis(50));
        }
    };
    let (phone, pid) = start();
    shows("first: label");
    let product = dev_cache(dir, "dev-ios").join("phone/Phone Trial.app");
    assert!(product.join("hello.plan").is_file() && !product.join(PHONE_PAIRING).exists());

    let save = || phone.save(&request, || false);
    save().unwrap();
    let before = captions();
    edit(dir, "app.contract", ": label", ": changed");
    save().unwrap();
    shows("first: changed");
    assert!(captions().len() > before.len());
    edit(dir, "app.ts", "\"first\"", "JSON.stringify(2).normalize()");
    save().unwrap();
    shows("2: changed");

    // The launcher refuses an edit that does not compile, and the app refuses a broken revision.
    let kept = captions();
    edit(dir, "app.ts", "=> JSON", "=> (JSON");
    assert!(save().is_err());
    edit(dir, "app.ts", "=> (JSON", "=> JSON");
    let whole = ios::revision(&product).unwrap();
    let plan = u32::from_be_bytes(whole[..4].try_into().unwrap()) as usize;
    let truncated_plan = [&8u32.to_be_bytes(), &whole[4..12], &whole[4 + plan..]].concat();
    let refusal = phone.pair.connect(10).unwrap().publish(truncated_plan);
    eprintln!("refused: {}", refusal.unwrap_err());
    // The engine loads the bytecode only after the page is open. The last page comes back.
    let bytecode =
        8 + plan + u32::from_be_bytes(whole[4 + plan..][..4].try_into().unwrap()) as usize;
    let half = &whole[bytecode + 4..][..(whole.len() - bytecode - 4) / 2];
    let length = (half.len() as u32).to_be_bytes();
    let truncated_bytecode = [&whole[..bytecode], &length, half].concat();
    let refusal = phone.pair.connect(10).unwrap().publish(truncated_bytecode);
    eprintln!("refused: {}", refusal.unwrap_err());
    let until = Instant::now() + Duration::from_secs(30);
    while captions().len() == kept.len() || captions().last() != kept.last() {
        assert!(Instant::now() < until, "{:?}", captions());
        thread::sleep(Duration::from_millis(50));
    }
    // Two pages open one after the other, and the older one may not write last.
    thread::sleep(Duration::from_secs(1));
    let kept = captions();
    assert_eq!(kept.last().map(String::as_str), Some("2: changed"));
    // A save of the revision on the page opens nothing.
    save().unwrap();
    assert_eq!(captions(), kept);

    edit(
        dir,
        SWIFT,
        "= props.caption",
        "= props.caption.uppercased()",
    );
    let refusal = save().unwrap_err().to_string();
    assert!(
        refusal.contains(&format!("{SWIFT} changed")) && refusal.contains("rebuild"),
        "{refusal}"
    );
    edit(dir, "app.contract", ": changed", ": again");
    assert!(save().unwrap_err().to_string().contains(SWIFT));
    assert_eq!(captions(), kept);
    edit(dir, SWIFT, ".uppercased()", "");
    save().unwrap();
    shows("2: again");
    assert!(super::super::super::pid_alive(pid));

    edit(
        dir,
        SWIFT,
        "= props.caption",
        "= props.caption.uppercased()",
    );
    let (next, _) = start();
    shows("2: AGAIN");
    // The older launch may not send a save to an executable that another one replaced.
    assert!(save().unwrap_err().to_string().contains("rebuild"));
    drop(next);
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "links an app for a device from the checkout, in development and release"]
fn only_the_phone_launch_links_the_save_client() {
    let (app, _) = fixture();
    let dir = app.path();
    let work = tempfile::tempdir().unwrap();
    let pair = pair::Pair::bind(Ipv4Addr::LOCALHOST).unwrap();
    edit(
        dir,
        "app.json",
        r#""start_url""#,
        r#""host":{"ios":{"minimumOS":"16.0"}},"start_url""#,
    );
    let phone = request(dir, "");
    assert!(!runs_template(&phone).unwrap());
    let (whole, bundle, _) =
        Whole::launch(&phone, SdkTarget::Device, work.path(), &pair, accepts).unwrap();
    edit(dir, "app.contract", ": label", ": changed");
    assert!(!whole.save(&phone).unwrap().is_empty());
    edit(dir, "app.json", "/sheet", "/");
    let refusal = whole.save(&phone).unwrap_err().to_string();
    assert!(refusal.contains("app.json changed"), "{refusal}");
    edit(
        dir,
        "app.json",
        r#""start_url":"/""#,
        r#""start_url":"/sheet""#,
    );
    edit(
        dir,
        SWIFT,
        "= props.caption",
        "= props.caption.uppercased()",
    );
    let refusal = whole.save(&phone).unwrap_err().to_string();
    assert!(refusal.contains(&format!("{SWIFT} changed")), "{refusal}");

    check_client(&bundle, &whole.out, true);

    for release in ["", " --release"] {
        let line = format!("build ios --sdk device --unsigned{release}");
        let args: Vec<_> = line.split(' ').map(String::from).collect();
        let (_, build) = crate::parse::parse(&crate::grammar(), &args, dir).unwrap();
        let built = actor::link(&build, |_, _, _| panic!("an unsigned build has no signer"));
        let built = dir.join(built.unwrap().result["bundle"].as_str().unwrap());
        check_client(&built, built.parent().unwrap(), false);
    }
}

/// Whether the device product in `bundle` holds the save client and what it needs.
fn check_client(bundle: &Path, out: &Path, expected: bool) {
    let text = |command: &str, args: &[&str]| {
        let args: Vec<_> = args.iter().map(|arg| arg.to_string()).collect();
        exact_apple_tool::run(command, &args).unwrap()
    };
    let executable = bundle.join("Phone Trial");
    let build = text(
        "xcrun",
        &["vtool", "-show-build", executable.to_str().unwrap()],
    );
    assert!(build.contains("platform IOS\n"), "{build}");
    let symbols = fs::read_to_string(out.join("symbols.txt")).unwrap();
    assert!(symbols.contains("SessionView"));
    for client in [
        "PhoneSaves",
        "LiveDevReloader",
        "LiveDevRevision",
        "exact_phone_open_status",
    ] {
        assert_eq!(symbols.contains(client), expected, "{client}");
    }
    assert_eq!(bundle.join(PHONE_PAIRING).exists(), expected);
    let plist = bundle.join("Info.plist");
    let info = text("/usr/bin/plutil", &["-p", plist.to_str().unwrap()]);
    assert_eq!(info.contains("NSLocalNetworkUsageDescription"), expected);
    assert!(!info.contains("NSAppTransportSecurity"), "{info}");
}

#[test]
fn a_phone_template_uses_the_bundle_id_supplied_for_signing() {
    let app = tempfile::tempdir().unwrap();
    let dir = app.path();
    fs::copy("../apps/hello/app.contract", dir.join("app.contract")).unwrap();
    let launch = request(dir, "--bundle-id org.example.hello");
    assert!(runs_template(&launch).unwrap());
    fs::write(
        dir.join("app.json"),
        r#"{"app":{"id":"unqualified","name":"Hello"}}"#,
    )
    .unwrap();
    assert!(runs_template(&launch)
        .unwrap_err()
        .to_string()
        .contains("/app/id"));
}

#[test]
fn an_older_deployment_target_uses_a_per_app_link() {
    let (app, _) = fixture();
    edit(
        app.path(),
        "app.json",
        r#""start_url""#,
        r#""host":{"ios":{"minimumOS":"16.0"}},"start_url""#,
    );
    assert!(!runs_template(&request(app.path(), "")).unwrap());
}

#[cfg(target_os = "macos")]
#[test]
fn a_phone_launch_refuses_multiple_windows_and_widget_extensions() {
    let (app, _) = fixture();
    let dir = app.path();
    edit(
        dir,
        "app.contract",
        "modal Sheet",
        "modal Sheet window=reuse",
    );
    let refusal = refused_launch(dir);
    assert!(refusal.contains("one window"), "{refusal}");
    edit(dir, "app.contract", " window=reuse", "");
    fs::create_dir(dir.join("Widgets")).unwrap();
    fs::write(dir.join("Widgets/Card.swift"), "import WidgetKit").unwrap();
    edit(
        dir,
        "app.json",
        r#""start_url""#,
        r#""host":{"ios":{"widgetBundle":"Widgets"}},"start_url""#,
    );
    let refusal = refused_launch(dir);
    assert!(
        refusal.contains("embeds") && refusal.contains(".appex"),
        "{refusal}"
    );
}
