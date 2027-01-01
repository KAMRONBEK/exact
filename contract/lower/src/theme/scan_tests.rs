#[test]
fn a_repeated_colour_points_to_its_first_strict_use() {
    let design = exact_forma::parse("forma t\n\ntheme\n  ink = #111111\n").unwrap();
    let source = r#"component App:
  view:
    column:
      text "A" title="light-dark(ink, missing)"
      text "B" color="light-dark(ink, missing)"
      text "C" box-shadow="0 1px 2px light-dark(ink, missing)"
"#;
    let file = contract_syntax::parse(source).unwrap();
    let said = super::Read::bind_lite(&file, &file.components[0], &design);
    assert_eq!(said.synthetic.len(), 1);
    let colour = &said.synthetic[0];
    assert!(colour.strict);
    assert_eq!(colour.span.line, 5);
}

/// A multi-byte character just before a colour function is not part of
/// its name, and the name's start is found on a character boundary.
#[test]
fn a_colour_function_after_a_multi_byte_character_is_found() {
    let is_token = |w: &str| w == "eu.glow";
    assert_eq!(
        super::expressions("→rgb(eu.glow / 50%) 1px", &is_token),
        ["rgb(eu.glow / 50%)"]
    );
}

/// The row that a swipe in a grouped list names yields its marked look (`row_look`), whose rows
/// the scan does not keep, unless the scroll's class or the scroll itself sets a leading padding.
#[test]
fn a_classed_swipes_row_yields_its_look() {
    let keeps_the_look = |scroll: &str| {
        let source = format!(
            r#"style Surface
  background-color="transparent"
style Padded
  padding-left=8
component App
  state on = true
  view
    list listStyle="inset-grouped"
      section
        scroll swipeContent="body" {scroll}
          row id="body" -exact-row-look="platform" padding-right="gap"
            text "Updates"
"#
        );
        let file = contract_syntax::parse(&source).unwrap();
        let read = super::Read::of(
            &crate::cx::LowerCx::default(),
            &file,
            &file.components[0],
            &Default::default(),
            &crate::theme::rows::Typing::new(Default::default(), Default::default()),
            &Default::default(),
        );
        read.rows.iter().any(|r| r.attr.name == "padding-right")
    };
    for (scroll, kept) in [
        ("", false),
        ("class=Surface", false),
        ("class=(on ? Surface : none)", false),
        ("class=Padded", true),
        ("class=(on ? Surface : Padded)", true),
        ("padding-left=8", true),
    ] {
        assert_eq!(keeps_the_look(scroll), kept, "{scroll}");
    }
}
