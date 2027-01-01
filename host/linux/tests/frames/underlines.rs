//! Underlines on text that a box around it underlines too. Chrome draws the same lines
//! (CSS Text Decoration 3 §2).
use super::*;

const SIZE: [usize; 2] = [240, 100];

/// The pixels that green and then blue leads in, as column and row. The letters are red.
fn lines(view: &str, scale: f32) -> [Vec<(usize, usize)>; 2] {
    let source = format!(
        "component App\n  view\n    column width=240 height=100 background-color=\"#ffffff\" color=\"#ff0000\" font-size=20 line-height=\"40px\"\n{view}"
    );
    let [width, height] = SIZE.map(|n| (n as f32 * scale) as usize);
    let mut frames = sized(&source, width as u32, height as u32, scale).unwrap();
    frames.advance(STEP).unwrap();
    let frame = frames.frame();
    [1, 0].map(|lead| {
        let at = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
        at.filter(|&(x, y)| {
            let p = pixel(&frame, x, y).map(i32::from);
            (0..3).all(|i| i == lead || p[lead] > p[i] + 60)
        })
        .collect()
    })
}

fn underline(ink: &str, offset: &str) -> String {
    format!("text-decoration=\"underline {ink}\" text-underline-offset=\"{offset}\"")
}

/// Three words in `outer`, where the second one is in `inner`.
fn nested(outer: &str, inner: &str) -> String {
    format!("      text {outer}:\n        text \"HHH \"\n        text \"HHH\" {inner}\n        text \" HHH\"\n")
}

#[test]
fn seeded_text_shows_its_own_underline_and_that_of_the_text_around_it() {
    for (outer_at, inner_at, scales) in [
        ("4px", "9px", &[1., 1.25, 2.][..]),
        ("9px", "4px", &[1., 1.25, 2.]),
        // The font places the first line, which Pango draws with a soft edge at a fractional scale.
        ("auto", "-25px", &[1., 2.]),
    ] {
        for &scale in scales {
            let (outer, inner) = (
                underline("#00ff00", outer_at),
                underline("#0000ff", inner_at),
            );
            let [green, none] = lines(&nested(&outer, ""), scale);
            let [no, blue] = lines(&nested("", &inner), scale);
            assert!(!green.is_empty() && !blue.is_empty() && none.is_empty() && no.is_empty());
            let both = lines(&nested(&outer, &inner), scale);
            assert_eq!(both, [green, blue], "{outer_at} {inner_at} at {scale}");
        }
    }
    // Each line has one sharp edge from end to end.
    let (outer, inner) = (underline("#00ff00", "auto"), underline("#0000ff", "-25px"));
    let [green, _] = lines(&nested(&outer, &inner), 1.25);
    let top = green[0].1;
    let first = green.iter().filter(|at| at.1 == top);
    let end = first.map(|at| at.0).max().unwrap();
    assert!(
        green.iter().all(|at| at.1 == top) && green.len() == end + 1,
        "{green:?}"
    );
    // In one place, the inner line covers the outer one.
    let (outer, inner) = (
        "text-decoration=\"underline #00ff00\"",
        "text-decoration=\"underline #0000ff\"",
    );
    let [mut green, _] = lines(&nested(outer, ""), 1.);
    let [_, blue] = lines(&nested("", inner), 1.);
    green.retain(|at| !blue.contains(at));
    assert_eq!(lines(&nested(outer, inner), 1.), [green, blue]);
}

#[test]
fn a_line_keeps_the_colour_and_the_size_of_the_text_that_draws_it() {
    let tops = |pixels: &[(usize, usize)]| {
        let rows: std::collections::BTreeSet<_> = pixels.iter().map(|&(_, y)| y).collect();
        rows
    };
    let green = "color=\"#00ff00\" text-decoration=\"underline\"";
    let plain = lines(&nested(green, "color=\"#00ff00\""), 1.);
    let under = |inner: &str| {
        let [found, blue] = lines(&nested(green, &format!("color=\"#ff0000\" {inner}")), 1.);
        // Green letters are above the line.
        let bottom = *tops(&plain[0]).last().unwrap();
        let row = |pixels: &[(usize, usize)]| pixels.iter().filter(|p| p.1 == bottom).count();
        (row(&found), row(&plain[0]), blue.is_empty())
    };
    let (found, all, _) = under("");
    assert_eq!(found, all, "red words in the green line");
    let (found, all, no_blue) = under(&underline("#0000ff", "9px"));
    assert_eq!((found, no_blue), (all, false));

    // The line of large letters stays straight under small and larger ones.
    let outer = "text-decoration=\"underline #00ff00\"";
    let [straight, _] = lines(&nested(outer, ""), 1.);
    for size in [10, 30] {
        for own in [String::new(), underline("#0000ff", "12px")] {
            let inner = format!("font-size={size} {own}");
            let [found, blue] = lines(&nested(outer, &inner), 1.);
            assert_eq!(tops(&found).len(), tops(&straight).len(), "{inner}");
            assert_eq!(blue.is_empty(), own.is_empty(), "{inner}");
        }
    }
}

