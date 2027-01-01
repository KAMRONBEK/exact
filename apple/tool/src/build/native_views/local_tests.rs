#[path = "local_cache_tests.rs"]
mod cache;
#[path = "clipboard_tests.rs"]
mod clipboard;
#[path = "device_provider_tests.rs"]
mod device;
#[path = "grant_tests.rs"]
mod grants;
#[path = "name_tests.rs"]
mod names;
mod rebuild_tests;
#[path = "recording_tests.rs"]
mod recording;
use super::*;
use names::meter_bindings;

#[path = "reminder_tests.rs"]
mod reminders;

#[path = "hatch_view_tests.rs"]
mod hatches;

const READING_TYPES: &str = "type default = { self: number? }
type Report = {
  id: string,
  label: string?,
  flag: bool?,
  reading: default?,
  samples: number[]?,
  values: option<number>[],
}
";

#[test]
fn ios_links_only_the_requested_photo_sources_and_purpose() {
    let purpose = "NSPhotoLibraryUsageDescription";
    for (example, library) in [("choose", false), ("find", true)] {
        let dir = root().join("modules/packages/photos/tests").join(example);
        let built = contract::compile_path_for_build(
            &dir.join("app.contract"),
            Default::default(),
            Some("ios"),
        )
        .unwrap();
        let plan = built.compiled.0.unwrap().0;
        let packages = ios(&plan, &dir).unwrap();
        assert!(packages.calls && packages.selected() && !packages.views);
        let sources = &packages.providers[0].sources;
        let links = |name| sources.iter().any(|path| path.ends_with(name));
        assert!(links("Module.swift"));
        assert_eq!(links("Library.swift"), library, "{example}: {sources:?}");
        assert_eq!(links("PickerProvider.swift"), !library);
        assert_eq!(links("ExactPhotos.swift"), !library);
        if library {
            assert!(packages.purposes.contains_key(purpose));
            let missing = tempfile::tempdir().unwrap();
            let mut manifest: serde_json::Value =
                serde_json::from_slice(&fs::read(dir.join("app.json")).unwrap()).unwrap();
            manifest.as_object_mut().unwrap().remove("apple");
            fs::write(missing.path().join("app.json"), manifest.to_string()).unwrap();
            assert!(ios(&plan, missing.path()).unwrap_err().contains(purpose));
        } else {
            assert!(packages.purposes.is_empty());
        }
    }
}

#[test]
fn ios_check_and_build_identify_the_missing_photo_purpose() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let dir = root.join("modules/scanner");
    fs::create_dir_all(dir.join("ios")).unwrap();
    fs::write(dir.join("ios/Scanner.swift"), "").unwrap();
    fs::write(
        dir.join("module.contract"),
        "module:\n  requires photos.library\n  view photo-card:\n    prop index: number\n",
    )
    .unwrap();
    let entry = root.join("app.contract");
    fs::write(
        &entry,
        r#"use photo-card from "local/scanner"
component App:
  view:
    photo-card index=1 width=100 height=100
"#,
    )
    .unwrap();
    let mut manifest = serde_json::json!({
        "app":{"name":"Reader","id":"org.example.reader"},
        "packages":["local/scanner"],"grants":["photos.library"]
    });
    fs::write(root.join("app.json"), manifest.to_string()).unwrap();
    let plan = contract::compile_path(&entry).unwrap();
    let check = crate::admit_ios_plan(&plan, root, false).unwrap_err();
    let [issue] = check.as_slice() else {
        panic!("{check:?}");
    };
    let key = "apple.permissions.NSPhotoLibraryUsageDescription";
    assert_eq!(issue.key.as_deref(), Some(key));
    assert!(issue.message.contains("photos.library"));
    let hint = issue.guidance.as_deref().unwrap();
    assert!(hint.contains("app.json") && hint.contains(key), "{hint}");

    let options = crate::build::Options {
        simulator: true,
        development: true,
        reference: false,
    };
    let build = crate::build::build_app_core_from(options, "reader", &entry)
        .unwrap_err()
        .outcome();
    let [finding] = build.findings.as_slice() else {
        panic!("{:?}", build.findings);
    };
    assert_eq!(finding.class, exact_diag::Class::Finding);
    assert_eq!(finding.actual, issue.key);
    assert_eq!(finding.expected, issue.guidance);
    assert_eq!(finding.message, issue.message);

    manifest["apple"]["permissions"]["NSPhotoLibraryUsageDescription"] = "Read a test album".into();
    fs::write(root.join("app.json"), manifest.to_string()).unwrap();
    crate::admit_ios_plan(&plan, root, false).unwrap();
}

#[test]
fn the_shared_module_header_omits_ios_presentation_retirement() {
    assert!(!super::super::calls::HEADER.contains("exact_app_modules_retire"));
}

#[test]
fn swift_dispatch_preserves_underscores_in_argument_types() {
    for (op, args) in [
        ("load_items", "LocalMeter_Load_itemsArgs"),
        ("loadItems", "LocalMeter_LoadItemsArgs"),
    ] {
        let bindings = meter_bindings(&format!("module:\n  async {op}(label: string) -> string\n"));
        for pattern in [
            format!("struct {args}:"),
            format!("func {op}(context: CallContext, args: {args})"),
            format!("extension {args}: Decodable"),
            format!("decode({args}.self,"),
            format!("(CallContext, {args}) async throws -> String = provider.{op}("),
        ] {
            let count = bindings.matches(&pattern).count();
            assert_eq!(count, 1, "expected one {pattern} in {bindings}");
        }
    }
}

#[test]
fn swift_byte_argument_uses_a_call_label_for_a_keyword() {
    let bindings = meter_bindings("module:\n  async echo(self: bytes) -> bytes\n");
    assert!(
        bindings.contains("LocalMeter_EchoArgs(self: try await"),
        "{bindings}"
    );
}

#[test]
fn swift_checks_cancellation_between_the_bytes_and_the_provider() {
    let bindings = meter_bindings("module:\n  async store(image: bytes) -> string\n");
    let (_, after) = bindings
        .split_once("try await ExactByteLayout.argument(")
        .unwrap_or_else(|| panic!("{bindings}"));
    let (before, _) = after.split_once("provider.store(").unwrap();
    assert!(
        before.contains("try Swift.Task.checkCancellation()"),
        "{bindings}"
    );
}

#[test]
fn swift_checks_cancellation_before_encoding_a_task_record_with_bytes() {
    let bindings =
        meter_bindings("type Task = { payload: bytes }\nmodule:\n  async read() -> Task\n");
    let (call, reply) = bindings
        .split_once("try Swift.Task.checkCancellation()")
        .unwrap_or_else(|| panic!("{bindings}"));
    assert!(call.contains("try await call(context, args)"), "{bindings}");
    assert!(reply.contains("ExactByteLayout.record"), "{bindings}");
    assert!(reply.contains("JSONEncoder().encode(result)"), "{bindings}");
}

