use super::*;

const SHARED: &str =
    "component ExtLink(url: string):\n  view:\n    link href=url:\n      text \"Open\"\n";
const BROWSER: &str = r#"use { openBrowser, BrowserResult } from "@exact/in-app-browser"
component ExtLink(url: string):
  mutation reply as shape BrowserResult
  action go:
    send reply = openBrowser(url=url)
  view:
    button "Open" press=go
    if failed(reply):
      text "Failed"
"#;
const APP: &str = r#"use { ExtLink } from "./links.contract" by platform
component App:
  view:
    column:
      ExtLink(url="https://example.com")
"#;
const UNUSED: &str = "manifest-package-unused";
const UNSUPPORTED: &str = "contract-module-target-unsupported";

fn listed(packages: &[&str]) -> Value {
    json!({"app": {"id": "example.platformpkg", "name": "PlatformPkg"}, "packages": packages,
        "host": {"web": {}, "ios": {"minimumOS": "17.4"}, "macos": {"minimumOS": "15.0"}}})
}

/// An app whose iOS and macOS files open links with `@exact/in-app-browser`.
fn links() -> App {
    let app = App::new();
    app.write("app.contract", APP);
    app.write("links.contract", SHARED);
    app.write("links.ios.contract", BROWSER);
    app.write("links.macos.contract", BROWSER);
    app.manifest(&listed(&["@exact/in-app-browser"]));
    app
}

/// The code and package of each refusal, for a check of `target` or of none.
fn refusals(app: &App, target: Option<&str>) -> Vec<(String, String)> {
    let errors = contract::preflight(&app.0, target).err();
    let rows = errors.into_iter().flatten();
    rows.map(|e| (e.code, e.name.unwrap_or_default())).collect()
}

fn targets() -> impl Iterator<Item = Option<&'static str>> {
    let each = contract::MODULE_TARGETS.iter().copied();
    std::iter::once(None).chain(each.map(Some))
}

#[test]
fn a_package_of_another_platforms_file_is_not_unused() {
    let app = links();
    for target in targets() {
        assert_eq!(refusals(&app, target), [], "{target:?}");
    }
    // A file that the platform's file imports counts too.
    app.write("browser.contract", BROWSER);
    let through = "use { ExtLink as Browser } from \"./browser.contract\"\ncomponent ExtLink(url: string):\n  view:\n    Browser(url=url)\n";
    app.write("links.ios.contract", through);
    std::fs::remove_file(app.0.join("links.macos.contract")).unwrap();
    assert_eq!(refusals(&app, Some("web")), []);

    // No file of any target uses the clipboard.
    app.manifest(&listed(&["@exact/in-app-browser", "@exact/clipboard"]));
    let unused = [(UNUSED.to_owned(), "@exact/clipboard".to_owned())];
    for target in targets() {
        assert_eq!(refusals(&app, target), unused, "{target:?}");
    }
    app.write("links.ios.contract", SHARED);
    assert_eq!(refusals(&app, Some("web")).len(), 2);
}

#[test]
fn a_package_is_refused_only_where_the_hosts_own_file_uses_it() {
    let app = links();
    // The named file uses the package, and each host that refuses it has its own file.
    app.write("links.contract", BROWSER);
    for host in ["linux", "windows"] {
        let own = format!("links.{host}.contract");
        let refused = (UNSUPPORTED.to_owned(), "@exact/in-app-browser".to_owned());
        assert_eq!(refusals(&app, Some(host)), [refused], "{host}");
        app.write(&own, SHARED);
        assert_eq!(refusals(&app, Some(host)), [], "{host}");
    }

    let translation = "use translationStatus from \"@exact/translation\"\ncomponent ExtLink(url: string):\n  mutation reply as shape string\n  action go:\n    send reply = translationStatus(source=\"en\", target=\"fr\")\n  view:\n    button \"Open\" press=go\n";
    app.manifest(&listed(&["@exact/translation"]));
    app.write("links.contract", SHARED);
    app.write("links.macos.contract", SHARED);
    app.write("links.ios.contract", translation);
    for target in targets() {
        assert_eq!(refusals(&app, target), [], "{target:?}");
    }
    app.write("links.web.contract", translation);
    let web = refusals(&app, Some("web"));
    assert!(web.iter().all(|(code, _)| code == UNSUPPORTED), "{web:?}");
    assert!(!web.is_empty());
}

#[test]
fn another_platforms_broken_file_is_reported_by_its_own_check() {
    let app = links();
    app.manifest(&listed(&["@exact/in-app-browser", "@exact/clipboard"]));
    app.write("links.macos.contract", "component ExtLink(\n");
    // Whether that file uses the clipboard is unknown.
    assert_eq!(refusals(&app, Some("web")), []);
    let own = refusals(&app, Some("macos"));
    assert!(!own.is_empty() && own.iter().all(|(code, _)| code != UNUSED));
}

#[test]
fn a_watch_entry_chooses_by_platform_too() {
    let app = links();
    app.write(
        "app.contract",
        "component App\n  view\n    text \"Hello\"\n",
    );
    app.write("watch.contract", APP);
    let mut manifest = listed(&["@exact/in-app-browser"]);
    manifest["watch"] = json!({"source": "watch.contract", "component": "App"});
    app.manifest(&manifest);
    assert_eq!(refusals(&app, Some("android")), []);
    app.write("links.ios.contract", SHARED);
    app.write("links.macos.contract", SHARED);
    assert_eq!(refusals(&app, Some("android"))[0].0, UNUSED);
}

#[test]
fn a_package_of_another_platform_adds_nothing_to_the_plan() {
    let app = links();
    let web = [BUILD, &["--target", "web"]].concat();
    let path = app.0.join("app.plan");
    let build = || {
        app.run(&web, 0);
        std::fs::read(&path).unwrap()
    };
    let bytes = build();
    let plan = exact_plan::Plan::decode(&bytes).unwrap();
    assert!(plan.package_extensions().is_empty());
    // The saved plan passes without the sources of the other platform.
    let replay = || contract::admit_saved_web_plan(&plan, &bytes, &path, &app.0, None, &[]);
    replay().unwrap();
    app.manifest(&listed(&["@exact/in-app-browser", "@exact/clipboard"]));
    let errors = replay().unwrap_err();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].message.contains("@exact/clipboard"), "{errors:?}");
    app.manifest(&listed(&[]));
    replay().unwrap();
    assert_eq!(build(), bytes);
}

