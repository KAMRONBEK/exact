//! An APK with signed updates lists what `plan-features.sh` answers for its plan, and an
//! installed app refuses an update whose list has a feature that its own lacks (LLP 1030.006
//! §7). The general engine admits these plans without the code that draws them, so an update
//! would open undrawn if the list named nothing new.
use std::process::Command;

fn queries() -> impl Iterator<Item = &'static str> {
    include_str!("../../../android/hybrid/plan-features.sh")
        .split_whitespace()
        .filter_map(|row| row.split_once(':').map(|(_, query)| query))
        .filter(|query| query.starts_with("--"))
}

fn features(view: &str) -> Vec<String> {
    features_of(&format!("component App:\n  state n = 1\n  action go:\n    n = 2\n  view:\n    column:\n      text \"Home\"\n      button \"Go\" press=go\n      {view}\n"))
}

fn features_of(source: &str) -> Vec<String> {
    let plan = contract::compile(source).unwrap_or_else(|e| panic!("{source}: {e}"));
    // Tests of one process run at the same time.
    let file = format!("android-update-{:?}.plan", std::thread::current().id());
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(file);
    std::fs::write(&path, plan.encode()).unwrap();
    // Only plan predicates, without app metadata or text shaping diagnostics.
    let queries: Vec<_> = queries()
        .filter(|query| query.starts_with("--has-") && !query.ends_with('='))
        .collect();
    let run = Command::new(env!("CARGO_BIN_EXE_exact-core-link"))
        .args(&queries)
        .arg(&path)
        .output()
        .unwrap();
    assert!(run.status.success(), "{source}: {run:?}");
    let answers = String::from_utf8(run.stdout).unwrap();
    let answers: Vec<&str> = answers.split_whitespace().collect();
    assert_eq!(answers.len(), queries.len(), "{source}");
    let linked = queries
        .iter()
        .zip(answers)
        .filter(|(_, answer)| *answer != "0");
    linked.map(|(query, _)| query.to_string()).collect()
}