#[test]
fn ios_encodes_every_field_of_records_with_options() {
    let bindings = meter_bindings(&format!(
        "{READING_TYPES}module:\n  async report() -> Report\n"
    ));
    for key in [
        "`self`", "id", "label", "flag", "reading", "samples", "values",
    ] {
        assert!(
            bindings.contains(&format!("encode(self.{key}, forKey: .{key})")),
            "{bindings}"
        );
    }
}

#[test]
fn swift_record_protocols_survive_literals_and_prior_declarations() {
    let select = |sources: &[&str]| {
        let mut protocols = super::super::calls::RecordProtocols::default();
        for text in sources {
            protocols.read("LocalWords", Path::new("Words.swift"), text);
        }
        protocols.selected()
    };
    let row = "extension Lexicon.WordSummary: WordReply.Fields {}";
    for prefix in [
        r#"@MainActor let token = /[^"]+/"#,
        r##"@MainActor let token = #/[^"/]+/#"##,
        r##"@MainActor let token = #/
            [^"]+
            /#"##,
        "import struct Foundation.Date\ntypealias Keys<T> = [T] where T: Hashable",
        r#"let unfinished = /[^"]+"#,
    ] {
        let records = select(&[&format!("{prefix}\n{row}")]);
        assert!(records.contains_key("WordReply"), "{prefix}");
    }
    let division = format!("let quotient = 48/2; {row}");
    assert!(select(&[&division]).contains_key("WordReply"));
    let attributed = "extension Row: @MainActor LocalWords.WordReply.Fields {}";
    assert!(select(&[attributed]).contains_key("WordReply"));
    let own = "extension WordReply { protocol Fields { var id: Int64 { get } } }";
    assert!(select(&[row, own]).is_empty());
    assert!(select(&[own, row]).is_empty());
    assert!(select(&[row, "extension WordReply { typealias Fields = RowFields }"]).is_empty());
    let conditional = format!("#if os(iOS)\n{own}\n#endif");
    assert_eq!(select(&[&conditional, row])["WordReply"], "!((os(iOS)))");
    assert!(select(&[
        r##"let pattern = #/extension Row: WordReply.Fields {}/#"##,
        "extension Row: Other.WordReply.Fields {}",
        "import struct Foundation.Date\nvar key: WordReply.Fields { .x }",
    ])
    .is_empty());
}

#[test]
fn swift_record_protocols_follow_the_provider_sources_on_each_host() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let dir = root.join("modules/words");
    for host in ["apple", "ios", "macos"] {
        fs::create_dir_all(dir.join(host)).unwrap();
    }
    fs::write(
        root.join("app.json"),
        r#"{"app":{"id":"dev.exact.words"},"packages":["local/words"]}"#,
    )
    .unwrap();
    fs::write(
        dir.join("module.contract"),
        "type Fields = { default: string }
type Page = { words: Fields[], Fields: string }
module:
  view word-list:
    prop page: Page
",
    )
    .unwrap();
    let mut plan = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    let id = "local/words";
    plan.add_view(&local::view_tag(id, "word-list"), (id, id), false, &[], "");
    let shared = dir.join("apple/Provider.swift");
    fs::write(
        &shared,
        r#"// Fields.Fields
let example = "Page.Fields"
let key = \Page.Fields
let value = Other.Page.Fields
extension Row: OtherFields.Fields, Page.FieldsExtra {}
"#,
    )
    .unwrap();
    fs::write(
        dir.join("ios/Row.swift"),
        "extension Row: `Fields` /* row */ .Fields {}",
    )
    .unwrap();
    let bindings = |target| {
        resolve(&plan, root, target)
            .unwrap()
            .providers
            .remove(0)
            .bindings
    };
    assert!(!bindings(Target::Macos).contains("protocol Fields"));
    let ios = bindings(Target::Ios);
    assert_eq!(ios.matches("public protocol Fields").count(), 1);
    assert!(ios.contains("var `default`: String { get }"));
    fs::write(
        &shared,
        "#if os(iOS)
extension Batch: Page.Fields {}
#elseif os(macOS)
extension Batch: Sendable,
  Page.Fields {}
#endif",
    )
    .unwrap();
    let mac = bindings(Target::Macos);
    assert!(mac.contains("#if (os(iOS)) || !(os(iOS)) && (os(macOS))"));
    assert!(mac.contains("typealias _ExactFields = Fields"));
    assert!(mac.contains("var words: [_ExactFields] { get }"));
    assert!(mac.contains("var Fields: String { get }"));

    fs::write(
        &shared,
        "extension Fields { protocol Fields { var `default`: String { get } } }",
    )
    .unwrap();
    assert!(!bindings(Target::Ios).contains("protocol Fields"));
}

#[test]
fn selects_a_live_provider_and_emits_an_ordered_subscription() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let dir = root.join("modules/first");
    fs::create_dir_all(dir.join("ios")).unwrap();
    fs::write(dir.join("ios/Provider.swift"), "").unwrap();
    fs::write(
        root.join("app.json"),
        r#"{"app":{"id":"dev.exact.live","name":"Live"},"packages":["local/first"]}"#,
    )
    .unwrap();
    fs::write(
        dir.join("module.contract"),
        "module:\n  stream samples: string lossless(10)\n",
    )
    .unwrap();
    let entry = root.join("app.contract");
    fs::write(
        &entry,
        r#"use samples from "local/first"
component App:
  resource latest = samples() as shape string
  view:
    text latest
"#,
    )
    .unwrap();
    let plan = contract::compile_path(&entry).unwrap();
    let local = ios(&plan, root).unwrap();
    let bindings = &local.providers[0].bindings;
    assert!(bindings.contains("provider.samples(context: context)) { (result: String) in"));
    assert!(!bindings.contains("ExactLatestSamples"));
    assert_eq!(
        local.provider_archives(root),
        [root.join("libLocalFirst.a")]
    );
    assert!(local.calls);
    assert!(!local.background_calls);
}