#[test]
fn a_check_observes_the_files_of_other_platforms() {
    let app = links();
    let entry = app.0.join("app.contract");
    let mut session = contract::CompileSession::new();
    let (built, paths) = session
        .observe_source_paths(|session| session.compile_path_ported_for_target(&entry, "web"));
    assert!(built.is_ok());
    assert!(paths.contains(&app.0.join("links.ios.contract")));
    app.write("links.ios.contract", SHARED);
    app.write("links.macos.contract", SHARED);
    let errors = session.compile_path_ported_for_target(&entry, "web");
    assert_eq!(errors.err().unwrap()[0].id, UNUSED);
}

const HOSTS: [&str; 6] = ["ios", "macos", "web", "android", "linux", "windows"];

/// An app that shows a number on its icon. `body` follows the assignment of its action, and `more`
/// its button.
fn counted(body: &str, more: &str) -> App {
    let app = App::new();
    let used = [body, more].iter().any(|text| text.contains("show"));
    let show = match used {
        true => "  action show:\n    setAppBadge(count=1)\n",
        false => "",
    };
    app.write(
        "app.contract",
        &format!(
            r#"use setAppBadge from "@exact/notifications"
type Page = {{ platform: string }}
component App:
  resource page = exactPage() as shape Page
  state due = 3
  action review:
    let left = due - 1
    due = left
{body}
{show}  view:
    column:
      button "Review" press=review disabled=(due == 0)
{more}
"#
        ),
    );
    let mut manifest = listed(&["@exact/notifications"]);
    manifest["grants"] = json!(["notifications.deliver"]);
    for host in HOSTS {
        if manifest["host"][host].is_null() {
            manifest["host"][host] = json!({});
        }
    }
    app.manifest(&manifest);
    app
}

/// The names of the packages that the plan for `target` calls.
fn called(app: &App, target: &str) -> Vec<String> {
    app.run(&[BUILD, &["--target", target]].concat(), 0);
    let bytes = std::fs::read(app.0.join("app.plan")).unwrap();
    let plan = exact_plan::Plan::decode(&bytes).unwrap();
    let rows = plan.modules.iter();
    rows.map(|m| format!("{} {}", plan.str(m.package), plan.str(m.declared)))
        .collect()
}

#[test]
fn an_imported_predicate_selects_package_calls_before_files_merge() {
    let app = counted("    if onIos(page):\n      setAppBadge(count=left)", "");
    let source = std::fs::read_to_string(app.0.join("app.contract")).unwrap();
    app.write(
        "app.contract",
        &source.replace(
            "type Page = { platform: string }",
            r#"use { Page, apple as onIos } from "./device.contract""#,
        ),
    );
    app.write(
        "device.contract",
        r#"type Page = { platform: string }
fn apple(p: Page) -> bool = p.platform == "ios"
"#,
    );
    assert_eq!(refusals(&app, Some("android")), []);
    assert!(called(&app, "android").is_empty());
    assert_eq!(
        called(&app, "ios"),
        ["local/@exact/notifications setAppBadge"]
    );
}

#[test]
fn a_call_is_judged_and_linked_only_where_its_arm_runs() {
    let badge = |package: &str| vec![format!("{package} setAppBadge")];
    for (body, more, runs) in [
        (
            "    if page.platform == \"ios\":\n      setAppBadge(count=left)",
            "",
            &["ios"][..],
        ),
        (
            "    if page.platform != \"android\" && !(page.platform == \"linux\" || page.platform == \"windows\"):\n      setAppBadge(count=left)",
            "",
            &["ios", "macos", "web"],
        ),
        (
            "    if left == 0 && page.platform == \"macos\":\n      setAppBadge(count=left)\n    else:\n      due = left",
            "",
            &["macos"],
        ),
        // An action that only such an arm calls, and one that only a view of such an arm presses.
        (
            "    if page.platform == \"ios\":\n      show()",
            "",
            &["ios"],
        ),
        (
            "",
            "      if page.platform == \"ios\":\n        button \"Show\" press=show",
            &["ios"],
        ),
    ] {
        let app = counted(body, more);
        assert_eq!(refusals(&app, None), [], "{body}{more}");
        for host in HOSTS {
            assert_eq!(refusals(&app, Some(host)), [], "{host}: {body}{more}");
            let expected = match host {
                _ if !runs.contains(&host) => vec![],
                "web" => badge("@exact/notifications"),
                _ => badge("local/@exact/notifications"),
            };
            assert_eq!(called(&app, host), expected, "{host}: {body}{more}");
        }
    }
}

#[test]
fn a_call_in_a_condition_that_the_platform_does_not_settle_stays_refused() {
    for body in [
        // The other arm.
        "    if page.platform != \"ios\":\n      setAppBadge(count=left)",
        "    if page.platform == \"ios\":\n      due = 0\n    else:\n      setAppBadge(count=left)",
        "    if left == 0 || page.platform == \"ios\":\n      setAppBadge(count=left)",
        "    if left > 0:\n      show()",
    ] {
        let app = counted(body, "");
        let errors = contract::preflight(&app.0, Some("android")).unwrap_err();
        assert_eq!(errors.len(), 1, "{body}: {errors:?}");
        assert_eq!(errors[0].code, UNSUPPORTED);
        let form = "under `if page.platform == \"ios\":`";
        assert!(errors[0].remedy.contains(form), "{errors:?}");
        // A check without a host judges the app for each one that it lists.
        assert!(!refusals(&app, None).is_empty(), "{body}");
    }
}

#[test]
fn a_check_without_a_host_judges_the_file_of_each_listed_platform() {
    let app = App::new();
    let main =
        "use Count from \"./count.contract\" by platform\ncomponent App:\n  view:\n    Count()\n";
    app.write("app.contract", main);
    let count = "component Count():\n  view:\n    text \"Due\"\n";
    app.write("count.android.contract", count);
    let badge = "use setAppBadge from \"@exact/notifications\"\ncomponent Count():\n  action show:\n    setAppBadge(count=2)\n  view:\n    button \"Due\" press=show\n";
    app.write("count.contract", badge);
    let mut manifest = listed(&["@exact/notifications"]);
    manifest["grants"] = json!(["notifications.deliver"]);
    manifest["host"]["android"] = json!({});
    app.manifest(&manifest);
    assert_eq!(refusals(&app, None), []);
    manifest["host"]["windows"] = json!({});
    app.manifest(&manifest);
    assert_eq!(refusals(&app, None), []);
    app.write("count.android.contract", badge);
    let refused = [(UNSUPPORTED.to_owned(), "@exact/notifications".to_owned())];
    assert_eq!(refusals(&app, None)[..1], refused);
}

