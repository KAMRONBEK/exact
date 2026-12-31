//! What only the uniform renderer draws of a box in a window (LLP 1172.023.007 D10, D19).
use super::{admit, refused, view, App};

#[test]
fn the_uniform_renderer_brings_what_a_box_shows_beside_its_colours() {
    let uniform = App {
        uniform: true,
        ..App::default()
    };
    let says = |body: &str| match admit(&view(body), &uniform) {
        Ok(_) => String::new(),
        Err(all) => all.into_iter().map(|r| r.message).collect(),
    };
    for style in [
        r##"background-image="linear-gradient(90deg, #112233, light-dark(#445566, #778899))""##,
        r##"background-image="radial-gradient(#112233, #445566), linear-gradient(#112233, #445566)""##,
        r##"box-shadow="0 1px 2px #000000, inset 0 0 4px 1px light-dark(#000000, #ffffff)""##,
        r##"filter="drop-shadow(0 2px 4px #00000066)""##,
        r##"border="2px dashed #112233""##,
        r##"border-top-width=1 border-top-color="#112233" border-top-style="dotted""##,
    ] {
        for element in ["column width=40 height=20", "button \"a\""] {
            let body = format!("{element} {style}");
            // The engine gives a gradient to a box alone, on every host.
            let paints = !element.starts_with("button") || !style.starts_with("background");
            assert_eq!(says(&body).is_empty(), paints, "{body}: {}", says(&body));
            assert_ne!(refused(&view(&body)), "", "{body}");
        }
        if !style.starts_with("filter") {
            // The host paints this box.
            let field = format!("input aria-label=\"a\" {style}");
            assert_ne!(says(&field), "", "{field}");
        }
    }
    let label = r##"text "a" text-shadow="0 1px 2px #000000""##;
    assert_eq!(says(label), "");
    assert_ne!(refused(&view(label)), "");
    let caption = r#"text "a" -webkit-text-stroke="6px light-dark(red, blue)""#;
    for message in [says(caption), refused(&view(caption))] {
        assert!(
            message.contains("Remove `-webkit-text-stroke`"),
            "{message}"
        );
    }
    // As on every host, a blur is of what has nothing in it.
    assert_eq!(says(r#"text "a" filter="blur(2px)""#), "");
    let filled = "column filter=\"blur(2px)\":\n        text \"a\"";
    assert_ne!(says(filled), "");
}