#[test]
fn background_calls_selects_only_eligible_local_operations() {
    let cases = [
        (
            "stream-only",
            "module:\n  stream samples: string lossless(10)\n",
            "use samples from \"local/pkg\"\ncomponent App:\n  resource latest = samples() as shape string\n  view:\n    text latest\n",
            false,
        ),
        (
            "read",
            "module:\n  read lookup(key: string) -> string\n",
            "use lookup from \"local/pkg\"\ncomponent App:\n  resource item = lookup(key=\"a\") as shape string\n  view:\n    text item\n",
            false,
        ),
        (
            "async-op",
            "module:\n  async fetch() -> string\n",
            "use fetch from \"local/pkg\"\ncomponent App:\n  mutation out as shape string\n  action run:\n    send out = fetch()\n  view:\n    button \"Go\" press=run\n",
            true,
        ),
        (
            "present-op",
            "module:\n  present scan() -> string\n",
            "use scan from \"local/pkg\"\ncomponent App:\n  mutation out as shape string\n  action run:\n    send out = scan()\n  view:\n    button \"Go\" press=run\n",
            true,
        ),
    ];
    for (label, module_src, app_src, expect_bg) in cases {
        let app = tempfile::tempdir().unwrap();
        let root = app.path();
        let dir = root.join("modules/pkg");
        fs::create_dir_all(dir.join("ios")).unwrap();
        fs::write(dir.join("ios/Provider.swift"), "").unwrap();
        fs::write(dir.join("module.contract"), module_src).unwrap();
        fs::write(
            root.join("app.json"),
            r#"{"app":{"id":"dev.exact.bg","name":"BG"},"packages":["local/pkg"]}"#,
        )
        .unwrap();
        let entry = root.join("app.contract");
        fs::write(&entry, app_src).unwrap();
        let plan = contract::compile_path(&entry).unwrap();
        let pkg = ios(&plan, root).unwrap();
        assert!(pkg.calls, "{label}: foreground calls should be enabled");
        assert_eq!(
            pkg.background_calls, expect_bg,
            "{label}: unexpected background_calls selection"
        );
        if label == "read" {
            let bindings = &pkg.providers[0].bindings;
            assert!(bindings.contains("provider.lookup(context:args:)"));
            assert!(!bindings.contains("AsyncStream"));
            fs::write(
                dir.join("module.contract"),
                module_src.replace("read ", "async "),
            )
            .unwrap();
            let error = ios(&plan, root)
                .err()
                .expect("a stale read cannot restart a send");
            assert!(error.contains("lookup"), "{error}");
        }
    }
}

#[test]
fn reading_desk_builds_linked_providers_first_and_keeps_sibling_order() {
    let entry = root().join("modules/packages/webview/tests/panel/app.contract");
    let contract::PortCompiled::Ordinary(mut plan, _) =
        contract::compile_path_ported_for_target(&entry, "macos").unwrap()
    else {
        panic!("expected a browser panel")
    };
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path();
    let browser = local::webview::PACKAGE_ID;
    let manifest = serde_json::json!({
        "app": {"id": "dev.exact.reader", "name": "Reader"},
        "packages": [browser, "local/zine", "local/notes"]
    });
    fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    for (extension, slug) in [("first", "zine"), ("next", "notes")] {
        let directory = app.join("modules").join(slug);
        fs::create_dir_all(directory.join("macos")).unwrap();
        fs::write(directory.join("macos/Provider.swift"), "").unwrap();
        fs::write(
            directory.join("module.contract"),
            "module:\n  view page-card:\n    prop title: string\n",
        )
        .unwrap();
        let id = format!("local/{slug}");
        plan.add_view(
            &local::view_tag(&id, "page-card"),
            (extension, &id),
            false,
            &[],
            "",
        );
    }
    let packages = macos(&plan, app).unwrap();
    let order: Vec<_> = packages
        .providers
        .iter()
        .map(|p| p.package.as_str())
        .collect();
    assert_eq!(order, [browser, "local/zine", "local/notes"]);
}

#[test]
fn legacy_sdk_can_supply_a_controller_without_naming_the_hook_in_app_source() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let entry = root.join("app.contract");
    fs::write(&entry, "component App:\n  view:\n    sample-panel\n").unwrap();
    fs::write(
        root.join("app.json"),
        r#"{"app":{"id":"dev.exact.panel","name":"Panel"},"modules":["sample-panel"]}"#,
    )
    .unwrap();
    let plan = contract::compile_path(&entry).unwrap();
    let apple = root.join("modules/apple");
    fs::create_dir_all(&apple).unwrap();
    fs::write(apple.join("Panel.swift"), "import Panel").unwrap();
    let selected = || {
        resolve(&plan, root, Target::Ios)
            .unwrap()
            .may_embed_controller()
    };
    assert!(!selected());
    let sdk = apple.join("SDK/Panel");
    fs::create_dir_all(&sdk).unwrap();
    fs::write(sdk.join("Package.swift"), "").unwrap();
    assert!(selected());
}

#[test]
fn only_a_slot_links_child_placement() {
    let root = root().join("apple/tool/tests/native_views");
    for (name, slotted) in [("slots", true), ("gauge", false)] {
        let dir = root.join(name);
        let plan = contract::compile_path(&dir.join("app.contract")).unwrap();
        assert_eq!(exact_core_link::plan_uses_native_slots(&plan), slotted);
        let packages = resolve(&plan, &dir, Target::Ios).unwrap();
        let mut files = Vec::new();
        packages.add_host_sources("iphonesimulator", &mut files);
        assert!(files.iter().any(|path| path.ends_with("NativeMount.swift")));
        assert_eq!(
            files.iter().any(|path| path.ends_with("NativeSlots.swift")),
            slotted
        );
    }
}

#[test]
fn an_empty_card_needs_no_placement_host() {
    let dir = root().join("apple/tool/tests/native_views/slots");
    let plan = contract::compile_path_source(
        &dir.join("app.contract"),
        "use glass-card from \"local/card\"\ncomponent App:\n  view:\n    glass-card title=\"Empty\"\n",
    )
    .unwrap();
    assert!(!exact_core_link::plan_uses_native_slots(&plan));
    for target in [Target::Ios, Target::Macos] {
        let packages = resolve(&plan, &dir, target).unwrap();
        assert!(!packages.slots);
        assert!(packages.can_reuse_host());
    }
}

#[test]
fn widget_back_links_only_for_history_with_a_native_bar_and_navigation_back() {
    use crate::build::{core_product::Selected, BuildAction};
    let app = tempfile::tempdir().unwrap();
    let dir = app.path();
    let apple = dir.join("modules/apple");
    fs::create_dir_all(&apple).unwrap();
    fs::write(
        dir.join("app.json"),
        r#"{"app":{"id":"dev.exact.panel","name":"Panel"},"modules":["sample-panel"]}"#,
    )
    .unwrap();
    let provider = apple.join("Panel.swift");
    let links = |back: &str, bar: &str| {
        let source = format!(
            r#"routes nav:
  home "/":
    detail "/detail"
component App:
  view:
    main {back}:
      for e in stack(nav) key=e.id:
        column navigationKey=`${{e.id}}` {bar}:
          sample-panel
"#
        );
        let plan = contract::compile_path_source(&dir.join("app.contract"), &source).unwrap();
        let mut own = Selected::of(&BuildAction::Link);
        own.packages = resolve(&plan, dir, Target::Ios).unwrap();
        let mut files = Vec::new();
        swift_link::select_opt_in_hosts(&plan, dir, false, false, false, &mut files, &own).unwrap();
        assert!(files.iter().any(|p| p.ends_with("NativeViewHost.swift")));
        files.iter().any(|p| p.ends_with("WidgetBack.swift"))
    };
    let back = r#"navigationBack="back""#;
    let bar = r#"navigationBar="auto""#;
    fs::write(&provider, "class Panel {}").unwrap();
    assert!(!links(back, bar));
    fs::write(&provider, "extension Panel: ExactNavigationHistory {}").unwrap();
    assert!(links(back, bar));
    assert!(!links("", bar));
    assert!(!links(back, ""));
}

