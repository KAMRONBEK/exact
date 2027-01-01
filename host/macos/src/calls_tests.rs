use super::*;
use std::fs;

fn app(files: &[(&str, &str)]) -> (tempfile::TempDir, Plan, MacosAppConfig) {
    let app = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| fs::write(app.path().join(name), text).unwrap();
    write(
        "app.contract",
        "component App:\n  resource fast = quick(2) as shape string\n  resource slow = script(3) as shape string\n  view:\n    column:\n      text fast\n      text slow\n",
    );
    write("app.rs", "struct A;\n\nexact_app::export!(A: quick);\n");
    write(
        "app.ts",
        "export function script(n: number): string {\n  return `${n}`;\n}\n",
    );
    for (name, text) in files {
        write(name, text);
    }
    let plan = crate::build::compile_app_plan(app.path()).unwrap().0;
    let config = MacosAppConfig::load(app.path()).unwrap();
    (app, plan, config)
}

#[test]
fn app_ts_answers_what_app_rs_does_not() {
    let (app, plan, config) = app(&[]);
    let build = |config: &_| compile(&plan, app.path(), config, false, false);
    assert!(build(&config).unwrap().is_some());

    fs::remove_file(app.path().join("app.ts")).unwrap();
    let missing = build(&config).unwrap_err();
    assert!(
        missing.starts_with("Missing app.ts for script."),
        "{missing}"
    );

    let both = "struct A;\n\nexact_app::export!(A: quick, script);\n";
    fs::write(app.path().join("app.rs"), both).unwrap();
    assert_eq!(build(&config), Ok(None));
}

#[test]
fn a_source_that_both_files_answer_is_refused() {
    let both = "export const quick = (n: number) => `${n}`;\nexport const script = quick;\n";
    let (app, plan, config) = app(&[("app.ts", both)]);
    let refusal = compile(&plan, app.path(), &config, false, false).unwrap_err();
    assert_eq!(
        refusal,
        "app.rs and app.ts both answer `quick`. Remove it from one of them."
    );
}

#[test]
fn app_rs_combines_with_store_and_delivery_and_refuses_store_overlap() {
    let (app, plan, mut config) = app(&[]);
    let refusal =
        |config: &_, origin| compile(&plan, app.path(), config, origin, false).unwrap_err();
    config.store = true;
    fs::write(app.path().join("store.rs"), "pub struct Store;\n").unwrap();
    // Without storeSources, combining store.rs with app.rs/app.ts asks to list storeSources.
    assert!(refusal(&config, false).contains("host.macos.storeSources"));
    // Overlapping source between app.rs and storeSources is refused.
    config.store_sources = vec!["quick".into()];
    assert!(refusal(&config, false).contains("app.rs and store.rs both answer `quick`"));
    // Disjoint storeSources beside app.rs (without app.ts) compiles and keeps uses_app_code = true.
    fs::remove_file(app.path().join("app.ts")).unwrap();
    config.store_sources = vec!["script".into()];
    let prov = compile_mapped(&plan, app.path(), None, &config, Session::App, false, None).unwrap();
    assert!(prov.uses_app_code);
    assert!(prov.ibc.is_none());
    // Signed updates (delivery.json) combine cleanly with app.rs + app.ts.
    config.store = false;
    config.store_sources.clear();
    fs::write(
        app.path().join("app.ts"),
        "export function script(n: number): string { return `${n}`; }\n",
    )
    .unwrap();
    fs::write(app.path().join("delivery.json"), "{}").unwrap();
    let prov = compile_mapped(&plan, app.path(), None, &config, Session::App, false, None).unwrap();
    assert!(prov.uses_app_code);
    assert!(prov.ibc.is_some());
}

#[test]
fn only_an_app_with_app_rs_links_a_library() {
    let (_app, plan, config) = app(&[]);
    let links = |config: &_| {
        // A development host of its own, for an app that the shared one cannot open.
        let mut development = crate::select::select_for_plan(&plan, config, false);
        development.archive_plan.ibex_carrier = true;
        let swift = crate::build::emit_links(&development).1;
        assert!(swift.contains("let hasAppCode"));
        let selected = crate::select::select_for_plan(&plan, config, true);
        (
            selected.archive_plan.app_code,
            crate::build::emit_links(&selected).1,
        )
    };
    let (selected, swift) = links(&config);
    assert!(
        selected
            && swift.contains(
                "func loadAppCodeLibraries() -> UnsafeRawPointer? { exact_app_libraries() }"
            )
            && swift.contains("exact_app_libraries_install(worker, loadAppCodeLibraries())")
    );
    let (selected, swift) = links(&MacosAppConfig {
        app_code: false,
        ..config
    });
    assert!(!selected && !swift.contains("exact_app_libraries"));
    assert!(!swift.contains("dlopen"));
}