#[test]
fn an_update_lists_each_feature_that_its_apk_would_leave_undrawn() {
    // Text that names a feature's key does not ask for the feature.
    let own = features("text \"exact-backdrop-color\"");
    for (view, feature) in [
        (r#"text "78" text-shadow="0 1px 3px red""#, "--has-box-shadows"),
        ("box width=40 height=40 box-shadow=\"0 2px 4px #000000\"", "--has-box-shadows"),
        ("box width=40 height=40 border-width=2 border-style=\"dashed\" border-color=\"#000000\"", "--has-border-patterns"),
        ("button \"b\" press=go -exact-hit-slop=\"10px\"", "--has-hit-slop"),
        ("box width=40 height=40 filter=\"blur(4px)\"", "--has-image-blur"),
        ("image \"https://example.com/a.png\" alt=\"\" width=40 height=40 fadeDuration=250", "--has-image-fade"),
        ("button \"b\" press=go -exact-press-opacity=0.5", "--has-press-feedback"),
        ("box width=40 height=40:\n        :hover:\n          opacity=0.5", "--has-hover-look"),
        ("dialog id=\"b\" aria-label=\"b\":\n        ::backdrop:\n          background-color=\"#00000066\"", "--has-dialog-backdrop"),
        ("column id=\"b\" popover=\"auto\" position-area=\"bottom\"", "--has-popover-anchor"),
        ("list virtualized=true listStyle=\"none\" height=40:\n        view height=1\n        for i in range(9) key=i:\n          box width=40 height=40", "--has-list-marks"),
        ("list virtualized=true display=\"flex\" height=40 estimated-item-width=40:\n        for i in range(9) key=i:\n          box width=40 height=40", "--has-list-strip"),
        ("text \"b\" text-decoration=\"underline\"", "--has-text-decoration"),
        ("text \"b\" text-decoration=\"underline red\"", "--has-text-line-ink"),
        ("text \"b\" text-decoration=\"underline\" text-underline-offset=4", "--has-text-line-ink"),
        ("text \"b\" text-box-trim=\"trim-both\"", "--has-text-box"),
        ("text \"b\" line-height=\"-exact-gap(4px)\"", "--has-line-room"),
        ("text \"b\" letter-spacing=3", "--has-font-typography"),
        ("text:\n        text \"a\"\n        text \"b\" padding-left=8", "--has-paragraphs"),
        ("column user-select=\"text\":\n        text \"b\"", "--has-text-groups"),
        ("text \"b\" user-select=\"text\"", "--has-text-selection"),
        ("button \"b\" press=go contextmenu=go", "--has-context-menus"),
        ("text \"**b**\" markup=\"markdown\"", "--has-markdown"),
        ("textarea value=\"**b**\" aria-label=\"b\" markup=\"markdown\"", "--has-markdown-field"),
        ("select aria-label=\"b\":\n        optgroup label=\"c\":\n          option \"d\" value=\"d\"", "--has-option-groups"),
        ("select aria-label=\"b\":\n        option value=\"c\":\n          text \"c\"\n          text \"d\"", "--has-option-lines"),
    ] {
        assert!(!own.iter().any(|name| name == feature), "{feature}");
        assert!(features(view).iter().any(|name| name == feature), "{view}");
    }
    let app = |class: &str| {
        format!("routes nav:\n  home \"/\"\n  notfound\nkeyframes appear:\n  from opacity=0\nstyle Fades:\n  ::view-transition-new:\n    animation=\"appear 1s\"\ncomponent App:\n  view:\n    column navigationKey=`${{top(nav).id}}` navigationBack=\"back\":\n      for e in stack(nav) key=e.id:\n        column navigationKey=`${{e.id}}`{class}:\n          text e.name\n")
    };
    for (class, listed) in [("", false), (" class=Fades", true)] {
        let features = features_of(&app(class));
        let found = features.iter().any(|name| name == "--has-page-keyframes");
        assert_eq!(found, listed, "{features:?}");
    }
}

/// The keyboard's focus is linked for what Tab reaches. A page of text stays without it.
#[test]
fn an_app_links_the_focus_of_the_elements_that_tab_reaches() {
    for (view, links) in [
        ("text \"Home\"", false),
        ("input type=\"text\" value=name input=type aria-label=\"b\"", false),
        ("progress value=1 max=2 aria-label=\"b\"", false),
        ("link \"b\" href=\"/b\"", true),
        ("button \"b\" press=go", true),
        ("box width=9 height=9 role=\"button\" press=go aria-label=\"b\"", true),
        ("button \"b\" popovertarget=\"c\"\n      column id=\"c\" popover=\"auto\":\n        text \"c\"", true),
        ("details:\n        summary \"b\"\n        text \"c\"", true),
        ("input type=\"checkbox\" checked=true aria-label=\"b\"", true),
        ("select aria-label=\"b\":\n        option \"c\" value=\"c\"", true),
        ("input type=\"range\" min=0 max=9 value=1 aria-label=\"b\"", true),
        ("canvas width=9 height=9 tabindex=0 keydown=hear aria-label=\"b\"", true),
        ("input type=\"text\" value=name input=type keydown=hear aria-label=\"b\"", true),
    ] {
        let source = format!("component App:\n  state name = \"\"\n  action go:\n    name = \"b\"\n  action type(value: string):\n    name = value\n  action hear(k: string):\n    name = k\n  view:\n    column:\n      {view}\n");
        let linked = features_of(&source).iter().any(|name| name == "--has-focus-stops");
        assert_eq!(linked, links, "{view}");
    }
}

#[test]
fn the_linker_lists_the_queries_the_build_uses() {
    let run = Command::new(env!("CARGO_BIN_EXE_exact-core-link"))
        .output()
        .unwrap();
    assert_eq!(run.status.code(), Some(2));
    let help = String::from_utf8(run.stderr).unwrap();
    let names = help.split_once("queries: ").unwrap().1;
    let names: Vec<_> = names.split_whitespace().collect();
    assert!(names.windows(2).all(|pair| pair[0] < pair[1]));
    for query in queries() {
        let name = if query.ends_with('=') {
            format!("{query}<app.json>")
        } else {
            query.to_owned()
        };
        assert!(names.contains(&name.as_str()), "missing {query}");
    }
    assert!(names.contains(&"--has-tier2"));
}

#[test]
fn only_focus_groups_link_recovery() {
    let flags = features_of(
        r#"component App:
  state heard = ""
  action hear(k: string):
    heard = k
  view:
    column keydown=hear:
      row role="toolbar" aria-label="Tools":
        button "Cut" press=hear("Cut")
      text heard
"#,
    );
    assert!(flags.iter().any(|f| f == "--has-key-routes"));
    for (role, linked, choices) in [
        ("group", false, false),
        ("grid", true, false),
        ("toolbar", true, false),
        ("tablist", true, false),
        ("listbox", true, true),
        ("tree", true, true),
    ] {
        let flags = features(&format!(
            "column role=\"{role}\" aria-label=\"Tools\":\n        button \"Cut\" press=go"
        ));
        let has = |flag: &str| flags.iter().any(|f| f == flag);
        assert_eq!(has("--has-focus-groups"), linked, "{role}");
        assert_eq!(has("--has-choice-keys"), choices, "{role}");
    }
}

#[test]
fn an_unrelated_listener_does_not_link_tab_keys() {
    let app = r#"component App:
  state label = "Help"
  action hear(k: string):
    label = k
  view:
    column:
      column keydown=hear:
        text label
      row role="tablist" aria-label="Sections":
        button "Home" role="tab" press=hear("Home")
        button "Saved" role="tab" press=hear("Saved")
"#;
    let flags = features_of(app);
    assert!(flags.iter().any(|f| f == "--has-focus-groups"));
    assert!(!flags.iter().any(|f| f == "--has-key-routes"));
    let member = app
        .replace("keydown=hear", "")
        .replace("role=\"tab\"", "role=\"tab\" keydown=hear");
    assert!(features_of(&member).iter().any(|f| f == "--has-key-routes"));
}

#[test]
fn only_an_inline_frame_with_navigation_needs_the_form_observer() {
    for (view, needed) in [
        (r#"iframe "https://example.com/""#, false),
        (r#"iframe "https://example.com/" navigate=went"#, false),
        (r#"iframe "data:text/html,Hello""#, false),
        (r#"iframe "data:text/html,Hello" navigate=went"#, true),
        (r#"iframe src=last navigate=went"#, true),
    ] {
        let source = format!(
            "component App\n  state last = \"data:text/html,Hello\"\n  action went(e: FrameNavigation)\n    last = e.destination\n  view\n    {view}\n"
        );
        let linked = features_of(&source);
        assert_eq!(
            linked.iter().any(|f| f == "--has-frame-forms"),
            needed,
            "{view}"
        );
    }
}

#[test]
fn only_a_list_that_keeps_keys_needs_pins() {
    let list = "list virtualized=true height=40:\n        for i in range(90) key=i:\n          box height=40";
    let plain = features(list);
    let mut kept = features(&list.replace("height=40:", "height=40 keep-mounted=[80]:"));
    assert!(!plain.iter().any(|q| q == "--has-list-pins"));
    assert!(kept.iter().any(|q| q == "--has-list-pins"));
    kept.retain(|q| q != "--has-list-pins");
    assert_eq!(kept, plain);
}

#[test]
fn only_a_strip_that_can_run_left_links_right_edge_placement() {
    for direction in ["ltr", "rtl"] {
        let linked = features(&format!(
            "list virtualized=true display=\"flex\" direction=\"{direction}\" height=40 estimated-item-width=40:\n        for i in range(9) key=i:\n          box width=40 height=40"
        ));
        assert!(linked.iter().any(|q| q == "--has-list-strip"));
        assert_eq!(
            linked.iter().any(|q| q == "--has-rtl-strip"),
            direction == "rtl",
            "{linked:?}"
        );
    }
}

#[test]
fn only_choices_on_the_windowed_list_need_reveal_and_focus() {
    for (role, window, needed) in [
        ("listbox", true, true),
        ("tree", true, true),
        ("listbox", false, false),
        ("list", true, false),
    ] {
        let flags = features(&format!(
            "column role=\"tree\":\n        button \"Cut\" role=\"treeitem\" press=go\n      list virtualized={window} role=\"{role}\" height=80:\n        for i in range(90) key=i:\n          button i.toString() role=\"option\" press=go"
        ));
        for flag in ["--has-list-reveals", "--has-field-commands"] {
            assert_eq!(
                flags.iter().any(|f| f == flag),
                needed,
                "{role} {window} {flag}"
            );
        }
    }
}

#[test]
fn a_popover_action_links_the_anchor_presenter() {
    let source = r#"component App:
  action open:
    showPopover("panel", source="source")
  view:
    column:
      button "Open" id="source" press=open
      column id="panel" popover="manual":
        text "Note"
"#;
    for name in ["showPopover", "togglePopover"] {
        let linked = features_of(&source.replace("showPopover", name));
        assert!(linked.iter().any(|key| key == "--has-popover-anchor"));
        let plain = source
            .replace("showPopover", name)
            .replace(", source=\"source\"", "");
        // A panel that state names is centered too.
        let computed = plain
            .replace("  action open", "  state id = \"panel\"\n  action open")
            .replace("(\"panel\")", "(id)");
        for centered in [plain, computed] {
            let linked = features_of(&centered);
            assert!(!linked.iter().any(|key| key == "--has-popover-anchor"));
        }
    }
}
