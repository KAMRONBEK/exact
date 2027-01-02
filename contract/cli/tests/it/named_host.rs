//! A check that names a host says a warning of one host only for that host. A check that names
//! none says it for the hosts under `host` in `app.json`.

use crate::folder::Folder;

const APP: &str = r#"component App:
  state remember = false
  state screen = "one"
  action check(checked: bool):
    remember = checked
  action back:
    screen = "one"
  view:
    column navigationKey="root" navigationBack="close":
      column navigationKey=screen:
        header:
          text "Settings" role="heading"
          text "Account" role="heading"
        input type="checkbox" switch accent-color="-exact-system-green" checked=remember change=check aria-label="Remember"
        image "symbol:sf/bird" alt="Bird"
        text "Note" text-wrap="balance"
        button "Back" id="close" press=back
"#;

/// The same app with an arm for one host, which a check compiles for no host first.
fn compared() -> String {
    let page = "type Page = { platform: string }\ncomponent App:\n  resource page = exactPage() as shape Page\n";
    APP.replace("component App:\n", page).replace(
        "        text \"Note\"",
        "        if page.platform == \"web\":\n          text \"Web\"\n        text \"Note\"",
    )
}

/// The warnings of a check, without the advice that is the same for each host.
fn said(source: &str, ships: &str, host: Option<&str>) -> Vec<String> {
    let dir = Folder::new();
    let path = dir.join("app.contract");
    let manifest =
        format!(r#"{{"app":{{"id":"org.example.hosts","name":"Hosts"}},"host":{{{ships}}}}}"#);
    std::fs::write(dir.join("app.json"), manifest).unwrap();
    std::fs::write(&path, source).unwrap();
    let mut session = contract::CompileSession::new();
    let mut report = session.check_path_source_for_target(&path, source, host);
    assert!(report.ok, "{:?}", report.diagnostics);
    if host.is_some() {
        let admitted = session.check_target(&path, host, &mut Default::default());
        assert!(admitted.is_ok(), "{:?}", admitted.err());
    }
    session.add_target_warnings(&path, &mut report);
    let mut ids: Vec<_> = report.diagnostics.into_iter().map(|d| d.error.id).collect();
    ids.sort();
    ids
}

/// A browser chooses among the files of a player. An app keeps the first that it can play, and only
/// an Android app a stacked one. Linux and Windows take one `src`.
#[test]
fn a_host_that_plays_one_file_keeps_the_first_that_it_can() {
    let clip = |files: &str| format!("component Clip:\n  view:\n    video muted=true:\n{files}");
    let webm = "      source \"assets/a.webm\" type=\"video/webm; codecs=vp9\"\n";
    let mov = "      source src=\"assets/a.mov\" type=\"video/quicktime; codecs=hvc1\"\n";
    let mp4 = "      source \"assets/a.mp4\" type=\"video/mp4\"\n";
    let stacked = "      source \"assets/s.mp4\" type=\"video/mp4\" alpha=\"stacked\"\n";
    let dir = Folder::new();
    let app = dir.join("app.contract");
    let files = |host| {
        let mut session = contract::CompileSession::new();
        match session.check_target(&app, Some(host), &mut Default::default()) {
            Ok(contract::PortCompiled::Ordinary(plan, _)) => Ok(plan
                .strings
                .iter()
                .filter(|text| text.starts_with("assets/") || *text == "stacked")
                .map(str::to_owned)
                .collect::<Vec<_>>()),
            Ok(_) => panic!("no plan"),
            Err(errors) => Err(errors[0].message.clone()),
        }
    };
    let manifest = r#"{"app":{"id":"org.example.clip","name":"Clip"},"host":{"web":{},"ios":{}}}"#;
    std::fs::write(dir.join("app.json"), manifest).unwrap();
    std::fs::write(&app, clip(&format!("{webm}{mov}"))).unwrap();
    assert_eq!(files("web").unwrap(), ["assets/a.webm", "assets/a.mov"]);
    for host in ["ios", "macos"] {
        assert_eq!(files(host).unwrap(), ["assets/a.mov"], "{host}");
    }
    for host in ["linux", "windows"] {
        let message = files(host).unwrap_err();
        let want = format!("For {host}, give the `video` one `src`");
        assert!(message.contains(&want), "{message}");
    }
    let message = files("android").unwrap_err();
    assert!(message.contains("android plays none"), "{message}");
    std::fs::write(&app, clip(&format!("{webm}{mov}{mp4}"))).unwrap();
    assert_eq!(files("android").unwrap(), ["assets/a.mp4"]);
    // Every other host leaves the stacked file out, wherever it stands.
    std::fs::write(&app, clip(&format!("{stacked}{webm}{mp4}"))).unwrap();
    assert_eq!(files("web").unwrap(), ["assets/a.webm", "assets/a.mp4"]);
    assert_eq!(files("ios").unwrap(), ["assets/a.mp4"]);
    std::fs::write(&app, clip(&format!("{webm}{mp4}{stacked}"))).unwrap();
    assert_eq!(files("android").unwrap(), ["assets/s.mp4", "stacked"]);
    std::fs::write(&app, clip(stacked)).unwrap();
    for (host, want) in [("web", "Only Android"), ("ios", "ios plays none")] {
        let message = files(host).unwrap_err();
        assert!(message.contains(want), "{message}");
    }
    // A MIME type may be written in capitals, and without one the file's ending decides.
    let open =
        "      source \"assets/a.webm\" type=\"video/WebM\"\n      source \"assets/b.OGV\"\n";
    std::fs::write(&app, clip(&format!("{open}{mov}{mp4}"))).unwrap();
    assert_eq!(files("ios").unwrap(), ["assets/a.mov"]);
    assert_eq!(files("android").unwrap(), ["assets/a.mp4"]);
    std::fs::write(&app, clip(webm)).unwrap();
    let message = files("ios").unwrap_err();
    assert!(
        message.contains("ios plays none of these files"),
        "{message}"
    );
    // A host reads no `source` in a file that it never loads.
    let whole =
        "use Clip from \"./clip.contract\" by platform\ncomponent App:\n  view:\n    Clip()\n";
    std::fs::write(&app, whole).unwrap();
    std::fs::write(dir.join("clip.contract"), clip(webm)).unwrap();
    let own = "component Clip:\n  view:\n    video \"assets/a.mp4\"\n";
    std::fs::write(dir.join("clip.android.contract"), own).unwrap();
    assert_eq!(files("web").unwrap(), ["assets/a.webm"]);
    assert_eq!(files("android").unwrap(), ["assets/a.mp4"]);
}

#[test]
fn a_warning_of_one_host_is_said_for_that_host() {
    let all = r#""ios":{},"macos":{},"web":{},"android":{}"#;
    let (ios, symbol) = (
        ["lower-back-twice", "lower-header-no-bar"],
        "lower-symbol-platform",
    );
    for source in [APP.to_owned(), compared()] {
        let declared = said(&source, all, None);
        assert_eq!(
            declared,
            ["forma-unreachable", ios[0], ios[1], symbol].map(String::from)
        );
        assert_eq!(said(&source, all, Some("ios")), ios);
        assert_eq!(said(&source, all, Some("macos")), ["forma-unreachable"]);
        assert_eq!(said(&source, all, Some("web")), [symbol]);
        assert_eq!(said(&source, all, Some("android")), [symbol]);
        assert_eq!(said(&source, r#""macos":{}"#, None), ["forma-unreachable"]);
        assert_eq!(said(&source, r#""web":{}"#, None), [symbol]);
    }
}

/// A build leaves out what stands under a condition on another platform.
#[test]
fn a_warning_of_one_host_leaves_out_the_arms_of_the_others() {
    let page = "type Page = { platform: string }\ncomponent App:\n  resource page = exactPage() as shape Page\n";
    // Nests what follows `view` in an arm for `host`.
    let arm = |source: &str, view: &str, other: &str, host: &str| {
        let (head, _) = source.split_once(view).unwrap();
        let indent = &view[..view.len() - view.trim_start().len()];
        let body = source[head.len()..].lines();
        let body: String = body.map(|line| format!("  {line}\n")).collect();
        let arm = format!("{indent}if page.platform == \"{host}\":\n{body}");
        format!("{head}{arm}{indent}else:\n{indent}  {other}\n")
            .replacen("component App:\n", page, 1)
            .replacen("component App\n", page, 1)
    };
    let back = r#"button "Other" id="close" press=back"#;
    let all = r#""ios":{},"macos":{},"web":{},"android":{},"linux":{}"#;
    let app = |host| arm(APP, "      column navigationKey=screen", back, host);
    let beside = super::fixed_beside::route(
        "column flex=1 min-height=0\n  list flex=1 min-height=0\n    text \"row\"\n  row\n    text \"320 messages\"",
    );
    let beside = |host| arm(&beside, "          column flex=1", "text \"Other\"", host);
    for host in ["ios", "macos", "web", "android"] {
        for source in [app("linux"), beside("linux")] {
            assert_eq!(said(&source, all, Some(host)), [""; 0], "{host}\n{source}");
        }
    }
    assert_eq!(
        said(&beside("ios"), all, Some("ios")),
        ["lower-list-beside-fixed"]
    );
    assert_eq!(
        said(&app("macos"), all, Some("macos")),
        ["forma-unreachable"]
    );
}

#[test]
fn circular_buttons_need_an_apple_host_and_a_symbol() {
    let source = r#"component App:
  view:
    button buttonStyle="bordered" aria-label="Close" -exact-corner-style="circle":
      image "symbol:close"
"#;
    let check = |host, app: &str| {
        contract::CompileSession::new().check_path_source_for_target(
            std::path::Path::new("app.contract"),
            app,
            Some(host),
        )
    };
    for host in ["ios", "macos"] {
        let report = check(host, source);
        assert!(report.ok, "{host}: {:?}", report.diagnostics);
        let text = source.replace("image", "text");
        assert!(!check(host, &text).ok);
        for bar in [
            "header",
            r#"row role="toolbar" toolbarPlacement="bottom" aria-label="Tools""#,
        ] {
            let app = source
                .replace(
                    "    button",
                    &format!("    column:\n      {bar}:\n        button"),
                )
                .replace("      image", "          image");
            let report = check(host, &app);
            assert!(
                report
                    .diagnostics
                    .iter()
                    .any(|d| d.error.message.contains("outside a system bar")),
                "{host} {bar}: {:?}",
                report.diagnostics
            );
        }
    }
    for host in ["android", "linux", "web"] {
        let report = check(host, source);
        assert!(
            report
                .diagnostics
                .iter()
                .any(|d| d.error.message.contains("-exact-corner-style")
                    && d.error.message.contains("Omit")),
            "{host}: {:?}",
            report.diagnostics
        );
    }
}

#[test]
fn the_last_corner_style_overrides_the_class() {
    let source = r#"style Round
  -exact-corner-style="circle"
component App
  view
    button "Close" class=Round -exact-corner-style="capsule"
"#;
    let report = contract::CompileSession::new().check_path_source_for_target(
        std::path::Path::new("app.contract"),
        source,
        Some("web"),
    );
    assert!(report.ok, "{:?}", report.diagnostics);
}

#[test]
fn an_unnamed_check_considers_the_shipped_hosts_for_circles() {
    let dir = Folder::new();
    let path = dir.join("app.contract");
    let source = r#"component App:
  view:
    button aria-label="Close" -exact-corner-style="circle":
      image "symbol:close"
"#;
    std::fs::write(&path, source).unwrap();
    for (ships, ok) in [(r#""ios":{}"#, true), (r#""ios":{},"web":{}"#, false)] {
        let manifest =
            format!(r#"{{"app":{{"id":"org.example.hosts","name":"Hosts"}},"host":{{{ships}}}}}"#);
        std::fs::write(dir.join("app.json"), manifest).unwrap();
        let report =
            contract::CompileSession::new().check_path_source_for_target(&path, source, None);
        assert_eq!(report.ok, ok, "{ships}: {:?}", report.diagnostics);
    }
}

#[test]
fn each_host_with_a_pointer_takes_pointer_down_capture() {
    let source = r#"component App:
  state pressed = false
  action heard:
    pressed = true
  view:
    column pointerdowncapture=heard:
      text `${pressed}`
"#;
    let app = super::control_roles::app("", "", source);
    for host in ["web", "macos", "ios", "android", "linux", "windows"] {
        let mut session = contract::CompileSession::new();
        let result = session.check_target(&app, Some(host), &mut Default::default());
        assert!(result.is_ok(), "{host}: {:?}", result.err());
    }
}

#[test]
fn only_ios_keeps_keyboard_roles_in_native_plans() {
    let dir = Folder::new();
    let path = dir.join("app.contract");
    let mut session = contract::CompileSession::new();
    let mut compile = |host, view: &str| {
        let source = format!("component App:\n  state role = \"draft\"\n  view:\n    {view}\n");
        session.set_contract_overlay(&path, source);
        session
            .compile_path_ported_for_target(&path, host)
            .map(|app| {
                let contract::PortCompiled::Ordinary(plan, _) = app else {
                    panic!("expected an editor plan")
                };
                plan.encode()
            })
    };
    let named = r#"column:
      input aria-label="Title" -exact-keyboard-context="draft"
      textarea aria-label="Notes" -exact-keyboard-context="draft""#;
    let editors = named.replace(r#" -exact-keyboard-context="draft""#, "");
    for host in ["ios", "macos", "android", "linux", "windows", "tvos"] {
        let plain = compile(host, &editors).unwrap();
        let roles = compile(host, named).unwrap();
        assert_eq!(plain == roles, host != "ios", "{host}");

        for (element, id) in [
            (r#"input -exact-keyboard-context=" ""#, "lower-attr-value"),
            (
                r#"textarea -exact-keyboard-context=role"#,
                "lower-attr-value",
            ),
            (
                r#"text "Title" -exact-keyboard-context="draft""#,
                "lower-attr-tag",
            ),
        ] {
            let errors = compile(host, element).unwrap_err();
            assert!(
                errors.iter().any(|e| e.id == id),
                "{host} {element} {errors:?}"
            );
        }
    }
}