#[test]
fn a_component_of_another_platforms_arm_is_not_judged() {
    let app = App::new();
    app.write(
        "app.contract",
        r#"use IconCount from "./count.contract"
type Page = { platform: string }
component App:
  resource page = exactPage() as shape Page
  state due = 3
  provide:
    apple = page.platform == "ios" || page.platform == "macos"
  view:
    column:
      IconCount(due=due)
"#,
    );
    let count = r#"use setAppBadge from "@exact/notifications"
component IconCount(due: number):
  inject:
    apple: bool
  view:
    column:
      if apple:
        Show(due=due)
      text `Due: ${due}`

component Show(due: number):
  action show:
    setAppBadge(count=due)
  view:
    button "Show on the icon" press=show
"#;
    app.write("count.contract", count);
    let mut manifest = listed(&["@exact/notifications"]);
    manifest["grants"] = json!(["notifications.deliver"]);
    app.manifest(&manifest);
    for host in HOSTS {
        assert_eq!(refusals(&app, Some(host)), [], "{host}");
        let apple = ["ios", "macos"].contains(&host);
        assert_eq!(called(&app, host).len(), usize::from(apple), "{host}");
    }
    // A name with another value somewhere in the app decides nothing.
    let other = count.replace(
        "  view:\n    button",
        "  provide:\n    apple = true\n  view:\n    button",
    );
    app.write("count.contract", &other);
    assert_eq!(refusals(&app, Some("android"))[0].0, UNSUPPORTED);
}

#[test]
fn a_page_predicate_selects_the_package_calls_of_its_body() {
    let app = App::new();
    let source = r#"use setAppBadge from "@exact/notifications"
type Page = { platform: string }
fn onApple(device: Page) -> bool = device.platform == "ios" || device.platform == "macos"
component App:
  resource page = exactPage() as shape Page
  action show:
    setAppBadge(count=1)
  view:
    column:
      if onApple(page):
        button "Show" press=show
      text "Inbox"
"#;
    let mut manifest = listed(&["@exact/notifications"]);
    manifest["grants"] = json!(["notifications.deliver"]);
    app.manifest(&manifest);
    app.write("app.contract", source);
    for (host, calls) in [("android", 0), ("ios", 1)] {
        assert_eq!(refusals(&app, Some(host)), [], "{host}");
        assert_eq!(called(&app, host).len(), calls, "{host}");
    }
    let changed = source.replace("ios", "android");
    app.write("app.contract", &changed);
    assert_eq!(refusals(&app, Some("android"))[0].0, UNSUPPORTED);
}

#[test]
fn a_members_file_and_an_image_follow_the_same_conditions() {
    let app = App::new();
    app.write(
        "app.contract",
        r#"use setAppBadge from "@exact/notifications"
type Page = { platform: string }
component App:
  members "./more.contract"
  state due = 3
  action review:
    let left = due - 1
    due = left
    if page.platform == "ios":
      setAppBadge(count=left)
    skip()
  view:
    column:
      if page.platform == "ios":
        image "assets/cover.svg" alt="Cover"
      button "Review" press=review
"#,
    );
    app.write(
        "more.contract",
        r#"use clearAppBadge from "@exact/notifications"
type Page = { platform: string }
members App
  resource page = exactPage() as shape Page
  action skip:
    if page.platform == "ios" || page.platform == "macos":
      clearAppBadge()
"#,
    );
    let mut manifest = listed(&["@exact/notifications"]);
    manifest["grants"] = json!(["notifications.deliver"]);
    manifest["host"]["android"] = json!({});
    app.manifest(&manifest);
    assert_eq!(refusals(&app, None), []);
    let packaged = |call: &str| format!("local/@exact/notifications {call}");
    let clear = packaged("clearAppBadge");
    for (host, calls) in [
        ("ios", vec![clear.clone(), packaged("setAppBadge")]),
        ("macos", vec![clear]),
        ("web", vec![]),
        ("android", vec![]),
    ] {
        assert_eq!(refusals(&app, Some(host)), [], "{host}");
        let mut found = called(&app, host);
        found.sort();
        assert_eq!(found, calls, "{host}");
    }
}

#[test]
fn a_saved_web_plan_passes_without_the_package_of_another_arm() {
    let app = counted(
        "    if page.platform == \"ios\":\n      setAppBadge(count=left)",
        "",
    );
    let path = app.0.join("app.plan");
    app.run(&[BUILD, &["--target", "web"]].concat(), 0);
    let bytes = std::fs::read(&path).unwrap();
    let plan = exact_plan::Plan::decode(&bytes).unwrap();
    contract::admit_saved_web_plan(&plan, &bytes, &path, &app.0, None, &[]).unwrap();
}

const UNLISTED: &str = "manifest-package-unlisted";
const NO_GRANT: &str = "manifest-grant-missing";

/// Change the app's manifest.
fn rewrite(app: &App, change: impl FnOnce(&mut Value)) {
    let text = std::fs::read_to_string(app.0.join("app.json")).unwrap();
    let mut manifest = serde_json::from_str(&text).unwrap();
    change(&mut manifest);
    app.manifest(&manifest);
}

/// app.json lists packages for every host, so each check names one that is missing.
#[test]
fn the_package_of_another_arm_is_still_listed() {
    let body = "    if page.platform == \"ios\":\n      setAppBadge(count=left)";
    let app = counted(body, "");
    rewrite(&app, |manifest| {
        manifest["packages"] = json!([]);
        manifest["host"] = json!({"android": {}});
    });
    let missing = [(UNLISTED.to_owned(), "@exact/notifications".to_owned())];
    for target in [None, Some("android"), Some("ios")] {
        assert_eq!(refusals(&app, target), missing, "{target:?}");
    }
}

