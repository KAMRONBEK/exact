//! Return on a focused control or a default button (LLP 1115 D6, LLP 1252 D3).

use crate::exact_runner::Kernel;
use crate::exact_runner::Runner;
use exact_kernel_style::PropId;

fn app(value: &str) -> String {
    format!(
        "component App\n  state on = \"descendants\"\n  view\n    column -exact-return-presses={value} testId=\"transcript\"\n      button \"Copy\"\n"
    )
}

#[test]
fn the_container_carries_the_word_to_the_host() {
    let plan = contract::compile(&app("\"descendants\"")).unwrap_or_else(|e| panic!("{e}"));
    let r = Runner::boot(plan, (), Kernel::with_monospace(), Default::default(), "/").unwrap();
    let key = r.kernel().find_by_test_id("transcript")[0];
    let id = r.kernel().node_by_key(key).unwrap().id;
    assert_eq!(
        r.kernel()
            .node(id)
            .unwrap()
            .props
            .str(PropId::ReturnPresses),
        Some("descendants")
    );
}

#[test]
fn it_takes_descendants_or_none() {
    for value in ["\"descendants\"", "\"none\"", "on"] {
        contract::compile(&app(value)).unwrap_or_else(|e| panic!("{value}: {e}"));
    }
    for value in ["\"\"", "\"all\"", "\"children\""] {
        let error = contract::compile(&app(value)).unwrap_err().to_string();
        assert!(
            error.contains("lower-attr-value") && error.contains("`-exact-return-presses` takes"),
            "{value}: {error}"
        );
    }
}

const DISCARD: &str = r#"component App:
  state deleted = false
  action remove:
    deleted = true
  view:
    dialog id="discard" role="alertdialog":
      text "Discard edits?"
      button "Delete" press=remove destructive=true commandfor="discard" command="close"
      button "Keep Editing" commandfor="discard" command="close" -exact-return-presses="default"
"#;

