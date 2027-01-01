use super::*;

#[test]
#[ignore = "launches a release with an off-main engine on a Simulator"]
fn worker_checks_update_kinds() {
    if std::env::var("EXACT_APPLE_WORKER").as_deref() == Ok("1") {
        check_update_kinds(false);
    } else {
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "kinds::worker_checks_update_kinds",
                "--ignored",
                "--nocapture",
            ])
            .env("EXACT_APPLE_WORKER", "1")
            .status()
            .unwrap();
        assert!(status.success());
    }
}

#[test]
#[ignore = "launches a standalone canvas release on a Simulator"]
fn canvas_checks_update_kinds() {
    check_update_kinds(true);
}

#[test]
#[ignore = "launches a shared switch catalogue with signed updates on a Simulator"]
fn switch_checks_updates_off_main() {
    switch_update(false);
}

#[test]
#[ignore = "launches a shared switch catalogue with signed updates on a Simulator"]
fn shared_catalogue_checks_update_kinds() {
    switch_update(true);
}

fn switch_update(add_input: bool) {
    let dir = tempfile::tempdir().unwrap();
    let installed = r#"component App:
  view:
    column margin-top=24:
      text "Embedded"
      input type="checkbox" switch aria-label="On"
"#;
    let good = installed.replace("Embedded", "Updated");
    let bad = good.replace("margin-top=24", r#"margin-top="-33.333%""#);
    let (name, bad, reason) = if add_input {
        (
            "switch-input",
            format!("{good}      input aria-label=\"Name\"\n"),
            "node.TextInput",
        )
    } else {
        ("switch-updates", bad, "margin-top")
    };
    let app = install(
        dir.path(),
        name,
        installed,
        [(&bad, None), (&good, None)],
        "exact_uikit_switch_metrics",
        ProductKind::Switch,
    );
    check_release(app, reason);
}

#[test]
#[ignore = "launches a world with signed updates on a Simulator"]
fn world_checks_update_kinds() {
    let dir = tempfile::tempdir().unwrap();
    let installed = r#"component App:
  view:
    column:
      text "Embedded"
      canvas surface=world() width=100 height=100
"#;
    let good = installed.replace("Embedded", "Updated");
    let bad = format!("{installed}      input aria-label=\"Name\"\n");
    let app = install(
        dir.path(),
        "world-updates",
        installed,
        [(&bad, None), (&good, None)],
        "exact_apple_check_update",
        ProductKind::World,
    );
    check_release(app, "node.TextInput");
}

fn check_update_kinds(canvas: bool) {
    let dir = tempfile::tempdir().unwrap();
    let (name, extra, entry) = if canvas {
        let fixture = exact_apple_tool::root().join("apple/tool/tests/canvas/resident");
        std::os::unix::fs::symlink(fixture.join("data"), dir.path().join("data")).unwrap();
        (
            "canvas-updates",
            r##"canvas surface=rectangle(36, "#d02020") width=100 height=32"##,
            "exact_host_canvas_session",
        )
    } else {
        (
            "worker-updates",
            r#"button "More" appearance="auto" -exact-control-size="regular" press=more"#,
            "exact_worker_create_styled_ctx_inputs",
        )
    };
    let page = |label: &str, field: &str| {
        format!(
            r#"component App:
  state count = 1
  action more:
    count = 2
  view:
    column:
      text (count == 1 ? "{label}" : "Pressed") font-size=20
      {extra}
{field}"#
        )
    };
    let bad = page("Unsupported", "      input aria-label=\"Name\"\n");
    let good = page("Updated", "");
    let installed = page("Embedded", "");
    let app = install(
        dir.path(),
        name,
        &installed,
        [(&bad, None), (&good, None)],
        entry,
        if canvas {
            ProductKind::Canvas
        } else {
            ProductKind::Core
        },
    );
    check_release(app, "node.TextInput");
}

fn check_release((mut journey, origin, [bad, good]): (Journey, Origin, [Release; 2]), kind: &str) {
    let scripted = journey.app.bundle.join("app.ibc").is_file();
    let launch = |journey: &mut Journey, label: &str| {
        if scripted {
            journey.launch_with(&["--main-stall-probe", label])
        } else {
            journey.launch()
        }
    };
    origin.serve(bad.json());
    let first = launch(&mut journey, "Embedded");
    first.screen("Embedded");
    let check = |journey: &Journey, launch: &Launch| {
        let refusal = journey.logged(launch, "refused the update");
        assert!(refusal.contains(kind), "{refusal}");
    };
    if scripted {
        journey.until("sequence 2 staged", 30, |r| sequence(&r["a"]) == Some(2));
    } else {
        journey.refused(1, None);
        check(&journey, &first);
    }
    journey.stop(&first);
    origin.serve(good.json());
    let kept = launch(&mut journey, "Embedded");
    if scripted {
        check(&journey, &kept);
    }
    kept.screen("Embedded");
    journey.until("sequence 3 staged", 30, |r| sequence(&r["a"]) == Some(3));
    let violations = journey.logged(&kept, "off the main thread");
    assert!(!violations.contains("UIKit:Assert"), "{violations}");
    journey.stop(&kept);
    origin.serve(Vec::new());
    let updated = launch(&mut journey, "Updated");
    updated.screen("Updated");
    journey.stop(&updated);
}

#[test]
#[ignore = "launches a release with a header search field and swipe actions on a Simulator"]
fn a_search_toggle_cannot_report_a_swipe() {
    let dir = tempfile::tempdir().unwrap();
    let installed = include_str!("search.contract");
    let bad = installed
        .replace("delete=go", "delete=go toggle=changed")
        .replace("Embedded", "Unsupported");
    let good = installed.replace("Embedded", "Updated");
    let app = install(
        dir.path(),
        "search-updates",
        installed,
        [(&bad, None), (&good, None)],
        "exact_delivery_is_staged",
        ProductKind::Core,
    );
    check_release(app, "handlers.swipe-toggle");
}

enum ProductKind {
    Core,
    Canvas,
    World,
    Switch,
}

fn install<const N: usize>(
    dir: &Path,
    name: &str,
    installed: &str,
    updates: [(&str, Option<&[u8]>); N],
    entry: &str,
    product: ProductKind,
) -> (Journey, Origin, [Release; N]) {
    install_with(dir, name, installed, updates, entry, product, |_, _| {})
}

fn install_with<const N: usize>(
    dir: &Path,
    name: &str,
    installed: &str,
    updates: [(&str, Option<&[u8]>); N],
    entry: &str,
    product: ProductKind,
    edit: impl Fn(u64, &mut [u8]),
) -> (Journey, Origin, [Release; N]) {
    let base = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        - 120;
    let keys = Keys::new();
    let mut app = json!({
        "app": {"id": "org.example.updates", "name": "Updates"},
        "host": {"ios": {"minimumOS": "26.0"}},
    });
    match product {
        ProductKind::World => app["worlds"] = json!({"world":"exact-game-vector-swarm"}),
        ProductKind::Switch => {}
        ProductKind::Core | ProductKind::Canvas => {
            app["host"]["ios"]["updates"] = json!({"expressions":"any"});
        }
    }
    fs::write(dir.join("app.json"), app.to_string()).unwrap();
    let source = dir.join("app.contract");
    let mut seq = 1;
    let mut blobs = BTreeMap::new();
    let releases = updates.map(|(text, script)| {
        seq += 1;
        fs::write(&source, text).unwrap();
        let candidate = contract::compile_path(&source).unwrap();
        let world = matches!(product, ProductKind::World).then(|| {
            build::world_table_name(exact_delivery::IOS_WORLDS, &candidate, "world").unwrap()
        });
        let mut plan = candidate.encode();
        edit(seq, &mut plan);
        let extra = script.map(|bytes| {
            blobs.insert(encode_hex(sha256(bytes)), bytes.to_vec());
            ("app.ibc", bytes)
        });
        let capabilities = world.as_deref().into_iter().collect::<Vec<_>>();
        let release = keys.release_of(seq, base + 10 * seq, &plan, &capabilities, extra);
        let (digest, bytes) = release.blob.clone();
        blobs.insert(digest, bytes);
        release
    });
    let origin = Origin::start(blobs);
    write_bootstrap(
        dir,
        &keys.root(base),
        &format!("http://127.0.0.1:{}/metadata.json", origin.port),
        base,
    );
    fs::write(&source, installed).unwrap();
    let core = matches!(product, ProductKind::Core | ProductKind::World);
    let app = build::build_path(OPTIONS, name, &source, core).unwrap();
    assert!(
        !link::live(&link::link_map(&app), entry).is_empty(),
        "missing {entry}"
    );
    let device = Simulator::fresh_named(name).unwrap();
    device.install(&app).unwrap();
    let journey = Journey {
        device,
        app,
        evidence: dir.to_owned(),
        launches: 0,
    };
    (journey, origin, releases)
}

#[path = "../support/ui.rs"]
mod ui;

#[test]
#[ignore = "swipes a row in a signed update on a Simulator"]
fn an_update_can_add_a_row_toggle_when_another_row_reports_swipes() {
    let dir = tempfile::tempdir().unwrap();
    let source = include_str!("../gestures/swipe-state/app.contract");
    let installed = source.replace("toggle=changed(item)", "");
    let next = source.replace("state log = \"log\"", "state log = \"Updated\"");
    let (mut journey, origin, [update]) = install(
        dir.path(),
        "swipe-updates",
        &installed,
        [(&next, None)],
        "exact_delivery_is_staged",
        ProductKind::Core,
    );
    origin.serve(update.json());
    let first = journey.launch();
    first.screen("log");
    journey.until("sequence 2 staged", 30, |r| sequence(&r["a"]) == Some(2));
    journey.stop(&first);
    origin.serve(Vec::new());
    let observer = include_str!("../gestures/Drags.swift")
        .replace("PRODUCT_IDENTIFIER", &journey.app.identifier)
        .replace(
            "var expected: [String: [String]] = [:]",
            "XCTAssertEqual(log.label, \"Updated\")\n    var expected: [String: [String]] = [:]",
        );
    ui::run_xctest(&journey.device, "testSwipeState", &observer).unwrap();
}

#[test]
#[ignore = "runs signed TypeScript updates on a Simulator"]
fn a_script_cannot_add_an_unlisted_keychain_store() {
    use exact_js_ibex_compile::{compile_bundle, compile_module, BundleInput};
    let dir = tempfile::tempdir().unwrap();
    let page = "component App:\n  resource title = label() as shape string else empty()\n  view:\n    text title\n";
    fs::write(
        dir.path().join("app.ts"),
        "export function label(): string { return 'Embedded' }",
    )
    .unwrap();
    let source = r#"import { read } from "exact:secrets"
async function label() { return await read("example") }
export { label };"#;
    let range = source.find("export {").unwrap()..source.len();
    let bindings = [("label".to_string(), "label".to_string())];
    let input = BundleInput::admit(source, range.clone(), &bindings)
        .unwrap()
        .with_secrets();
    let kept = compile_bundle("app.mjs", &input, Some(range))
        .unwrap()
        .with_secret_grants(&["secret.keep example".into()]);
    let good = compile_module("app.ts", "export function label() { return 'Updated' }").unwrap();
    let app = install(
        dir.path(),
        "script-updates",
        page,
        [(page, Some(&kept.bytes)), (page, Some(&good.bytes))],
        "exact_ibex_update_loads",
        ProductKind::Core,
    );
    check_release(app, "exact:secrets");
}

fn label_top(launch: &Launch, text: &str) -> f64 {
    let session = &launch.tree["sessions"][0];
    let label = session["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["text"] == text)
        .unwrap();
    eprintln!(
        "content area {}, label {}",
        launch.tree["contentArea"], label["sceneFrame"]
    );
    label["sceneFrame"][1].as_f64().unwrap()
}

#[test]
#[ignore = "launches a signed safe-area update on a Simulator"]
fn a_release_reads_the_first_safe_area_padding_on_the_first_launch() {
    let dir = tempfile::tempdir().unwrap();
    let installed = r#"component App:
  state count = 1
  view:
    column padding-top=24:
      text (count == 1 ? "Today" : "Away")
"#;
    let next = installed
        .replace("count == 1", "count > 0 && count < 3")
        .replace("24", r#""env(safe-area-inset-top)""#);
    let calc = next.replace("env(safe-area-inset-top)", "calc(33.333% + 8px)");
    let overflow = next
        .replace("padding-top", "margin-top")
        .replace("env(safe-area-inset-top)", "-33.333%");
    let (mut journey, origin, [damaged, unlinked, outside, good]) = install_with(
        dir.path(),
        "f3-update-lengths",
        installed,
        [
            (&next, None),
            (&calc, None),
            (&overflow, None),
            (&next, None),
        ],
        "exact_delivery_is_staged",
        ProductKind::Core,
        |sequence, plan| {
            if sequence == 2 {
                let name = b"safe-area-inset-top";
                let at = plan.windows(name.len()).position(|w| w == name).unwrap();
                plan[at + name.len() - 1] = b'x';
            }
        },
    );
    for (count, release, property) in [
        (1, damaged, "padding-top"),
        (2, unlinked, "padding-top"),
        (3, outside, "margin-top"),
    ] {
        origin.serve(release.json());
        let running = journey.launch();
        assert_eq!(label_top(&running, "Today"), 24.);
        journey.refused(count, None);
        let refusal = journey.logged(&running, "refused the update");
        eprintln!("{refusal}");
        assert!(
            refusal.contains(&format!("View element 0, {property} at offset")),
            "{refusal}"
        );
        if count == 1 {
            assert!(refusal.contains("style.value-unlinked"), "{refusal}");
        }
        journey.stop(&running);
    }
    origin.serve(good.json());
    let kept = journey.launch();
    assert_eq!(label_top(&kept, "Today"), 24.);
    journey.until("sequence 5 staged", 30, |r| sequence(&r["a"]) == Some(5));
    journey.stop(&kept);

    origin.serve(Vec::new());
    let updated = journey.launch();
    // The default viewport already starts below the safe area.
    assert!(updated.tree["contentArea"][1].as_f64().unwrap() > 0.);
    assert_eq!(label_top(&updated, "Today"), 0.);
    assert_eq!(sequence(&journey.record()["a"]), Some(5));
    journey.stop(&updated);
}

#[test]
#[ignore = "checks a signed scroll update on a Simulator"]
fn a_covering_scroll_credits_updated_padding_once() {
    let dir = tempfile::tempdir().unwrap();
    let installed = r##"component App:
  view:
    scroll height=430 viewport-fit="cover" -exact-scroll-inset-adjustment="always" padding-top=24:
      box width=100 height=20 background-color="#ff0000"
      text "Embedded"
      box height=900
"##;
    let next = installed
        .replace("24", r#""env(safe-area-inset-top)""#)
        .replace("Embedded", "Updated");
    let (mut journey, origin, [update]) = install(
        dir.path(),
        "f3-update-lengths-scroll",
        installed,
        [(&next, None)],
        "exact_delivery_is_staged",
        ProductKind::Core,
    );
    origin.serve(update.json());
    let first = journey.launch();
    let marker_height = 20.;
    assert_eq!(label_top(&first, "Embedded"), 24. + marker_height);
    journey.until("sequence 2 staged", 30, |r| sequence(&r["a"]) == Some(2));
    journey.stop(&first);

    origin.serve(Vec::new());
    let updated = journey.launch();
    let top = updated.tree["contentArea"][1].as_f64().unwrap();
    let scale = updated.tree["scale"].as_f64().unwrap();
    assert!(top > 0.);
    assert_eq!(label_top(&updated, "Updated"), top + marker_height);
    // The scene frame omits UIKit's scroll adjustment. Measure the painted edge.
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let bands = drawn(&journey.device, "delivery-scroll.png");
        if bands.first() == Some(&((top * scale).round() as usize, RED)) {
            eprintln!("top inset {top} pt at {scale}x, painted bands {bands:?}");
            break;
        }
        assert!(
            Instant::now() < until,
            "top inset {top} pt at {scale}x, painted bands {bands:?}"
        );
        thread::sleep(Duration::from_millis(100));
    }
    journey.stop(&updated);
}
