//! Which elements can give a screen reader a value (LLP 1172.001).

#[test]
fn only_a_spinbutton_that_takes_the_arrow_keys_has_a_value() {
    let check = |element: &str| {
        let plan = contract::compile(&format!(
            "component App:\n  state n = 1\n  action adjust(key: string):\n    n = n + 1\n  view:\n    {element} aria-label=\"Boxes\" aria-valuenow=n aria-valuemin=0 aria-valuemax=9 aria-valuetext=`${{n}} boxes`:\n      text \"Boxes\"\n"
        ))
        .unwrap();
        let root = tempfile::tempdir().unwrap();
        let checked = exact_linux_api::describe(root.path(), &plan, false);
        checked.map(drop).map_err(|e| e.to_string())
    };
    check(r#"row role="spinbutton" tabindex=0 keydown=adjust"#).unwrap();
    for element in [
        r#"row role="spinbutton" tabindex=0"#,
        r#"row role="slider" tabindex=0 keydown=adjust"#,
    ] {
        let refusal = check(element).unwrap_err();
        for name in ["now", "min", "max", "text"] {
            let says = format!("Linux gives a screen reader `aria-value{name}` only");
            assert!(refusal.contains(&says), "{element}: {refusal}");
        }
    }
}

#[test]
fn a_button_or_a_pressed_box_says_only_whether_tab_stops_at_it() {
    let check = |element: &str, tab: &str| {
        let plan = contract::compile(&format!(
            "component App:\n  state n = 1\n  state on = false\n  action turn:\n    n = 1 - n\n  view:\n    {element} tabindex={tab}\n"
        ))
        .unwrap();
        let root = tempfile::tempdir().unwrap();
        let checked = exact_linux_api::describe(root.path(), &plan, false);
        checked.map(drop).map_err(|e| e.to_string())
    };
    let button = "button \"Turn\" press=turn";
    // A box that takes a press needs no text for this check, because it has a name.
    let option = "view role=\"option\" aria-label=\"Turn\" press=turn";
    for tab in ["0", "-1", "(n == 1 ? 0 : -1)"] {
        assert_eq!(check(button, tab), Ok(()), "{tab}");
        assert_eq!(check(option, tab), Ok(()), "{tab}");
    }
    let toggle = "input type=\"checkbox\" aria-label=\"On\" bind=on";
    let progress = "progress value=0.5 aria-label=\"Done\"";
    for (element, tab) in [
        (button, "2"),
        (button, "-2"),
        (button, "n"),
        (option, "2"),
        ("view role=\"group\" aria-label=\"Turn\"", "-1"),
        (toggle, "-1"),
        (progress, "0"),
    ] {
        let refusal = check(element, tab).unwrap_err();
        assert!(
            refusal.contains("`0` or `-1` on a button"),
            "{element} {tab}: {refusal}"
        );
    }
}
