use super::*;

#[test]
fn decorations_require_a_controlled_plain_textarea_and_a_linked_reader() {
    let source = include_str!("../tests/fields/decorations.contract");
    let (app, plan) = compile_ios_plan(source);
    admit_ios_plan(&plan, app.path(), false).unwrap();
    for host in [
        exact_core_plan::AdmissionHost::AppKit,
        exact_core_plan::AdmissionHost::AndroidCanvas,
        exact_core_plan::AdmissionHost::Portable,
    ] {
        let result = link::DYNAMIC.admit_on(host, &plan, |_, _| {}).unwrap();
        assert!(result.missing.contains_key("prop.decorations"));
    }
    for s in [
        source.replace(" input=typed", ""),
        source.replace(" value=note", ""),
        source.replace("color=\"mention-ink\"", "text-shadow=\"1px 1px #fff\""),
    ] {
        let (app, p) = compile_ios_plan(&s);
        let errors = admit_ios_plan(&p, app.path(), false).unwrap_err();
        assert!(
            errors.iter().any(|e| e.message.contains("decorations")),
            "{errors:?}"
        );
    }
}

#[test]
fn decoration_refusal_names_the_declared_colour_profile() {
    let source = include_str!("../tests/fields/decorations.contract");
    let profile = r#"color-profile --press src="assets/press.icc""#;
    let colour = "color(--press 0.1 0.8 0.2 0.05)";
    for paint in ["mention-ink", "light-dark(#d52052, #ff85ad)"] {
        let text = source.replace(&format!("{paint:?}"), &format!("{colour:?}"));
        let (app, plan) = compile_ios_plan(&format!("{profile}\n{text}"));
        for links in [false, true] {
            let errors = check_ios_plan(&plan, app.path(), false, links).unwrap_err();
            assert!(
                errors
                    .iter()
                    .any(|e| e.message.contains("decoration mention")
                        && e.message.contains("--press")
                        && e.message.contains("literal")),
                "{errors:?}"
            );
        }
    }
}

#[test]
fn decorations_resolve_the_plans_colours() {
    let source = include_str!("../tests/fields/decorations.contract");
    let [light, dark] = [0xd52052ffu32, 0xff85adff];
    for (paint, expected) in [
        (
            r#"color="color(display-p3 1 0 0)""#,
            [1, 0xff0000ff, 0xff0000ff, 0, 0],
        ),
        (
            r#"color="-exact-platform-color(ios labelColor, #112233)""#,
            [1, 0x112233ff, 0x112233ff, 0, 0],
        ),
        (r#"color="mention-ink""#, [1, light, dark, 0, 0]),
        (
            r#"color="mention-ink" background-color="currentcolor""#,
            [3, light, dark, light, dark],
        ),
        (r#"background-color="transparent""#, [2, 0, 0, 0, 0]),
        (
            r#"background-color="unset" color="mention-ink""#,
            [1, light, dark, 0, 0],
        ),
        (r#"color="unset""#, [0; 5]),
        (r#"color="inherit""#, [0; 5]),
        (r#"color="currentcolor""#, [0; 5]),
        (r#"text-shadow="none""#, [0; 5]),
    ] {
        let src = source.replace(r#"color="mention-ink""#, paint);
        let (_, plan) = compile_ios_plan(&src);
        let links = link::emit_uikit(&plan, false, false, true, false).unwrap();
        assert!(
            links.contains(&format!("\"mention\") => Some({expected:?})")),
            "{paint}"
        );
    }
}

#[test]
fn decoration_background_currentcolor_needs_a_foreground() {
    let source = include_str!("../tests/fields/decorations.contract").replace(
        r#"color="mention-ink""#,
        r#"background-color="currentcolor""#,
    );
    let (app, plan) = compile_ios_plan(&source);
    let errors = admit_ios_plan(&plan, app.path(), false).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|e| e.message.contains("decoration mention")
                && e.message.contains("currentcolor")
                && e.message.contains("literal")),
        "{errors:?}"
    );
}