#[test]
fn every_worker_of_a_collection_takes_the_plan_of_its_window() {
    let (_app, plan, config) = app(&[]);
    for (script, app_code) in [(true, false), (false, true), (true, true)] {
        let mut selected = crate::select::select_for_plan(&plan, &config, true);
        selected.origin = true;
        selected.archive_plan.ibex_carrier = script;
        selected.archive_plan.app_code = app_code;
        selected.archive_plan.app_services.streams = app_code;
        let (header, swift) = crate::build::emit_links(&selected);
        assert!(header.contains("*exact_origin_calls_start(void *"));
        assert!(!header.contains("exact_mac_calls_start_in_app"));
        assert_eq!(
            header.contains("exact_origin_app_calls_pump_frame"),
            app_code
        );
        assert!(!header.contains("bool exact_mac_calls_pump_frame("));
        assert!(swift.contains("let exact_mac_calls_start_in_app = exact_origin_calls_start\n"));
    }
}

#[test]
fn app_c_and_swift_coexist_with_app_ts_and_main_apps_are_never_refused() {
    // 1. app.c and app.swift coexist with app.ts and enforce host.macos.minimumOS for Swift.
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| fs::write(dir.path().join(name), text).unwrap();
    write(
        "app.contract",
        "component App:\n  resource fast = quick(2) as shape string\n  resource slow = script(3) as shape string\n  view:\n    column:\n      text fast\n      text slow\n",
    );
    write("app.c", "EXACT_EXPORT(App, quick, iosOnly);\n");
    write(
        "helpers.ts",
        "export function script(n: number): string { return `${n}`; }\n",
    );
    write("app.ts", "export * from './helpers';\n");
    let plan = crate::build::compile_app_plan(dir.path()).unwrap().0;
    let config = MacosAppConfig::load(dir.path()).unwrap();
    assert!(config.app_code);
    let provider =
        compile_mapped(&plan, dir.path(), None, &config, Session::App, false, None).unwrap();
    assert!(provider.ibc.is_some() && provider.uses_app_code);

    // Duplicate exported through `export *` in app.ts is refused.
    write(
        "helpers.ts",
        "export function quick(n: number): string { return `${n}`; }\nexport function script(n: number): string { return `${n}`; }\n",
    );
    let dup = compile(&plan, dir.path(), &config, false, false).unwrap_err();
    assert_eq!(
        dup,
        "app.c and app.ts both answer `quick`. Remove it from one of them."
    );
    write(
        "helpers.ts",
        "export function script(n: number): string { return `${n}`; }\n",
    );
    fs::remove_file(dir.path().join("app.c")).unwrap();

    // Swift is refused below macOS 14.0 and coexists with app.ts at default macOS 14.0+.
    write(
        "app.swift",
        "let exactApp = exactExport(Notes.self, \"quick\")\n",
    );
    let mut config_13 = MacosAppConfig::load(dir.path()).unwrap();
    config_13.minimum_os = "13.0".to_owned();
    let min_err = compile(&plan, dir.path(), &config_13, false, false).unwrap_err();
    assert!(
        min_err.contains("host.macos.minimumOS") && min_err.contains("14.0"),
        "{min_err}"
    );
    let config_14 = MacosAppConfig::load(dir.path()).unwrap();
    assert!(compile(&plan, dir.path(), &config_14, false, false)
        .unwrap()
        .is_some());

    // 2. Parity group for apps that built on main: app.rs alone, app.ts alone, both, platform
    // condition, preview (unused compiled code sets `uses_app_code = false`), and macOS widget.
    let parity = tempfile::tempdir().unwrap();
    let pwrite = |name: &str, text: &str| fs::write(parity.path().join(name), text).unwrap();
    pwrite(
        "app.json",
        r#"{"app":{"id":"dev.exact.parity","name":"Parity"}}"#,
    );
    pwrite(
        "app.contract",
        "component App:\n  resource fast = quick(2) as shape string\n  resource slow = script(3) as shape string\n  view:\n    column:\n      text fast\n      text slow\n\ncomponent StaticPreview:\n  view:\n    text \"preview\"\n",
    );
    // app.ts alone (with `export *`)
    pwrite(
        "helpers.ts",
        "export function quick(n: number): string { return `${n}`; }\nexport function script(n: number): string { return `${n}`; }\n",
    );
    pwrite("app.ts", "export * from './helpers';\n");
    let full_plan = crate::build::compile_app_plan(parity.path()).unwrap().0;
    let ts_only_cfg = MacosAppConfig::load(parity.path()).unwrap();
    let ts_only = compile_mapped(
        &full_plan,
        parity.path(),
        None,
        &ts_only_cfg,
        Session::App,
        false,
        None,
    )
    .unwrap();
    assert!(ts_only.ibc.is_some() && !ts_only.uses_app_code);

    // app.rs alone (also declaring extra `iosOnly` and `widgetFeed` sources)
    fs::remove_file(parity.path().join("app.ts")).unwrap();
    pwrite(
        "app.rs",
        "struct A;\nexact_app::export!(A: quick, script, iosOnly, widgetFeed);\n",
    );
    let rs_only_cfg = MacosAppConfig::load(parity.path()).unwrap();
    let rs_only = compile_mapped(
        &full_plan,
        parity.path(),
        None,
        &rs_only_cfg,
        Session::App,
        false,
        None,
    )
    .unwrap();
    assert!(rs_only.ibc.is_none() && rs_only.uses_app_code);

    // Preview using zero app sources: passes AND `uses_app_code == false` (not built/linked).
    let preview_plan =
        contract::compile("component StaticPreview:\n  view:\n    text \"preview\"\n").unwrap();
    let preview_res = compile_mapped(
        &preview_plan,
        parity.path(),
        None,
        &rs_only_cfg,
        Session::App,
        false,
        None,
    )
    .unwrap();
    assert!(preview_res.ibc.is_none() && !preview_res.uses_app_code);

    // Platform-conditioned contract where macOS calls only `script` (in app.ts) while `app.rs`
    // only exports `iosOnly`: passes AND `uses_app_code == false`.
    pwrite("app.rs", "struct A;\nexact_app::export!(A: iosOnly);\n");
    pwrite(
        "app.ts",
        "export function script(n: number): string { return `${n}`; }\n",
    );
    let mac_subset = contract::compile(
        "component App:\n  resource slow = script(3) as shape string\n  view:\n    text slow\n",
    )
    .unwrap();
    let subset_res = compile_mapped(
        &mac_subset,
        parity.path(),
        None,
        &rs_only_cfg,
        Session::App,
        false,
        None,
    )
    .unwrap();
    assert!(subset_res.ibc.is_some() && !subset_res.uses_app_code);

    // macOS widget with a refresh source beside app.rs + app.ts.
    pwrite(
        "app.json",
        r#"{"app":{"id":"dev.exact.parity","name":"Parity"},"widgets":[{"kind":"reading","families":["systemSmall"],"component":"Reading","props":"Props","refresh":"entries","preview":{"title":""}}]}"#,
    );
    pwrite(
        "app.rs",
        "struct A;\nexact_app::export!(A: quick, iosOnly);\n",
    );
    pwrite(
        "app.ts",
        "export function entries() { return [{ date: 1, props: { title: 'w' } }]; }\n",
    );
    pwrite(
        "app.contract",
        r#"type Props = { title: string }
component App:
  resource fast = quick(2) as shape string
  view:
    text fast
component Reading:
  props:
    title: string
  view:
    text title
"#,
    );
    let widget_plan = crate::build::compile_app_plan(parity.path()).unwrap().0;
    let widgets = exact_apple_tool::mac_widgets::select(parity.path(), &widget_plan).unwrap();
    assert!(widgets.as_ref().is_some_and(|w| w.has_refresh()));
    let widget_res = compile_mapped(
        &widget_plan,
        parity.path(),
        None,
        &rs_only_cfg,
        Session::App,
        false,
        widgets.as_ref(),
    )
    .unwrap();
    assert!(widget_res.uses_app_code);
}

