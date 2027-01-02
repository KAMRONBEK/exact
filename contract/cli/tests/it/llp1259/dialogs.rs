/// The hosts that present a dialog with `bind`.
const SUPPORTED: [&str; 7] = [
    "web", "ios", "macos", "android", "linux", "windows", "terminal",
];

const BOUND_DIALOG: &str = r#"component App:
  state pending: string? = none
  action ask:
    pending = some("A")
  view:
    column:
      button "Ask" press=ask
      dialog id="remove" bind=pending aria-label="Remove":
        button "Cancel" commandfor="remove" command="close"
"#;

#[test]
fn dialog_binding_errors_name_only_authored_actions() {
    let write = "    pending = some(\"A\")\n";
    for (second, words) in [
        ("    pending = some(\"B\")\n", "can assign it once"),
        ("    seen = pending\n", "after action `ask` assigns it"),
        (
            "    seen = none\n    pending = seen\n",
            "`seen` is read here",
        ),
    ] {
        let source = BOUND_DIALOG.replace(write, &format!("{write}{second}"));
        let source = if second.contains("= seen") {
            source.replacen(write, "", 1)
        } else {
            source
        };
        let source = source.replace("  action ask", "  state seen: string? = none\n  action ask");
        let error = contract::compile(&source).err().expect(second).message;
        assert!(error.contains(words) && !error.contains("@__"), "{error}");
    }
    // A child's state is renamed when its component is inlined.
    let child = BOUND_DIALOG
        .replace(write, &format!("{write}{write}"))
        .replace("component App:", "component Orders:");
    let source = format!("component App:\n  view:\n    Orders()\n{child}");
    let error = contract::compile(&source).err().unwrap().message;
    assert!(
        error.contains("`pending` opens a dialog") && !error.contains('#'),
        "{error}"
    );
}

#[test]
fn dialog_binding_host_support() {
    let path = std::path::Path::new("app.contract");
    let (plan, map) = contract::compile_path_source_mapped(path, BOUND_DIALOG).unwrap();
    let saved = exact_plan::Plan::decode(&plan.encode()).unwrap();
    for (plan, map) in [(&plan, Some(&map)), (&saved, None)] {
        for target in SUPPORTED {
            if let Err(errors) = contract::check_plan_target(plan, target, map, path) {
                panic!("{target}, mapped = {}: {errors:?}", map.is_some());
            }
        }
        let Err(errors) = contract::check_plan_target(plan, "tvos", map, path) else {
            panic!("mapped = {}", map.is_some())
        };
        let error = errors
            .iter()
            .find(|e| e.message.contains("dialog `bind`"))
            .unwrap_or_else(|| panic!("{errors:?}"));
        if map.is_some() {
            assert_eq!(error.span.line, 8);
        }
    }
}

#[test]
fn a_dialog_button_gives_its_value_to_the_close_action() {
    let source = r#"enum Choice = *"once" | "always"
component App:
  state pending: string? = none
  state done = ""
  action ask:
    pending = some("A")
  action finish(choice: Choice?):
    done = choice ?? "none"
  view:
    column:
      button "Ask" press=ask
      dialog id="archive" role="alertdialog" bind=pending close=finish aria-label="Archive?":
        text done
        button "Archive" value="once" commandfor="archive" command="close"
        button "Always" value="always" commandfor="archive" command="close"
        button "Cancel" commandfor="archive" command="close"
"#;
    let mut session = contract::CompileSession::new();
    let path = std::path::Path::new("app.contract");
    // Only the button without a value is the alert's Cancel.
    for host in SUPPORTED {
        let report = session.check_path_source_for_target(path, source, Some(host));
        assert!(report.ok, "{host}: {:?}", report.diagnostics);
    }
    for (from, to, words) in [
        ("value=\"once\"", "value=\"never\"", "`value` expects"),
        ("value=\"once\"", "value=1", "`value` expects"),
        (
            "Choice?):",
            "Choice):",
            "optional, such as `choice: string?`",
        ),
        ("Choice?):", "option<action>):", "cannot hold an action"),
        (
            "Choice?):",
            "Choice?, extra: number):",
            "one parameter at most",
        ),
        (" close=finish", "", "`action finish(choice: string?)`"),
        ("\"close\"", "\"request-close\"", "Only `command=\"close\"`"),
        (
            "value=\"once\"",
            "value=\"once\" press=ask",
            "Remove `press`",
        ),
        (" bind=pending", "", "use dialog `bind`"),
    ] {
        let bad = source.replacen(from, to, 1);
        let error = contract::compile(&bad).err().expect(to).message;
        assert!(error.contains(words) && !error.contains("@__"), "{error}");
    }
    let unvalued = source
        .replace(" value=\"once\"", "")
        .replace(" value=\"always\"", "");
    let error = contract::compile(&unvalued).err().unwrap().message;
    assert!(error.contains("Remove the parameter"), "{error}");
}