/// A check without a host gives each refusal of a call as the host that runs it has it.
#[test]
fn a_check_without_a_host_blames_only_the_hosts_that_run_the_call() {
    let ios = "    if page.platform == \"ios\":\n      setAppBadge(count=left)";
    let app = counted(ios, "");
    // tvOS refuses these icons for a reason of their own.
    rewrite(&app, |manifest| {
        manifest["alternate_icons"] =
            json!([{"name": "Night", "icons": [{"src": "assets/night.png"}]}]);
    });
    assert!(!refusals(&app, Some("tvos")).is_empty());
    assert_eq!(refusals(&app, None), []);

    let body = "    if page.platform == \"ios\" || page.platform == \"android\":\n      setAppBadge(count=left)";
    let app = counted(body, "");
    let errors = contract::preflight(&app.0, None).unwrap_err();
    let hosts: Vec<_> = HOSTS
        .iter()
        .filter(|host| {
            errors
                .iter()
                .any(|e| e.remedy.contains(&format!("`{host}`")))
        })
        .collect();
    assert_eq!((errors.len(), hosts), (1, vec![&"android"]), "{errors:?}");
}

/// A fragment mounts a component whose call the first pass over the files does not see.
#[test]
fn a_call_behind_a_fragment_is_judged_where_its_arm_runs() {
    let app = App::new();
    app.write(
        "app.contract",
        r#"use setAppBadge from "@exact/notifications"
type Page = { platform: string }
component App:
  resource page = exactPage() as shape Page
  fragment badge():
    if page.platform == "ios":
      Show()
  view:
    column:
      badge()
component Show:
  action show:
    setAppBadge(count=1)
  view:
    button "Show" press=show
"#,
    );
    app.manifest(&listed(&["@exact/notifications"]));
    let missing = [(NO_GRANT.to_owned(), "notifications.deliver".to_owned())];
    assert_eq!(refusals(&app, Some("ios")), missing);
    assert_eq!(refusals(&app, Some("web")), []);
}

#[test]
fn a_watch_apps_members_file_selects_the_watch_arm() {
    let app = App::new();
    app.write(
        "app.contract",
        "component App:\n  view:\n    text \"Hello\"\n",
    );
    app.write(
        "watch.contract",
        r#"type Page = { platform: string }
component Wrist:
  members "./more.contract"
  resource page = exactPage() as shape Page
  view:
    button "Go" press=go
"#,
    );
    let mut manifest = listed(&["@exact/notifications"]);
    manifest["watch"] = json!({"source": "watch.contract", "component": "Wrist"});
    app.manifest(&manifest);
    let missing = (NO_GRANT.to_owned(), "notifications.deliver".to_owned());
    for host in ["web", "ios", "watchos"] {
        app.write(
            "more.contract",
            &format!(
                r#"use setAppBadge from "@exact/notifications"
members Wrist
  action go:
    if page.platform == "{host}":
      setAppBadge(count=1)
"#
            ),
        );
        let errors = refusals(&app, Some("ios"));
        if host == "watchos" {
            assert!(errors.contains(&missing), "{errors:?}");
        } else {
            assert_eq!(errors, [], "{host}");
        }
    }
}

/// app.json starts the action too, on every host.
#[test]
fn the_action_of_an_event_stream_is_judged() {
    let app = counted("    if page.platform == \"web\":\n      show()", "");
    let missing = (NO_GRANT.to_owned(), "notifications.deliver".to_owned());
    rewrite(&app, |manifest| manifest["grants"] = json!([]));
    assert!(!refusals(&app, Some("ios")).contains(&missing));
    rewrite(&app, |manifest| {
        manifest["event_streams"] = json!({"page": {"on_event": "show"}});
    });
    assert!(refusals(&app, Some("ios")).contains(&missing));
}

/// Another platform's program is not the web's, also where nothing in it reads `exactPage()`.
#[test]
fn a_plan_saved_for_another_platform_is_refused_on_the_web() {
    let arm = counted(
        "    if page.platform == \"ios\":\n      setAppBadge(count=left)",
        "",
    );
    let file = links();
    // The file of Linux uses no package.
    file.write("links.linux.contract", SHARED);
    for (app, target) in [
        (&arm, "android"),
        (&arm, "ios"),
        // No page is left in this plan.
        (&arm, "linux"),
        (&file, "linux"),
        (&file, "ios"),
    ] {
        let path = app.0.join("app.plan");
        let replay = |target: &str| {
            app.run(&[BUILD, &["--target", target]].concat(), 0);
            let bytes = std::fs::read(&path).unwrap();
            let plan = exact_plan::Plan::decode(&bytes).unwrap();
            contract::admit_saved_web_plan(&plan, &bytes, &path, &app.0, None, &[])
        };
        replay("web").unwrap();
        let errors = replay(target).err().unwrap_or_default();
        assert_eq!(errors[0].id, "page-platform-target", "{target}: {errors:?}");
    }
}

/// Maps on Android and the web need the address of a style, and MapKit does not.
#[test]
fn a_map_in_the_arm_of_another_platform_needs_no_settings() {
    let app = App::new();
    let source = r#"use Map, MapCenter from "@exact/maps"
type Page = { platform: string }
component App:
  resource page = exactPage() as shape Page
  view:
    column:
      if page.platform != "android" && page.platform != "web":
        map center=MapCenter(latitude=37.77, longitude=-122.42) zoom=12 width="100%" height=300
      else:
        text "Map"
"#;
    app.write("app.contract", source);
    app.manifest(&listed(&["@exact/maps"]));
    let missing = [("manifest-config-missing".to_owned(), "styleUrl".to_owned())];
    for host in ["ios", "macos", "web", "android"] {
        assert_eq!(refusals(&app, Some(host)), [], "{host}");
        app.run(&[BUILD, &["--target", host]].concat(), 0);
        let bytes = std::fs::read(app.0.join("app.plan")).unwrap();
        let plan = exact_plan::Plan::decode(&bytes).unwrap();
        let apple = ["ios", "macos"].contains(&host);
        assert_eq!(plan.views.len(), usize::from(apple), "{host}");
    }
    app.write(
        "app.contract",
        &source.replace(" && page.platform != \"web\"", ""),
    );
    assert_eq!(refusals(&app, Some("android")), []);
    assert_eq!(refusals(&app, Some("web")), missing);
    // A host that cannot show the map refuses it where it is written.
    let errors = contract::preflight(&app.0, Some("linux")).unwrap_err();
    assert_eq!(errors[0].code, UNSUPPORTED);
    app.write(
        "app.contract",
        &source.replace("!= \"android\"", "== \"ios\""),
    );
    assert_eq!(refusals(&app, Some("linux")), []);
}

