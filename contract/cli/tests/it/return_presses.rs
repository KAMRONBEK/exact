//! Return on a focused control or an alert's default button (LLP 1115 D6, LLP 1252 D3).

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
fn only_apple_alerts_admit_an_explicit_default() {
    let path = std::path::Path::new("app.contract");
    let (plan, map) = contract::compile_path_source_mapped(path, DISCARD).unwrap();
    let mut session = contract::CompileSession::new();
    session.set_contract_overlay(path, DISCARD);
    for &host in contract::MODULE_TARGETS {
        let built = contract::check_plan_target(&plan, host, Some(&map), path);
        let saved = contract::check_plan_target(&plan, host, None, path);
        let checked = session.check_target(path, Some(host), &mut Default::default());
        if matches!(host, "ios" | "macos") {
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