#[test]
fn a_dialog_gives_the_value_of_a_button_to_an_action_prop() {
    let source = r#"enum Choice = *"once" | "always"
component App:
  state done = ""
  action finish(choice: Choice?):
    done = choice ?? "none"
  view:
    column:
      text done
      Confirm(onClose=finish)
component Confirm(onClose: action(Choice?)):
  state pending: string? = none
  action ask:
    pending = some("A")
  view:
    column:
      button "Ask" press=ask
      dialog id="archive" bind=pending close=onClose aria-label="Archive?":
        button "Archive" value="once" commandfor="archive" command="close"
        button "Always" value="always" commandfor="archive" command="close"
        button "Cancel" commandfor="archive" command="close"
"#;
    contract::compile(source).unwrap();
    for (from, to, words) in [
        ("value=\"once\"", "value=\"never\"", "`value` expects"),
        (
            "action(Choice?)",
            "action(Choice)",
            "`action(string?)` in a prop",
        ),
        ("action(Choice?)", "action()", "`onClose: action(string?)`"),
    ] {
        let bad = source.replacen(from, to, 1);
        let error = contract::compile(&bad).err().expect(to).message;
        assert!(error.contains(words) && !error.contains("@__"), "{error}");
    }
}

#[test]
fn llp1259_dialog_bind_needs_one_stable_owner() {
    let source = BOUND_DIALOG;
    contract::compile(source).unwrap();
    let mut session = contract::CompileSession::new();
    for host in SUPPORTED.into_iter().chain(["tvos"]) {
        let report = session.check_path_source_for_target(
            std::path::Path::new("app.contract"),
            source,
            Some(host),
        );
        assert_eq!(
            report.ok,
            host != "tvos",
            "{host}: {:?}",
            report.diagnostics
        );
        if !report.ok {
            assert!(
                report.diagnostics.iter().any(|d| {
                    let message = &d.error.message;
                    message.contains("dialog `bind`")
                        && message.contains("explicit confirmation view")
                }),
                "{host}: {:?}",
                report.diagnostics
            );
        }
    }
    for bad in [
        source
            .replace("string? = none", "string = \"\"")
            .replace("some(\"A\")", "\"A\""),
        source.replace("bind=pending", "bind=pending.name"),
        source.replace("id=\"remove\"", ""),
        source
            .replace(
                "      dialog",
                "      for id in [\"A\"] key=id:\n        dialog",
            )
            .replace("        button", "          button"),
        source
            .replace("  view:", "  derive item = pending\n  view:")
            .replace("bind=pending", "bind=item"),
        source.replace("string? = none", "string? = none persist"),
        format!("{source}      dialog id=\"second\" bind=pending aria-label=\"Second\"\n"),
    ] {
        let errors = contract::compile(&bad)
            .err()
            .expect("invalid binding")
            .message;
        assert!(errors.contains("bind"), "{bad}\n{errors}");
    }
}

#[test]
fn a_bound_dialog_lasts_for_one_opening() {
    for marker in ["restore", "persist"] {
        let source = BOUND_DIALOG.replace("= none", &format!("= none {marker}"));
        let error = contract::compile(&source).err().unwrap();
        assert!(
            error.message.contains(&format!("Remove `{marker}`")),
            "{error}"
        );
    }
}

#[test]
fn a_dialog_opened_by_an_invoker_accepts_a_string_choice() {
    let source = r#"component App:
  state result = ""
  action finish(choice: string):
    result = choice
  view:
    column:
      text result
      button "Ask" commandfor="d" command="show-modal"
      dialog id="d" close=finish aria-label="Confirm" closedby="any":
        button "Confirm" commandfor="d" command="close" value="confirm"
        button "Cancel" commandfor="d" command="close"
"#;
    let unvalued = source.replace(" value=\"confirm\"", "");
    contract::compile(&unvalued).unwrap();
    let prop = source.replace(
        "      dialog",
        "      Confirm(onClose=finish)\ncomponent Confirm(onClose: action(string)):\n  view:\n      dialog",
    ).replace("close=finish", "close=onClose");
    contract::compile(&prop).unwrap();
    let mut session = contract::CompileSession::new();
    for host in SUPPORTED {
        let report = session.check_path_source_for_target(
            std::path::Path::new("app.contract"),
            source,
            Some(host),
        );
        assert!(report.ok, "{host}: {:?}", report.diagnostics);
    }
}