#[test]
fn apple_and_the_web_hear_that_a_reminder_appeared() {
    let app = App::new();
    let source = r#"use scheduleLocal, notificationshow, NotificationEvent from "@exact/notifications"
component App:
  state heard = ""
  action remind:
    scheduleLocal(id="r", title="Read")
  action arrived(e: NotificationEvent):
    heard = e.id + e.title + e.body
  view:
    column notificationshow=arrived:
      text heard
      button "Remind" press=remind
"#;
    app.write("app.contract", source);
    let mut manifest = listed(&["@exact/notifications"]);
    manifest["grants"] = json!(["notifications.deliver"]);
    let asks = json!({"android.permission.POST_NOTIFICATIONS": "Tells you what is due."});
    manifest["permissions"] = asks;
    app.manifest(&manifest);
    let path = app.0.join("app.contract");
    let (plan, map) = contract::compile_path_source_mapped(&path, source).unwrap();
    assert_eq!(plan.module_events.len(), 1);
    assert_eq!(refusals(&app, Some("web")), []);
    contract::check_plan_target(&plan, "web", Some(&map), &path).unwrap();
    let errors = contract::check_plan_target(&plan, "tvos", Some(&map), &path).unwrap_err();
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(errors[0].message.contains("notificationshow"));
    assert!(errors[1].message.contains("scheduleLocal"), "{errors:?}");
    for host in ["ios", "macos"] {
        assert_eq!(refusals(&app, Some(host)), []);
        contract::check_plan_target(&plan, host, Some(&map), &path).unwrap();
    }
    let does = "iOS, macOS and the web report when a reminder appears.";
    for host in ["android", "linux", "windows"] {
        let remedy =
            format!("Remove `notificationshow` from `@exact/notifications` on `{host}`. {does}");
        let errors = contract::preflight(&app.0, Some(host)).unwrap_err();
        assert_eq!(errors.len(), 1, "{host}: {errors:?}");
        assert_eq!(errors[0].code, UNSUPPORTED);
        assert!(errors[0].remedy.starts_with(&remedy), "{errors:?}");
        // The outermost node is in no branch, so no branch can keep the attribute.
        assert!(!errors[0].remedy.contains("page.platform"), "{errors:?}");
        let errors = contract::check_plan_target(&plan, host, Some(&map), &path).unwrap_err();
        assert!(errors[0].message.starts_with(&remedy), "{host}: {errors:?}");
    }
}

#[test]
fn a_saved_web_plan_can_hear_that_a_reminder_appeared() {
    let app = App::new();
    let source = r#"use scheduleLocal, notificationshow as shown, NotificationEvent from "@exact/notifications"
fn notificationshow(s: string) -> string = s
component App:
  state heard = ""
  action remind:
    scheduleLocal(id="r", title="Read")
  action arrived(e: NotificationEvent):
    heard = notificationshow(e.id)
  view:
    column shown=arrived:
      text heard
      button "Remind" press=remind
"#;
    app.write("app.contract", source);
    let mut manifest = listed(&["@exact/notifications"]);
    manifest["grants"] = json!(["notifications.deliver"]);
    app.manifest(&manifest);
    app.run(&[BUILD, &["--target", "web"]].concat(), 0);
    let path = app.0.join("app.plan");
    let bytes = std::fs::read(&path).unwrap();
    let mut plan = exact_plan::Plan::decode(&bytes).unwrap();
    contract::admit_saved_web_plan(&plan, &bytes, &path, &app.0, None, &[]).unwrap();

    // Another host names the import of the event.
    let errors = contract::check_plan_target(&plan, "linux", None, &path).unwrap_err();
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].message.contains("`notificationshow`"),
        "{errors:?}"
    );
    let file = errors[0].file.as_deref();
    assert_eq!(file, Some(std::path::Path::new("app.contract")));
    let span = &errors[0].span;
    assert_eq!((span.line, span.col, span.end_col), (1, 20, 36));

    // A stream event has the declared hold and no activation budget.
    let admitted = |plan: &exact_plan::Plan| {
        contract::admit_saved_web_plan(plan, &bytes, &path, &app.0, None, &[]).is_ok()
    };
    plan.module_events[0].hold += 1;
    assert!(!admitted(&plan));
    plan.module_events[0].hold -= 1;
    plan.module_events[0].budget = 1;
    assert!(!admitted(&plan));
}

#[test]
fn notification_permission_reads_need_no_android_prompt_and_refusals_name_the_call() {
    let app = App::new();
    app.manifest(&json!({
        "app": {"id": "example.alerts", "name": "Alerts"},
        "packages": ["@exact/notifications"], "grants": ["notifications.deliver"]
    }));
    for (name, body) in [
        (
            "notificationStatus",
            r#"  resource status = notificationStatus() as shape NotificationStatus
  view:
    text status.state"#,
        ),
        (
            "requestNotificationPermission",
            r#"  mutation status as shape NotificationStatus
  action ask:
    send status = requestNotificationPermission()
  view:
    button "Allow" press=ask"#,
        ),
    ] {
        app.write("app.contract", &format!("use {name}, NotificationStatus from \"@exact/notifications\"\ncomponent App:\n{body}\n"));
        contract::preflight(&app.0, Some("linux")).unwrap();
        contract::preflight(&app.0, Some("windows")).unwrap();
        let errors = contract::preflight(&app.0, Some("tvos")).unwrap_err();
        assert!(
            errors.iter().any(|error| error.remedy.contains(name)),
            "{errors:?}"
        );
        let android = contract::preflight(&app.0, Some("android"));
        if name == "notificationStatus" {
            android.unwrap();
        } else {
            assert!(android
                .unwrap_err()
                .iter()
                .any(|error| error.code == "manifest-android-permission-missing"));
        }
    }
}

