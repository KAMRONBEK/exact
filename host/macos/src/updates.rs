//! The delegate pins one generation for all windows, including the embedded fallback.

use exact_apple_tool::build::{delivery, world_table_name};
use exact_apple_tool::swift_sources;

/// Selection flags that shape the build or the window, not what a plan can call. `styled_measure`
/// follows the archive choice that the core flags already name. A native store or data actor
/// stays in the list: it changes which provider answers a call. A flag that only corrects AppKit
/// is left out too: an installed app without it runs the update as before.
const BUILD_ONLY: &str =
    "core.development core.debug_info styled_measure keep_running ideal_window_size auto_hide_toolbar hidden_title hide_buttons window_background accessory automatic_activation launch workspace menu_titles menu_languages menu_language_choice first_click bare_field password_field link_titles";

/// The final selection's features that a delivered plan can need, the engine's native tables,
/// which the core link emits only for a build with native hints, and the files that the plan's
/// numbers point into: drawings come from the release, the font table, the route settings and the
/// worlds of canvases have to be the installed ones.
pub(crate) fn host_features(
    selected: &super::SelectedPlan,
    plan: &exact_plan::Plan,
) -> Vec<String> {
    use exact_core_plan::native_tables::selection_for_native as tables;
    let linked = selected
        .capabilities()
        .into_iter()
        .filter(|name| !BUILD_ONLY.split(' ').any(|flag| flag == *name));
    let tables = selected
        .native_hints
        .then(|| tables(plan, selected.scene_admission));
    let bits = (0..8).filter(|bit| tables.unwrap_or(0) & (1 << bit) != 0);
    let vectors = exact_apple_stamp::vectors::needed(plan).then(|| "vectors-file".to_owned());
    let fonts = selected
        .custom_fonts
        .then(|| exact_core_link::serialize_custom_font_stacks(plan));
    let fonts = fonts.flatten();
    let routes = numbered_settings(selected);
    let routes = delivery::table_name("routes#", &routes);
    let worlds = selected
        .worlds
        .then(|| world_table_name("worlds:", plan, &selected.default_world));
    linked
        .map(str::to_owned)
        .chain(bits.map(|bit| format!("tables.{bit}")))
        .chain(vectors)
        .chain(fonts.map(|table| delivery::font_table(&table)))
        .chain(routes)
        .chain(
            selected
                .workspace_save
                .as_deref()
                .and_then(|binding| delivery::table_name("workspaceSave#", binding)),
        )
        .chain(worlds.flatten())
        .chain(
            selected
                .header_origins
                .iter()
                .filter(|_| selected.archive_plan.origin_requests)
                .map(|(name, origin)| {
                    delivery::table_name("header#", &format!("{name} {origin}")).unwrap()
                }),
        )
        .collect()
}

/// The settings that the build writes into the app by route number, one a line. An update cannot
/// change them.
fn numbered_settings(selected: &super::SelectedPlan) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for pref in &selected.split_preferences {
        let _ = writeln!(out, "pane {pref:?}");
    }
    out.push_str(&selected.inspector_widths);
    for split in &selected.route_dividers {
        let _ = writeln!(out, "split {split:?}");
    }
    for height in &selected.route_heights {
        let _ = writeln!(out, "height {height:?}");
    }
    for width in &selected.form_widths {
        let _ = writeln!(out, "width {width:?}");
    }
    out
}

/// A release links only its own product kinds. A fixed evaluator also requires
/// each step body, including its operands. Repeated uses need one entry.
fn evaluator_features(
    selected: &super::SelectedPlan,
    plan: &exact_plan::Plan,
    update: bool,
) -> Result<Vec<String>, String> {
    use sha2::{Digest, Sha256};

    let (links, host) = contract::target_links("macos", plan);
    let used = if update {
        links.admit_update::<true, { u32::MAX }>(host, plan)?
    } else {
        links.admit_on(host, plan, |_, _| {})?
    }
    .used;
    let mut names: Vec<_> = exact_core_plan::kinds(plan, &used)
        .into_iter()
        .map(|kind| format!("kind.{kind}"))
        .collect();
    if selected.archive_plan.any_expression {
        if update {
            let mut required = std::collections::BTreeSet::new();
            plan.each_code(&mut |row| {
                required.extend(delivery::expression_instructions(&plan.code_at(row)));
            });
            for name in required {
                names.push(name.ok_or("unknown instruction in Mac update")?);
            }
        } else {
            names.extend(exact_core_link::Reach::instructions(plan));
        }
    } else if exact_core_plan::needs_session(plan, &used, links.opcodes) {
        let mut bodies = std::collections::BTreeSet::new();
        plan.each_step_body(&mut |row| {
            if row.len != 0 {
                bodies.insert(plan.code_at(row));
            }
        });
        // Keep the body list below half the 32 KiB bootstrap budget. A large
        // evaluator must keep its whole set, including bodies it stops using.
        if bodies.len() > 128 {
            let mut set = Sha256::new();
            for body in bodies {
                set.update(Sha256::digest(body));
            }
            names.push(format!("expressions#{:x}", set.finalize()));
        } else {
            names.extend(
                bodies
                    .into_iter()
                    .map(|body| format!("expression#{:x}", Sha256::digest(body))),
            );
        }
    }
    Ok(names)
}

/// Adds the final selection to the bundled `delivery.json`.
pub(crate) fn record_host(
    bootstrap: Option<Vec<u8>>,
    selected: &super::SelectedPlan,
    bundle: &std::path::Path,
    (plan, bytes): (&exact_plan::Plan, &[u8]),
    vectors: &[u8],
    update: bool,
    app_code_digest: Option<&str>,
) -> Result<Option<Vec<u8>>, String> {
    let Some(json) = bootstrap else {
        return Ok(None);
    };
    let mut linked = host_features(selected, plan);
    linked.extend(evaluator_features(selected, plan, update)?);
    if let Some(digest) = app_code_digest {
        linked.push(format!("app-code#{digest}"));
    }
    let names = linked.iter().map(String::as_str);
    delivery::record_mac_host(&json, names, bundle, (plan, bytes), vectors)
        .map(Some)
        .map_err(|e| format!("record Mac host features: {e:?}"))
}