#[test]
fn three_texts_in_one_another_show_three_lines() {
    let text = "      text text-decoration=\"underline #00ff00\" text-underline-offset=\"2px\":\n        text \"HH \"\n        text text-decoration=\"underline #0000ff\" text-underline-offset=\"6px\":\n          text \"HH \"\n          text \"HH\" text-decoration=\"underline #00ff00\" text-underline-offset=\"10px\"\n";
    let [green, blue] = lines(text, 1.);
    let width = |pixels: &[(usize, usize)], y| pixels.iter().filter(|p| p.1 == y).count();
    let first = green[0].1;
    let wide = width(&green, first);
    let inner = width(&blue, first + 4);
    let last = width(&green, first + 8);
    assert!(
        wide > inner + 20 && inner > last + 20 && last > 20,
        "{wide} {inner} {last}"
    );
}

#[test]
fn seeded_a_caption_has_the_underline_of_its_button_and_of_the_boxes_around_it() {
    let green = underline("#00ff00", "4px");
    let blue = underline("#0000ff", "9px");
    let own = |owner: &str| {
        lines(
            &format!("      {owner}:\n        text \"HHHHH\" {green}\n"),
            1.,
        )
    };
    for owner in ["button appearance=\"none\" color=\"#ff0000\"", "column"] {
        let [wanted, _] = own(owner);
        assert!(wanted.len() > 30, "{owner}");
        let [found, _] = lines(
            &format!("      {owner} {green}:\n        text \"HHHHH\"\n"),
            1.,
        );
        assert_eq!(found, wanted, "{owner}");
        let [found, over] = lines(
            &format!("      {owner} {green}:\n        text \"HHHHH\" {blue}\n"),
            1.,
        );
        assert_eq!(found, wanted, "{owner} around an underlined text");
        assert!(over.len() > 30, "{owner}");
    }
    let [found, _] = lines(
        &format!("      button \"HHHHH\" appearance=\"none\" color=\"#ff0000\" {green}\n"),
        1.,
    );
    assert!(found.len() > 30);
    // A box out of the flow starts again.
    let [found, _] = lines(
        &format!("      column position=\"relative\" {green}:\n        text \"HHHHH\" position=\"absolute\"\n"),
        1.,
    );
    assert_eq!(found, []);
}

#[test]
fn a_line_that_changes_on_a_box_changes_under_the_text_inside_it() {
    let blue = underline("#0000ff", "9px");
    for state in [
        "text-decoration=(on ? \"underline #00ffff\" : \"underline #00ff00\") text-underline-offset=\"4px\"",
        "text-decoration=\"underline #00ff00\" text-underline-offset=(on ? \"2px\" : \"4px\")",
        "text-decoration=(on ? \"none\" : \"underline #00ff00\") text-underline-offset=\"4px\"",
    ] {
        let source = |on: bool| {
            format!(
                "component App\n  state on = {on}\n  action flip\n    on = true\n  view\n    column width=240 height=100 background-color=\"#ffffff\" color=\"#ff0000\" font-size=20 line-height=\"40px\"\n      column {state}\n        text \"HHH\" {blue}\n      button press=flip aria-label=\"Flip\" appearance=\"none\" width=40 height=20\n"
            )
        };
        let open = |on| {
            let mut frames = sized(&source(on), 240, 100, 1.).unwrap();
            frames.advance(STEP).unwrap();
            frames
        };
        let mut pressed = open(false);
        let before = pressed.frame().pixels.to_vec();
        pressed.press(5, 50).unwrap();
        pressed.advance(STEP).unwrap();
        let wanted = open(true).frame().pixels.to_vec();
        assert_ne!(before, wanted, "{state}");
        assert!(pressed.frame().pixels == wanted, "{state}");
    }
}

/// How many pixels the lowest row of these has.
fn lowest(pixels: &[(usize, usize)]) -> usize {
    let bottom = pixels.iter().map(|p| p.1).max().unwrap_or(0);
    pixels.iter().filter(|p| p.1 == bottom).count()
}

