//! LLP 1115.004 D9.6: in an app with a Windows host, a button chord that
//! never presses it on Windows is a warning.

use exact_core_plan::BindingKey;
use exact_kernel_style::PropId;

const SOURCE: &str = "component App
  view
    column
      button aria-keyshortcuts=\"Meta+N\" aria-label=\"New\"
        text \"New\"
      button aria-keyshortcuts=\"Meta+S Control+s\" aria-label=\"Save\"
        text \"Save\"
      button aria-keyshortcuts=\"Meta+Control+F Control+F Shift+Meta+Plus\" aria-label=\"Find\"
        text \"Find\"
      button aria-keyshortcuts=\"Alt+F4 Alt+Shift+Tab Control+Escape Alt+Space F4\" aria-label=\"Close\"
        text \"Close\"
      button aria-keyshortcuts=\"Meta+Escape\" aria-label=\"Stop\"
        text \"Stop\"
      Command(chord=\"Meta+.\")
component Command
  props
    chord: string
  view
    button aria-keyshortcuts=chord aria-label=\"Command\"
      text \"Command\"
";

fn app(name: &str, manifest: Option<&str>) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "contract-windows-shortcuts-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("app.contract"), SOURCE).unwrap();
    if let Some(manifest) = manifest {
        std::fs::write(dir.join("app.json"), manifest).unwrap();
    }
    dir
}

