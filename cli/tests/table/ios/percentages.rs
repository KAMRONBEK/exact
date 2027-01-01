//! What a check says about a percentage that a release cannot keep exactly.
use super::*;

#[test]
fn percentage_choices_name_only_inexact_literals_and_offer_admitted_values() {
    let source = r#"component App:
  state wide = false
  view:
    row(width=300):
      column(width=wide ? "50%" : "33.333%", height=8)
"#;
    let check = |text: &str| run("exact check ios", &[("app.contract", text.as_bytes())]).0;
    let out = check(source);
    assert_eq!(out.exit_code, 1);
    let key = "style-binding.computed";
    let error = finding(&out, key).unwrap();
    let range = error.range.as_ref().unwrap();
    assert_eq!(&source[range.start..range.end], "width");
    assert_eq!(range.line, 5);
    assert!(error.message.contains("33.333%"), "{error:?}");
    assert!(!error.message.contains("50%"));
    let hint = error.expected.as_deref().unwrap();
    assert!(
        hint.contains("hundredths of a percent") && hint.contains("33.33%"),
        "{hint}"
    );
    let (plan, _) = run(
        "exact build ios --plan",
        &[("app.contract", source.as_bytes())],
    );
    let reason = &plan.result["native_reasons"][0];
    assert_eq!(reason["kind"], "core_engine_unsupported");
    assert!(
        reason["detail"].as_str().unwrap().contains(hint),
        "{reason}"
    );
    for value in ["33.33%", "33.330%", "3333e-2%"] {
        let fixed = check(&source.replace("33.333%", value));
        assert_eq!(fixed.exit_code, 0, "{value}: {:?}", fixed.findings);
    }

    let mixed = source.replace("50%", "66.667%")
        + "      column(overflow-x=wide ? \"hidden\" : \"scroll\")\n";
    let out = check(&mixed);
    let [width, overflow] = out.findings.as_slice() else {
        panic!("{:?}", out.findings);
    };
    assert_eq!(width.range.as_ref().unwrap().line, 5);
    assert!(width.related.is_empty());
    for value in ["33.333%", "66.667%", "66.67%"] {
        assert!(width.message.contains(value), "{width:?}");
    }
    assert_eq!(overflow.range.as_ref().unwrap().line, 6);
    assert_eq!(overflow.actual.as_deref(), Some(key));
    assert!(!overflow.message.contains("percent"));
    assert!(overflow.message.contains("a computed `overflow-x`"));
}

#[test]
fn percentage_advice_keeps_the_other_refused_choice() {
    let source = r#"component App:
  state wide = false
  view:
    scroll(height=200, scroll-padding-top=wide ? "max(env(safe-area-inset-top), 8px)" : "33.333%")
"#;
    let check = |text: &str| run("exact check ios", &[("app.contract", text.as_bytes())]).0;
    let out = check(source);
    let [length, precision, range] = out.findings.as_slice() else {
        panic!("{:?}", out.findings);
    };
    assert_eq!(precision.actual.as_deref(), Some("style-binding.computed"));
    assert!(precision.message.contains("33.33%"));
    assert!(!precision
        .message
        .contains("max(env(safe-area-inset-top), 8px)"));
    assert_eq!(range.range, precision.range);
    let rounded = check(&source.replace("33.333%", "33.33%"));
    assert_eq!(rounded.findings, [length.clone(), range.clone()]);
}

#[test]
fn percentage_advice_names_the_authored_shorthand_once() {
    let source = r#"component App:
  state wide = false
  view:
    column(padding=wide ? "50%" : "33.333%")
"#;
    let literal = source.replace(r#"wide ? "50%" : "#, "");
    for text in [source, &literal] {
        let files = &[("app.contract", text.as_bytes())];
        let (check, _) = run("exact check ios", files);
        let [error] = check.findings.as_slice() else {
            panic!("{:?}", check.findings);
        };
        assert!(error.message.contains("1 occurrence"), "{error:?}");
        assert!(error.related.is_empty());
        if text == literal {
            let keys: Vec<_> = std::iter::once(error)
                .chain(&error.consequences)
                .map(|d| d.actual.as_deref().unwrap())
                .collect();
            assert_eq!(
                keys,
                [
                    "value.style.padding_bottom",
                    "value.style.padding_left",
                    "value.style.padding_right",
                    "value.style.padding_top"
                ]
            );
        }
        let (plan, _) = run("exact build ios --plan", files);
        let detail = plan.result["native_reasons"][0]["detail"].as_str().unwrap();
        let rendered = exact_cli::render::envelope(&check);
        for message in [rendered.as_str(), detail] {
            assert!(message.contains("`padding`"), "{message}");
            assert_eq!(message.matches("33.333%").count(), 1, "{message}");
            assert_eq!(message.matches("33.33%").count(), 1, "{message}");
        }
    }
}

#[test]
fn percentage_plan_locates_the_imported_property_in_json_and_text() {
    let files: super::Files = &[
        (
            "app.contract",
            b"use Panel from \"./Panel.contract\"\ncomponent App:\n  view:\n    Panel()\n",
        ),
        (
            "Panel.contract",
            b"component Panel:\n  view:\n    column(width=\"33.333%\")\n",
        ),
    ];
    let (plan, _) = run("exact build ios --plan --json", files);
    let reason = &plan.result["native_reasons"][0];
    assert_eq!(reason["path"], "Panel.contract", "{reason}");
    let text = exact_cli::render::envelope(&plan);
    for message in [reason["detail"].as_str().unwrap(), &text] {
        for term in ["Panel.contract:3:12", "33.333%", "33.33%"] {
            assert_eq!(message.matches(term).count(), 1, "{message}");
        }
    }
}

#[test]
fn percentage_precision_advice_follows_the_check_of_the_range() {
    let source = r#"component App:
  view:
    column:
      row max-width="1.2347e1%"
      row max-width="21474836.48%"
"#;
    let check = |text: &str| run("exact check ios", &[("app.contract", text.as_bytes())]).0;
    let out = check(source);
    let [range] = out.findings.as_slice() else {
        panic!("{:?}", out.findings);
    };
    assert_eq!(range.range.as_ref().unwrap().line, 5);
    assert!(range
        .message
        .contains("this percentage is at most 21,474,836.47%"));
    let out = check(&source.replace("21474836.48%", "50%"));
    let [precision] = out.findings.as_slice() else {
        panic!("{:?}", out.findings);
    };
    assert_eq!(precision.actual.as_deref(), Some("value.style.max_width"));
    assert_eq!(precision.range.as_ref().unwrap().line, 4);
    for term in ["max-width", "1.2347e1%", "12.35%"] {
        assert!(precision.message.contains(term), "{precision:?}");
    }
    assert!(precision.related.is_empty());
}