#[test]
fn bar_space_links_only_when_a_bar_can_name_a_native_view() {
    use crate::build::{core_product::Selected, BuildAction};
    let app = tempfile::tempdir().unwrap();
    let dir = app.path();
    fs::create_dir_all(dir.join("modules/apple")).unwrap();
    fs::write(
        dir.join("app.json"),
        r#"{"app":{"id":"dev.exact.panel","name":"Panel"},"modules":["sample-panel"]}"#,
    )
    .unwrap();
    fs::write(dir.join("modules/apple/Panel.swift"), "class Panel {}").unwrap();
    let links = |id: &str, bar: &str| {
        let source = format!(
            r#"component App:
  state name = "rows"
  view:
    column position="relative" height=200:
      sample-panel {id} flex=1
      scroll id="other" flex=1
      row position="absolute" bottom=0 height=40 {bar}
"#
        );
        let plan = contract::compile_path_source(&dir.join("app.contract"), &source).unwrap();
        let mut own = Selected::of(&BuildAction::Link);
        own.packages = resolve(&plan, dir, Target::Ios).unwrap();
        let mut files = Vec::new();
        swift_link::select_opt_in_hosts(&plan, dir, false, false, false, &mut files, &own).unwrap();
        files.iter().any(|p| p.ends_with("BarSpace.swift"))
    };
    let bar = r##"-exact-scroll-content-inset="bottom #rows""##;
    assert!(links(r#"id="rows""#, bar));
    assert!(links("id=name", bar));
    assert!(links(
        r#"id="rows""#,
        r##"-exact-scroll-content-inset=(name == "rows" ? "bottom #rows" : "bottom #other")"##
    ));
    assert!(!links(
        r#"id="rows""#,
        r##"-exact-scroll-content-inset="bottom #other""##
    ));
    assert!(!links(r#"id="rows""#, ""));
    assert!(!links("", bar));
    let dynamic = r##"-exact-scroll-content-inset=(name.includes("row") ? "bottom #rows" : "bottom #other")"##;
    assert!(links(r#"id="rows""#, dynamic));
    assert!(!links(r#"id="unrelated""#, dynamic));
    assert!(!links(r#"id=(name.includes("row") ? "one" : "two")"#, bar));
    assert!(!links(
        r#"id="rows""#,
        &format!(r#"navigationKey="2" {bar}"#)
    ));
}

#[test]
fn only_reachable_providers_supply_views_on_the_selected_host() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let mut plan = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    fs::write(root.join("app.json"), r#"{"app":{"id":"dev.exact.providers"},"packages":["local/first","local/other","local/unused"]}"#).unwrap();
    assert!(resolve(&plan, root, Target::Ios)
        .unwrap()
        .providers
        .is_empty());
    for slug in ["first", "other"] {
        let dir = root.join("modules").join(slug);
        let package = format!("local/{slug}");
        let tag = format!("local-s5-{slug}-map-view");
        plan.add_view(&tag, (&package, &package), false, &[], "");
        fs::create_dir_all(dir.join("ios")).unwrap();
        fs::write(
            dir.join("module.contract"),
            "module:\n  view map-view:\n    prop city: string\n  view sibling-view:\n    slot\n",
        )
        .unwrap();
        fs::write(dir.join("ios/Provider.swift"), "").unwrap();
    }
    let providers = resolve(&plan, root, Target::Ios).unwrap();
    assert_eq!(providers.providers.len(), 2);
    assert!(!providers.slots);
    assert!(providers.independent_providers());
    let mut installed = Packages::default();
    installed.enable_installed_abi();
    assert!(installed.may_embed_controller());
    assert!(installed.may_supply_history());
    let sibling = root.join("modules/other/ios/Provider.swift");
    fs::write(
        &sibling,
        r##"class Card {
        // override var viewController: UIViewController? { nil }
        // extension Page: ExactNavigationHistory {}
        // factory(measureAtWidth: fit)
        let measureAtWidthHint = "measureAtWidth"
        func measureAtWidth(_ width: CGFloat) -> CGFloat { width }
        let info = "ExactNavigationHistory"
        /* outer /* nested */ var viewController */
        let log = "var viewController"
        let message = "title \(label ?? "var viewController")"
        let example = #"""
            class Sample { var viewController: UIViewController? }
            """#
        var viewControllerName = ""
        func show() { var viewController = 0 }
    }
    struct State { var viewController: Int }"##,
    )
    .unwrap();
    assert!(!providers.may_embed_controller());
    assert!(!providers.may_supply_history());
    assert!(!providers.measures_native_views());
    fs::write(
        &sibling,
        "Card.factory(measureAtWidth: fit) { _, events in Card(events) }",
    )
    .unwrap();
    assert!(providers.measures_native_views());
    fs::write(&sibling, "extension Card: ExactNavigationHistory {}").unwrap();
    assert!(providers.may_supply_history());
    assert!(!providers.may_embed_controller());
    fs::write(
        &sibling,
        "import LocalFirst\nclass Card: LocalOther_MapView { override var /* child */ viewController: UIViewController? { dictionary } }",
    )
    .unwrap();
    assert!(providers.may_embed_controller());
    assert!(!providers.may_supply_history());
    assert!(!providers.independent_providers());
    fs::remove_file(&sibling).unwrap();
    assert!(!providers.independent_providers());
    fs::write(sibling, "").unwrap();
    let binary = root.join("modules/first/ios/Frameworks/iphoneos/Card.framework");
    fs::create_dir_all(&binary).unwrap();
    let framework = resolve(&plan, root, Target::Ios).unwrap();
    assert!(framework.may_embed_controller() && framework.may_supply_history());
    assert!(framework.measures_native_views());
    fs::rename(
        root.join("modules/first/ios/Frameworks"),
        root.join("saved"),
    )
    .unwrap();
    let package = root.join("modules/other/apple/SDK/Card");
    fs::create_dir_all(&package).unwrap();
    fs::write(package.join("Package.swift"), "").unwrap();
    let packaged = resolve(&plan, root, Target::Ios).unwrap();
    assert!(packaged.has_swift_packages() && packaged.may_embed_controller());
    assert!(packaged.may_supply_history());
    assert!(packaged.measures_native_views());
    assert!(providers.providers[0].bindings.contains("FirstModule.self"));
    assert!(providers.providers[1].bindings.contains("OtherModule.self"));
    assert!(resolve(&plan, root, Target::Macos).is_err());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(
            root.join("app.json"),
            root.join("modules/first/ios/Other.swift"),
        )
        .unwrap();
        assert!(resolve(&plan, root, Target::Ios).is_err());
    }
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "builds a transitive SwiftPM graph and runs two AppKit providers"]
fn isolated_swift_targets_share_one_runtime_and_retire_each_mount() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path();
    let mut plan = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.providers","name":"Providers"},"packages":["local/one","local/two"],
           "grants":["media.camera","auth.redirect"],
           "apple":{"permissions":{"NSCameraUsageDescription":"Scan item codes."}},
           "protocol_handlers":[{"protocol":"appauth","url":"/authorize?url=%s"}]}"#,
    )
    .unwrap();
    for (name, title) in [("one", "One"), ("two", "Two")] {
        let package = format!("local/{name}");
        plan.add_view(
            &local::view_tag(&package, "tap-view"),
            (&package, &package),
            false,
            &[],
            "",
        );
        let dir = app.join("modules").join(name);
        let sdk = dir.join("macos/SDK").join(format!("{title}Reader"));
        let sources = sdk.join("Sources").join(format!("{title}Reader"));
        fs::create_dir_all(&sources).unwrap();
        if name == "one" {
            let shared = sdk.join("Dependencies/Shared/Sources/Shared");
            fs::create_dir_all(&shared).unwrap();
            fs::write(shared.join("Marker.txt"), title).unwrap();
            fs::write(
                shared.join("Shared.swift"),
                "import Foundation\npublic func marker() -> Bundle { Bundle.module }",
            )
            .unwrap();
            fs::write(
                sdk.join("Dependencies/Shared/Package.swift"),
                r#"// swift-tools-version: 6.0
import PackageDescription
let package = Package(name:"Shared", products:[.library(name:"Shared",targets:["Shared"])],
  targets:[.target(name:"Shared",resources:[.copy("Marker.txt")])])
"#,
            )
            .unwrap();
            fs::write(
                sdk.join("Package.swift"),
                r#"// swift-tools-version: 6.0
import PackageDescription
let package = Package(name:"Reader", products:[.library(name:"Reader",targets:["Reader"])],
  dependencies:[.package(path:"Dependencies/Shared")],
  targets:[.target(name:"Reader",dependencies:[.product(name:"Shared",package:"Shared")])])
"#
                .replace("Reader", &format!("{title}Reader")),
            )
            .unwrap();
        } else {
            fs::write(
                sdk.join("Package.swift"),
                r#"// swift-tools-version: 6.0
import PackageDescription
let package = Package(name:"TwoReader", products:[.library(name:"TwoReader",targets:["TwoReader"])],
  targets:[.target(name:"TwoReader")])
"#,
            )
            .unwrap();
        }
        fs::write(
            sources.join("Reader.swift"),
            format!("public func readLabel() -> String {{ \"{title}\" }}"),
        )
        .unwrap();
        fs::write(
            dir.join("module.contract"),
            format!(
                "{READING_TYPES}type Task = {{ title: string }}
type Row = {{ id: int, exactCheckedIntegers: boolean }}
type Deadline = {{ due: number?, day: string }}
type WordPage = {{ rows: Row[], payload: bytes }}
type UndoArgs = {{ changed: boolean, remaining: number }}
type exactCheckedIntegers = {{ encoder: int, fields: int, checked: int }}
module:
  requires media.camera
  requires auth.redirect
  async read(default: string) -> string
  async echo(value: bytes) -> bytes
  async reading(self: number?) -> default
  async report(input: Report) -> Report
  async latest() -> Row
  async deadline(present: bool) -> Deadline
  async exactCheckedIntegers(exactCheckedIntegers: exactCheckedIntegers) -> int
  value self: string
  stream init: Task latest-value
  stream words: WordPage latest-value
  stream counted(self: int, label: string?): string lossless(4)
  stream shown(payload: bytes, class: string): Task latest-value
  view tap-view:
    prop class: string
    event import(value: string)
    command default(inout: string) once
    command undo(count: number) -> UndoArgs once
    command inspect(inout: bytes) -> bytes once
    command index() -> int once
    command selection() -> string? once
"
            ),
        )
        .unwrap();
        fs::write(
            dir.join("macos/Provider.swift"),
            include_str!("../../../tests/native_views/Provider.swift").replace("NAME", title),
        )
        .unwrap();
    }
    let packages = macos(&plan, app).unwrap();
    let mut sources = vec![];
    let sdk = crate::run("xcrun", &strings(&["--sdk", "macosx", "--show-sdk-path"])).unwrap();
    let links = packages
        .attach_swift(
            &Build {
                out: app,
                cache: app,
                resources: app,
                sdk: &sdk,
                sdk_name: "macosx",
                triple: "arm64-apple-macos14",
                has_exact_modules: false,
            },
            &mut sources,
            None,
            true,
        )
        .unwrap();
    assert!(app.join("ExactModules.json").is_file());
    assert!(app.join("Shared_Shared.bundle").is_dir());
    rebuild_tests::rebuild_provider(app);
    let main = app.join("Exercise.swift");
    fs::write(&main,r##"import AppKit
import LocalOne
import LocalTwo
import enum ExactModules.ModuleCallError
import struct ExactModules.CallContext
typealias SceneNativeEvent = ExactNativeAction
@main struct Exercise {
  @MainActor static func main() async throws {
    let host = NSView()
    let manager = AppModuleHost.owned(by: host)
    let context = CallContext(sessionId: 1, generation: 1, owner: 1, requestId: 1, origin: .app, userActivation: false, foreground: true)
    let module = manager.module(LocalOneProvider())!
    precondition(module.context.developmentDataDirectory == nil)
    let bytes = try await LocalOneInvoke(module, "read", context, Data(#"{"default":"fallback"}"#.utf8))
    precondition(String(decoding: bytes, as: UTF8.self) == #""Onefallback""#)
    func checkRecord(_ reply: Data, _ expected: Data) throws {
      let actual = try JSONSerialization.jsonObject(with: reply) as! NSDictionary
      let record = try JSONSerialization.jsonObject(with: expected) as! NSDictionary
      precondition(actual == record)
    }
    for (present, due) in [(true, "978307200000"), (false, "null")] {
      let request = Data(#"{"present":\#(present)}"#.utf8)
      let reply = try await LocalOneInvoke(module, "deadline", context, request)
      try checkRecord(reply, Data(#"{"due":\#(due),"day":"2024-02-29"}"#.utf8))
    }
    let row = try await LocalOneInvoke(module, "latest", context, Data("{}".utf8))
    try checkRecord(row, Data(#"{"id":1,"exactCheckedIntegers":true}"#.utf8))
    let args = Data(#"{"exactCheckedIntegers":{"encoder":1,"fields":2,"checked":3}}"#.utf8)
    let count = try await LocalOneInvoke(module, "exactCheckedIntegers", context, args)
    precondition(count == Data("6".utf8))
    let reads = (module as! OneModule).pending
    var heldReads = reads.stream.makeAsyncIterator()
    let stale = Swift.Task { @MainActor in
      defer { reads.continuation.finish() }
      return try await LocalOneInvoke(module, "reading", context, Data(#"{"self":-1}"#.utf8))
    }
    let held = await heldReads.next()!
    stale.cancel()
    for reading in [#"{"self":42}"#, #"{"self":null}"#] {
      let input = Data(reading.utf8)
      let reply = try await LocalOneInvoke(module, "reading", context, input)
      try checkRecord(reply, input)
    }
    // JSONEncoder rejects NaN if the adapter starts encoding the cancelled read.
    held.resume(returning: .nan)
    do {
      _ = try await stale.value
      fatalError("cancelled read returned a reply")
    } catch is CancellationError {}
    for report in [
      #"{"id":"a","label":null,"flag":null,"reading":null,"samples":null,"values":[1,null]}"#,
      #"{"id":"b","label":"","flag":false,"reading":{"self":null},"samples":[0],"values":[]}"#
    ] {
      let input = Data(#"{"input":\#(report)}"#.utf8)
      let reply = try await LocalOneInvoke(module, "report", context, input)
      try checkRecord(reply, Data(report.utf8))
    }
    let echo = try await LocalOneInvoke(module, "echo", context, Data(#"{"value":"YWJj","extra":1}"#.utf8))
    precondition(String(decoding: echo, as: UTF8.self) == #""YWJj""#)
    for invalid in [#"{"value":"AB=="}"#, #"{"value":null}"#, "{}"] {
      do {
        _ = try await LocalOneInvoke(module, "echo", context, Data(invalid.utf8))
        fatalError("invalid bytes were accepted")
      } catch ModuleCallError.declaredRefusal {}
    }
    let sdk = ExactSDKHost(anchor: host)
    let owner = module.context
    let request = CallContext(sessionId: 1, generation: 7, owner: 1, requestId: 2, origin: .userGesture, userActivation: true, foreground: true)
    let other = CallContext(sessionId: 1, generation: 7, owner: 2, requestId: 3, origin: .userGesture, userActivation: true, foreground: true)
    sdk.begin(request, live: { true })
    sdk.begin(other, live: { true })
    sdk.bind(owner, request, grants: [])
    sdk.bind(owner, other, grants: [])
    do {
      _ = try await owner.request(.camera,for:request)
      fatalError("camera request skipped grant check")
    } catch {}
    do {
      let _: String = try await owner.present(request) { _,_ in fatalError("presentation without a window") }
      fatalError("headless presentation")
    } catch {}
    let started=AsyncStream<Void>.makeStream()
    var pending: ExactSDKReply<String>?
    var revoked = 0
    let task = Swift.Task { @MainActor in
      try await owner.withSDKResult(request, facility: "reader") { (reply: ExactSDKReply<String>) in
        pending = reply
        started.continuation.yield(())
        return { revoked += 1 }
      }
    }
    for await _ in started.stream { break }
    precondition(pending != nil)
    do {
      let _: String = try await owner.withSDKResult(other, facility: "reader") { _ in fatalError("overlap") }
      fatalError("duplicate facility reservation")
    } catch {}
    sdk.retire(2)
    let cancelled = await task.result
    if case .success = cancelled { fatalError("retired result delivered") }
    precondition(revoked == 1 && pending!.send("late") == false)
    let answer: String = try await owner.withSDKResult(other, facility: "reader") { reply in
      precondition(reply.send("fresh") && !reply.send("duplicate"))
      return {}
    }
    precondition(answer == "fresh")
    do {
      let _: String = try await owner.withSDKResult(other, facility:"reader") { reply in
        precondition(reply.send("already queued"))
        sdk.retire(3)
        return {}
      }
      fatalError("result resumed after retirement")
    } catch ModuleCallError.cancelled(let id) { precondition(id == 3) }
    sdk.begin(other, live: { true })
    sdk.bind(owner, other, grants: [])
    do {
      let _: String = try await owner.withSDKResult(other, facility:"reader") { reply in
        precondition(reply.fail(ModuleCallError.busy(resource: "late")))
        sdk.retire(3)
        return {}
      }
      fatalError("error resumed after retirement")
    } catch ModuleCallError.cancelled(let id) { precondition(id == 3) }
    sdk.close()
    try await verifyLatestDelivery()
    let status = try await LocalOneInvoke(module, "self", context, Data())
    precondition(status == Data(#""status""#.utf8))
    var published: Data?
    let terminal = try await LocalOneInvoke(module, "init", context, Data()) { sample in
      published = sample
      return true
    }
    let expected = Data(#"{"title":"last"}"#.utf8)
    precondition(published == expected && terminal == expected)
    let page = try await LocalOneInvoke(module, "words", context, Data()) { _ in true }
    try checkRecord(page, Data(#"{"rows":[{"id":1,"exactCheckedIntegers":true}],"payload":"AAEC"}"#.utf8))
    var counted = [String]()
    do {
      let args = Data(#"{"self":2,"label":null}"#.utf8)
      _ = try await LocalOneInvoke(module, "counted", context, args) { sample in
        counted.append(String(decoding: sample, as: UTF8.self))
        return true
      }
      fatalError("lost the error of a stream")
    } catch ModuleCallError.busy {}
    precondition(counted == [#""none0""#, #""none1""#])
    let bytes3 = Data(#"{"payload":"AAEC","class":"bytes"}"#.utf8)
    let shown = try await LocalOneInvoke(module, "shown", context, bytes3) { _ in true }
    precondition(shown == Data(#"{"title":"bytes 3"}"#.utf8))
    (module as! OneModule).rowID = .max
    do {
      _ = try await LocalOneInvoke(module, "words", context, Data()) { _ in
        fatalError("published an unsafe integer")
      }
      fatalError("accepted an unsafe integer")
    } catch let refusal as _ExactUnsafeInteger {
      precondition(refusal.message.contains("rows[].id"))
    }
    let mount = NativeMount()
    var received = [String]()
    func show(_ name: String, _ generation: UInt32) {
      try! mount.configure(owner: host, parent: host, node: 1, generation: generation, payload: "local-s3-\(name)-tap-view\0{\"@exact:id\":\"panel\",\"class\":\"initial\"}") {
        _, value in received.append(value)
      }
    }
    show("one", 0)
    mount.instance!.events.message("uncommitted")
    precondition(received.isEmpty)
    manager.applied(false)
    precondition(host.subviews.isEmpty)
    show("one", 1)
    manager.applied(true)
    let old = mount.instance!
    let focus = manager.capture(tag: "local-s3-one-tap-view", id: "panel", command: "default", args: ["inout": "focus"])
    let unit = Data("null".utf8)
    precondition(try! focus() == unit)
    show("one", 1)
    precondition(old === mount.instance)
    show("one", 2)
    manager.applied(true)
    precondition(old !== mount.instance && (try! focus()) == nil)
    old.events.message("late")
    show("two", 2)
    manager.applied(true)
    let next = mount.instance!
    next.events.message("fresh")
    mount.teardown()
    next.events.message("late")
    AppModuleHost.detach(from: host)
    let event = try JSONSerialization.jsonObject(with: Data(received[0].utf8)) as! [String: Any]
    precondition(event["exact:event"] as? String == "import" && event["args"] as? [String] == ["focus"])
    precondition(received.dropFirst() == ["fresh"] && host.subviews.isEmpty)
    precondition(manager.module(LocalTwoProvider()) == nil)
    try verifyCommandReplies()
    await verifyRequestRetirement()
    refusePresentations()
    await verifyScreenWait()

    let first = NSView(), second = NSView()
    let a = NativeMount(), b = NativeMount()
    let tag = "local-s3-one-tap-view"
    var deliveries: [Int] = []
    func bind(_ mount: NativeMount, _ owner: NSView, _ id: String, _ node: UInt32) {
      try! mount.configure(owner: owner, parent: owner, node: node, generation: 1,
          payload: tag + "\0{\"@exact:id\":\"\(id)\",\"class\":\"initial\"}") {
        _,_ in deliveries.append(Int(node))
      }
      AppModuleHost.owned(by: owner).applied(true)
    }
    func target(_ owner: NSView, _ id: String) -> () -> Bool {
      let apply = AppModuleHost.owned(by: owner).capture(tag: tag, id: id, command: "default", args: ["inout": "focus"])
      return { try! apply() == unit }
    }
    bind(a, first, "box", 1)
    bind(b, second, "box", 2)
    let before = target(first, "box")
    precondition(before() && target(second, "box")() && deliveries == [1,2])
    bind(a, first, "renamed", 1)
    precondition(!before() && !target(first, "box")(), "old ID still accepted")
    let current = target(first, "renamed")
    precondition(current() && deliveries == [1,2,1])
    bind(b, first, "renamed", 2)
    precondition(!target(second, "box")() && !current() && !target(first, "renamed")(), "ambiguous ID")
    b.teardown()
    precondition(target(first, "renamed")() && deliveries == [1,2,1,1])
    a.teardown()
    AppModuleHost.detach(from: first)
    AppModuleHost.detach(from: second)
  }
}
"##).unwrap();
    let bin = app.join("exercise");
    // Optimized like the runtime: see `development_flags` on shared copies of
    // `withCheckedContinuation`.
    let mut command = strings(&[
        "swiftc",
        "-Osize",
        "-assert-config",
        "Debug",
        "-target",
        "arm64-apple-macos14",
        "-parse-as-library",
        "-I",
        &app.display().to_string(),
        "-o",
        &bin.display().to_string(),
    ]);
    sources.push(root().join("apple/native-views/Samples.swift"));
    sources.push(root().join("apple/native-views/LatestSamples.swift"));
    sources.push(root().join("apple/tool/tests/native_views/LatestDelivery.swift"));
    sources.push(root().join("apple/tool/tests/native_views/NativeRequests.swift"));
    sources.push(root().join("apple/native-views/CallNotice.swift"));
    sources.push(main);
    command.extend(sources.iter().map(|p| p.display().to_string()));
    command.extend(links);
    crate::run_swift(&command, app).unwrap();
    let library = swift_archive(app, "LocalOne");
    let args = strings(&["dwarfdump", "--debug-line", library.to_str().unwrap()]);
    let lines = crate::run("xcrun", &args).unwrap();
    assert!(lines.contains("Provider.swift"));
    let ran = std::process::Command::new(&bin)
        .env("EXACT_MAC_DEVELOPMENT_DATA", app)
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&ran.stderr);
    assert!(ran.status.success(), "{log}");
    let notices: Vec<_> = log
        .lines()
        .filter_map(|line| line.split_once("Exact refused ")?.1.split_once(':'))
        .map(|(call, _)| call)
        .collect();
    assert_eq!(
        notices,
        ["local/one.pick (action save)", "local/one.pick"],
        "{log}"
    );
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "executes the Swift frame dispatcher with a reentrant session shutdown"]
fn cancelling_a_timer_or_frame_prevents_queued_callbacks() {
    let app = tempfile::tempdir().unwrap();
    let file = app.path().join("Frames.swift");
    let source = include_str!("../../../../../modules/apple-runtime/ExactAppModules.swift");
    fs::write(
        &file,
        source.to_owned()
            + r#"
extension ExactModuleContext {
    func verify() async {
        var fired = [String]()
        let timer = after(60000) { fired.append("timer") }
        timers.values.first!.fire()
        timer.stop()
        let frame = frames { _ in fired.append("frame") }
        frame.stop()
        fireFrames(timestamp: 1)
        await withCheckedContinuation { continuation in
            Task { @MainActor in continuation.resume() }
        }
        precondition(fired.isEmpty, "delivered after stop: \(fired)")
        var count = 0
        let tickets = (0..<2).map { _ in
            frames { _ in
                count += 1
                self.close()
            }
        }
        withExtendedLifetime(tickets) { fireFrames(timestamp: 1) }
        precondition(count == 1, "callback ran after the owner closed")
    }
}
@main struct Exercise {
    @MainActor static func main() async { await ExactModuleContext().verify() }
}
"#,
    )
    .unwrap();
    let bin = app.path().join("frames");
    crate::run_swift(
        &strings(&[
            "swiftc",
            "-swift-version",
            "6",
            "-parse-as-library",
            "-target",
            "arm64-apple-macos14",
            file.to_str().unwrap(),
            "-o",
            bin.to_str().unwrap(),
        ]),
        app.path(),
    )
    .unwrap();
    crate::run(bin.to_str().unwrap(), &[]).unwrap();
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "builds the macOS voice meter and recording reader with Xcode"]
fn macos_recording_level_rejects_a_late_start() {
    let media = root().join("modules/packages/media");
    let app = media.join("tests/meter");
    let contract::PortCompiled::Ordinary(plan, _) =
        contract::compile_path_ported_for_target(&app.join("app.contract"), "macos").unwrap()
    else {
        panic!("expected an ordinary app")
    };
    let mut packages = macos(&plan, &app).unwrap();
    packages.picked_files = true;
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path();
    let sdk = crate::run("xcrun", &strings(&["--sdk", "macosx", "--show-sdk-path"])).unwrap();
    let ctx = Build {
        out,
        cache: out,
        resources: out,
        sdk: &sdk,
        sdk_name: "macosx",
        triple: "arm64-apple-macos14",
        has_exact_modules: false,
    };
    packages.attach(&ctx, &mut Vec::new()).unwrap();
    let bin = out.join("recording");
    let mut args = strings(&[
        "swiftc",
        "-swift-version",
        "6",
        "-sdk",
        ctx.sdk,
        "-target",
        ctx.triple,
        "-I",
        out.to_str().unwrap(),
        "-L",
        out.to_str().unwrap(),
        "-lExactAppModules",
        "-lExactModules",
        "-o",
        bin.to_str().unwrap(),
    ]);
    args.extend(
        [
            out.join("ExactMediaBindings.swift"),
            media.join("swift/ExactMedia.swift"),
            media.join("swift/Voice.swift"),
            media.join("swift/RecordingProvider.swift"),
            media.join("swift/RecordingLevel.swift"),
            media.join("tests/ios/AudioInput.swift"),
            media.join("tests/macos/RecordingTest.swift"),
        ]
        .map(|p| p.display().to_string()),
    );
    crate::run_swift(&args, out).unwrap();
    crate::run(bin.to_str().unwrap(), &[]).unwrap();
}

#[test]
fn seeded_ios_location_follows_the_selected_recorder() {
    use exact_apple_stamp::plist::{render_info_plist, PlistOptions};
    let probe = root().join("apple/tool/tests/fixtures/track-probe");
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path();
    let entry = app.join("app.contract");
    for path in [
        "app.contract",
        "modules/recorder/module.contract",
        "modules/recorder/ios/Recorder.swift",
    ] {
        let dest = app.join(path);
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        fs::copy(probe.join(path), dest).unwrap();
    }
    let mut manifest = contract::Manifest::read(&probe).unwrap();
    let key = "NSLocationWhenInUseUsageDescription";
    let grant = "geolocation.background-updates";
    let compile = |doc: &serde_json::Value| {
        fs::write(app.join("app.json"), doc.to_string()).unwrap();
        contract::compile_path(&entry).unwrap()
    };
    let plist = |packages: &Packages, manifest: &contract::Manifest| {
        let mut opts = PlistOptions::minimal(&manifest.id, &manifest.name)
            .with_background_tasks(manifest)
            .unwrap();
        packages.apply_plist(&mut opts);
        render_info_plist(&opts)
    };
    let recorder = ios(&compile(&manifest.json), app).unwrap();
    let xml = plist(&recorder, &manifest);
    assert!(xml.contains("<key>UIBackgroundModes</key><array><string>location</string></array>"));
    assert!(!xml.contains("BGTaskSchedulerPermittedIdentifiers"));
    assert!(!recorder.needs_capture_permission());
    assert!(recorder.providers[0]
        .bindings
        .contains("case \"start\":\n    guard context.userActivation && context.foreground"));
    let registry = |packages: &Packages| {
        let mut out = String::new();
        packages.emit_registration(&mut out, Composition::Embedded);
        out
    };
    let launch = "resolve(LocalRecorderProvider()) { LocalRecorderLaunch(module) }";
    assert!(registry(&recorder).contains(launch));
    assert!(recorder.providers[0].bindings.contains("?.launch()"));
    assert!(!recorder.can_reuse_host());
    let hooked = |packages: &Packages| {
        let mut out = Vec::new();
        packages.add_host_sources("iphoneos", &mut out);
        out.iter().any(|path| path.ends_with("ModuleLaunch.swift"))
    };
    assert!(hooked(&recorder));
    assert!(recorder.can_register());
    let mut installed = String::new();
    recorder.emit_registration(&mut installed, Composition::Installed(app));
    assert!(installed.contains(launch));
    assert!(!installed.contains("AppModuleHost"));

    let map = app.join("modules/map");
    fs::create_dir_all(map.join("ios")).unwrap();
    fs::write(map.join("ios/Map.swift"), "").unwrap();
    fs::write(
        map.join("module.contract"),
        "module:\n  requires geolocation\n  async locate() -> bool\n",
    )
    .unwrap();
    manifest.json["packages"] = serde_json::json!(["local/map", "local/recorder"]);
    manifest.json["link"] = serde_json::json!(["local/map"]);
    manifest.json["apple"]["permissions"][key] = "  Record the route while locked.  ".into();
    manifest.json["background_tasks"] = serde_json::json!([
        {"id":"sync","kind":"refresh","handler":"sync"},
        {"id":"upload","kind":"processing","handler":"upload"}
    ]);
    let both = ios(&compile(&manifest.json), app).unwrap();
    let xml = plist(&both, &manifest);
    assert!(xml.contains(&format!(
        "<key>{key}</key><string>Record the route while locked.</string>"
    )));
    assert!(xml.contains(
        "<key>UIBackgroundModes</key><array><string>fetch</string>\
         <string>location</string><string>processing</string></array>"
    ));
    assert!(xml.contains(
        "<key>BGTaskSchedulerPermittedIdentifiers</key><array>\
         <string>org.example.trackprobe.processing.network</string>\
         <string>org.example.trackprobe.refresh</string></array>"
    ));

    manifest
        .json
        .as_object_mut()
        .unwrap()
        .remove("background_tasks");
    fs::write(&entry, "component App:\n  view:\n    text \"Map\"\n").unwrap();
    for link in [serde_json::json!([]), serde_json::json!(["local/map"])] {
        manifest.json["link"] = link;
        let unused = compile(&manifest.json);
        let errors = crate::admit_ios_plan(&unused, app, false).unwrap_err();
        assert!(
            errors.iter().any(|e| e.message.contains(grant)),
            "{errors:?}"
        );
    }
    manifest.json["grants"] = serde_json::json!(["geolocation"]);
    let remaining = ios(&compile(&manifest.json), app).unwrap();
    let mut expected = PlistOptions::minimal(&manifest.id, &manifest.name);
    expected
        .usage_descriptions
        .insert(key.into(), "Record the route while locked.".into());
    assert_eq!(plist(&remaining, &manifest), render_info_plist(&expected));
    assert_eq!(remaining.providers.len(), 1);
    assert_eq!(remaining.providers[0].module, "LocalMap");
    assert!(!registry(&remaining).contains("launchAppModules"));
    assert!(!hooked(&remaining));
    assert!(remaining.can_reuse_host());
    let release = |p: &Packages| {
        serde_json::from_slice::<local::Release>(p.receipt.as_ref().unwrap()).unwrap()
    };
    let (full, subset) = (release(&both), release(&remaining));
    full.check(&subset).unwrap();
    assert!(subset
        .delivery_capabilities()
        .is_subset(&full.delivery_capabilities()));
}

#[test]
fn only_exit_readers_link_metric_kit() {
    let examples = root().join("modules/packages/device/tests");
    let both = tempfile::tempdir().unwrap();
    fs::copy(
        examples.join("exits/app.json"),
        both.path().join("app.json"),
    )
    .unwrap();
    fs::write(
        both.path().join("app.contract"),
        format!(
            r#"use exitReasons, ExitReason, networkChanges, NetworkState from "{}"
component App:
  resource exits = exitReasons() as shape ExitReason[] else empty()
  resource link = networkChanges() as shape NetworkState
  view:
    text `${{exits.length}} ${{link.connection}}`
"#,
            local::device::PACKAGE_ID,
        ),
    )
    .unwrap();
    for host in ["ios", "macos"] {
        for (app, exits, core) in [
            (examples.join("exits"), true, false),
            (examples.join("reconnect"), false, true),
            (both.path().to_owned(), true, true),
        ] {
            let contract::PortCompiled::Ordinary(plan, _) =
                contract::compile_path_ported_for_target(&app.join("app.contract"), host).unwrap()
            else {
                panic!()
            };
            let packages = if host == "ios" {
                ios(&plan, &app)
            } else {
                macos(&plan, &app)
            }
            .unwrap();
            let files = &packages.providers[0].sources;
            let links = |file| files.iter().any(|path| path.ends_with(file));
            assert_eq!(links("ExitReasons.swift"), exits);
            assert_eq!(links("DeviceModule.swift"), !core);
            assert_eq!(links("ExactDevice.swift"), core);
            assert_eq!(
                packages.providers[0]
                    .bindings
                    .contains("provider.exitReasons("),
                exits
            );
        }
    }
}