#[test]
fn only_one_visible_alert_button_can_take_return() {
    let keep = DISCARD.lines().last().unwrap().trim();
    let branches = DISCARD.replace(
        keep,
        &format!("if deleted:\n        {keep}\n      else:\n        {keep}"),
    );
    contract::compile(&branches).unwrap();
    for (source, reason) in [
        (
            DISCARD.replace(
                "destructive=true",
                r#"destructive=true -exact-return-presses="default""#,
            ),
            "one",
        ),
        (
            DISCARD.replace("role=", r#"closedby="any" role="#),
            "action sheet",
        ),
        (
            DISCARD.replace("text \"Discard edits?\"", ""),
            "action sheet",
        ),
        (app(r#""default""#), "button"),
        (format!("component App:\n  view:\n    {keep}\n"), "alert"),
    ] {
        let error = contract::compile(&source).unwrap_err().to_string();
        assert!(
            error.contains("-exact-return-presses") && error.contains(reason),
            "{error}"
        );
    }
}

#[test]
fn apple_and_web_alerts_admit_an_explicit_default() {
    let path = std::path::Path::new("app.contract");
    let (plan, map) = contract::compile_path_source_mapped(path, DISCARD).unwrap();
    let mut session = contract::CompileSession::new();
    session.set_contract_overlay(path, DISCARD);
    for &host in contract::MODULE_TARGETS {
        let built = contract::check_plan_target(&plan, host, Some(&map), path);
        let saved = contract::check_plan_target(&plan, host, None, path);
        let checked = session.check_target(path, Some(host), &mut Default::default());
        if matches!(host, "ios" | "macos" | "web") {
            built.unwrap();
            saved.unwrap();
            checked.unwrap();
        } else {
            let errors = built.unwrap_err();
            assert_eq!(saved.unwrap_err()[0].message, errors[0].message);
            assert_eq!(errors[0].span.line, 9);
            assert!(errors[0]
                .message
                .contains(r#"-exact-return-presses="default""#));
            assert!(errors[0].message.contains("Remove"));
            assert_eq!(checked.err().unwrap()[0].message, errors[0].message);
        }
    }
}

#[test]
fn a_web_default_needs_a_dialog_even_when_a_popover_has_the_alert_role() {
    let path = std::path::Path::new("app.contract");
    let source = DISCARD
        .replace("dialog id", r#"column popover="auto" id"#)
        .replace("commandfor", "popovertarget")
        .replace(r#"command="close""#, r#"popovertargetaction="hide""#);
    let (plan, map) = contract::compile_path_source_mapped(path, &source).unwrap();
    contract::check_plan_target(&plan, "macos", Some(&map), path).unwrap();
    for sites in [Some(&map), None] {
        let errors = contract::check_plan_target(&plan, "web", sites, path).unwrap_err();
        let message = &errors[0].message;
        assert!(
            message.contains("popover") && message.contains(r#"`dialog role="alertdialog"`"#),
            "{message}"
        );
    }
}

#[test]
fn one_header_press_can_be_the_apple_confirmation() {
    let path = std::path::Path::new("app.contract");
    let source = r#"routes nav:
  home "/":
    edit "/edit" modal
component App:
  state invalid = false
  action save:
    nav = back(nav)
  view:
    main navigationKey=`${top(nav).id}`:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          header:
            h1 "Editor"
            button "Save" press=save disabled=invalid -exact-return-presses="default"
"#;
    let (plan, map) = contract::compile_path_source_mapped(path, source).unwrap();
    let saved = exact_plan::Plan::decode(&plan.encode()).unwrap();
    for host in ["macos", "ios", "web", "android", "windows", "linux"] {
        for (candidate, source_map) in [(&plan, Some(&map)), (&saved, None)] {
            let checked = contract::check_plan_target(candidate, host, source_map, path);
            if matches!(host, "macos" | "ios") {
                checked.unwrap();
            } else {
                let error = &checked.unwrap_err()[0];
                if source_map.is_some() {
                    assert_eq!(error.span.line, 14);
                }
                let message = &error.message;
                assert!(
                    message.contains(host)
                        && message.contains("-exact-return-presses")
                        && message.contains("Remove"),
                    "{message}"
                );
            }
        }
    }
    let bar = |mode: &str| {
        source.replace(
            "column navigationKey",
            &format!("column navigationBar={mode} navigationKey"),
        )
    };
    contract::compile(
        &bar(r#"(invalid ? "auto" : "transparent")"#)
            .replace("header:", "head title=\"Draft\"\n          header:"),
    )
    .unwrap();
    let after = |prefix: &str| source.replace("header:", &format!("{prefix}\n          header:"));
    contract::compile(&after("if invalid:\n            text \"Invalid\"")).unwrap();
    for bad in [
        after("column height=10"),
        after("with style(color=\"red\"):\n            text \"First\""),
        after("if invalid:\n            text \"Invalid\"\n          else:\n            text \"Valid\""),
        bar(r#"(invalid ? "none" : "auto")"#),
        source.replace("header:", "column:"),
        bar(r#""none""#),
        source
            .replace(
                "          header:",
                "          column:\n            header:",
            )
            .replace("            h1", "              h1")
            .replace("            button", "              button"),
        source.replace("press=save ", ""),
        source.replace("header:", "header appearance=\"none\":"),
        source.replace(
            "h1",
            "button \"More\" press=save -exact-return-presses=\"default\"\n            h1",
        ),
        source.replace("\"default\"", "(invalid ? \"none\" : \"default\")"),
        app("\"default\""),
    ] {
        let error = contract::compile(&bad).unwrap_err();
        assert!(error.message.contains("-exact-return-presses"), "{error}");
    }
}

#[test]
fn shared_confirmation_is_checked_in_each_header() {
    let shared = r#"routes nav:
  home "/":
    edit "/edit" modal
component App:
  action close:
    nav = back(nav)
  view:
    main navigationKey=`${top(nav).id}`:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          if e.name == "edit":
            header:
              h1 "Editor"
              Done(save=close)
          else:
            header:
              h1 "Home"
              Done(save=close)
component Done:
  props:
    save: action
  view:
    button "Done" press=save -exact-return-presses="default"
"#;

    contract::compile(shared).unwrap();
    let twice = shared.replace("h1 \"Home\"", "Done(save=close)");
    let error = contract::compile(&twice).unwrap_err();
    assert!(error.message.contains("Only one visible header"), "{error}");
}
