//! Integration tests for LLP 1261.000 (contrast-safe on_accent_fill, light-dark(X, X),
//! implied bare button in lower-flex-on-block) and LLP 1261.001 (logical box shorthands).

fn warnings_of(src: &str) -> Vec<(String, String)> {
    let (res, warnings) = contract::compile_warned(src);
    res.expect("contract should compile");
    warnings
        .into_iter()
        .map(|w| (w.id.to_string(), w.message))
        .collect()
}

#[test]
fn llp1261_styling_on_accent_fill_and_same_light_dark() {
    // 1. White text on dark-in-both-schemes light-dark brand fill (>= 3:1 contrast) -> 0 warnings.
    let ok_src = r##"component App:
  view:
    button background-color="light-dark(#2563eb, #3b82f6)" color="#ffffff" border-radius=8:
      text "Save"
"##;
    let w = warnings_of(ok_src);
    assert!(
        !w.iter().any(|(id, _)| id == "lower-colour-one-scheme"),
        "white on dark brand fill must be exempt: {w:?}"
    );

    // 2. White text on light fill -> still warns (P13).
    let light_src = r##"component App:
  view:
    button background-color="light-dark(#e2e8f0, #334155)" color="#ffffff":
      text "Bad"
"##;
    let w = warnings_of(light_src);
    assert!(
        w.iter().any(|(id, _)| id == "lower-colour-one-scheme"),
        "white on light fill must still warn: {w:?}"
    );

    // 3. White text on mixed ternary fill (one light arm) -> still warns (P13: ALL arms must qualify).
    let mixed_src = r##"component App:
  state active = false
  view:
    button background-color=(active ? "light-dark(#2563eb, #3b82f6)" : "light-dark(#e2e8f0, #334155)") color="#ffffff":
      text "Mixed"
"##;
    let w = warnings_of(mixed_src);
    assert!(
        w.iter().any(|(id, _)| id == "lower-colour-one-scheme"),
        "mixed ternary with light arm must still warn: {w:?}"
    );

    // 4. Degenerate light-dark(X, X) on non-exempt surface warns (closes loophole).
    let same_src = r##"component App:
  view:
    column background-color="light-dark(#ffffff, #ffffff)":
      text "Hello" color="light-dark(black, #000000)"
"##;
    let w = warnings_of(same_src);
    assert!(
        w.iter().any(|(id, _)| id == "lower-colour-one-scheme"),
        "degenerate light-dark(X, X) must warn: {w:?}"
    );
}

#[test]
fn llp1261_styling_flex_on_block_implied_bare_button() {
    // Styled button (background-color disables native appearance) without display="flex" warns.
    let styled_btn = r##"component App:
  view:
    button background-color="light-dark(#2563eb, #3b82f6)" color="#ffffff" flex-direction="row" gap=8:
      text "Go"
"##;
    let w = warnings_of(styled_btn);
    assert!(
        w.iter().any(|(id, _)| id == "lower-flex-on-block"),
        "styled button without display=flex must emit lower-flex-on-block: {w:?}"
    );

    // Explicit appearance="auto" stays native and does not warn.
    let native_btn = r#"component App:
  view:
    button appearance="auto" flex-direction="row" gap=8:
      text "Native"
"#;
    let w = warnings_of(native_btn);
    assert!(
        !w.iter().any(|(id, _)| id == "lower-flex-on-block"),
        "explicit appearance=auto must not emit lower-flex-on-block: {w:?}"
    );
}

#[test]
fn llp1261_logical_shorthands() {
    let ok_src = r#"component App:
  state pad = 12
  view:
    column padding-inline=pad padding-block=8 margin-inline="auto" margin-block="calc(1rem + 4px)":
      text "Centered"
"#;
    contract::compile(ok_src).expect("symmetric logical box shorthands must compile");

    for name in ["padding", "margin"] {
        let source = |attrs: &str| format!("component App:\n  view:\n    column {attrs}\n");
        contract::compile(&source(&format!(r#"{name}-inline="8px 16px""#))).unwrap();
        for side in ["start", "end"] {
            let row = format!("{name}-inline-{side}");
            contract::compile(&source(&format!("{row}=8 {name}-top=4"))).unwrap();
            for physical in [
                name.to_owned(),
                format!("{name}-left"),
                format!("{name}-right"),
            ] {
                let error =
                    contract::compile(&source(&format!("{row}=8 {physical}=4"))).unwrap_err();
                assert_eq!(error.id, "lower-attr-value");
                assert!(error.message.contains(&row) && error.message.contains(&physical));
            }
            let hover =
                format!("component App:\n  view:\n    column:\n      :hover:\n        {row}=8\n");
            assert_eq!(contract::compile(&hover).unwrap_err().id, "lower-state-row");
        }
        for (axis, values) in [("block", "8px 16px"), ("inline", "2px 4px 8px")] {
            assert!(contract::compile(&source(&format!(r#"{name}-{axis}="{values}""#))).is_err());
        }
    }

    let inline_conflict = r#"component App:
  view:
    column padding-inline=12 padding-left=8:
      text "Conflict"
"#;
    let err = contract::compile(inline_conflict).unwrap_err();
    assert_eq!(err.id, "lower-attr-value", "{err:?}");

    let class_conflict = r#"style Card:
  margin-inline-end="auto"
component App:
  view:
    column class=Card margin-left=4:
      text "Conflict"
"#;
    let err = contract::compile(class_conflict).unwrap_err();
    assert_eq!(err.id, "lower-attr-value", "{err:?}");
}