#[cfg(target_os = "macos")]
#[test]
fn external_c_header_is_watched_by_macos_dev_even_after_a_failed_first_build() {
    let outer = tempfile::tempdir().unwrap();
    let shared = outer.path().join("shared");
    let app_dir = outer.path().join("app");
    let work_dir = outer.path().join("work");
    let bundle = outer.path().join("Dev.app");
    fs::create_dir_all(&shared).unwrap();
    fs::create_dir_all(&app_dir).unwrap();
    fs::create_dir_all(&work_dir).unwrap();
    let header = shared.join("h.h");
    fs::write(&header, "#define BROKEN syntax_error_here(\n").unwrap();
    fs::write(
        app_dir.join("app.contract"),
        "component App:\n  resource g = greeting() as shape string\n  view:\n    text g\n",
    )
    .unwrap();
    fs::write(
        app_dir.join("app.c"),
        r#"#include "exact_types.h"
#include "../shared/h.h"
typedef struct { int unused; } App;
static void greeting(App *a, exact_call *call) {
    (void)a;
    int x = BROKEN; (void)x;
    exact_answer_greeting(call, exact_str_lit("ok"));
}
EXACT_EXPORT(App, greeting);
"#,
    )
    .unwrap();

    let target = format!("{}-apple-darwin", std::env::consts::ARCH);
    let make_code = || app_code::Build {
        app: &app_dir,
        manifest: &serde_json::Value::Null,
        work: work_dir.clone(),
        target: &target,
        minimum: "14.0",
        plan: None,
    };

    // 1. Broken external header fails the first build, yet `c_headers` already records it.
    let mut inputs = app_code::c_headers(&app_dir, &target, "14.0");
    let first = crate::build::bundle_app_code(Some(make_code()), &bundle, Some(&mut inputs));
    assert!(
        first.is_err(),
        "broken external header must fail first build"
    );
    let canon_header = header.canonicalize().unwrap();
    assert!(
        inputs.iter().any(|p| p == &canon_header),
        "external header must be watched even after failed first build: {inputs:?}"
    );

    // 2. Fixing the external header lets the next build succeed and continues watching it.
    fs::write(&header, "#define BROKEN 42\n").unwrap();
    inputs.clear();
    crate::build::bundle_app_code(Some(make_code()), &bundle, Some(&mut inputs)).unwrap();
    assert!(bundle.join(app_code::BUNDLED).is_file());
    assert!(
        inputs.iter().any(|p| p == &canon_header),
        "external header must remain watched after successful build: {inputs:?}"
    );
}

