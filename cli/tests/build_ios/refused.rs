//! What `exact check ios` refuses because the build would drop or refuse it.
use std::fs;
use std::path::Path;
use tempfile::TempDir;

fn findings(app: &Path, host: &str) -> Vec<exact_diag::Diagnostic> {
    let out = exact_cli::run(&["check".into(), host.into()], app);
    let errors: Vec<_> = out
        .findings
        .into_iter()
        .filter(|finding| finding.severity == exact_diag::Severity::Error)
        .collect();
    assert_eq!(out.exit_code != 0, !errors.is_empty(), "{errors:?}");
    errors
}

#[test]
fn seeded_the_check_and_the_build_give_one_minimum_ios() {
    let app = TempDir::new().unwrap();
    let source = "component App\n  view\n    text \"Old\"\n";
    fs::write(app.path().join("app.contract"), source).unwrap();
    let run = |args: &str| {
        let args: Vec<_> = args.split(' ').map(str::to_owned).collect();
        let found = exact_cli::run(&args, app.path()).findings;
        let row =
            |f: exact_diag::Diagnostic| (f.severity == exact_diag::Severity::Error, f.message);
        found.into_iter().map(row).collect::<Vec<_>>()
    };
    for (version, stamped, linked) in [
        ("17.0", true, true),
        ("16.0", false, true),
        ("15.9", false, false),
    ] {
        let manifest = format!(
            r#"{{"app":{{"id":"org.example.old","name":"Old"}},"host":{{"ios":{{"minimumOS":"{version}"}}}}}}"#
        );
        fs::write(app.path().join("app.json"), manifest).unwrap();
        let refusal = format!(
            "host.ios.minimumOS {version:?} < host minimum 17.0. Set it to \"17.0\" or later."
        );
        let build = run("build ios --profile app-drop --plan");
        let check = run("check ios --profile app-drop");
        let plain = run("check ios");
        if stamped {
            assert!(build.is_empty() && check.is_empty() && plain.is_empty());
            continue;
        }
        assert_eq!(build, [(true, refusal.clone())]);
        assert_eq!(check, build);
        assert_eq!(plain.len(), 1, "{plain:?}");
        assert_eq!(plain[0].0, !linked, "{plain:?}");
        assert!(plain[0].1.starts_with(&refusal), "{plain:?}");
        assert_eq!(run("check ios --strict").is_empty(), linked);
    }
}

#[test]
fn seeded_background_modes_without_host_code_are_refused_at_their_lines() {
    let app = TempDir::new().unwrap();
    let write = |modes: &str| {
        let text = format!(
            r#"{{
  "app": {{ "id": "org.example.modes", "name": "Modes" }},
  "host": {{ "ios": {{ "backgroundModes": [{modes}] }} }}
}}"#
        );
        fs::write(app.path().join("app.json"), text).unwrap();
    };
    let source = "component App\n  view\n    text \"Modes\"\n";
    fs::write(app.path().join("app.contract"), source).unwrap();
    write("");
    assert!(findings(app.path(), "ios").is_empty());
    write("\n\"fetch\",\n\"voip\",\n\"remote-notification\"");
    let refused = findings(app.path(), "ios");
    assert_eq!(refused.len(), 3, "{refused:?}");
    for (finding, (line, mode, repair)) in refused.iter().zip([
        (4, "fetch", "background_tasks"),
        (5, "voip", "device.calls"),
        (6, "remote-notification", "notifications.push"),
    ]) {
        let range = finding.range.as_ref().unwrap();
        assert_eq!((range.file.as_str(), range.line), ("app.json", line));
        assert!(
            finding.message.contains(&format!("Remove {mode} from"))
                && finding.message.contains(repair),
            "{finding:?}"
        );
    }
}

