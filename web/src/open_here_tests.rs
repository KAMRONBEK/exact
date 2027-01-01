//! `openURL(url, target="_self")` on each host, and what a page pays for it.
use std::path::Path;

fn app(call: &str) -> tempfile::TempDir {
    let app = tempfile::tempdir().unwrap();
    let manifest = r#"{"app":{"id":"test.pay","name":"Pay"}}"#;
    std::fs::write(app.path().join("app.json"), manifest).unwrap();
    let source = format!("component App:\n  state heard = \"\"\n  action pay(url: string):\n    {call}\n  action hear(value: string):\n    heard = value\n  view:\n    column id=\"pay\" change=hear:\n      button \"Pay\" press=pay(\"https://pay.example.com/1\")\n      text heard\n");
    std::fs::write(app.path().join("app.contract"), source).unwrap();
    app
}

fn page(call: &str) -> String {
    let app = app(call);
    crate::tests::publish(app.path(), &app.path().join("out"))
}

#[test]
fn only_a_page_that_moves_itself_carries_the_script() {
    let plain = page("openURL(url)");
    assert!(!plain.contains("openHere"));
    assert_eq!(page("openURL(url, target=\"_blank\")"), plain);

    let moves = page("openURL(url, target=\"_self\")");
    assert!(moves.contains("location.assign(url.href)"));
    assert!(!moves.contains("window.open") && !moves.contains("focusById"));
    let hears = page("openURL(url, \"pay\", target=\"_self\")");
    assert!(hears.contains("focusById(id,key"));
}

#[test]
fn an_app_inside_another_page_leaves_that_page() {
    let app = app("openURL(url, target=\"_self\")");
    let build = |fragment| crate::Build {
        app: app.path().into(),
        out: app.path().join("out"),
        development: false,
        fragment,
    };
    for built in [
        crate::build_embed(&build(None), &crate::EmbedBuild::default()),
        crate::build(&build(Some("root".into()))),
    ] {
        let why = serde_json::to_string(&built).unwrap();
        assert!(
            built.exit_code != 0 && why.contains("cannot replace the page that holds it"),
            "{why}"
        );
    }
}

/// The page cannot choose between two elements with the `id`, so neither would hear the result.
#[test]
fn an_id_names_one_element() {
    let build = |rows: &str, outside: &str, inside: &str| {
        let app = app("openURL(url)");
        let source = format!("component App:\n  state heard = \"\"\n  action pay(url: string):\n    openURL(url, \"pay\", target=\"_self\")\n  action hear(value: string):\n    heard = value\n  view:\n    column:\n      for i in {rows} key=i:\n        column id=\"pay\" change=hear:\n          button \"In\" {inside}\n      button \"Out\" {outside}\n      text heard\n");
        std::fs::write(app.path().join("app.contract"), source).unwrap();
        crate::build(&crate::Build {
            app: app.path().into(),
            out: app.path().join("out"),
            development: false,
            fragment: None,
        })
    };
    let press = "press=pay(\"https://pay.example.com/1\")";
    let refused = serde_json::to_string(&build("[1, 2]", press, "")).unwrap();
    assert!(refused.contains("is ambiguous"), "{refused}");
    for built in [build("[1]", press, ""), build("[1, 2]", "", press)] {
        assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    }
}

#[test]
fn a_target_is_one_of_two_words() {
    for call in [
        "openURL(url, target=\"_top\")",
        "openURL(url, target=url)",
        "openURL(url, target=\"_self\", target=\"_self\")",
        "openURL(url, rel=\"_self\")",
        "openURL(target=\"_self\")",
        "canOpenURL(url, \"pay\", target=\"_self\")",
    ] {
        let app = app(call);
        let refused = contract::compile_path(&app.path().join("app.contract")).unwrap_err();
        assert!(
            refused.id == "type-open-url-argument",
            "{call}: {refused:?}"
        );
    }
}

/// A native host has no tab, so its plan is the one without the word.
#[test]
fn a_native_plan_has_a_plain_open_url() {
    let plan =
        |path: &Path, host| match contract::compile_path_ported_for_target(path, host).unwrap() {
            contract::PortCompiled::Ordinary(plan, _) => plan.encode(),
            contract::PortCompiled::Collection(..) => unreachable!("the app has no collection"),
        };
    for (word, plain) in [
        ("openURL(url, target=\"_self\")", "openURL(url)"),
        (
            "openURL(url, \"pay\", target=\"_self\")",
            "openURL(url, \"pay\")",
        ),
    ] {
        let (word, plain) = (app(word), app(plain));
        for host in ["ios", "macos", "android", "windows", "linux"] {
            let [word, plain] =
                [&word, &plain].map(|app| plan(&app.path().join("app.contract"), host));
            assert_eq!(word, plain, "{host}");
        }
    }
}