#[test]
fn direct_only_and_unused_source_app_rs_stay_used_and_non_rust_direct_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| fs::write(dir.path().join(name), text).unwrap();
    write(
        "app.json",
        r#"{"app":{"id":"dev.exact.macdirect","name":"MacDirect"},"host":{"macos":{"minimumOS":"15.0"}}}"#,
    );
    write(
        "app.contract",
        "component App:\n  resource s = score() as shape number\n  view:\n    text `${s}`\n",
    );
    let plan = crate::build::compile_app_plan(dir.path()).unwrap().0;

    for header in [
        "exact_app::export!(direct: best);\nfn best() -> f64 { 1.0 }\n",
        "exact_app::export!(App: iosOnly; best);\nfn best() -> f64 { 1.0 }\n",
    ] {
        write("app.rs", header);
        write("app.ts", "export function score(): number { return 1; }\n");
        let config = MacosAppConfig::load(dir.path()).unwrap();
        let unused =
            compile_mapped(&plan, dir.path(), None, &config, Session::App, false, None).unwrap();
        assert!(
            !unused.uses_app_code,
            "unused app.rs without direct import should be skipped"
        );

        write(
            "app.ts",
            "import { best } from 'exact:app';\nexport function score(): number { return best(); }\n",
        );
        let used =
            compile_mapped(&plan, dir.path(), None, &config, Session::App, false, None).unwrap();
        assert!(
            used.uses_app_code && used.ibc.is_some(),
            "app.rs whose direct function app.ts imports must stay built and linked"
        );
    }
    fs::remove_file(dir.path().join("app.rs")).unwrap();

    // app.c direct functions stay built and linked on macOS just like app.rs.
    write(
        "app.c",
        "EXACT_EXPORT_DIRECT(best);\nstatic double best(void) { return 1.0; }\n",
    );
    let config = MacosAppConfig::load(dir.path()).unwrap();
    let used_c =
        compile_mapped(&plan, dir.path(), None, &config, Session::App, false, None).unwrap();
    assert!(
        used_c.uses_app_code && used_c.ibc.is_some(),
        "app.c exporting a direct function must stay built and linked"
    );
    fs::remove_file(dir.path().join("app.c")).unwrap();

    // app.swift direct functions stay built and linked on macOS just like app.rs and app.c.
    write(
        "app.swift",
        "func best() -> Double { 1.0 }\nlet exactApp = exactExport(direct: \"best\")\n",
    );
    let config = MacosAppConfig::load(dir.path()).unwrap();
    let used_swift =
        compile_mapped(&plan, dir.path(), None, &config, Session::App, false, None).unwrap();
    assert!(
        used_swift.uses_app_code && used_swift.ibc.is_some(),
        "app.swift exporting a direct function must stay built and linked"
    );
    fs::remove_file(dir.path().join("app.swift")).unwrap();

    // `code.swift.infoPlist` and `code.swift.entitlements` merge into macOS Info.plist and
    // entitlements plist cleanly.
    write(
        "app.json",
        r#"{
            "app":{"id":"dev.exact.macswift","name":"MacSwift"},
            "code":{
                "swift":{
                    "infoPlist":{"NSBluetoothAlwaysUsageDescription":"Talk to sensors"},
                    "entitlements":{"com.apple.security.device.bluetooth":true}
                }
            }
        }"#,
    );
    let swift_cfg = MacosAppConfig::load(dir.path()).unwrap();
    let plist_xml = crate::plist::render_info_plist(&swift_cfg).unwrap();
    assert!(
        plist_xml.contains("NSBluetoothAlwaysUsageDescription")
            && plist_xml.contains("Talk to sensors"),
        "{plist_xml}"
    );
    let ent_xml = crate::plist::module_entitlements_with_extra(
        &Default::default(),
        &swift_cfg.bundle_id,
        false,
        &[],
        &swift_cfg.swift_entitlements,
    );
    assert!(
        ent_xml.contains("<key>com.apple.security.device.bluetooth</key><true/>"),
        "{ent_xml}"
    );

    // Overlapping `code.swift.{infoPlist, entitlements}` must never emit duplicate `<key>`s.
    write(
        "app.json",
        r#"{
            "app":{"id":"dev.exact.macswift","name":"MacSwift"},
            "host":{"macos":{"appTransportSecurity":{"allowsLocalNetworking":true}}},
            "code":{
                "swift":{
                    "infoPlist":{
                        "NSAppTransportSecurity":{"NSAllowsArbitraryLoads":true}
                    },
                    "entitlements":{
                        "com.apple.security.application-groups":["group.dev.exact.extra"],
                        "keychain-access-groups":["$(AppIdentifierPrefix)dev.exact.shared"]
                    }
                }
            }
        }"#,
    );
    let overlap_cfg = MacosAppConfig::load(dir.path()).unwrap();
    let overlap_plist = crate::plist::render_info_plist(&overlap_cfg).unwrap();
    assert_eq!(
        overlap_plist
            .matches("<key>NSAppTransportSecurity</key>")
            .count(),
        1,
        "duplicate NSAppTransportSecurity key:\n{overlap_plist}"
    );
    let overlap_ent = crate::plist::bundle_entitlements_with_extra(
        &Default::default(),
        &overlap_cfg.bundle_id,
        false,
        &["group.dev.exact.base"],
        Some(&overlap_cfg.bundle_id),
        &overlap_cfg.swift_entitlements,
    );
    assert_eq!(
        overlap_ent
            .matches("<key>com.apple.security.application-groups</key>")
            .count(),
        1,
        "duplicate application-groups key:\n{overlap_ent}"
    );
    assert_eq!(
        overlap_ent
            .matches("<key>keychain-access-groups</key>")
            .count(),
        1,
        "duplicate keychain-access-groups key:\n{overlap_ent}"
    );
    assert!(
        overlap_ent.contains("group.dev.exact.base"),
        "{overlap_ent}"
    );
    assert!(
        overlap_ent.contains("group.dev.exact.extra"),
        "{overlap_ent}"
    );
    assert!(overlap_ent.contains("dev.exact.shared"), "{overlap_ent}");
}