#[test]
fn seeded_refused_background_modes_hide_no_other_finding() {
    let app = TempDir::new().unwrap();
    let write = |path: &str, text: &str| {
        let path = app.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    write(
        "modules/alarm/module.contract",
        "module:\n  requires media.microphone\n  async ring() -> bool\n",
    );
    write("modules/alarm/ios/Alarm.swift", "");
    let silent = "component App\n  view\n    text \"Silent\"\n";
    let calls = r#"use ring from "local/alarm"
component App
  mutation ringing as shape bool
  action start
    send ringing = ring()
  view
    button "Start" press=start
"#;
    let always = r#""apple":{"permissions":{"NSLocationAlwaysUsageDescription":"Maps"}}"#;
    let microphone = r#""packages":["local/alarm"],"grants":["media.microphone"]"#;
    for (source, modes, setting, hidden) in [
        (
            silent,
            r#""fetch""#,
            always,
            "NSLocationAlwaysUsageDescription",
        ),
        (
            silent,
            r#""fetch""#,
            r#""grants":["app.launch"]"#,
            "app.launch",
        ),
        (
            silent,
            r#""audio","fetch""#,
            r#""grants":[]"#,
            "Remove audio from",
        ),
        (
            calls,
            r#""fetch""#,
            microphone,
            "NSMicrophoneUsageDescription",
        ),
        (
            calls,
            r#""audio","fetch""#,
            microphone,
            "NSMicrophoneUsageDescription",
        ),
    ] {
        write("app.contract", source);
        write(
            "app.json",
            &format!(
                r#"{{"app":{{"id":"org.example.modes","name":"Modes"}},"host":{{"ios":{{"backgroundModes":[{modes}]}}}},{setting}}}"#
            ),
        );
        let refused = findings(app.path(), "ios");
        assert_eq!(refused.len(), 2, "{modes} {setting}: {refused:?}");
        for named in ["Remove fetch from", hidden] {
            assert!(
                refused
                    .iter()
                    .any(|finding| finding.message.contains(named)),
                "{named}: {refused:?}"
            );
        }
    }
}

#[test]
fn seeded_pictures_that_a_native_build_refuses_are_named_by_the_check() {
    let app = TempDir::new().unwrap();
    let write = |path: &str, text: &str| {
        let path = app.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    write(
        "app.json",
        r#"{"app":{"id":"org.example.pictures","name":"Pictures"},"host":{"ios":{},"macos":{}}}"#,
    );
    write(
        "app.contract",
        r#"use Card from "@acme/one"
use Tile from "@acme/two"
component App
  view
    column
      image "assets/plain.svg" alt="Plain"
      image "assets/wide.svg" alt="Wide"
      Card()
      Tile()
"#,
    );
    let drawing = |width: u32| {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="9"><path d="M0 0h9v9Z"/></svg>"#
        )
    };
    write("assets/plain.svg", &drawing(4096));
    let icon = |shape: &str| format!(r#"<svg viewBox="0 0 9 9"><path d="{shape}"/></svg>"#);
    for (package, view) in [("one", "Card"), ("two", "Tile")] {
        let file = |name: &str| format!("node_modules/@acme/{package}/{name}");
        write(
            &file("package.json"),
            &format!(r#"{{"name":"@acme/{package}","exports":{{".":"./index.contract"}}}}"#),
        );
        write(
            &file("index.contract"),
            &format!(
                "component {view}\n  view\n    image \"symbol:{package}.star\" alt=\"Star\"\n"
            ),
        );
        write(
            &file(&format!("{package}.forma")),
            &format!("forma {package}\n\nicons\n  {package}.star = icon(svg \"star.svg\")\n"),
        );
    }
    write("node_modules/@acme/one/assets/star.svg", &icon("M0 0h9v9Z"));
    write("node_modules/@acme/two/assets/star.svg", &icon("M0 0h4v4Z"));
    write("assets/other.svg", &icon("M0 0h4v4Z"));
    for (width, icons, expected) in [
        (
            4097,
            "",
            vec![
                vec!["assets/wide.svg", "4096"],
                vec!["one.star", "two.star", "star.svg"],
            ],
        ),
        // Both remedies.
        (
            4096,
            "\nicons\n  two.star = icon(svg \"other.svg\")\n",
            vec![],
        ),
    ] {
        write("assets/wide.svg", &drawing(width));
        write("app.forma", &format!("forma pictures\n{icons}"));
        for host in ["ios", "macos"] {
            let refused = findings(app.path(), host);
            assert_eq!(refused.len(), expected.len(), "{host}: {refused:?}");
            for (finding, names) in refused.iter().zip(&expected) {
                assert!(
                    names.iter().all(|name| finding.message.contains(name)),
                    "{host}: {finding:?}"
                );
            }
        }
    }
}

#[cfg(not(windows))]
#[test]
fn an_unsigned_build_gives_the_repair_of_the_check() {
    let (app, pack) = (TempDir::new().unwrap(), TempDir::new().unwrap());
    super::make_app(app.path());
    super::make_host_pack(pack.path(), super::SdkTarget::Device);
    let source = r#"component App
  state row = "stay"
  action grade
    row = "done"
  view
    column refresh=grade
      text row
"#;
    fs::write(app.path().join("app.contract"), source).unwrap();
    let build = format!("build ios --unsigned --host-pack {}", pack.path().display());
    let refused = &super::mobile(app.path(), &build, false)["findings"][0];
    let checked = &findings(app.path(), "ios")[0];
    assert_eq!(refused["message"], checked.message.as_str());
    let message = &checked.message;
    assert!(
        message.contains("`handlers.refresh-target`") && message.contains("fix: attach `refresh=`"),
        "{message}"
    );
    assert_eq!(refused["range"]["line"], 6);
}

#[test]
fn a_check_and_a_plan_refuse_the_same_input_types() {
    let app = TempDir::new().unwrap();
    super::make_app(app.path());
    for (ty, refused) in [
        ("month", true),
        ("week", true),
        ("date", false),
        ("color", false),
        ("text", false),
    ] {
        let source = format!(
            r#"component App
  state due = ""
  action set(next: string)
    due = next
  view
    input type="{ty}" value=due change=set aria-label="Due"
"#
        );
        fs::write(app.path().join("app.contract"), source).unwrap();
        let checked = findings(app.path(), "ios");
        let plan = super::mobile(app.path(), "build ios --plan", false);
        let reasons = plan["result"]["native_reasons"].as_array().unwrap();
        assert_eq!(reasons.len(), usize::from(refused), "{ty}: {plan}");
        assert_eq!(checked.len(), usize::from(refused), "{ty}: {checked:?}");
        if refused {
            let (check, reason) = (&checked[0], &reasons[0]);
            let key = format!("host.ios.unpresented-control.{ty}");
            assert_eq!(check.actual.as_deref(), Some(key.as_str()));
            assert_eq!(check.range.as_ref().unwrap().line, 6);
            let detail = reason["detail"].as_str().unwrap();
            assert_eq!(check.message, detail);
            for part in [
                format!("type=\"{ty}\"").as_str(),
                "a `select`",
                "a text field",
            ] {
                assert!(detail.contains(part), "{detail}");
            }
        }
    }
}

#[test]
fn ios_bundle_settings_name_the_invalid_value() {
    let app = TempDir::new().unwrap();
    let root = app.path();
    fs::write(
        root.join("app.contract"),
        "component App\n  view\n    text \"Gallery\"\n",
    )
    .unwrap();
    fs::write(root.join("script"), b"#!/bin/sh").unwrap();
    fs::write(root.join("binary"), [0xcf, 0xfa, 0xed, 0xfe, 0, 0, 0, 0]).unwrap();
    for (setting, key, line) in [
        (
            r#""resources":[
            {"from":"app.contract"}]"#,
            "resources",
            4,
        ),
        (
            r#""resources":[
            {"to":"Gallery"}]"#,
            "resources",
            4,
        ),
        (r#""resources":42"#, "resources", 3),
        (r#""resources":{"Gallery/script":"script"}"#, "resources", 3),
        (r#""resources":{"Gallery/bin":"binary"}"#, "resources", 3),
        (r#""resources":{"hELLo":"app.contract"}"#, "resources", 3),
        (
            r#""resources":{"exactimages/a":"app.contract"}"#,
            "resources",
            3,
        ),
        (
            r#""resources":{"Metadata.appintents":"app.contract"}"#,
            "resources",
            3,
        ),
        (r#""gameMode":"yes""#, "gameMode", 3),
        (
            r#""resources":{
              "Gallery/colors.json":"missing.json"}"#,
            "resources",
            4,
        ),
        (
            r#""resources":{"Info.plist":"app.contract"}"#,
            "resources",
            3,
        ),
        (
            r#""resources":[{"from":"app.contract","to":"Colors/list"},
            {"from":"app.contract","to":"colors/List"}]"#,
            "resources",
            4,
        ),
        (
            r#""resources":[
            {"from":"app.contract","to":"../outside"}]"#,
            "resources",
            4,
        ),
    ] {
        let manifest = format!(
            r#"{{
  "app":{{"id":"org.example.gallery","name":"Palette"}},"host":{{"ios":{{
  {setting}
}}}}}}"#
        );
        fs::write(root.join("app.json"), manifest).unwrap();
        let errors = findings(root, "ios");
        assert_eq!(errors.len(), 1, "{setting}: {errors:?}");
        let finding = &errors[0];
        assert!(finding.message.contains(key), "{finding:?}");
        let range = finding.range.as_ref().unwrap();
        assert_eq!((range.file.as_str(), range.line), ("app.json", line));
    }
}