pub(super) fn emit_workspace_check(
    selected: &super::SelectedPlan,
    delivery: bool,
    header: &mut String,
    swift: &mut String,
) {
    use std::fmt::Write;
    if let Some(binding) = &selected.workspace_save {
        writeln!(
            swift,
            "let macSaveBinding: [UInt8] = {:?}",
            binding.as_bytes()
        )
        .unwrap();
    }
    if !delivery {
        return;
    }
    if selected.origin {
        if selected.archive_plan.ibex_carrier {
            header.push_str("bool exact_ibex_update_loads(const uint8_t *, size_t, const uint8_t *, size_t, const uint8_t *, size_t, uint8_t *, size_t);\n");
            swift.push_str(include_str!(
                "../../../apple/delivery/swift/ScriptCheck.swift"
            ));
        }
        header.push_str(
            "bool exact_origin_check_update(const uint8_t *, size_t, const uint8_t *, size_t);\n",
        );
        swift.push_str(include_str!(
            "../../../apple/delivery/swift/StageCheck.swift"
        ));
        swift.push_str(
            r#"
func deliveryStageRefusal(_ plan: Data) -> String? { deliverySessionRefusal(plan) }
func deliverySessionRefusal(_ plan: Data) -> String? {
  guard let url = Bundle.main.url(forResource: "origin", withExtension: "plan"),
    let installed = try? Data(contentsOf: url, options: .mappedIfSafe)
  else { return "Cannot read the installed origin.plan." }
  let accepted = installed.withUnsafeBytes { old in
    plan.withUnsafeBytes { new in
      exact_origin_check_update(old.bindMemory(to: UInt8.self).baseAddress, old.count,
                                new.bindMemory(to: UInt8.self).baseAddress, new.count)
    }
  }
  return accepted ? nil : "The update must keep the installed collection layout and links."
}
"#,
        );
        return;
    }
    header.push_str("size_t exact_apple_check_update(const uint8_t *, size_t, const uint8_t *, size_t, uint8_t *, size_t);\n");
    swift.push_str(include_str!(
        "../../../apple/delivery/swift/StageCheck.swift"
    ));
    swift.push_str(
        r#"func deliveryStageRefusal(_ plan: Data) -> String? { deliverySessionRefusal(plan) }
func deliverySessionRefusal(_ plan: Data) -> String? {
  var message = [UInt8](repeating: 0, count: 1024)
  guard let count = withDecodedPlanBytes(plan, { bytes in
    exact_apple_check_update(bytes.baseAddress, bytes.count, nil, 0, &message, message.count)
  }) else { return "Cannot read the update plan." }
  if count != 0 { return String(decoding: message.prefix(count), as: UTF8.self) }
"#,
    );
    if selected.workspace_save.is_some() {
        header.push_str(
            "bool exact_mac_save_matches(const uint8_t *, size_t, const uint8_t *, size_t);\n",
        );
        swift.push_str(r#"  let valid = withDecodedPlanBytes(plan) { bytes in
    exact_mac_save_matches(bytes.baseAddress, bytes.count, macSaveBinding, macSaveBinding.count)
  }
  guard valid == true else { return "Keep the installed workspace Save button, write and unsaved indicator." }
"#);
    }
    swift_sources!(swift; selected.archive_plan.mac_table => ["  return macTableRefusal(plan)\n}\n"]
            else "  return nil\n}\n");
    if selected.archive_plan.mac_table {
        writeln!(
            swift,
            "private let macTableActivation = {}\nprivate let macTableTypeSelect = {}",
            selected.workspace_activation, selected.archive_plan.mac_type_select
        )
        .unwrap();
        header.push_str(
            "bool exact_mac_table_matches(const uint8_t *, size_t, const uint8_t *, size_t, bool, bool);\n",
        );
        swift.push_str(r#"
private func macTableRefusal(_ plan: Data) -> String? {
  guard let json = Bundle.main.object(forInfoDictionaryKey: "ExactWorkspace") as? String,
    let options = try? JSONDecoder().decode(MacWorkspace.Options.self, from: Data(json.utf8))
  else { return "Missing workspace settings" }
  var ids = ([options.rows] + macTableIDs).joined(separator: "\0")
  let matches = withDecodedPlanBytes(plan) { bytes in
    ids.withUTF8 {
      exact_mac_table_matches(bytes.baseAddress, bytes.count, $0.baseAddress, $0.count,
                              macTableActivation, macTableTypeSelect)
    }
  }
  return matches == true ? nil : "The update must match the installed workspace table columns and row actions"
}
"#);
    }
}

/// Reads the drawings of the plan that runs: the release's, or the bundled ones of the embedded
/// plan. Views and menus ask for it, so it runs on the main thread.
fn emit_vectors(swift: &mut String, delivery: bool) {
    swift_sources! { swift;
        true => ["func macVectorData() -> Data {\n"];
        delivery => [r#"  let delivered = MainActor.assumeIsolated {
    (NSApp.delegate as? ExactMacAppDelegate).flatMap {
      DeliveryHost.planFile("vectors.bin", attachedTo: $0)
    }
  }
  if let delivered { return delivered }
"#];
        true => [r#"  return Bundle.main.url(forResource: "vectors", withExtension: "bin")
    .flatMap { url in try? Data(contentsOf: url, options: .mappedIfSafe) } ?? Data()
}
"#];
        delivery => ["func deliveryPlanFiles(_: DeliveryHost) -> [String] { [\"vectors.bin\"] }\n"];
    }
}

pub(super) fn emit_checks(
    selected: &super::SelectedPlan,
    delivery: bool,
    header: &mut String,
    swift: &mut String,
) {
    if delivery && selected.release_pictures {
        swift.push_str(
            r#"
func macReleasePicture(_ name: String) -> (() throws -> (Data, CGFloat)?)? {
  MainActor.assumeIsolated {
    guard let app = NSApp.delegate as? ExactMacAppDelegate else { return nil }
    return DeliveryHost.attached(to: app)?.pictureReader(name)
  }
}
func releaseIcon(_: AnyObject, _ name: String) throws -> Data? {
  try macReleasePicture(name)?()?.0
}
"#,
        );
    }
    let relaunch = delivery && selected.archive_plan.mac_relaunch;
    crate::links_window::emit_window_records(selected, relaunch, header, swift);
    if relaunch {
        swift.push_str(include_str!("../swift/Relaunch.swift"));
        swift_sources!(swift; selected.multi_window => [r#"
@MainActor private func relaunchSettingsRoot(_ host: SessionView) -> String? {
  (host.window?.delegate as? MacWindowRegistry)?.settingsRoot(host.sessionId)
}
@MainActor private func reopenAuxiliary(_ app: ExactMacAppDelegate, _ saved: RelaunchWindow) -> ExactWindow? {
"#, if selected.origin { "" } else { "  guard let handle = app.appHandle else { return nil }\n" },
            r#"  let registry = app.windowRegistryStorage as? MacWindowRegistry ?? MacWindowRegistry()
  app.windowRegistryStorage = registry
  registry.appHandle = app.appHandle
  return registry.openAuxiliaryWindow(
    planData: app.planData, url: saved.settingsRoot ?? app.defaultStartURL,
    title: macAppName, size: saved.frame.size,
    targetId: saved.name.isEmpty ? nil : "exact:window:" + saved.name,
    reuse: false, epoch: "#, if selected.origin { "0" } else { "exact_app_auth_epoch(handle)" },
            r#", present: false, prepare: saved.prepare)
}
"#] else r#"
private func relaunchSettingsRoot(_: SessionView) -> String? { nil }
private func reopenAuxiliary(_: ExactMacAppDelegate, _: RelaunchWindow) -> ExactWindow? { nil }
"#);
    } else {
        swift.push_str(
            r#"
@inline(__always) func requestMacRelaunch(_: SessionView) {}
@inline(__always) func macQuitReply(_: ExactMacAppDelegate, _ reply: NSApplication.TerminateReply) -> NSApplication.TerminateReply { reply }
let macRestoringUpdate = false
@inline(__always) func reopenMacUpdate(_: ExactMacAppDelegate) -> Bool { false }
@inline(__always) func macRelaunchAfterQuit(_: ExactMacAppDelegate) -> (() -> Void)? { nil }
"#,
        );
    }
    if delivery
        && (selected.staged_update
            || selected.archive_plan.mac_delivery_check
            || selected.archive_plan.update_refusals)
    {
        selected
            .archive_plan
            .link_checks(selected.view_prefix(), header, swift);
        swift.push_str(
            r#"
extension SessionView {
  func refuse(_ message: String) { presentRefusal(message) }
}
@MainActor func observeMacUpdates(_ view: SessionView) {
  guard let app = NSApp.delegate as? ExactMacAppDelegate,
    let host = DeliveryHost.attached(to: app) else { return }
  DeliveryHost.attach(host, to: view)
  observeDeliveryChecks(view, host)
}
@MainActor func stopMacUpdates(_ view: SessionView) {
  DeliveryHost.attach(nil, to: view)
}
"#,
        );
    } else {
        swift.push_str(
            r#"
@inline(__always) func drainDeliveryChecks(_: SessionView) {}
@inline(__always) func observeMacUpdates(_: SessionView) {}
@inline(__always) func stopMacUpdates(_: SessionView) {}
"#,
        );
    }
}

pub(super) fn emit(
    swift: &mut String,
    delivery: bool,
    ibex: bool,
    framed: bool,
    vectors: bool,
    origin: bool,
) {
    if delivery {
        use std::fmt::Write;
        writeln!(
            swift,
            "private let deliveryStageFiles = (script: {ibex}, vectors: {vectors})"
        )
        .unwrap();
    }
    if vectors {
        emit_vectors(swift, delivery);
    }
    swift_sources! { swift;
        true => [crate::bundle_plan::reader(delivery || framed)];
        ibex => [r#"
private final class MacIbcSlot {}
private let ibcKey = unsafeBitCast(MacIbcSlot.self, to: UnsafeRawPointer.self)
extension ExactMacAppDelegate {
  var macDeliveryIbc: Data? { objc_getAssociatedObject(self, ibcKey) as? Data }
  func pinBytecode(_ bytes: Data) {
    objc_setAssociatedObject(self, ibcKey, bytes as NSData, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }
}
"#];
        origin && delivery => [r#"
private final class MacOriginSlot {}
private let originKey = unsafeBitCast(MacOriginSlot.self, to: UnsafeRawPointer.self)
@MainActor func macOriginPlanPath() -> String? {
  if let app = NSApp.delegate as? ExactMacAppDelegate,
    let path = objc_getAssociatedObject(app, originKey) as? String { return path }
  return Bundle.main.path(forResource: "origin", ofType: "plan")
}
"#] else if origin { r#"
func macOriginPlanPath() -> String? { Bundle.main.path(forResource: "origin", ofType: "plan") }
"# } else { "" };
        true => ["@MainActor func loadMacLaunchPlan(_ app: ExactMacAppDelegate, embedded: Data) -> Data {\n"];
        delivery && origin => ["  if let path = DeliveryHost.originPlanPath(attachedTo: app",
            if ibex { ", withScript: true, pinScript: app.pinBytecode" } else { "" },
            r#") {
    objc_setAssociatedObject(app, originKey, path as NSString, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    return embedded
  }
"#];
        delivery && !origin => [r#"  if let host = DeliveryHost.launchBundled() {
    DeliveryHost.attach(host, to: app)
"#,
            if ibex { r#"    if let pair = DeliveryHost.loadPlanAndAsset(attachedTo: app, planName: "plan.bin", assetName: "app.ibc") {
      app.pinBytecode(pair.asset)
      return host.runsStaged ? pair.plan : embedded
    }
"# } else { r#"    if let plan = DeliveryHost.loadPlan(attachedTo: app, name: "plan.bin") {
      return host.runsStaged ? plan : embedded
    }
"# },
            "    DeliveryHost.detach(from: app)\n  }\n"
        ];
        ibex => [r#"  if let url = Bundle.main.url(forResource: "app", withExtension: "ibc"),
    let bytes = try? Data(contentsOf: url, options: .mappedIfSafe) { app.pinBytecode(bytes) }
"#];
        true => ["  return embedded\n}\n"];
        delivery => [r#"@MainActor func macDeliveryFirstFrame() {
  guard let app = NSApp.delegate as? ExactMacAppDelegate else { return }
  DeliveryHost.attached(to: app)?.notifyFirstPixelAndScheduleHealth()
}
@MainActor func macDeliveryRefused() {
  guard let app = NSApp.delegate as? ExactMacAppDelegate,
    let host = DeliveryHost.attached(to: app) else { return }
  defer { DeliveryHost.detach(from: app) }
  do { try host.markAbnormalExit(nowMs: DispatchTime.now().uptimeNanoseconds / 1_000_000) }
  catch { NSLog("ExactDelivery: %@", error.localizedDescription) }
}
@MainActor func closeMacUpdates(_ app: ExactMacAppDelegate) {
  if let host = DeliveryHost.attached(to: app) {
    do { try host.markCleanExit() }
    catch { NSLog("ExactDelivery: %@", error.localizedDescription) }
    DeliveryHost.detach(from: app)
  }
}
"#] else r#"@inline(__always) func macDeliveryFirstFrame() {}
@inline(__always) func macDeliveryRefused() {}
@inline(__always) func closeMacUpdates(_ app: ExactMacAppDelegate) {}
"#;
    }
}

#[test]
fn workspace_count_requires_the_linked_cell_for_updates() {
    let mut config = crate::MacosAppConfig::defaults_for("notes");
    config.workspace = Some(
        serde_json::from_value(serde_json::json!({
            "panes": ["a","b"], "dividers": ["d"], "rows": "r",
            "documentField": "f", "documentTitle": "t"
        }))
        .unwrap(),
    );
    for (tail, required) in [
        ("Count(value=128)", true),
        (r#"time datetime=120000 format="relative""#, false),
        (r#"text "128" font-variant-numeric="tabular-nums""#, false),
        ("", false),
    ] {
        let source = format!(
            r#"use Count from "exact:content"
component App:
  view:
    list listStyle="inset-grouped" testId="r":
      section:
        link href="/notes":
          text "Notes"
          {tail}
"#
        );
        let plan =
            contract::compile_path_source(std::path::Path::new("app.contract"), &source).unwrap();
        let selected = crate::select::select_for_plan(&plan, &config, true);
        assert_eq!(selected.workspace_counts, required, "{tail}");
        let features = host_features(&selected, &plan);
        assert_eq!(
            features.iter().any(|name| name == "workspace_counts"),
            required
        );
    }
}

#[cfg(test)]
#[allow(dead_code)]
#[path = "../../../delivery/tests/common/mod.rs"]
mod signed;

#[cfg(test)]
type Names = std::collections::BTreeSet<String>;

/// What a build of `source` lists in its `delivery.json`.
#[cfg(test)]
fn recorded(source: &str, worlds: bool) -> Names {
    recorded_with_evaluator(source, worlds, false, false)
}

#[cfg(test)]
fn recorded_with_evaluator(source: &str, worlds: bool, any: bool, update: bool) -> Names {
    let plan = contract::compile(source).unwrap();
    let mut config = crate::MacosAppConfig::defaults_for("mail");
    config.any_expression = any;
    let mut selected = crate::select::select_for_plan(&plan, &config, true);
    selected.worlds = worlds;
    recorded_host(&plan, &selected, update)
}

#[cfg(test)]
fn recorded_host(plan: &exact_plan::Plan, selected: &super::SelectedPlan, update: bool) -> Names {
    let mut fixture = signed::Fixture::new();
    fixture.root.expires_at = u64::from(u32::MAX);
    let root = String::from_utf8(fixture.bootstrap().root_bytes).unwrap();
    let bootstrap = serde_json::json!({
        "domain": fixture.root.domain, "channel": fixture.root.channel,
        "origin": "https://example.com", "root_version": 1, "root_text": root,
        "target": "macos-arm64", "runtime_abi": 1, "plan_format": 1, "schema_version": 1
    });
    let bootstrap = Some(bootstrap.to_string().into_bytes());
    let bytes = plan.encode();
    let json = record_host(
        bootstrap,
        selected,
        fixture.dir.path(),
        (plan, &bytes),
        &delivery::NO_VECTORS,
        update,
        None,
    );
    let json: serde_json::Value = serde_json::from_slice(&json.unwrap().unwrap()).unwrap();
    serde_json::from_value(json["linked_capabilities"].clone()).unwrap()
}

#[test]
fn local_header_updates_require_the_installed_name_and_origin() {
    let features = |name: &str, host: &str| {
        let source = format!(
            r#"source profile() -> string:
  url "https://{host}/me"
  header "Authorization" "Bearer {{secret:{name}}}"
component App:
  resource me = profile() as shape string else empty()
  view:
    text me
"#
        );
        let plan = contract::compile(&source).unwrap();
        let config = crate::MacosAppConfig::defaults_for("Rooms");
        let mut selected = crate::select::select_for_plan(&plan, &config, true);
        selected.archive_plan.origin_requests = true;
        host_features(&selected, &plan)
            .into_iter()
            .collect::<Names>()
    };
    let installed = features("chat.session", "chat.example.com");
    assert_eq!(installed, features("chat.session", "Chat.Example.com:443"));
    for (name, host) in [
        ("other", "chat.example.com"),
        ("chat.session", "other.example.com"),
    ] {
        assert!(!features(name, host).is_subset(&installed));
    }
}

#[cfg(test)]
#[test]
fn seeded_mac_updates_keep_compiled_app_code_digest() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let write = |name: &str, text: &str| std::fs::write(app.join(name), text).unwrap();
    let manifest_text = r#"{"app":{"id":"com.example.macota","name":"MacOta"}}"#;
    write("app.json", manifest_text);
    write(
        "app.rs",
        "use exact_app::Error;\nexact_app::export!(App: greet);\n#[derive(Default)]\nstruct App;\nimpl App { async fn greet(&self) -> Result<String, Error> { Ok(\"v1\".into()) } }\n",
    );
    write(
        "app.ts",
        "export function subtitle(): string { return \"ts-v1\"; }\n",
    );
    let contract_v1 = r#"component App:
  resource g = greet() as shape string
  resource s = subtitle() as shape string
  view:
    column:
      text g
      text s
      text "Label v1"
"#;
    write("app.contract", contract_v1);
    let plan_v1 = contract::compile_path(&app.join("app.contract")).unwrap();
    let manifest_v1: serde_json::Value = serde_json::from_str(manifest_text).unwrap();
    let digest_v1 = exact_apple_tool::build::app_code::delivery_digest(
        app,
        exact_apple_tool::build::app_code::Host::Macos,
        &plan_v1,
        &manifest_v1,
    )
    .unwrap()
    .expect("app.rs digest");
    let record = |plan: &exact_plan::Plan, digest: Option<&str>| -> Names {
        let mut fixture = signed::Fixture::new();
        fixture.root.expires_at = u64::from(u32::MAX);
        let root = String::from_utf8(fixture.bootstrap().root_bytes).unwrap();
        let bootstrap = serde_json::json!({
            "domain": fixture.root.domain, "channel": fixture.root.channel,
            "origin": "https://example.com", "root_version": 1, "root_text": root,
            "target": "macos-arm64", "runtime_abi": 1, "plan_format": 1, "schema_version": 1
        });
        let selected = crate::select::select_for_plan(
            plan,
            &crate::MacosAppConfig::defaults_for("MacOta"),
            false,
        );
        let bytes = plan.encode();
        let json = record_host(
            Some(bootstrap.to_string().into_bytes()),
            &selected,
            fixture.dir.path(),
            (plan, &bytes),
            &delivery::NO_VECTORS,
            false,
            digest,
        )
        .unwrap()
        .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&json).unwrap();
        serde_json::from_value(json["linked_capabilities"].clone()).unwrap()
    };
    let installed = record(&plan_v1, Some(&digest_v1));
    assert!(
        installed
            .iter()
            .any(|c| c == &format!("{}{digest_v1}", exact_delivery::MAC_APP_CODE)),
        "{installed:?}"
    );

    // Updating only Contract UI and app.ts keeps the compiled app-code digest unchanged: accepted.
    write(
        "app.ts",
        "export function subtitle(): string { return \"ts-v2\"; }\n",
    );
    write("app.contract", &contract_v1.replace("Label v1", "Label v2"));
    let plan_v2 = contract::compile_path(&app.join("app.contract")).unwrap();
    let digest_v2 = exact_apple_tool::build::app_code::delivery_digest(
        app,
        exact_apple_tool::build::app_code::Host::Macos,
        &plan_v2,
        &manifest_v1,
    )
    .unwrap()
    .expect("app.rs digest");
    assert_eq!(digest_v1, digest_v2);
    assert_eq!(
        stage(&installed, record(&plan_v2, Some(&digest_v2))),
        "staged"
    );

    // Changing app.rs changes the digest and is refused by exact-delivery (LLP 1172.014 E7).
    write(
        "app.rs",
        "use exact_app::Error;\nexact_app::export!(App: greet);\n#[derive(Default)]\nstruct App;\nimpl App { async fn greet(&self) -> Result<String, Error> { Ok(\"v2\".into()) } }\n",
    );
    let digest_v3 = exact_apple_tool::build::app_code::delivery_digest(
        app,
        exact_apple_tool::build::app_code::Host::Macos,
        &plan_v2,
        &manifest_v1,
    )
    .unwrap()
    .expect("app.rs digest");
    assert_ne!(digest_v1, digest_v3);
    let refused = stage(&installed, record(&plan_v2, Some(&digest_v3)));
    assert!(
        refused.contains("compiled app code, which only a new binary can change"),
        "{refused}"
    );
}

/// What an app with the list `installed` says to an update with the list `listed`.
#[cfg(test)]
fn stage(installed: &Names, listed: Names) -> String {
    let mut fixture = signed::Fixture::new();
    fixture.envelope.linked_capabilities = installed.clone();
    let mut update = fixture.manifest(&[("plan.bin", b"plan"), ("vectors.bin", b"")]);
    update.linked_capabilities = listed;
    let signed = fixture.signed(1, &update);
    let staged = fixture.open().stage_update(signed.input(), signed::SCHEMA);
    staged.map_or_else(|error| error.to_string(), |_| "staged".into())
}

#[test]
fn seeded_mac_updates_keep_the_workspace_save_binding() {
    let source = include_str!("../tests/words/app.contract")
        .replace(" -exact-type-select=w.reading", "")
        .replace(
            "  view:",
            "  mutation saved as shape bool\n  action save:\n    send saved = writeNote()\n  view:",
        )
        .replace(
            "        header:",
            r#"        header:
          text "Edited" testId="dirty"
          button "Save" testId="save" press=save"#,
        );
    let plan = contract::compile(&source).unwrap();
    let mut config =
        crate::MacosAppConfig::parse_json(include_str!("../tests/words/app.json"), "Words")
            .unwrap();
    for (rows, table) in [("words", false), ("vocabulary", true)] {
        let workspace = config.workspace.as_mut().unwrap();
        workspace.rows = rows.into();
        workspace.unsaved_indicator = Some("dirty".into());
        workspace.save_button = Some("save".into());
        config.validate_workspace(&plan).unwrap();
        let selected = crate::select::select_for_plan(&plan, &config, true);
        assert_eq!(selected.archive_plan.mac_table, table);
        assert!(selected.archive_plan.ibex_carrier);
        let (header, swift) = super::emit_with_updates(&selected, true, true, true);
        assert!(header.contains("exact_mac_save_matches"));
        assert_eq!(swift.matches("let macSaveBinding:").count(), 1);
        let mut check = String::new();
        emit_workspace_check(&selected, true, &mut String::new(), &mut check);
        assert!(check.contains("let macSaveBinding:"));
        assert_eq!(swift.matches("func deliverySessionRefusal(").count(), 1);
        assert!(swift.contains("exact_mac_save_matches(bytes.baseAddress"));
        assert_eq!(swift.contains("return macTableRefusal(plan)"), table);
        let installed = recorded_host(&plan, &selected, false);
        let has_binding = |names: &Names| {
            names
                .iter()
                .any(|s| s.starts_with(exact_delivery::MAC_WORKSPACE_SAVE))
        };
        assert!(has_binding(&installed));
        assert_eq!(
            stage(&installed, recorded_host(&plan, &selected, true)),
            "staged"
        );
        config.workspace.as_mut().unwrap().save_button = None;
        let plain = crate::select::select_for_plan(&plan, &config, true);
        let (_, swift) = super::emit_with_updates(&plain, true, true, true);
        assert!(!swift.contains("exact_mac_save_matches"));
        assert!(swift.contains("func deliverySessionRefusal("));
        let removed = recorded_host(&plan, &plain, true);
        assert!(!has_binding(&removed));
        let refusal = stage(&installed, removed);
        assert!(refusal.contains("workspace Save binding"), "{refusal}");
    }
}

#[test]
fn a_mac_update_keeps_the_route_settings_of_the_installed_app() {
    let sheets = include_str!("../tests/mail/route-heights.contract");
    let split = r#"routes nav:
  home "/" split Home width=240 minWidth=600 minPane=200 maxPane=300:
    item "/item"
component App:
  view:
    main:
      outlet
component Home:
  view:
    text "Home"
"#;
    // Adding a route can renumber string operands. Let the evaluator
    // take those changes so this test isolates the numbered settings.
    let build = |s: &str| recorded_with_evaluator(s, false, true, false);
    let reason = "route settings, which only a new binary can change";
    for (source, setting) in [
        (sheets, "width=640"),
        (sheets, "fit-content"),
        (split, "maxPane=300"),
    ] {
        let installed = build(source);
        let changed = setting.replace("640", "650").replace("300", "310");
        let changed = changed.replace("fit-content", "50%");
        let edited = source.replacen(setting, &changed, 1);
        let above = source.replacen("  home", "  first \"/first\"\n  home", 1);
        let plain = "component App:\n  view:\n    text \"Hello\"\n";
        for after in [&edited, &above, plain] {
            let refused = stage(&installed, build(after));
            assert!(refused.contains(reason), "{refused}: {after}");
        }
        let below = source.replacen("component App:", "  last \"/last\"\ncomponent App:", 1);
        let text = source.replacen("text \"Home\"", "text \"New\"", 1);
        let text = text.replacen("text \"Open\"", "text \"New\"", 1);
        for after in [below, text] {
            assert_ne!(source, after);
            assert_eq!(stage(&installed, build(&after)), "staged");
        }
    }
}

#[test]
fn a_mac_update_keeps_the_canvas_worlds_of_the_installed_app() {
    let source = r#"component App:
  view:
    column:
      canvas surface=garden()
      canvas surface=arena()
      text "Below"
"#;
    let named = |names: &Names| names.iter().any(|name| name.contains("worlds:"));
    let installed = recorded(source, true);
    assert!(named(&installed));
    assert!(!named(&recorded(source, false)));
    let above = source.replace("column:\n", "column:\n      text \"New\"\n");
    let refused = stage(&installed, recorded(&above, true));
    let reason = "canvas worlds, which only a new binary can change";
    assert!(refused.contains(reason), "{refused}");
    let text = source.replace("Below", "Under");
    assert_eq!(stage(&installed, recorded(&text, true)), "staged");

    // Another first world matters only to a canvas that names none.
    let listed = |source: &str, first: &str| {
        let plan = contract::compile(source).unwrap();
        let mut config = crate::MacosAppConfig::defaults_for("mail");
        config.default_world = Some(first.into());
        let mut selected = crate::select::select_for_plan(&plan, &config, true);
        selected.worlds = true;
        let mut names = host_features(&selected, &plan);
        names.retain(|name| name.starts_with("worlds:"));
        names
    };
    let unnamed = source.replace(" surface=garden()", "");
    assert_ne!(listed(&unnamed, "arena"), listed(&unnamed, "alps"));
    assert_eq!(listed(source, "arena"), listed(source, "alps"));
}

#[test]
fn a_mac_update_needs_the_share_template_renderer() {
    let source = r##"component App:
  action send:
    share(files=["#report"])
  view:
    column:
      template id="report" width=360:
        text "Today"
      button "Share" press=send
"##;
    let update = recorded(source, false);
    // Isolate the renderer from the other capabilities of an inert column.
    let mut installed = update.clone();
    assert!(installed.remove("host.macos.v1.share_template"));
    let reason = stage(&installed, update.clone());
    assert!(reason.contains("share_template"), "{reason}");
    assert_eq!(stage(&update, update.clone()), "staged");
}

#[test]
fn a_mac_update_needs_swipe_reporting_beside_popover_reporting() {
    let source = r#"component App:
  state shown = false
  action go:
    shown = false
  action changed(e: ToggleEvent):
    shown = e.newState == "open"
  view:
    column:
      column id="options" popover="auto" toggle=changed:
        text "Menu"
      column delete=go:
        text "Card"
"#;
    let before = recorded(source, false);
    let next = recorded(
        &source.replace("delete=go", "delete=go toggle=changed"),
        false,
    );
    let reason = stage(&before, next.clone());
    assert!(reason.contains("swipe_toggles"), "{reason}");
    assert_eq!(stage(&next, next.clone()), "staged");
}

#[test]
fn a_mac_update_needs_the_linked_expression_and_product_kinds() {
    let source = r#"component App:
  state count = 0
  action add:
    count = count + 1
  view:
    button "Add" press=add
"#;
    for any in [false, true] {
        let installed = recorded_with_evaluator(source, false, any, false);
        let candidate = |s: &str| recorded_with_evaluator(s, false, any, true);
        let edit = |from, to| stage(&installed, candidate(&source.replace(from, to)));
        assert_eq!(edit("Add", "Plus"), "staged");
        let changed = edit("+ 1", "+ 2");
        if any {
            assert_eq!(changed, "staged");
            let mut older = installed.clone();
            assert!(older.remove("host.macos.v1.opcode.Sub"));
            let needs_sub = candidate(&source.replace("+ 1", "- 1"));
            let refusal = stage(&older, needs_sub);
            assert!(refusal.contains("opcode.Sub"), "{refusal}");
            assert_eq!(stage(&older, candidate(source)), "staged");
        } else {
            assert!(changed.contains("expression"), "{changed}");
        }
        let changed = edit("press=add", "press=add title=\"Add\"");
        assert!(changed.contains("prop.title"), "{changed}");
    }
}

#[test]
fn a_mac_update_checks_standard_calls_and_shared_function_bodies() {
    let source = r#"fn adjust(x: number) -> number = (x + 1) * 2 + 3 + 4
component App:
  state count = 0
  action change:
    count = adjust(adjust(adjust(count)))
  view:
    button "Change" press=change
"#;
    let candidate = |s: &str| recorded_with_evaluator(s, false, true, true);
    let original = candidate(source);
    assert!(original.contains("host.macos.v1.opcode.CallFn"));
    let mut installed = recorded_with_evaluator(source, false, true, false);
    for (feature, from, to) in [
        (
            "host.macos.v1.stdlib.round",
            "adjust(count)",
            "adjust(round(count))",
        ),
        ("host.macos.v1.opcode.Sub", "x + 1", "x - 1"),
    ] {
        assert!(installed.remove(feature));
        let refusal = stage(&installed, candidate(&source.replace(from, to)));
        assert!(refusal.contains(feature), "{feature}: {refusal}");
    }
    assert_eq!(stage(&installed, original), "staged");
}

#[test]
fn a_large_fixed_evaluator_records_one_digest_for_the_set() {
    use std::fmt::Write;
    let mut source = "component App:\n  state n = 1\n  view:\n    column:\n".to_owned();
    for i in 1..=350 {
        writeln!(source, "      text (n + {i})").unwrap();
    }
    let installed = recorded(&source, false);
    let prefix = "host.macos.v1.expressions#";
    assert_eq!(
        installed.iter().filter(|s| s.starts_with(prefix)).count(),
        1
    );
    let changed = source.replace("n + 350", "n + 351");
    assert!(stage(&installed, recorded(&changed, false)).contains(prefix));
}

#[test]
fn only_a_mac_app_reading_refusals_links_and_admits_the_reader() {
    let config = crate::MacosAppConfig::defaults_for("reader");
    for field in ["seq: number", "refusedReason: string", "refusedSeq: number"] {
        let source = format!(
            "type Release = {{ {field} }}\ncomponent App:\n  resource release = exactDelivery() as shape Release\n  view:\n    text \"Reader\"\n"
        );
        let plan = contract::compile(&source).unwrap();
        let (selected, args) = crate::build::preview_recipe_args(&plan, &config, true).unwrap();
        let reads = field.starts_with("refused");
        assert_eq!(
            args.iter().any(|arg| arg.contains("exact_update_refusals")),
            reads
        );
        let (header, swift) = super::emit_with_updates(&selected, true, false, false);
        assert_eq!(header.contains("ExactDeliveryStatus"), reads);
        assert_eq!(swift.contains("observeChecks"), reads);
        let update = recorded(&source, false);
        let mut installed = update.clone();
        assert_eq!(
            installed.remove("host.macos.v1.core.update_refusals"),
            reads
        );
        if reads {
            assert!(stage(&installed, update).contains("update_refusals"));
        }
    }
}

#[test]
fn relaunch_requires_the_installed_command_even_with_other_window_commands() {
    let source = r#"component App:
  action restart:
    relaunch()
  view:
    button "Restart" press=restart
"#;
    let config = crate::MacosAppConfig::defaults_for("reader");
    let feature = "host.macos.v1.core.mac_relaunch";
    let update = recorded(source, false);
    let mut installed = update.clone();
    assert!(installed.remove(feature));
    assert!(stage(&installed, update).contains(feature));
    for (source, enabled, router) in [
        (source.to_owned(), true, false),
        (source.replace("relaunch", "focus"), false, false),
        (format!("routes nav:\n  home \"/\"\n{source}"), true, true),
    ] {
        let plan = contract::compile(&source).unwrap();
        let (selected, args) = crate::build::preview_recipe_args(&plan, &config, true).unwrap();
        assert!(selected.window_commands && !selected.archive_plan.restoration_state);
        assert_eq!(selected.router, router);
        assert_eq!(
            args.iter().any(|arg| arg.contains("exact_mac_relaunch")),
            enabled
        );
        for delivery in [false, true] {
            let (_, swift) = super::emit_with_updates(&selected, delivery, false, false);
            assert_eq!(swift.contains("let next = Process()"), enabled && delivery);
            for entry in [
                "let exportMacRecord =",
                "let restoreMacRecord =",
                "class MacWindowRecord:",
            ] {
                assert_eq!(
                    swift.contains(entry),
                    router && delivery,
                    "{entry}, delivery={delivery}, router={router}"
                );
            }
        }
    }
}

#[test]
fn a_mac_update_needs_the_departure_prompt_in_the_binary() {
    let source = include_str!("../../../apple/tool/tests/navigation/departure/app.contract");
    let update = recorded_with_evaluator(source, false, true, true);
    let mut installed = recorded_with_evaluator(source, false, true, false);
    assert_eq!(stage(&installed, update.clone()), "staged");
    // A plain editor can also lack Back guards. Isolate the prompt.
    let prompt = "host.macos.v1.core.confirm_leave";
    assert!(installed.remove(prompt));
    let reason = stage(&installed, update);
    assert!(reason.contains(prompt), "{reason}");
}

#[test]
fn signed_mac_updates_refuse_every_style_gap_in_target_admission() {
    use exact_core_plan::AdmissionSite;
    use exact_schema::StyleId;

    let config = crate::MacosAppConfig::defaults_for("Reader");
    let source = |value| format!("component App:\n  view:\n    view margin-top={value}\n");
    let mut refused = 0;
    for value in [r#""-33.333%""#, "-1e38", "1e38"] {
        let mut plan = contract::compile(&source(value)).unwrap();
        let selected = crate::select::select_for_plan(&plan, &config, true);
        let index = plan.bindings.iter().position(|b| b.written).unwrap();
        for id in StyleId::ALL {
            plan.bindings.to_mut()[index].id = id.bit() as u16;
            let wire = exact_plan::Plan::decode(&plan.encode()).unwrap();
            let (links, host) = contract::target_links("macos", &wire);
            let report = links.admit_on(host, &wire, |_, _| {}).unwrap();
            if report.missing.is_empty() {
                continue;
            }
            refused += 1;
            let reason = evaluator_features(&selected, &wire, true).unwrap_err();
            let site = AdmissionSite::Binding(exact_plan::BindingsId(index as u32));
            let location = site.style_location(&wire).unwrap();
            assert!(
                location.starts_with("View element 0, ") && reason.contains(&location),
                "{id:?}: {reason}"
            );
        }
    }
    eprintln!("{refused} refusals across {} styles", StyleId::COUNT);
    assert!(refused >= StyleId::COUNT);
    let valid = contract::compile(&source(r#""-21474836.47%""#)).unwrap();
    let selected = crate::select::select_for_plan(&valid, &config, true);
    evaluator_features(&selected, &valid, true).unwrap();
}

#[test]
#[cfg(unix)]
fn a_delivery_path_that_cannot_supply_a_file_is_never_an_opt_out() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("delivery.json");
    let plan = contract::compile("component App:\n  view:\n    text \"Rooms\"\n").unwrap();
    let refuse = || {
        let errors = crate::admit_plan(&plan, root.path(), false).unwrap_err();
        assert!(
            errors.iter().any(|r| r.message.contains("delivery.json")),
            "{errors:?}"
        );
    };
    std::fs::create_dir(&file).unwrap();
    refuse();
    std::fs::remove_dir(&file).unwrap();
    std::os::unix::fs::symlink("missing", &file).unwrap();
    refuse();
}

#[test]
fn a_collection_checks_the_bootstrap_even_without_manual_checks() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("delivery.json");
    let plan = contract::compile("component App:\n  view:\n    text \"Rooms\"\n").unwrap();
    assert!(delivery::check_mac(&plan, root.path(), false).is_none());
    for invalid in ["", "{", "{}"] {
        std::fs::write(&file, invalid).unwrap();
        let (key, reason) = delivery::check_mac(&plan, root.path(), false).unwrap();
        assert_eq!(key, "delivery.json");
        assert!(reason.contains("delivery.json"), "{reason}");
    }
}

#[test]
fn a_mac_collection_links_only_its_own_update_checks() {
    let plan = contract::compile("type Update = { staged: bool }\ncomponent App:\n  resource release = exactDelivery() as shape Update\n  view:\n    text \"Rooms\"\n").unwrap();
    let config = crate::MacosAppConfig::defaults_for("Rooms");
    let mut selected =
        crate::select::select_host(&plan, &config, true, crate::select::Session::Origin);
    selected.origin = true;
    selected.captured = None;
    for (updates, script) in [(false, true), (true, false), (true, true)] {
        selected.archive_plan.ibex_carrier = script;
        let (header, swift) = super::emit_with_updates(&selected, updates, script, false);
        assert_eq!(
            header.contains("exact_origin_view_delivery_checked("),
            updates
        );
        assert_eq!(
            header.contains("exact_origin_view_take_delivery_check("),
            updates
        );
        for code in [header, swift] {
            assert_eq!(code.contains("exact_ibex_update_loads("), updates && script);
        }
    }
}

#[test]
fn only_a_collection_with_updates_links_an_unused_version_reader() {
    use crate::select::{select_host, Session};
    let plan = contract::compile("component App:\n  view:\n    text \"Rooms\"\n").unwrap();
    let config = crate::MacosAppConfig::defaults_for("Rooms");
    for (origin, updates) in [(false, true), (true, false), (true, true)] {
        let mut selected = select_host(&plan, &config, true, Session::Origin);
        selected.origin = origin;
        crate::build::finish_session(&mut selected, false, updates);
        let linked = origin && updates;
        assert_eq!(selected.archive_plan.bundle_version, linked);
        let name = "core.bundle_version".to_owned();
        assert_eq!(host_features(&selected, &plan).contains(&name), linked);
    }
}
