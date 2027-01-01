use exact_macos::{
    build::{emit_links, select_for_plan},
    MacosAppConfig,
};

const APP: &str = include_str!("../menus/popover_commands.contract");

#[test]
fn appkit_selects_popover_commands_on_both_session_owners() {
    let plan = contract::compile(APP).unwrap();
    assert!(exact_core_plan::dialog_commands_required(&plan));
    let app = tempfile::tempdir().unwrap();
    exact_macos::admit_plan(&plan, app.path(), false).unwrap();
    let secure =
        contract::compile(&APP.replace("textarea id=", r#"input type="password" id="#)).unwrap();
    let errors = exact_macos::admit_plan(&secure, app.path(), false).unwrap_err();
    assert!(
        errors.iter().any(|r| r.message.contains("selectionStart")),
        "{errors:?}"
    );
    let mut config = MacosAppConfig::defaults_for("Popover");
    for worker in [false, true] {
        config.worker_engine = worker;
        let selected = select_for_plan(&plan, &config, true);
        assert_eq!(selected.worker_engine, worker);
        assert!(selected.dialog_commands && selected.dialogs && selected.native_hints);
        assert!(selected.toggle_events);
        let (header, swift) = emit_links(&selected);
        assert!(swift.contains("func macTextSegments("));
        assert!(header.contains(if worker {
            "exact_worker_take_window_updates"
        } else {
            "acknowledge_dialogs"
        }));
        exact_core_link::emit_appkit(
            &plan,
            selected.archive_plan.images,
            selected.archive_plan.tier2,
            selected.native_hints,
            selected.scene_admission,
        )
        .unwrap();
    }
    exact_core_link::admit_ios(&plan, false).unwrap();
}

#[test]
fn invoker_toggle_and_imperative_delivery_link_independently() {
    let app = tempfile::tempdir().unwrap();
    for (command, event) in [
        ("", " toggle=changed"),
        ("showPopover(\"menu\")", ""),
        ("hidePopover(\"menu\")", ""),
    ] {
        let source = format!(
            r#"component App:
  state count = 0
  action changed:
    count = count + 1
    {command}
  view:
    column:
      button popovertarget="menu" press=changed:
        text "Open"
      column id="menu" popover="auto"{event}:
        text `${{count}}`
"#
        );
        let plan = contract::compile(&source).unwrap();
        exact_macos::admit_plan(&plan, app.path(), false).unwrap();
        let selected = select_for_plan(&plan, &MacosAppConfig::defaults_for("Popover"), true);
        assert!(selected.dialogs);
        assert!(!emit_links(&selected).1.contains("func macTextSegments("));
        assert_eq!(selected.dialog_commands, !command.is_empty());
        assert_eq!(selected.toggle_events, !event.is_empty());
    }
}

#[test]
fn range_admission_ignores_other_targets() {
    let app = tempfile::tempdir().unwrap();
    let mixed = APP.replace("showPopover(\"search\")", "showPopover(focusPair)");
    exact_macos::admit_plan(&contract::compile(&mixed).unwrap(), app.path(), false).unwrap();
}

#[test]
fn range_admission_refuses_an_ambiguous_source() {
    let app = tempfile::tempdir().unwrap();
    for source in [
        APP.replace("showPopover(panelId", r#"showPopover("sentence""#),
        APP.replace("button \"Reading\"", "button \"Reading\" id=focusPair"),
        APP.replace(
            "button \"Reading\"",
            r#"button "Reading" id=(mirrored ? "sentence" : "other")"#,
        ),
    ] {
        let plan = contract::compile(&source).unwrap();
        let errors = exact_macos::admit_plan(&plan, app.path(), false).unwrap_err();
        assert!(errors.iter().any(|r| r.message.contains("selectionStart")));
    }
}

#[test]
fn range_refuses_repeated_editors() {
    let app = tempfile::tempdir().unwrap();
    let editor = APP
        .lines()
        .find(|line| line.contains("textarea"))
        .unwrap()
        .trim();
    let repeated = APP.replace(editor, &format!("for i in rows key=i:\n          {editor}"));
    let component = format!(
        "{}\ncomponent Sentence:\n  view:\n    column:\n      input id=\"sentence\" aria-label=\"Sentence\"",
        APP.replace(editor, "Sentence()\n        Sentence()")
    );
    let refused = [(repeated, 0), (component, 2)].map(|(source, uses)| {
        let plan = contract::compile(&source).unwrap();
        assert!(exact_core_plan::dialog_commands_required(&plan));
        assert_eq!(plan.component_uses.len(), uses);
        exact_macos::admit_plan(&plan, app.path(), false)
            .is_err_and(|errors| errors.iter().any(|r| r.message.contains("selectionStart")))
    });
    assert_eq!(refused, [true, true]);
}