#[test]
fn seeded_text_without_a_line_of_its_own_shows_that_of_a_box_in_the_look_of_the_box() {
    let text = "text \"HHHHH\" color=\"#ff0000\" font-size=12";
    let line = "text-decoration=\"underline\"";
    // The letters of a box can have the colour of a box around it.
    for view in [
        format!("      column color=\"#00ff00\" {line}:\n        {text}\n"),
        format!("      column color=\"#00ff00\":\n        column {line}:\n          {text}\n"),
        format!(
            "      column color=\"#00ff00\" {line}:\n        {text} {}\n",
            underline("#0000ff", "12px")
        ),
    ] {
        assert!(lowest(&lines(&view, 1.)[0]) > 30, "{view}");
    }
    let top = |size: u32| {
        let view = format!("      column text-decoration=\"underline #00ff00\" font-size={size}:\n        {text} line-height=\"40px\"\n");
        lines(&view, 1.)[0][0].1
    };
    assert!(top(60) > top(12), "the font of the box places the line");
}

#[test]
fn seeded_a_box_without_an_underline_hands_on_the_one_above_it() {
    let green = underline("#00ff00", "4px");
    let text = format!("text \"HHHHH\" {}\n", underline("#0000ff", "9px"));
    let direct = lines(&format!("      column {green}:\n        {text}"), 1.);
    let view = format!(
        "      column {green}:\n        column text-decoration=\"none\":\n          {text}"
    );
    assert_eq!(lines(&view, 1.), direct);
}

#[test]
fn seeded_the_colour_scheme_of_the_box_that_draws_a_line_chooses_its_colour() {
    let pair = underline("light-dark(#00ff00, #0000ff)", "4px");
    let red = underline("#ff0000", "9px");
    let view =
        format!("      column {pair}:\n        text \"HHHHH\" color-scheme=\"dark\" {red}\n");
    let [green, blue] = lines(&view, 1.);
    assert!(lowest(&green) > 30 && blue.is_empty());
}

#[test]
fn seeded_a_button_with_the_look_of_the_host_shows_the_underline_around_it() {
    let green = underline("#00ff00", "4px");
    let button = "button appearance=\"auto\" width=200 height=60";
    for button in [
        format!("{button} \"HHHHH\""),
        format!("{button}:\n          text \"HHHHH\""),
    ] {
        let view = format!("      column {green}:\n        {button}\n");
        assert!(lowest(&lines(&view, 1.)[0]) > 30, "{view}");
    }
}

#[test]
fn seeded_a_box_out_of_the_flow_shows_its_own_underline_alone() {
    let green = underline("#00ff00", "4px");
    let blue = underline("#0000ff", "9px");
    for apart in [
        format!("text \"HHHHH\" position=\"absolute\" {blue}\n"),
        format!("column position=\"absolute\" {blue}:\n          text \"HHHHH\"\n"),
    ] {
        let inside = |line: &str| {
            let column = format!("      column position=\"relative\" {line}:\n        {apart}");
            lines(&column, 1.)
        };
        let [none, wanted] = inside("");
        assert!(none.is_empty() && wanted.len() > 30, "{apart}");
        assert_eq!(inside(&green), [none, wanted], "{apart}");
    }
}

/// A line in the colour of the letters is as opaque as those of the box that draws it.
#[test]
fn seeded_the_line_of_a_box_has_the_opacity_of_the_letters_of_the_box() {
    let shades = |ink: &str, own: &str| {
        let text = format!("      text color=\"{ink}\" text-decoration=\"underline\" line-height=\"40px\":\n        text \"HHHHH\" color=\"#ff0000\" {own}\n");
        let source = format!("component App\n  view\n    column width=240 height=100 background-color=\"#ffffff\" font-size=20\n{text}");
        let mut frames = sized(&source, 240, 100, 1.).unwrap();
        frames.advance(STEP).unwrap();
        let frame = frames.frame();
        // Red letters leave the red of a white ground as it is.
        let red = (0..100).flat_map(|y| (0..240).map(move |x| (x, y)));
        red.map(|(x, y)| pixel(&frame, x, y)[2]).min().unwrap()
    };
    for own in ["", "font-size=12"] {
        assert_eq!(shades("transparent", own), 255, "{own}");
        let half = shades("#00000080", own);
        assert!((120..=135).contains(&half), "{half} {own}");
    }
}

#[test]
fn seeded_the_captions_of_one_button_stand_on_an_even_line() {
    let rows = |size: u32| {
        let button = format!("      column text-decoration=\"underline #00ff00\" font-size=20:\n        button appearance=\"auto\" width=200 height=44:\n          text \"HHH\"\n          text \"HHH\" font-size={size}\n");
        let [green, _] = lines(&button, 1.25);
        green
            .iter()
            .map(|at| at.1)
            .collect::<std::collections::BTreeSet<_>>()
    };
    assert_eq!(rows(12).len(), 1, "{:?}", rows(12));
}
