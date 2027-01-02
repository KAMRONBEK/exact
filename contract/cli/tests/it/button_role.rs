//! Header buttons that stand for the system's Close, Cancel and Done (LLP 1172.023.000 R10).

const EDITOR: &str = r#"routes nav:
  home "/":
    edit "/edit" modal
component App:
  state dirty = false
  action leave:
    nav = back(nav)
  view:
    main navigationKey=`${top(nav).id}`:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          header:
            if dirty:
              button -exact-button-role="cancel" commandfor="discard" command="show-modal"
            else:
              button -exact-button-role="close" press=leave
            h1 "Editor"
            button press=leave -exact-button-role="confirm" -exact-return-presses="default"
          dialog id="discard" role="alertdialog" aria-label="Discard changes?":
            button "Keep editing" commandfor="discard" command="close"
            button "Discard" commandfor="discard" command="close" press=leave
"#;

#[test]
fn a_header_button_with_a_role_needs_no_title() {
    contract::compile(EDITOR).unwrap();
    for named in [
        r#"button "Save Deck" press=leave"#,
        r#"button aria-label="Save Deck" press=leave"#,
        r#"button press=leave"#,
    ] {
        contract::compile(&EDITOR.replace("button press=leave", named)).unwrap();
    }
    let title =
        "if dirty:\n              h1 \"Draft\"\n            else:\n              h1 \"Editor\"";
    contract::compile(&EDITOR.replace(r#"h1 "Editor""#, title)).unwrap();
    let shown = EDITOR.replace(
        r#"-exact-button-role="close" press=leave"#,
        "-exact-button-role=\"close\" press=leave:\n                image \"symbol:close\"",
    );
    contract::compile(&shown).unwrap();
}

#[test]
fn a_shared_close_button_keeps_its_role() {
    let cancel = r#"button -exact-button-role="cancel" commandfor="discard" command="show-modal""#;
    let close = r#"button -exact-button-role="close" press=leave"#;
    let twice = EDITOR.replace(cancel, "Leave(leave=leave)");
    let shared = twice.replace(close, "Leave(leave=leave)")
        + r#"component Leave(leave: action):
  view:
    button -exact-button-role="close" press=leave
"#;
    contract::compile(&shared).unwrap();
    let page = shared.replace("header:", "column:");
    let error = contract::compile(&page).unwrap_err().to_string();
    assert!(error.contains("`header`"), "{error}");
}

#[test]
fn a_role_is_refused_where_no_system_button_can_show_it() {
    let role = r#"-exact-button-role="close""#;
    for (bad, reason) in [
        (EDITOR.replace(role, ""), "lower-zero-size"),
        (
            EDITOR.replace(role, r#"-exact-button-role="done""#),
            r#""confirm""#,
        ),
        (
            EDITOR.replace(role, r#"-exact-button-role=(dirty ? "cancel" : "close")"#),
            "each arm of an `if`",
        ),
        (
            EDITOR.replace("else:\n              button", "else:\n              link"),
            "lower-",
        ),
        (
            EDITOR.replace("press=leave\n            h1", "\n            h1"),
            "`press`",
        ),
        (EDITOR.replace("header:", "column:"), "`header`"),
        (
            EDITOR.replace(r#"h1 "Editor""#, "h1 \"Editor\"\n            h2 \"Draft\""),
            "it has 2 headings",
        ),
        (
            EDITOR.replace(
                r#"h1 "Editor""#,
                "row:\n              h1 \"Editor\"\n              h2 \"Draft\"",
            ),
            "it has 2 headings",
        ),
        (
            EDITOR.replace(r#"h1 "Editor""#, "if dirty:\n              h1 \"Editor\""),
            "a condition decides",
        ),
        (
            EDITOR.replace(
                "          header:",
                "          if dirty:\n            column height=10\n          header:",
            ),
            "comes before it",
        ),
        (
            EDITOR.replace("header:", r#"header popover="auto":"#),
            "it can be hidden",
        ),
        (
            EDITOR.replace(r#"h1 "Editor""#, r#"text "Editor""#),
            "not all of it is a bar item",
        ),
        (
            EDITOR.replace(
                r#"h1 "Editor""#,
                r#"image "symbol:pencil" aria-label="Editor""#,
            ),
            "not all of it is a bar item",
        ),
        (
            EDITOR
                .replace(r#" -exact-return-presses="default""#, "")
                .replace("header:", r#"header appearance="none":"#),
            "draws itself with `appearance`",
        ),
        (
            EDITOR
                .replace(r#" -exact-return-presses="default""#, "")
                .replace(
                    "column navigationKey",
                    r#"column navigationBar="none" navigationKey"#,
                ),
            "`navigationBar=\"none\"`",
        ),
    ] {
        let error = contract::compile(&bad).unwrap_err().to_string();
        assert!(error.contains(reason), "{reason}: {error}");
    }
}

#[test]
fn only_apple_apps_have_system_toolbar_buttons() {
    let path = std::path::Path::new("app.contract");
    let source = EDITOR.replace(r#" -exact-return-presses="default""#, "");
    let (plan, map) = contract::compile_path_source_mapped(path, &source).unwrap();
    for &host in contract::MODULE_TARGETS {
        let built = contract::check_plan_target(&plan, host, Some(&map), path);
        let saved = contract::check_plan_target(&plan, host, None, path);
        if matches!(host, "ios" | "macos") {
            built.unwrap();
            saved.unwrap();
            continue;
        }
        let refusal = &built.unwrap_err()[0];
        assert_eq!(refusal.span.line, 14);
        assert!(refusal.message.contains(&format!("`{host}`")));
        assert!(refusal.message.contains("`-exact-fallback-title="));
        assert_eq!(saved.unwrap_err()[0].message, refusal.message);
    }
}

#[test]
fn a_role_needs_the_bar_that_routes_bring() {
    let one = r#"component App:
  state shown = true
  action leave:
    shown = false
  view:
    main navigationKey="home":
      column navigationKey="home":
        header:
          button -exact-button-role="close" press=leave
          h1 "Editor"
"#;
    let error = contract::compile(one).unwrap_err().to_string();
    assert!(error.contains("`routes`"), "{error}");
    contract::compile(&one.replace(r#"-exact-button-role="close""#, r#""Close""#)).unwrap();
}

/// A stack that the app walks itself, whose routes name no component and no presentation, has
/// the bar too. The role and `requires="navigation-bar"` ask for the same bar.
#[test]
fn a_role_and_a_required_bar_take_the_same_routes() {
    let editor = r#"routes nav:
  home "/"
  notfound render=build
component App:
  state editing = true
  action finish:
    editing = false
  view:
    main navigationKey=`${top(nav).id}`:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          header:
            text "Editor" role="heading" aria-level=2
            button press=finish aria-label="Done" -exact-button-role="confirm"
          text (editing ? "Editing" : "Saved")
"#;
    let requires = |source: &str| source.replace("header:", r#"header requires="navigation-bar":"#);
    let plan = contract::compile(editor).unwrap();
    assert!(plan.router.is_some());
    assert_eq!(
        plan.encode(),
        contract::compile(&requires(editor)).unwrap().encode()
    );

    let start = editor.find("component App").unwrap();
    let unrouted = editor[start..]
        .replace("`${top(nav).id}`", "\"home\"")
        .replace("for e in stack(nav) key=e.id", "if true")
        .replace("`${e.id}`", "\"home\"");
    let required =
        requires(&unrouted).replace(r#"-exact-button-role="confirm""#, "width=44 height=44");
    for source in [&unrouted, &requires(&unrouted), &required] {
        let error = contract::compile(source).unwrap_err();
        assert_eq!(error.id, "lower-route-bar", "{error}");
        assert!(error.message.contains("declares no `routes`"), "{error}");
    }
}

/// The plan of `source` for each target, or the first refusal. One without a target runs in a test.
pub(super) fn each_target(source: &str) -> Vec<(&'static str, Result<exact_plan::Plan, String>)> {
    let files = crate::diagnostics::App::new();
    let path = files.write("app.contract", source);
    let mut built = vec![("test", contract::compile(source).map_err(|e| e.to_string()))];
    for &host in contract::MODULE_TARGETS {
        let plan = match contract::compile_path_ported_for_target(&path, host) {
            Ok(contract::PortCompiled::Ordinary(plan, _)) => Ok(plan),
            Ok(_) => panic!("expected an ordinary plan"),
            Err(errors) => Err(errors[0].to_string()),
        };
        built.push((host, plan));
    }
    built
}

/// One header button serves the hosts that have system toolbar buttons and those without.
#[test]
fn a_role_shows_its_fallback_title_where_the_system_has_no_words() {
    let start = EDITOR.replace(r#" -exact-return-presses="default""#, "");
    let editor = |confirm: &str| {
        start
            .replace(
                r#"button press=leave -exact-button-role="confirm""#,
                confirm,
            )
            .replace(r#"-exact-button-role="cancel""#, "\"Cancel\"")
            .replace(r#"-exact-button-role="close""#, "\"Close\"")
    };
    let rest = r#"press=leave disabled=dirty aria-label="Finish editing""#;
    let role = editor(&format!(r#"button {rest} -exact-button-role="confirm""#));
    let title = editor(&format!("button (dirty ? \"Wait\" : \"Done\") {rest}"));
    let fallback = editor(&format!(
        r#"button {rest} -exact-button-role="confirm" -exact-fallback-title=(dirty ? "Wait" : "Done")"#
    ));
    for (host, invalid) in each_target(&fallback.replace("confirm", "incorrect")) {
        assert!(invalid.unwrap_err().contains("confirm"), "{host}");
    }
    let (roles, titles) = (each_target(&role), each_target(&title));
    for (at, (host, plan)) in each_target(&fallback).into_iter().enumerate() {
        let system = matches!(host, "ios" | "macos");
        let same = if system { &roles } else { &titles };
        let plan = plan.unwrap_or_else(|e| panic!("{host}: {e}"));
        assert_eq!(exact_core_plan::button_role(&plan), system, "{host}");
        if host == "web" {
            assert!(plan
                .strings
                .iter()
                .any(|s| s == contract_lower::dataset::BAR_ACTION_KEY));
        } else {
            assert_eq!(
                plan.encode(),
                same[at].1.as_ref().unwrap().encode(),
                "{host}"
            );
        }
        if !system && host != "test" {
            let refusal = roles[at].1.as_ref().unwrap_err();
            assert!(
                refusal.contains("-exact-fallback-title"),
                "{host}: {refusal}"
            );
        }
    }
}

/// A title already shows on every host, so it is the title of the ordinary button too.
#[test]
fn a_role_with_a_title_is_an_ordinary_button_elsewhere() {
    let source = |button: &str| {
        EDITOR
            .replace(
                r#"button press=leave -exact-button-role="confirm" -exact-return-presses="default""#,
                button,
            )
            .replace(r#"-exact-button-role="cancel""#, "\"Cancel\"")
            .replace(r#"-exact-button-role="close""#, "\"Close\"")
    };
    let plain = each_target(&source(r#"button "Save Deck" press=leave"#));
    let role = r#"button "Save Deck" press=leave -exact-button-role="confirm""#;
    for ((host, plan), (_, plain)) in each_target(&source(role)).into_iter().zip(plain) {
        let same = plan.unwrap().encode() == plain.unwrap().encode();
        // A plan without a target can still go to a host with a prominent button.
        assert_eq!(
            same,
            !matches!(host, "ios" | "macos" | "web" | "test"),
            "{host}"
        );
    }
    let sometimes = source(
        "button press=leave aria-label=\"Save\" -exact-button-role=\"confirm\":\n              if dirty:\n                text \"Save Deck\"",
    );
    for (host, plan) in each_target(&sometimes).into_iter().skip(1) {
        assert_eq!(plan.is_ok(), matches!(host, "ios" | "macos"), "{host}");
    }
}

#[test]
fn a_fallback_title_belongs_to_a_role_that_shows_nothing_of_its_own() {
    let words = r#"-exact-fallback-title="Close""#;
    let close = r#"-exact-button-role="close" press=leave"#;
    let with = |button: &str| EDITOR.replace(&format!("button {close}"), button);
    for (bad, reason) in [
        (with(&format!("button press=leave {words}")), "beside it"),
        (
            EDITOR.replace("h1 \"Editor\"", &format!("h1 \"Editor\" {words}")),
            "beside it",
        ),
        (
            with(&format!("button \"Leave\" {close} {words}")),
            "its own title or image",
        ),
        (
            with(&format!("button {close} -exact-fallback-title=\"\"")),
            "the words to show",
        ),
        (
            with(&format!("button {close} -exact-fallback-title=dirty")),
            "the words to show",
        ),
        (
            with(&format!("button {close} {words}")).replace("header:", "column:"),
            "`header`",
        ),
    ] {
        for (host, plan) in each_target(&bad) {
            let error = plan
                .err()
                .unwrap_or_else(|| panic!("{host} takes {reason}"));
            assert!(error.contains(reason), "{host}: {reason}: {error}");
        }
    }
}