#[test]
fn a_typescript_import_follows_the_sources_that_read_it() {
    let app = App::new();
    app.manifest(&json!({
        "app": {"id": "example.platformpkg", "name": "PlatformPkg"},
        "packages": ["@exact/passkeys"],
        "grants": ["passkeys"],
        "config": {"@exact/passkeys": {"passkeys.rpId": "example.com"}}
    }));
    app.write(
        "app.contract",
        r#"type Page = { platform: string }
type Check = { ok: bool }

component App:
  resource page = exactPage() as shape Page
  resource other = shared() as shape Check
  view:
    main:
      if page.platform == "ios":
        PasskeyGate()
      text (other.ok ? "yes" : "no")

component PasskeyGate:
  resource pk = checkPasskey() as shape Check
  view:
    text (pk.ok ? "yes" : "no")
"#,
    );
    let source = r#"import { isSupported as supported } from '@exact/passkeys';
export const grants = 'passkeys';
async function probe() { return { ok: await supported() }; }
export async function checkPasskey() { return probe(); }
export async function shared() { return { ok: true }; }
"#;
    app.write("app.ts", source);
    for host in ["linux", "windows", "ios"] {
        contract::preflight(&app.0, Some(host)).unwrap();
        let contract::PortCompiled::Ordinary(plan, _) =
            contract::compile_path_ported_for_target(&app.0.join("app.contract"), host).unwrap()
        else {
            panic!("unexpected collection")
        };
        assert_eq!(
            plan.modules
                .iter()
                .any(|m| plan.str(m.declared) == "isSupported"),
            host == "ios",
            "{host}"
        );
    }
    app.write(
        "probe.ts",
        r#"import { isSupported } from '@exact/passkeys';
export async function probe() { return { ok: await isSupported() }; }
"#,
    );
    let source = r#"import { probe } from './probe';
export const grants = 'passkeys';
export const checkPasskey = async () => probe();
export async function shared() { return { ok: true }; }
"#;
    app.write("app.ts", source);
    contract::preflight(&app.0, Some("linux")).unwrap();
    app.write("app.ts", &format!("{source}\nvoid probe();"));
    assert!(refusals(&app, Some("linux")).contains(&(UNSUPPORTED.into(), "@exact/passkeys".into())));
    app.write(
        "app.ts",
        &source.replace("return { ok: true }", "return probe()"),
    );
    assert!(refusals(&app, Some("linux")).contains(&(UNSUPPORTED.into(), "@exact/passkeys".into())));
    app.write(
        "probe.ts",
        r#"import { isSupported } from '@exact/passkeys';
export async function probe() { return { ok: await isSupported() }; }
export default function kept() { return probe(); }
"#,
    );
    let source = r#"import kept, { probe } from './probe';
export const grants = 'passkeys';
export async function checkPasskey() { return probe(); }
export async function shared() { return kept(); }
"#;
    app.write("app.ts", source);
    for host in ["linux", "windows"] {
        assert!(
            refusals(&app, Some(host)).contains(&(UNSUPPORTED.into(), "@exact/passkeys".into())),
            "{host}"
        );
    }
    app.write(
        "app.ts",
        r#"import kept from './probe';
export const grants = 'passkeys';
export async function checkPasskey() { return kept(); }
export async function shared() { return { ok: true }; }
"#,
    );
    contract::preflight(&app.0, Some("linux")).unwrap();
}

/// An app whose function `phone` only `gate` calls, while every platform calls `shared`.
fn scripted(gate: &str, packages: Value, grants: Value) -> App {
    let app = App::new();
    let config = match packages[0] == "@exact/passkeys" {
        true => json!({"@exact/passkeys": {"passkeys.rpId": "example.com"}}),
        false => json!({}),
    };
    app.manifest(&json!({
        "app": {"id": "example.platformpkg", "name": "PlatformPkg"},
        "packages": packages,
        "grants": grants,
        "config": config
    }));
    app.write(
        "app.contract",
        &format!(
            r#"type Page = {{ platform: string }}
component App:
  resource page = exactPage() as shape Page
  resource title = shared() as shape string
  view:
    main:
      if page.platform == "{gate}":
        Phone()
      text title
component Phone:
  resource label = phone() as shape string
  view:
    text label
"#
        ),
    );
    app
}

const SHARED_TS: &str = "export async function shared() { return 'everywhere'; }\n";

/// The codes of the refusals on both desktop platforms, which agree.
fn desktop(app: &App) -> Vec<String> {
    let [linux, windows] = ["linux", "windows"].map(|host| refusals(app, Some(host)));
    let codes = |rows: Vec<(String, String)>| rows.into_iter().map(|(code, _)| code);
    let linux: Vec<_> = codes(linux).collect();
    assert_eq!(linux, codes(windows).collect::<Vec<_>>());
    linux
}

#[test]
fn a_desktop_refuses_a_typescript_call_only_where_its_contract_reaches_it() {
    for (gate, package, call, grants, keep) in [
        (
            "ios",
            "@exact/notifications",
            "setAppBadge({ count: 1 })",
            json!(["notifications.deliver"]),
            "",
        ),
        // iOS and Android run this call only from Contract too.
        (
            "web",
            "@exact/clipboard",
            "writeText({ text: 'x' })",
            json!(["clipboard.write"]),
            "",
        ),
        (
            "ios",
            "exact:secrets",
            "write('login', 'x')",
            json!([]),
            "export const grants = 'secret.keep login';\n",
        ),
    ] {
        let packages = match package.starts_with('@') {
            true => json!([package]),
            false => json!([]),
        };
        let app = scripted(gate, packages, grants);
        let name = call.split('(').next().unwrap();
        let phone = format!(
            "import {{ {name} }} from '{package}';\n{keep}async function call() {{ await {call}; return 'x'; }}\nexport async function phone() {{ return call(); }}\n"
        );
        app.write("app.ts", &format!("{phone}{SHARED_TS}"));
        assert_eq!(desktop(&app), Vec::<String>::new(), "{package}");
        // The same call, from the function of every platform.
        app.write(
            "app.ts",
            &format!("{phone}{}", SHARED_TS.replace("'everywhere'", "call()")),
        );
        assert_eq!(desktop(&app), [UNSUPPORTED], "{package}");
        // A second refused operation stays refused beside the gated one.
        if package == "@exact/notifications" {
            let shared = SHARED_TS.replace("return", "await clearAppBadge(); return");
            let text = format!("{phone}{shared}").replace(name, &format!("{name}, clearAppBadge"));
            let text = text.replace("await setAppBadge, clearAppBadge", "await setAppBadge");
            app.write("app.ts", &text);
            assert_eq!(desktop(&app), [UNSUPPORTED], "{text}");
        }
    }
}