/// A `Meta` chord with no `Control` sibling names the sibling to add, in
/// the list as it would read, through a component prop too; a chord
/// Windows keeps for itself is named with what Windows does with it; a
/// sibling Windows keeps is not suggested. An app without a Windows host
/// hears none of it, and a warning refuses nothing.
#[test]
fn a_chord_windows_never_delivers_warns_in_an_app_with_a_windows_host() {
    let without = app(
        "none",
        Some(r#"{"app":{"id":"com.exact.none","name":"None"},"host":{"macos":{}}}"#),
    );
    assert!(contract::shortcut_findings(&without.join("app.contract"))
        .unwrap()
        .is_empty());
    std::fs::remove_dir_all(without).unwrap();

    let dir = app(
        "host",
        Some(r#"{"app":{"id":"com.exact.host","name":"Host"},"host":{"windows":{}}}"#),
    );
    let path = dir.join("app.contract");
    let found = contract::shortcut_findings(&path).unwrap();
    let said: Vec<_> = found
        .iter()
        .map(|e| (e.id.as_str(), e.is_warning(), e.span.line))
        .collect();
    assert_eq!(
        said,
        [
            ("analyze-shortcut-meta-only", true, 4),
            ("analyze-shortcut-meta-only", true, 8),
            ("analyze-shortcut-windows-reserved", true, 10),
            ("analyze-shortcut-windows-reserved", true, 10),
            ("analyze-shortcut-windows-reserved", true, 10),
            ("analyze-shortcut-windows-reserved", true, 10),
            ("analyze-shortcut-meta-only", true, 12),
            ("analyze-shortcut-meta-only", true, 19),
        ],
        "{found:#?}"
    );
    let message = |i: usize| found[i].message.as_str();
    assert!(
        message(0).starts_with("`aria-keyshortcuts` \"Meta+N\" has no Control chord beside it")
            && message(0).contains("add \"Control+N\" beside it: \"Meta+N Control+N\""),
        "{}",
        message(0)
    );
    // `Meta+Control+F`'s sibling is `Control+F`; only the Plus chord lacks one.
    assert!(
        message(1).contains(
            "add \"Shift+Control+Plus\" beside it: \"Meta+Control+F Control+F Shift+Meta+Plus Shift+Control+Plus\""
        ),
        "{}",
        message(1)
    );
    let reserved: Vec<&str> = (2..6).map(message).collect();
    for (chord, kept) in [
        ("Alt+F4", "closing the window"),
        ("Alt+Shift+Tab", "switching windows"),
        ("Control+Escape", "opening Start"),
        ("Alt+Space", "the window's system menu"),
    ] {
        assert!(
            reserved.iter().any(|m| m.starts_with(&format!(
                "`aria-keyshortcuts` \"{chord}\" is a chord Windows keeps for {kept}"
            ))),
            "{chord}: {reserved:#?}"
        );
    }
    assert!(
        message(6).contains("its Control chord, \"Control+Escape\", Windows keeps for opening Start, so add another"),
        "{}",
        message(6)
    );
    assert_eq!(found[7].related.len(), 1, "the use that passed \"Meta+.\"");
    assert_eq!(found[7].related[0].span.line, 14);
    let compiled = contract::compile_path_all(&path, false);
    assert!(
        compiled.is_ok(),
        "a warning refuses nothing: {:?}",
        compiled.err()
    );
    let (_, warned) = contract::compile_path_all_with_warnings(&path, false);
    assert_eq!(
        warned
            .iter()
            .filter(|e| e.id.starts_with("analyze-shortcut-"))
            .count(),
        8,
        "a build prints them: {warned:#?}"
    );
    std::fs::remove_dir_all(dir).unwrap();

    // A Windows crate is a Windows host too.
    let dir = app("crate", None);
    std::fs::create_dir_all(dir.join("windows")).unwrap();
    std::fs::write(dir.join("windows/Cargo.toml"), "").unwrap();
    assert_eq!(
        contract::shortcut_findings(&dir.join("app.contract"))
            .unwrap()
            .len(),
        8
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_target_sets_the_command_key_in_button_and_link_plans() {
    use exact_core_plan::native_tables::literal_string;
    let dir = app("plans", None);
    let path = dir.join("app.contract");
    std::fs::write(
        &path,
        r#"component App:
  view:
    column -exact-menu-keys="close-window=Shift+Mod+W":
      button "Run" aria-keyshortcuts="Mod+K"
      text formatShortcut("Mod+Shift+O") title=formatShortcut("Mod+Shift+O")
      link "Help" href="https://example.com" aria-keyshortcuts="Shift+Mod+Plus /"
"#,
    )
    .unwrap();
    for (host, key) in [
        ("ios", "Meta"),
        ("macos", "Meta"),
        ("linux", "Control"),
        ("android", "Control"),
        ("windows", "Control"),
    ] {
        let contract::PortCompiled::Ordinary(plan, _) =
            contract::compile_path_ported_for_target(&path, host).unwrap()
        else {
            panic!("expected an ordinary plan")
        };
        let values: Vec<_> = plan
            .bindings
            .iter()
            .filter(|b| b.is_prop(PropId::AccessibilityKeyShortcuts))
            .map(|b| literal_string(&plan, b.expr).unwrap())
            .collect();
        assert_eq!(
            values,
            [format!("{key}+K"), format!("Shift+{key}+Plus /")],
            "{host}"
        );
        let title = plan
            .bindings
            .iter()
            .find(|b| b.is_prop(PropId::Title))
            .unwrap();
        assert_eq!(
            literal_string(&plan, title.expr).unwrap(),
            if key == "Meta" {
                "⇧⌘O"
            } else {
                "Ctrl+Shift+O"
            }
        );
        let menu = plan
            .bindings
            .iter()
            .find(|b| b.is_prop(PropId::MenuKeys))
            .unwrap();
        assert_eq!(
            literal_string(&plan, menu.expr).unwrap(),
            format!("close-window=Shift+{key}+W"),
            "{host}"
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn shortcuts_check_the_authored_type_and_keep_fixed_state_reads_plain() {
    let source = |init| {
        format!("component App:\n  state keys = {init}\n  view:\n    button \"Run\" aria-keyshortcuts=keys\n")
    };
    let fixed = source(r#""Control+S""#).replace("=keys", "=keys title=keys");
    let plan = contract::compile(&fixed).unwrap();
    let code = |id| plan.bindings.iter().find(|b| b.is_prop(id)).unwrap().expr;
    assert_eq!(
        plan.code(code(PropId::AccessibilityKeyShortcuts)),
        plan.code(code(PropId::Title))
    );
    for value in ["123", "true"] {
        let problem = contract::compile(&source(value))
            .err()
            .expect("wrong shortcut type");
        assert_eq!(problem.id, "lower-attr-type");
        assert!(problem
            .message
            .contains("`aria-keyshortcuts` takes a string"));
    }
}

#[test]
fn literal_shortcuts_name_the_bad_chord_and_the_allowed_modifiers() {
    let menu = r#"component App:
  view:
    column -exact-menu-keys="close-window=Mod+Control+K"
"#;
    assert_eq!(contract::compile(menu).err().unwrap().id, "lower-menu-keys");
    for chord in ["Ctrl+K", "Cmd+K", "Mod+Control+K", "Meta+Shift+Mod+K"] {
        let source = format!(
            "component App:\n  view:\n    button \"Run\" aria-keyshortcuts=\"/ {chord}\"\n"
        );
        let problem = contract::compile(&source).err().expect("invalid shortcut");
        for name in [chord, "Mod", "Control", "Alt", "Shift", "Meta"] {
            assert!(problem.message.contains(name), "{problem}");
        }
    }
}

#[test]
fn windows_reservations_and_game_bindings_see_the_command_key() {
    let dir = app(
        "keys",
        Some(r#"{"app":{"id":"com.exact.keys","name":"Keys"},"host":{"windows":{}}}"#),
    );
    let path = dir.join("app.contract");
    std::fs::write(&path, "component App:\n  view:\n    button \"Run\" aria-keyshortcuts=\"Meta+K Mod+k Mod+Escape\"\n").unwrap();
    std::fs::create_dir(dir.join(".shells")).unwrap();
    let bindings = r#"{"world":{"KeyK":["jump"]}}"#;
    std::fs::write(dir.join(".shells/keys.json"), bindings).unwrap();
    let warnings = contract::shortcut_findings(&path).unwrap();
    assert!(
        warnings.iter().any(|e| e.message.contains("opening Start")),
        "{warnings:?}"
    );
    assert!(!warnings
        .iter()
        .any(|e| e.id == "analyze-shortcut-meta-only"));
    let file = contract_syntax::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let bound = serde_json::from_str(bindings).unwrap();
    for (host, key) in [("macos", "Meta"), ("windows", "Control")] {
        let findings = contract_analyze::check_shortcut_keys(&file, &bound, Some(host));
        let expected = format!(r#""Mod+k" takes KeyK pressed with exactly {key} held"#);
        assert!(
            findings.iter().any(|e| e.message.contains(&expected)),
            "{findings:?}"
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn shortcut_policy_reports_the_entry_to_correct() {
    let dir = app(
        "policy",
        Some(r#"{"web_shortcuts":{"repeat":["Mod+K","Cmd+K"],"in_editors":["Control+Mod+K"]}}"#),
    );
    let problems = contract::Manifest::read_diagnostics(&dir).unwrap_err();
    for at in ["/web_shortcuts/repeat/1", "/web_shortcuts/in_editors/0"] {
        assert!(
            problems
                .iter()
                .any(|e| e.pointer == at && e.remedy.contains("Mod")),
            "{problems:?}"
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}
