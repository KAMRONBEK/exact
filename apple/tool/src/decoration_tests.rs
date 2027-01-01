use super::*;

#[test]
fn decorations_require_a_controlled_plain_field_and_a_linked_reader() {
    let source = include_str!("../tests/fields/decorations.contract");
    let (app, plan) = compile_ios_plan(source);
    admit_ios_plan(&plan, app.path(), false).unwrap();
    use exact_core_plan::AdmissionHost::{AndroidCanvas, AppKit, Portable};
    for host in [Portable, AppKit, AndroidCanvas] {
        let result = link::DYNAMIC.admit_on(host, &plan, |_, _| {}).unwrap();
        assert_eq!(
            result.missing.contains_key("prop.decorations"),
            host == Portable
        );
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
            [1, 0xff0000ff, 0xff0000ff, 0, 0, 0],
        ),
        (
            r#"color="-exact-platform-color(ios labelColor, #112233)""#,
            [1, 0x112233ff, 0x112233ff, 0, 0, 0],
        ),
        (r#"color="mention-ink""#, [1, light, dark, 0, 0, 0]),
        (
            r#"color="mention-ink" background-color="currentcolor""#,
            [3, light, dark, light, dark, 0],
        ),
        (r#"background-color="transparent""#, [2, 0, 0, 0, 0, 0]),
        (
            r#"background-color="unset" color="mention-ink""#,
            [1, light, dark, 0, 0, 0],
        ),
        (r#"color="unset""#, [0; 6]),
        (r#"color="inherit""#, [0; 6]),
        (r#"color="currentcolor""#, [0; 6]),
        (r#"text-shadow="none""#, [0; 6]),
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

#[test]
fn both_apple_links_paint_single_line_fields_and_require_an_input_handler() {
    let source = include_str!("../tests/fields/decorations.contract").replace("textarea", "input");
    let (_, plan) = compile_ios_plan(&source);
    let (_, missing) = compile_ios_plan(&source.replace(" input=typed", ""));
    for emit in [link::emit_uikit, link::emit_appkit] {
        let output = emit(&plan, false, false, true, false).unwrap();
        assert!(output.contains("\"mention\") => Some("));
        let error = emit(&missing, false, false, true, false).unwrap_err();
        assert!(
            error.contains("input") && error.contains("decorations"),
            "{error}"
        );
    }
}

#[test]
fn text_decorations_link_on_apple_without_a_field() {
    let source = r##"decoration found background-color="#ffe08a"

component App:
  derive line = "The quick brown fox"
  view:
    column padding=24:
      text line decorations=TextDecorations(value=line, spans=[TextDecorationSpan(name="found", start=4, end=9)])
"##;
    let (app, plan) = compile_ios_plan(source);
    admit_ios_plan(&plan, app.path(), false).unwrap();
    for emit in [link::emit_uikit, link::emit_appkit] {
        let output = emit(&plan, false, false, true, false).unwrap();
        assert!(output.contains("\"found\") => Some([2,"));
    }
    use exact_core_plan::AdmissionHost::{AndroidCanvas, AppKit, Gtk, UIKit};
    for (host, name) in [(AndroidCanvas, "Android"), (Gtk, "Linux")] {
        let error = link::check_decorations(&plan, host).unwrap_err();
        assert!(
            error.starts_with(name) && error.contains("`decorations`") && error.contains("`text`"),
            "{error}"
        );
    }
    for (style, reason) in [
        (r#"text-align="justify""#, "Tier-2"),
        (r#"writing-mode="vertical-rl""#, "writing-mode"),
    ] {
        let (_, styled) =
            compile_ios_plan(&source.replace("text line", &format!("text line {style}")));
        for host in [AppKit, UIKit] {
            let error = link::check_decorations(&styled, host).unwrap_err();
            assert!(
                error.contains("decorations") && error.contains(reason),
                "{error}"
            );
        }
    }
}