#[test]
fn a_desktop_refuses_an_option_only_in_a_call_that_its_contract_reaches() {
    let app = scripted("ios", json!(["local/speech-synthesis"]), json!([]));
    // The app's own library speaks on both desktops.
    let library = app.0.join("modules/speech-synthesis/rust");
    std::fs::create_dir_all(&library).unwrap();
    std::fs::write(library.join("lib.rs"), "").unwrap();
    app.write(
        "modules/speech-synthesis/module.contract",
        "module:\n  async speak(text: string, audioSession: option<string>) -> string\n",
    );
    let phone = "import { speak } from 'local/speech-synthesis';
const say = () => speak({ text: 'a', audioSession: 'ambient' });
export async function phone() { return say(); }
";
    for (answer, expected) in [
        ("'everywhere'", vec![]),
        ("speak({ text: 'a' })", vec![]),
        ("say()", vec![UNSUPPORTED]),
        (
            "speak({ text: 'a', audioSession: 'ambient' })",
            vec![UNSUPPORTED],
        ),
    ] {
        let shared = SHARED_TS.replace("'everywhere'", answer);
        app.write("app.ts", &format!("{phone}{shared}"));
        assert_eq!(desktop(&app), expected, "{answer}");
    }
}

#[test]
fn a_client_of_gated_functions_keeps_no_secret_for_linux() {
    let app = scripted("ios", json!([]), json!([]));
    let path = app.0.join("app.json");
    let mut manifest: Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let script = |reader: &str| {
        let body = |name| match name == reader {
            true => "(await read('login')) ?? ''",
            false => "'x'",
        };
        let [phone, shared] = ["phone", "shared"].map(body);
        format!("import {{ read }} from 'exact:secrets';\nexport const grants = 'secret.keep login';\nexport async function phone() {{ return {phone}; }}\nexport async function shared() {{ return {shared}; }}\n")
    };
    for (sources, reader, refused) in [
        (json!(["phone"]), "phone", false),
        (json!(["phone", "shared"]), "shared", false),
        (json!(["phone"]), "shared", true),
    ] {
        manifest["dataActor"] = json!({"scope": "session-reset", "sources": sources});
        app.manifest(&manifest);
        app.write("app.ts", &script(reader));
        let errors = contract::preflight(&app.0, Some("linux")).err();
        let errors = errors.unwrap_or_default();
        assert_eq!(!errors.is_empty(), refused, "{sources}: {errors:?}");
        if refused {
            assert_eq!(errors[0].code, UNSUPPORTED);
            let remedy = &errors[0].remedy;
            assert!(
                remedy.contains("only in an app with `dataActor`"),
                "{remedy}"
            );
        }
    }
}

#[test]
fn a_namespace_keeps_a_package_only_where_code_reads_it() {
    let app = scripted("ios", json!(["@exact/passkeys"]), json!(["passkeys"]));
    let grants = "export const grants = 'passkeys';\n";
    let named = "import { isSupported } from '@exact/passkeys';\nexport async function phone() { return String(await isSupported()); }\n";
    let whole = "import * as passkeys from '@exact/passkeys';\nexport async function phone() { return String(await passkeys.isSupported()); }\n";
    for (gated, shared) in [
        // Only types read these.
        (
            format!("import type * as passkeys from '@exact/passkeys';\nexport type Found = passkeys.PasskeyCapabilities;\n{named}"),
            "",
        ),
        (
            format!("import type {{ PasskeyCapabilities }} from '@exact/passkeys';\nexport type {{ PasskeyCapabilities as Found }} from '@exact/passkeys';\n{named}"),
            "",
        ),
        (
            format!("import * as passkeys from '@exact/passkeys';\nexport type Found = passkeys.PasskeyCapabilities;\n{named}"),
            "",
        ),
        (whole.to_owned(), ""),
        (whole.to_owned(), "await passkeys.isSupported(); "),
        (whole.to_owned(), "await import('@exact/passkeys'); "),
    ] {
        let text = SHARED_TS.replace("return", &format!("{shared}return"));
        app.write("app.ts", &format!("{gated}{grants}{text}"));
        let expected = if shared.is_empty() { vec![] } else { vec![UNSUPPORTED] };
        assert_eq!(desktop(&app), expected, "{gated}{text}");
    }
}

#[cfg(unix)]
#[test]
fn a_desktop_plan_leaves_out_the_group_that_only_another_platform_reads() {
    let app = App::new();
    super::providers::install(
        &app.0,
        "instrument",
        "1.0.0",
        &json!({"kind":"interface","name":"instrument",
        "names":[{"send":"capture","answers":null},{"source":"status","answers":"string"}],
        "groups":{"camera":["capture"],"lens":{"ready":{"over":"status","field":"ready"}}}}),
    );
    app.write(
        "package.json",
        r#"{"dependencies": {"instrument": "1.0.0"}}"#,
    );
    app.write(
        "app.contract",
        r#"type Page = { platform: string }
component App:
  resource page = exactPage() as shape Page
  resource title = shared() as shape string
  view:
    main:
      if page.platform == "ios":
        Phone()
      text title
component Phone:
  resource label = phone() as shape string
  view:
    text label
"#,
    );
    app.manifest(&json!({"app":{"id":"example.group","name":"Group"}, "packages":["instrument"]}));
    let names = |host: &str| {
        let path = app.0.join("app.contract");
        let built = contract::compile_path_ported_for_target(&path, host);
        let contract::PortCompiled::Ordinary(plan, _) = built.unwrap() else {
            panic!("unexpected collection")
        };
        let rows = plan.modules.iter();
        let mut names: Vec<_> = rows.map(|m| plan.str(m.declared).to_owned()).collect();
        names.sort();
        names
    };
    let source = "import { camera, lens } from 'instrument';
export const phone = () => { camera.capture(); return String(lens.ready()); };
export const shared = () => 'everywhere';
";
    app.write("app.ts", source);
    assert_eq!(names("ios"), ["capture", "status"]);
    for host in ["linux", "windows"] {
        assert_eq!(names(host), [""; 0], "{host}");
    }
    app.write(
        "app.ts",
        &source.replace("'everywhere'", "String(lens.ready())"),
    );
    for host in ["linux", "windows"] {
        assert!(names(host).contains(&"status".to_owned()), "{host}");
    }
}

