use super::*;

#[test]
fn search_and_widget_roles_pass_without_landmarks() {
    for role in ["dialog", "grid", "listbox", "log", "search", "searchbox"] {
        let element = if role == "searchbox" {
            "input role=\"searchbox\" aria-label=\"Find\"".into()
        } else {
            let item = if role == "listbox" {
                "role=\"option\" aria-selected=true"
            } else {
                ""
            };
            format!("column role=\"{role}\" aria-label=\"Find\":\n        row {item}:\n          text \"Body\"")
        };
        let (dir, plan) = compile_ios_plan(&format!(
            "component App:\n  view:\n    main:\n      {element}\n"
        ));
        admit_ios_plan(&plan, dir.path(), false).unwrap_or_else(|e| panic!("{role}: {e:?}"));
        assert!(crate::selection::accessibility(&plan), "{role}");
        assert!(!crate::selection::landmarks(&plan), "{role}");
    }
    let (_, native_dialog) = compile_ios_plan(
        "component App:\n  action open:\n    showModal(\"find\")\n  view:\n    main:\n      button \"Find\" press=open\n      dialog id=\"find\" aria-label=\"Find\":\n        text \"Body\"\n",
    );
    assert!(!crate::selection::accessibility(&native_dialog));
}

#[test]
fn toolbar_needs_a_container_even_with_bottom_placement() {
    for placement in ["", r#" toolbarPlacement="bottom""#] {
        let (dir, plan) = compile_ios_plan(&format!(
            "component App:\n  state on = false\n  action toggle:\n    on = !on\n  view:\n    button \"Format\" press=toggle role=\"toolbar\"{placement}\n"
        ));
        let errors = admit_ios_plan(&plan, dir.path(), false).unwrap_err();
        assert!(errors
            .iter()
            .any(|error| error.key.as_deref() == Some("host.ios.unpresented-role.toolbar")));
    }
}

#[test]
fn combobox_needs_a_single_line_text_field() {
    for (tag, accepted) in [
        ("input", true),
        ("input type=\"text\"", true),
        ("input type=\"password\"", false),
        ("textarea", false),
        (
            r#"input -exact-text-axis="vertical" field-sizing="content" bind=text"#,
            false,
        ),
        ("row", false),
    ] {
        let (dir, plan) = compile_ios_plan(&format!(
            "component App:\n  state text = \"\"\n  view:\n    {tag} role=\"combobox\" aria-label=\"Command\"\n"
        ));
        let result = admit_ios_plan(&plan, dir.path(), false);
        if accepted {
            result.unwrap();
            assert!(selection::accessibility(&plan));
        } else {
            assert!(result.unwrap_err().iter().any(|error| error.key.as_deref()
                == Some("host.ios.unpresented-role.combobox")), "{tag}");
        }
    }
}