#[test]
fn multi_language_compiled_apps_combine_with_collections_delivery_actor_and_store() {
    let collection_contract = r#"type Note = { id: string, title: string }
collection notes: Note key id origin:
  order (id)
component App:
  resource a = fromCompiled() as shape string
  view:
    column:
      text a
      list virtualized=true height=200 estimated-item-height=40:
        for n in notes:
          row height=40:
            text n.title
"#;
    let actor_contract = r#"component App:
  resource a = fromCompiled() as shape string
  resource b = fromStore() as shape string
  resource c = fromActor() as shape string
  view:
    column:
      text a
      text b
      text c
"#;
    let cases = [
        ("app.cpp", "EXACT_EXPORT(App, fromCompiled);\n"),
        (
            "app.zig",
            "pub const exact_sources = .{\"fromCompiled\"};\n",
        ),
        ("app.lsr", "const EXACT_SOURCES = \"fromCompiled\"\n"),
        (
            "app.blood",
            "pub const EXACT_SOURCES: str = \"fromCompiled\"\n",
        ),
    ];
    for (file, code) in cases {
        // 1. Origin collection + delivery.json + compiled file.
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("app.contract"), collection_contract).unwrap();
        fs::write(
            dir.path().join("app.json"),
            r#"{"app":{"id":"dev.exact.mac.lang","name":"MacLang"}}"#,
        )
        .unwrap();
        fs::write(dir.path().join("delivery.json"), "{}").unwrap();
        fs::write(dir.path().join(file), code).unwrap();
        let plan = crate::build::compile_app_plan(dir.path()).unwrap().0;
        let config = MacosAppConfig::load(dir.path()).unwrap();
        let compiled = compile_mapped(
            &plan,
            dir.path(),
            None,
            &config,
            Session::Origin,
            false,
            None,
        )
        .unwrap_or_else(|e| panic!("{file} origin: {}", e.message));
        assert!(compiled.uses_app_code && compiled.ibc.is_none(), "{file}");

        // 2. dataActor in app.ts + host.macos.store + compiled file.
        let dir2 = tempfile::tempdir().unwrap();
        fs::write(dir2.path().join("app.contract"), actor_contract).unwrap();
        fs::write(
            dir2.path().join("app.json"),
            r#"{"app":{"id":"dev.exact.mac.actor","name":"MacActor"},"dataActor":{"scope":"session-reset","sources":["fromActor"]},"host":{"macos":{"store":true,"storeSources":["fromStore"]}}}"#,
        )
        .unwrap();
        fs::write(dir2.path().join("store.rs"), "// store\n").unwrap();
        fs::write(dir2.path().join(file), code).unwrap();
        fs::write(
            dir2.path().join("app.ts"),
            "export function fromActor(): string { return 'ts'; }\n",
        )
        .unwrap();
        let plan2 = crate::build::compile_app_plan(dir2.path()).unwrap().0;
        let config2 = MacosAppConfig::load(dir2.path()).unwrap();
        let compiled2 = compile_mapped(
            &plan2,
            dir2.path(),
            None,
            &config2,
            Session::App,
            false,
            None,
        )
        .unwrap_or_else(|e| panic!("{file} actor: {}", e.message));
        assert!(compiled2.uses_app_code && compiled2.ibc.is_some(), "{file}");
    }

    // In a mixed-language app (`app.rs` + `app.cpp`), overlap errors name the exporting file.
    let mixed = tempfile::tempdir().unwrap();
    fs::write(mixed.path().join("app.contract"), actor_contract).unwrap();
    fs::write(mixed.path().join("store.rs"), "// store\n").unwrap();
    fs::write(
        mixed.path().join("app.rs"),
        "exact_app::export!(App: fromCompiled);\n",
    )
    .unwrap();
    fs::write(
        mixed.path().join("app.cpp"),
        "EXACT_EXPORT(CppApp, fromStore);\n",
    )
    .unwrap();
    fs::write(
        mixed.path().join("app.ts"),
        "export function fromActor(): string { return 'ts'; }\n",
    )
    .unwrap();
    fs::write(
        mixed.path().join("app.json"),
        r#"{"app":{"id":"dev.exact.mac.mix","name":"MacMix"},"host":{"macos":{"store":true,"storeSources":["fromStore"]}}}"#,
    )
    .unwrap();
    let plan = crate::build::compile_app_plan(mixed.path()).unwrap().0;
    let config = MacosAppConfig::load(mixed.path()).unwrap();
    let store_err = compile_mapped(
        &plan,
        mixed.path(),
        None,
        &config,
        Session::App,
        false,
        None,
    )
    .err()
    .expect("app.cpp overlapping store source must fail");
    assert!(
        store_err.message.contains("app.cpp") && store_err.message.contains("fromStore"),
        "{}",
        store_err.message
    );
    fs::write(
        mixed.path().join("app.json"),
        r#"{"app":{"id":"dev.exact.mac.mix","name":"MacMix"},"dataActor":{"scope":"session-reset","sources":["fromStore"]}}"#,
    )
    .unwrap();
    let config = MacosAppConfig::load(mixed.path()).unwrap();
    let actor_err = compile_mapped(
        &plan,
        mixed.path(),
        None,
        &config,
        Session::App,
        false,
        None,
    )
    .err()
    .expect("app.cpp overlapping dataActor source must fail");
    assert!(
        actor_err.message.contains("app.cpp") && actor_err.message.contains("fromStore"),
        "{}",
        actor_err.message
    );
}