/// A desktop's plan keeps `exactPage()` only where something of the component that declares it
/// reads it, and then still leaves out the function for iPhones.
#[test]
fn a_desktop_plan_keeps_a_page_that_its_own_component_names() {
    let page = "  resource page = exactPage() as shape Page\n";
    let root = |members: &str, view: &str| {
        format!("component App:\n{page}{members}  view:\n    main:\n      if page.platform == \"ios\":\n        Phone()\n{view}")
    };
    let named = |rest: &str| {
        let note = "      Note(page=\"two\")\n";
        format!("{}component Note(page: string):\n{rest}", root("", note))
    };
    let store = |view: &str| {
        format!("store Device:\n{page}component App:\n  store device = Device()\n  view:\n    main:\n      if device.page.platform == \"ios\":\n        Phone()\n{view}")
    };
    let routed = |guard: &str| {
        format!("routes nav:\n  home \"/\" Home\n    {guard}\n  login \"/login\" Login\n{}component Home:\n  view:\n    text \"Home\"\ncomponent Login:\n  view:\n    text \"Login\"\n", root("", "      outlet\n"))
    };
    let again = "      button \"Again\" press=again\n";
    let sends = "  mutation saved as shape string\n    refreshes page\n  action again:\n    send saved = shared()\n";
    let mut wrong = Vec::new();
    for (program, kept) in [
        (root("", "      text \"hi\"\n"), false),
        (root("  action again:\n    refresh page\n", again), true),
        (root("  action again:\n    retry page\n", again), true),
        (root(sends, again), true),
        (routed("when page.hasFocus else redirect login"), true),
        (routed(""), false),
        // Another component's parameter and a local of the root have the name too.
        (named("  view:\n    text page\n"), false),
        (
            root(
                "",
                "      for page in [\"a\", \"b\"] key=page:\n        text page\n",
            ),
            false,
        ),
        // The component below reads its own resource, and the root none.
        (
            format!(
                "{}component Note:\n{page}  view:\n    text (page.hasFocus ? \"on\" : \"off\")\n",
                root("", "      Note()\n")
            ),
            true,
        ),
        (
            store("      text (device.page.hasFocus ? \"on\" : \"off\")\n"),
            true,
        ),
        (
            store("      text \"hi\"\n").replace(
                "  view:",
                "  mutation saved as shape string\n    refreshes device.page\n  action again:\n    send saved = shared()\n  view:",
            ) + again,
            true,
        ),
        // A preview binds its own names, outside every component.
        (
            format!(
                "{}component Note(size: number = 1 + 1):\n  view:\n    text `${{size}}`\npreview \"Note\":\n  Note(size=[1, 2].map(page => page + 1).length)\n",
                root("", "      Note()\n")
            ),
            false,
        ),
        // The root is not the first component.
        (
            format!(
                "app App uses [routes]\n{}",
                routed("when page.hasFocus else redirect login").replace(
                    "component App:",
                    "component First:\n  view:\n    text \"First\"\ncomponent App:",
                )
            ),
            true,
        ),
        (store("      text \"hi\"\n"), false),
    ] {
        let app = scripted("ios", json!([]), json!([]));
        let program = format!("type Page = {{ platform: string, hasFocus: bool }}\n{program}component Phone:\n  resource label = phone() as shape string\n  view:\n    text label\n");
        app.write("app.contract", &program);
        app.write(
            "app.ts",
            &format!("export async function phone() {{ return 'x'; }}\n{SHARED_TS}"),
        );
        for host in ["linux", "windows"] {
            let path = app.0.join("app.contract");
            let built = contract::compile_path_ported_for_target(&path, host);
            let contract::PortCompiled::Ordinary(plan, _) = built.unwrap() else {
                panic!("unexpected collection")
            };
            let has = |name: &str| plan.resources.iter().any(|r| plan.str(r.source) == name);
            if has("phone") || has("exactPage") != kept {
                wrong.push(format!("{host}, exactPage kept: {kept}\n{program}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_default_export_without_a_name_makes_its_own_calls() {
    let packages = json!(["@exact/notifications"]);
    let app = scripted("ios", packages, json!(["notifications.deliver"]));
    let call = "{ await setAppBadge({ count: 1 }); return 'x'; }";
    let mut wrong = Vec::new();
    for (probe, runs) in [
        (
            format!("export default async function badge() {call}"),
            false,
        ),
        (format!("export default async function () {call}"), false),
        (format!("export default async () => {call};"), false),
        (format!("export default (async function () {call});"), false),
        (
            format!("const badge = async () => {call};\nexport default badge;"),
            false,
        ),
        // The module itself calls this one.
        (
            format!("export default await (async () => {call})();"),
            true,
        ),
    ] {
        app.write(
            "probe.ts",
            &format!("import {{ setAppBadge }} from '@exact/notifications';\n{probe}\n"),
        );
        let phone = "import probe from './probe';\nexport async function phone() { return String(probe); }\n";
        app.write("app.ts", &format!("{phone}{SHARED_TS}"));
        let expected = if runs { vec![UNSUPPORTED] } else { vec![] };
        if desktop(&app) != expected {
            wrong.push(probe.clone());
        }
        // Every platform reads it.
        let shared = SHARED_TS.replace("'everywhere'", "String(probe)");
        app.write("app.ts", &format!("{phone}{shared}"));
        assert_eq!(desktop(&app), [UNSUPPORTED], "{probe}");
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The check without a host gives the refusal of a page that runs the import, and only that one.
#[test]
fn a_check_without_a_host_refuses_the_import_that_a_page_runs() {
    let app = App::new();
    let mut manifest = listed(&["local/lens"]);
    manifest["host"].as_object_mut().unwrap().remove("macos");
    app.manifest(&manifest);
    std::fs::create_dir_all(app.0.join("modules/lens/ios")).unwrap();
    app.write(
        "modules/lens/module.contract",
        "module:\n  async known() -> bool\n",
    );
    app.write("modules/lens/ios/Lens.swift", "// The provider\n");
    app.write("app.contract", "component App:\n  resource word = read() as shape bool else empty()\n  view:\n    text (word ? \"yes\" : \"no\")\n");
    app.write(
        "app.ts",
        "import { known } from 'local/lens';\nexport const read = async () => known();\n",
    );
    for target in [None, Some("web")] {
        let errors = contract::preflight(&app.0, target).unwrap_err();
        let [error] = errors.as_slice() else {
            panic!("{target:?}: {errors:?}")
        };
        assert!(error.file.ends_with("app.ts"), "{target:?}: {error:?}");
        assert_eq!(error.source_span().map(|span| span.line), Some(1));
        assert_eq!(error.name.as_deref(), Some("local/lens"));
    }
    app.write(
        "app.contract",
        "component App:\n  view:\n    text \"Hello\"\n",
    );
    for target in [None, Some("web"), Some("ios")] {
        assert_eq!(refusals(&app, target), [], "{target:?}");
    }
}
