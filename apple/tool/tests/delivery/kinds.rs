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
    origin.serve(bad.json());
    let first = journey.launch();
    first.screen("Embedded");
    journey.refused(1, None);
    let refusal = journey.logged(&first, "refused the update");
    assert!(refusal.contains(kind), "{refusal}");
    journey.stop(&first);
    origin.serve(good.json());
    let kept = journey.launch();
    kept.screen("Embedded");
    journey.until("sequence 3 staged", 30, |r| sequence(&r["a"]) == Some(3));
    let violations = journey.logged(&kept, "off the main thread");
    assert!(!violations.contains("UIKit:Assert"), "{violations}");
    journey.stop(&kept);
    origin.serve(Vec::new());
    let updated = journey.launch();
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
    let device = Simulator::fresh_for_automation(name).unwrap();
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
fn a_script_must_supply_the_staged_sources_and_use_only_installed_services() {
    use exact_js_ibex_compile::{compile_bundle, compile_module, BundleInput};
    let dir = tempfile::tempdir().unwrap();
    let page = "component App:\n  resource title = label() as shape string else empty()\n  view:\n    text title\n";
    // The app links the transport. Neither staging nor the first launch sends the request.
    let installed = page.replace(
        "  view:",
        "  mutation reply as shape string\n  action refresh:\n    send reply = request()\n  view:",
    );
    fs::write(
        dir.path().join("app.ts"),
        r#"import { fetch } from "exact:http"
export const grants = "net.fetch https://api.example.test"
export function label(): string { return 'Embedded' }
export function request(): string { return fetch("https://api.example.test") }"#,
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
    let staged = page.replace("label()", "heading()");
    let source = r#"import { fetch } from "exact:http"
function heading() { return 'Updated' }
function request() { return fetch("https://api.example.test") }
export { heading, request };"#;
    let range = source.find("export {").unwrap()..source.len();
    let bindings = ["heading", "request"].map(|name| (name.to_owned(), name.to_owned()));
    let input = BundleInput::admit(source, range.clone(), &bindings)
        .unwrap()
        .with_http();
    let good = compile_bundle("app.mjs", &input, Some(range))
        .unwrap()
        .with_fetch_grants(&["net.fetch https://api.example.test".into()]);
    let other = compile_module("app.ts", "export function label() { return 'Wrong' }").unwrap();
    let plain = |text| format!("component App:\n  view:\n    text \"{text}\"\n");
    let (bare, last) = (plain("Bare"), plain("Last"));
    let (mut journey, origin, [wrong, secrets, bare, good, last]) = install(
        dir.path(),
        "f3-update-check-behaviour",
        &installed,
        [
            (&staged, Some(&other.bytes)),
            (page, Some(&kept.bytes)),
            (&bare, None),
            (&staged, Some(&good.bytes)),
            (&last, Some(&other.bytes)),
        ],
        "exact_ibex_update_loads",
        ProductKind::Core,
    );
    let record = journey.app.bundle.with_file_name("linked-expressions.json");
    let record: Value = serde_json::from_slice(&fs::read(record).unwrap()).unwrap();
    assert_eq!(record["reads_script"], true);
    assert_eq!(record["app_http"], true);
    let launch =
        |journey: &mut Journey, label: &str| journey.launch_with(&["--main-stall-probe", label]);
    for (count, release, reason) in [(1, wrong, "heading"), (2, secrets, "exact:secrets")] {
        origin.serve(release.json());
        let running = launch(&mut journey, "Embedded");
        running.screen("Embedded");
        journey.refused(count, None);
        let refusal = journey.logged(&running, "refused the update");
        assert!(refusal.contains(reason), "{refusal}");
        journey.stop(&running);
    }
    // The installed app opens the file even when the plan has no call left.
    origin.serve(bare.json());
    let running = launch(&mut journey, "Embedded");
    running.screen("Embedded");
    journey.refused(3, None);
    journey.stop(&running);
    origin.serve(good.json());
    let kept = launch(&mut journey, "Embedded");
    kept.screen("Embedded");
    journey.until("sequence 5 staged", 30, |r| sequence(&r["a"]) == Some(5));
    journey.stop(&kept);
    origin.serve(last.json());
    let updated = launch(&mut journey, "Updated");
    updated.screen("Updated");
    journey.until("sequence 6 staged", 30, |r| sequence(&r["a"]) == Some(6));
    journey.stop(&updated);
    origin.serve(Vec::new());
    let updated = launch(&mut journey, "Last");
    updated.screen("Last");
    journey.stop(&updated);
}

fn label_top(launch: &Launch, text: &str) -> f64 {
    let session = &launch.tree["sessions"][0];
    let label = session["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["text"] == text)
        .unwrap();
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
    let position = next.replace(
        r#"padding-top="env(safe-area-inset-top)""#,
        r#"position=(count == 1 ? "absolute" : "relative")"#,
    );
    let (mut journey, origin, [damaged, unlinked, outside, moved, good]) = install_with(
        dir.path(),
        "f3-update-check-behaviour-inset",
        installed,
        [
            (&next, None),
            (&calc, None),
            (&overflow, None),
            (&position, None),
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
        (4, moved, "position"),
    ] {
        origin.serve(release.json());
        let running = journey.launch();
        assert_eq!(label_top(&running, "Today"), 24.);
        journey.refused(count, None);
        let refusal = journey.logged(&running, "refused the update");
        assert!(
            refusal.contains(&format!(
                "The installed app cannot read View element 0, {property} at offset 24."
            )),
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
    journey.until("sequence 6 staged", 30, |r| sequence(&r["a"]) == Some(6));
    journey.stop(&kept);

    origin.serve(Vec::new());
    let updated = journey.launch();
    // The default viewport already starts below the safe area.
    assert!(updated.tree["contentArea"][1].as_f64().unwrap() > 0.);
    assert_eq!(label_top(&updated, "Today"), 0.);
    assert_eq!(sequence(&journey.record()["a"]), Some(6));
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
        "f3-update-check-behaviour-scroll",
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

#[test]
#[ignore = "runs signed display updates on a Simulator"]
fn moving_display_to_text_needs_the_scope_reader() {
    let dir = tempfile::tempdir().unwrap();
    let installed = r#"component App:
  state shown = true
  view:
    view display=(shown ? "block" : "none"):
      text "Embedded"
"#;
    let changed = r#"component App:
  state shown = true
  view:
    view:
      text "Updated" display=(shown ? "block" : "none")
"#;
    let good = installed.replace("Embedded", "Updated");
    let app = install(
        dir.path(),
        "f3-update-check-behaviour-display",
        installed,
        [(changed, None), (&good, None)],
        "exact_apple_check_update",
        ProductKind::Core,
    );
    check_release(
        app,
        "The installed app cannot read Text element 1, display at offset 11.",
    );
}

#[test]
#[ignore = "runs signed account updates on a Simulator"]
fn an_account_update_checks_the_exports_of_its_collection() {
    account_updates(true);
}

#[test]
#[ignore = "runs signed account updates on a Simulator"]
fn an_account_without_a_script_requires_its_drawings_before_selection() {
    account_updates(false);
}

fn account_updates(script: bool) {
    let dir = tempfile::tempdir().unwrap();
    let fixture = exact_apple_tool::root().join("contract/tests/fixtures/account");
    let mut manifest: Value =
        serde_json::from_slice(&fs::read(fixture.join("app.json")).unwrap()).unwrap();
    if script {
        manifest["host"]["ios"]["updates"]["expressions"] = json!("any");
    }
    fs::write(dir.path().join("app.json"), manifest.to_string()).unwrap();
    let source = dir.path().join("app.contract");
    let page = fs::read_to_string(fixture.join("app.contract")).unwrap();
    let installed = if script {
        page.replace(
            "  resource account =",
            "  resource title = label() as shape string else empty()\n  resource account =",
        )
        .replace("    column:", "    column:\n      text title")
    } else {
        page.replace(
            "    column:",
            r#"    column:
      svg width=20 height=20 viewBox="0 0 10 10":
        rect x=0 y=0 width=10 height=10 fill="red""#,
        )
    };
    let compile = |text: &str| {
        fs::write(&source, text).unwrap();
        let contract::PortCompiled::Collection(app) =
            contract::compile_path_ported_for_target(&source, "ios").unwrap()
        else {
            panic!("expected an account collection");
        };
        assert!(app.plan.account_partition().is_some());
        app
    };
    let good = installed.replace("label()", "heading()");
    let next = compile(&good);
    let unlinked = compile(&good.replace(
        "    column:",
        "    column:\n      input aria-label=\"Name\"",
    ));
    let tinted = compile(&good.replace(
        "    column:",
        "    column:\n      text \"Tint\" accent-color=\"red\" color=\"AccentColor\"",
    ));
    let numeric = compile(&good.replace(
        "    column:",
        "    column:\n      text \"123\" -exact-content-transition=\"numeric\"",
    ));
    let base = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        - 120;
    let keys = Keys::new();
    let mut blobs = BTreeMap::new();
    let [missing, unsupported, tint, digits, matching] = [2, 3, 4, 5, 6].map(|seq| {
        let (file, bytes) = if script {
            let function = if seq == 2 { "label" } else { "heading" };
            let module = format!("export function {function}() {{return 'Updated'}}");
            let bytes = exact_js_ibex_compile::compile_module("app.ts", &module)
                .unwrap()
                .bytes;
            ("app.ibc", bytes)
        } else {
            (
                "vectors.bin",
                exact_apple_stamp::vectors::bake(next.plan.plan()).unwrap(),
            )
        };
        let plan = if !script && seq == 2 {
            "hello.plan"
        } else {
            "origin.plan"
        };
        let candidate = match seq {
            3 => &unlinked,
            4 => &tinted,
            5 => &numeric,
            _ => &next,
        };
        let release = keys.release_named(
            seq,
            base + 10 * seq,
            (plan, &candidate.envelope),
            &[],
            Some((file, &bytes)),
        );
        blobs.insert(encode_hex(sha256(&bytes)), bytes);
        let (digest, bytes) = release.blob.clone();
        blobs.insert(digest, bytes);
        release
    });
    let origin = Origin::start(blobs);
    write_bootstrap(
        dir.path(),
        &keys.root(base),
        &format!("http://127.0.0.1:{}/metadata.json", origin.port),
        base,
    );
    fs::write(&source, installed).unwrap();
    if script {
        fs::write(
            dir.path().join("app.ts"),
            "export function label() { return 'Embedded' }",
        )
        .unwrap();
    }
    let name = if script {
        "f3-update-check-behaviour-account"
    } else {
        "f3-update-check-behaviour-drawings"
    };
    let app = build::build_path(OPTIONS, name, &source, false).unwrap();
    let path = app
        .bundle
        .with_file_name(build::delivery::EXPRESSION_RECORD);
    let record: build::delivery::BuildRecord =
        serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(record.plan_name(), "origin.plan");
    assert_eq!(record.reads_script, script);
    let plan = record.decode_update(&next.envelope).unwrap();
    record.admit_update(&plan).unwrap();
    assert!(record.missing_kinds(&plan, None).unwrap().is_empty());
    assert!(record
        .missing_kinds(unlinked.plan.plan(), None)
        .unwrap()
        .iter()
        .any(|k| k == "node.TextInput"));
    let device = Simulator::fresh_for_automation(name).unwrap();
    device.install(&app).unwrap();
    let mut journey = Journey {
        device,
        app,
        evidence: dir.path().to_owned(),
        launches: 0,
    };
    // Account views publish their first pixel to the store without writing a tree.
    if !script {
        // The installed vector capability requires its file before a download.
        // With the drawings present, only the stage check requires origin.plan.
        let bare = keys.release_named(1, base + 10, ("origin.plan", &next.envelope), &[], None);
        origin.serve(bare.json());
        let pid = journey.start(&[], &[]);
        let record = journey.until("vector manifest checked", 30, |r| r["tv"] == 1);
        assert_eq!(sequence(&record["a"]), None, "{record}");
        journey.stop_pid(pid);
        assert_eq!(origin.requests(), ["/metadata.json"]);
    }
    origin.serve(missing.json());
    let first = journey.start(&[], &[]);
    journey.refused(1, None);
    if script {
        let refusal = journey.logged_pid(first, "refused the update");
        assert!(refusal.contains("export `heading` not found"), "{refusal}");
    }
    journey.stop_pid(first);
    for (count, release, reason) in [
        (2, unsupported, "node.TextInput"),
        (3, tint, "archive.accent-roles"),
        (4, digits, "archive.numerals"),
    ] {
        origin.serve(release.json());
        let pid = journey.start(&[], &[]);
        journey.refused(count, None);
        let refusal = journey.logged_pid(pid, "refused the update");
        assert!(refusal.contains(reason), "{refusal}");
        journey.stop_pid(pid);
    }
    origin.serve(matching.json());
    let second = journey.start(&[], &[]);
    journey.until("account update selected", 30, |r| {
        sequence(&r["a"]) == Some(6)
    });
    journey.stop_pid(second);
    origin.serve(Vec::new());
    let last = journey.start(&[], &[]);
    journey.until("account update healthy", 60, |r| {
        sequence(&r["a"]) == Some(6) && blessed(r)
    });
    journey.stop_pid(last);
}