#[test]
fn macos_background_op_emits_unified_background_runner_with_plan_budget_cancel_folders_and_http() {
    let (_app, plan, config) = app(&[]);
    let mut selected = crate::select::select_for_plan(&plan, &config, true);
    selected.archive_plan.app_code = true;
    selected.archive_plan.app_http = true;
    selected.archive_plan.app_services.background = true;
    selected.archive_plan.app_services.timers = true;
    selected.archive_plan.app_services.secrets = true;
    selected.archive_plan.app_services.files = true;
    selected.archive_plan.app_services.transfers = true;
    selected.archive_plan.app_services.sockets = true;
    let (header, swift) = crate::build::emit_links(&selected);
    assert!(
        header
            .contains("int32_t exact_library_background_run(const uint8_t *, size_t, const void *"),
        "macOS header must declare unified exact_library_background_run: {header}"
    );
    assert!(
        swift.contains("let budgetMs: UInt64 = kind == \"processing\" ? 600_000 : 30_000"),
        "macOS background op must pass task budget: {swift}"
    );
    assert!(
        swift.contains("exactMacBundledPlan(&planLen)")
            && swift.contains("exactWithAppleFolders(appGroupId: exactLibraryAppGroupId())")
            && swift.contains("cancel.pointer")
            && swift.contains("makeLibraryHttpHooks()")
            && swift.contains("makeLibraryTransferHooks()")
            && swift.contains("makeLibrarySocketsHooks()")
            && !swift.contains("func makeLibraryTransferHooks() -> ExactLibraryTransferHooks? { nil }")
            && swift.contains("exact_library_background_run("),
        "macOS background op must wire plan, folders, cancel, HTTP, transfers, and WebSockets: {swift}"
    );

    // P9: HTTP without transfers keeps the nil transfer stub and omits sockets when unused.
    selected.archive_plan.app_services.transfers = false;
    selected.archive_plan.app_services.sockets = false;
    let (_header, http_only_swift) = crate::build::emit_links(&selected);
    assert!(
        http_only_swift.contains("makeLibraryHttpHooks()")
            && http_only_swift
                .contains("func makeLibraryTransferHooks() -> ExactLibraryTransferHooks? { nil }")
            && !http_only_swift.contains("makeLibrarySocketsHooks()"),
        "macOS background op without transfers/sockets must stub transfers and omit sockets (P9): {http_only_swift}"
    );

    // Without net.fetch or sockets, neither HTTP nor WebSocket hooks are passed (P9).
    selected.archive_plan.app_http = false;
    let (_header, plain_swift) = crate::build::emit_links(&selected);
    assert!(
        plain_swift.contains("exact_library_background_run(")
            && !plain_swift.contains("makeLibraryHttpHooks()")
            && !plain_swift.contains("makeLibraryTransferHooks()")
            && !plain_swift.contains("makeLibrarySocketsHooks()"),
        "macOS background op without net.fetch or sockets must omit network hooks (P9): {plain_swift}"
    );
}
