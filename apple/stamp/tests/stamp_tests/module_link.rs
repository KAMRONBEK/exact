use super::*;

const MENU: &str = r#"column:
      button "Add" popovertarget="picker"
      column id="picker" popover="auto" role="menu":
        button "Copy" press=copy popovertarget="picker" popovertargetaction="hide""#;
const DIALOG: &str = r#"column:
      button "Delete" commandfor="sure" command="show-modal"
      dialog id="sure" role="alertdialog" aria-label="Delete it?":
        button "Copy" press=copy commandfor="sure" command="close""#;
const GUARD: &str = r#"main navigationKey="/" navigationBack="copy":
      button "Copy" id="copy" press=copy"#;

#[test]
fn seeded_module_link_reports_missing_readers_on_current_and_older_hosts() {
    let app = TempDir::new().unwrap();
    write_hello_app(
        app.path(),
        serde_json::json!({"app":{"id":"org.example.copy","name":"Copy"},"grants":["clipboard.write"]}),
    );
    let check = |view: &str, missing: Option<&str>| {
        let source = format!(
            r#"routes nav:
  home "/"

component App:
  action copy:
    copyText("Diary")
  action move(dx: number, dy: number):
    copyText("Diary")
  view:
    {view}
"#
        );
        fs::write(app.path().join("app.contract"), source).unwrap();
        for sdk in [SdkTarget::Device, SdkTarget::Simulator] {
            let mut host = HostPackManifest::default_for(sdk);
            // A pack can carry a template with every reader beside an older module SDK.
            for (template, module) in [(true, true), (true, false), (false, true), (false, false)] {
                host.hosts[0].gesture_bridge = template;
                host.hosts[0].materials = template;
                host.hosts[0].images = template;
                host.hosts[0].custom_fonts = template;
                host.hosts[0].plan_readers = template;
                let mut wire = serde_json::to_value(&host).unwrap();
                if !module {
                    wire["hosts"][0]
                        .as_object_mut()
                        .unwrap()
                        .remove("module_readers");
                }
                let manifest = serde_json::from_value(wire).unwrap();
                let missing = missing.filter(|_| !module);
                let result = classify_template(app.path(), sdk, &manifest);
                assert!(!result.stampable);
                assert_eq!(
                    result.module_link,
                    missing.is_none(),
                    "{sdk:?} {template} {module} {view}"
                );
                let mut gaps = result
                    .native_reasons
                    .iter()
                    .filter(|r| r.detail.contains("module SDK"));
                let gap = gaps.next();
                assert_eq!(
                    gap.map(|r| r.kind.as_str()),
                    missing,
                    "{:?}",
                    result.native_reasons
                );
                assert!(gap.is_none_or(
                    |r| r.detail.contains("Update the pack") && r.detail.contains("source")
                ));
                assert!(gaps.next().is_none());
            }
        }
    };
    let button = r#"button "Copy" press=copy"#;
    let gesture = Some("gesture_bridge_unsupported");
    let fonts = Some("custom_fonts_unsupported");
    check(button, None);
    check(
        r#"column:
      button "Copy" press=copy
      link "Read" href="https://example.org""#,
        Some("href_unsupported"),
    );
    let dialogs = Some("dialogs_unsupported");
    check(MENU, dialogs);
    check(DIALOG, dialogs);
    check(GUARD, Some("back_guards_unsupported"));
    for (attribute, kind) in [
        (
            r#"-exact-scroll-content-inset="12px""#,
            "scroll_policy_unlinked",
        ),
        (r#"-exact-layout-margins="12""#, "view_margins_unlinked"),
        (
            r#"-exact-respects-system-minimum-layout-margins="false""#,
            "view_margins_unlinked",
        ),
        ("scrollend=copy", "scrollend_unsupported"),
    ] {
        check(
            &format!("scroll height=200 {attribute}:\n      button \"Copy\" press=copy"),
            Some(kind),
        );
    }
    check(
        r#"button "Copy" press=copy backgroundMaterial="glass""#,
        Some("material_unsupported"),
    );
    check(
        r#"view gesture="swipe(both, knee=28, commit=56)" swiperight=copy"#,
        gesture,
    );
    check("view pan=move", gesture);
    check(
        r#"column:
      button "Copy" press=copy
      Card(active=false)
component Card:
  props:
    active: bool
  action roll:
    haptic("success")
  view:
    if active:
      view gesture="swipe(both, knee=28, commit=56)" swiperight=roll
    else:
      text "Static""#,
        gesture,
    );
    check(
        r#"column:
      button "Copy" press=copy
      image "assets/sample.png" aria-label="Die""#,
        Some("images_unsupported"),
    );
    check(
        r#"button "Copy" press=copy font-family="DejaVu Sans""#,
        fonts,
    );
    fs::create_dir_all(app.path().join("assets/fonts")).unwrap();
    fs::write(app.path().join("assets/fonts/Local.ttf"), b"font").unwrap();
    check(button, fonts);
}

#[test]
fn old_module_sdk_names_the_http_source_without_its_url() {
    let app = TempDir::new().unwrap();
    write_hello_app(
        app.path(),
        serde_json::json!({"app":{"id":"org.example.copy","name":"Copy"},"grants":["clipboard.write"]}),
    );
    fs::write(
        app.path().join("app.contract"),
        r#"source weather() -> string:
  url "https://example.org/weather"
component App:
  resource now = weather() as shape string
  action copy:
    copyText(now)
  view:
    button "Copy" press=copy
"#,
    )
    .unwrap();
    for sdk in [SdkTarget::Device, SdkTarget::Simulator] {
        let mut host = HostPackManifest::default_for(sdk);
        assert!(classify_template(app.path(), sdk, &host).module_link);
        host.hosts[0].module_readers = false;
        let result = classify_template(app.path(), sdk, &host);
        assert!(!result.module_link);
        let gap = result
            .native_reasons
            .iter()
            .find(|r| r.kind == "http_unsupported")
            .unwrap();
        assert!(
            gap.detail.contains("HTTP source `weather`") && gap.detail.contains("Update the pack")
        );
        assert!(!gap.detail.contains("example.org"));
    }
}

#[test]
fn module_link_names_readers_that_require_a_standalone_build() {
    let app = TempDir::new().unwrap();
    write_hello_app(
        app.path(),
        serde_json::json!({"app":{"id":"org.example.copy","name":"Copy"},"grants":["clipboard.write"]}),
    );
    for (contract, kind, feature) in [
        (
            r#"component App:
  action copy:
    copyText("Diary")
  view:
    column:
      button "Copy" press=copy
      video src="https://example.org/film.mp4"
"#,
            "video_unsupported",
            "video",
        ),
        (
            r#"routes nav:
  tab first "/"
  tab second "/second"
component App:
  action pick(name: string):
    nav = select(nav, name)
    copyText(name)
  view:
    row role="tablist":
      button role="tab" press=pick("first"):
        image "symbol:star" alt="First"
      button role="tab" press=pick("second"):
        image "symbol:heart" alt="Second"
"#,
            "tab_bar_unsupported",
            "UITabBarController",
        ),
    ] {
        fs::write(app.path().join("app.contract"), contract).unwrap();
        for sdk in [SdkTarget::Simulator, SdkTarget::Device] {
            let host = HostPackManifest::default_for(sdk);
            let result = classify_template(app.path(), sdk, &host);
            assert!(!result.module_link);
            assert!(
                result.native_reasons.iter().any(|r| r.kind == kind
                    && r.detail.contains(feature)
                    && r.detail.contains("standalone")),
                "{:?}",
                result.native_reasons
            );
        }
    }
}

#[test]
fn seeded_older_device_templates_refuse_menus_dialogs_guards_and_links() {
    let app = TempDir::new().unwrap();
    write_hello_app(
        app.path(),
        serde_json::json!({"app":{"id":"org.example.readers","name":"Readers"}}),
    );
    for (view, kind) in [
        (r#"button "Copy" press=copy"#, None),
        (MENU, Some("dialogs_unsupported")),
        (DIALOG, Some("dialogs_unsupported")),
        (
            r#"link "Read" href="https://example.org""#,
            Some("href_unsupported"),
        ),
        (GUARD, Some("back_guards_unsupported")),
    ] {
        let source = format!(
            "routes nav:\n  home \"/\"\n\ncomponent App:\n  state copied = false\n  action copy:\n    copied = true\n  view:\n    {view}\n"
        );
        fs::write(app.path().join("app.contract"), source).unwrap();
        for sdk in [SdkTarget::Device, SdkTarget::Simulator] {
            let host = HostPackManifest::default_for(sdk);
            assert!(classify_template(app.path(), sdk, &host).stampable);
            let mut wire = serde_json::to_value(&host).unwrap();
            let template = wire["hosts"][0].as_object_mut().unwrap();
            template.remove("plan_readers");
            let older = serde_json::from_value(wire).unwrap();
            let result = classify_template(app.path(), sdk, &older);
            // The Simulator template has always linked these readers.
            let missing = kind.filter(|_| sdk == SdkTarget::Device);
            let kinds: Vec<_> = result.native_reasons.iter().map(|r| &*r.kind).collect();
            assert_eq!(kinds, Vec::from_iter(missing), "{sdk:?} {view}");
            assert_eq!(result.stampable, missing.is_none());
            assert!(result
                .native_reasons
                .iter()
                .all(|r| r.detail.contains("template") && r.detail.contains("Update the pack")));
        }
    }
}
