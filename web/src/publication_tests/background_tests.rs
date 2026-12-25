use super::*;

/// Without the page's own link or accent colour, a link is a pair that meets WCAG AA as text. A fill
/// keeps the browser's accent, which its ink, `AccentColorText`, belongs to.
#[test]
fn a_link_without_a_colour_is_readable_and_a_fill_keeps_the_browsers_accent() {
    let page = crate::expr_tests::build(
        r##"component App:
  view:
    column accent-color="#224466":
      link href="https://example.org":
        text "Link"
      text "Fill" background-color="AccentColor" color="AccentColorText"
"##,
    )
    .unwrap();
    for css in [
        "accent-color:#224466ff;",
        "color:var(--exact-linktext, var(--exact-accent, light-dark(#0b66d6ff, #68a5feff)));",
        "background-color:var(--exact-accent, AccentColor);color:var(--exact-accent-text, AccentColorText);",
    ] {
        assert!(page.contains(css), "{css} in {page}");
    }
}

#[test]
fn the_body_takes_the_opaque_background_of_the_root() {
    let publish = |root: &str| {
        crate::expr_tests::build(&format!(
            r##"keyframes appear:
  from opacity=0
  to opacity=1

style Faint:
  :hover:
    opacity=0.5

style Pressed:
  :active:
    background-color="#00000000"

component App:
  state on = false
  action flip:
    on = !on
  view:
    {root}
"##
        ))
        .unwrap()
    };
    let choice = |other: &str| format!("background-color=(on ? \"{other}\" : \"#f0b429\")");
    let fixed = r##"background-color="#102a43""##;
    let check = |root: &str, body: &str, follows: bool| {
        let page = publish(&format!(
            "column {root}:\n      button \"Flip\" press=flip\n      text (on ? \"On\" : \"Off\")"
        ));
        let sheet = page.split_once("</style>").unwrap().0;
        assert_eq!(
            sheet.matches("body{").count(),
            1 + usize::from(!body.is_empty()),
            "{root}"
        );
        assert!(sheet.contains(&format!("body{{{body}")), "{root}: {sheet}");
        assert_eq!(page.contains("new MutationObserver("), follows, "{root}");
    };
    check(fixed, "background-color:#102a43ff", false);
    check(
        &format!(r#"width="100%" margin=0 position="relative" top=0 resize="vertical" {fixed}"#),
        "background-color:#102a43ff",
        false,
    );
    check(
        r#"color-scheme="dark" background-color="light-dark(#fff, #000)""#,
        "color-scheme:dark;background-color:light-dark(#ffffffff, #000000ff)",
        false,
    );
    // A root that clears its color or scheme also clears the variable, so neither is a fallback.
    let chosen = "--exact-ground:#f0b429ff;background-color:var(--exact-ground)}";
    for other in ["#102a43", "#00000000", "unset", ""] {
        check(&choice(other), chosen, true);
    }
    check(
        &format!(r#"color-scheme=(on ? "light" : "dark") {fixed}"#),
        "--exact-scheme:dark;color-scheme:var(--exact-scheme);background-color:#102a43ff}",
        true,
    );
    // The body would show through these, or show where they end.
    check(&choice("#102a4380"), "", false);
    check(&choice("color(--rec709 1 0 0 / 0.5)"), "", false);
    let platform =
        r#""-exact-platform-color(ios systemBackgroundColor, web rgb(0 0 0 / 50%), #fff)""#;
    check(&format!("background-color={platform}"), "", false);
    check(
        &format!(r##"background-color=(on ? {platform} : "#f0b429")"##),
        "",
        false,
    );
    let fading = format!(
        r#"transition="background-color 1s" {}"#,
        choice("#00000000")
    );
    check(&fading, "", false);
    check(r##"background-color="#102a4380""##, "", false);
    check(r#"background-color="transparent""#, "", false);
    check(r#"background-color="light-dark(#fff, #0008)""#, "", false);
    check("padding=8", "", false);
    for panel in [
        r#"popover="manual""#,
        r#"position="absolute" inset=16"#,
        r#"position="absolute""#,
        r#"position="relative" left=8"#,
        r#"aspect-ratio="2 / 1""#,
        r#"position="relative" inset-inline-start=8"#,
        r#"background-clip="content-box" padding=8"#,
        r#"width="50%""#,
        r#"width=(on ? "50%" : "100%")"#,
        r#"display="none""#,
        r#"display="unset""#,
        r#"display=(on ? "unset" : "flex")"#,
        r#"overflow="auto" resize="horizontal""#,
        r#"overflow="auto" resize="both""#,
        r#"overflow="auto" resize="inline""#,
        "margin=8",
        r#"margin="1em" font-size=(on ? 16 : 0)"#,
        "border-radius=8",
        "opacity=0.5",
        r#"filter="opacity(0.5)""#,
        r#"animation="appear 1s""#,
        "class=Faint",
        "class=Pressed",
    ] {
        check(&format!("{panel} {fixed}"), "", false);
    }
    // The browser gives a picture a size of its own, a list a margin above and below, and a
    // margin in `em` a width that the publisher computes as zero.
    for page in [
        format!("svg viewBox=\"0 0 4 4\" {fixed}:\n      path d=\"M0 0h4v4z\""),
        format!("ul {fixed}:\n      li:\n        text \"Page\""),
        format!("ol {fixed}:\n      li:\n        text \"Page\""),
        format!("column font-size=\"4vw\" margin=\"1em\" {fixed}:\n      text \"Page\""),
    ] {
        assert_eq!(publish(&page).matches("body{").count(), 1, "{page}");
    }
}

#[test]
fn a_media_query_can_change_the_root_background_or_coverage() {
    for (props, follows) in [
        (
            r##"background-color=(device.pointer == "coarse" ? "#102a43" : "#f0b429")"##,
            false,
        ),
        (
            r##"width=(device.pointer == "coarse" ? "50%" : "100%") background-color="#f0b429""##,
            false,
        ),
        (
            r##"padding=(device.pointer == "coarse" ? 20 : 8) background-color="#f0b429""##,
            true,
        ),
    ] {
        let page = crate::expr_tests::build(&format!(
            r#"type Device = {{ pointer: string }}
component App:
  resource device = exactViewport() as shape Device
  view:
    column {props}:
      text "Page"
"#
        ))
        .unwrap();
        assert!(page.contains("@media (pointer: coarse)"));
        assert_eq!(page.contains("body{background-color:"), follows, "{props}");
    }
}
