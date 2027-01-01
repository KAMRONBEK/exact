use super::native::render_at;

/// Chrome draws both lines, each where it is without the other.
#[test]
fn seeded_text_shows_its_own_underline_and_that_of_each_box_around_it() {
    let shown = |view: &str, outer: &str, inner: &str, dpi: u32| {
        let view = view.replace("{outer}", outer).replace("{inner}", inner);
        let source = format!(
            r##"component App:
  view:
    column width=300 height=100 background-color="#ffffff" color="#ff0000" font-size=20 line-height="40px":
{view}
"##
        );
        let frame = render_at(&source, (300 * dpi / 96, 100 * dpi / 96), dpi);
        [1, 0].map(|lead| {
            let pixels = frame.pixels.iter().enumerate();
            let found = pixels.filter(|(_, p)| {
                let p = p.to_le_bytes();
                (0..3).all(|i| i == lead || p[lead] > p[i].saturating_add(60))
            });
            found.map(|(i, _)| i).collect::<Vec<_>>()
        })
    };
    let green = "text-decoration=\"underline #00ff00\" text-underline-offset=\"4px\"";
    let blue = "text-decoration=\"underline #0000ff\" text-underline-offset=\"9px\"";
    // A button with the look of the system shows the line of the box around it.
    let view =
        "      column {outer}:\n        button \"HHHHH\" appearance=\"auto\" width=200 height=60";
    let [line, _] = shown(view, green, "", 96);
    assert!(line.len() > 30, "{}", line.len());
    for view in [
        "      text {outer}:\n        text \"HHH \"\n        text \"HHH\" {inner}\n        text \" HHH\"",
        "      text {outer}:\n        text \"HHH \"\n        text \"HHH\" font-size=14 {inner}",
        "      column {outer}:\n        text \"HHHHH\" {inner}",
        "      button appearance=\"none\" color=\"#ff0000\" {outer}:\n        text \"HHHHH\" {inner}",
    ] {
        for dpi in [96, 120, 192] {
            let [line, none] = shown(view, green, "", dpi);
            let [no, own] = shown(view, "", blue, dpi);
            assert!(line.len() > 30 && own.len() > 30, "{view} at {dpi}");
            assert!(none.is_empty() && no.is_empty(), "{view} at {dpi}");
            assert_eq!(shown(view, green, blue, dpi), [line, own], "{view} at {dpi}");
        }
    }
}
