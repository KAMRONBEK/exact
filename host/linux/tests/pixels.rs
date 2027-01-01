//! This host's frames against the images exact2's CPU painter drew of the same pages
//! (`painted/tests/pixels/images.toml` says how each was drawn). The images come from
//! outside this host and outside the scene: a frame that repeats a mistake of either
//! still differs from them.
//!
//! exact2 antialiases an edge and this host does not, so the comparison is of what both
//! must agree on. Where exact2 drew a flat colour, one that fills a region of its image,
//! this host draws that colour. Where exact2 blended an edge, this host draws one of the
//! flat colours beside it.
use exact_linux::frame::{Clip, SQUARE};
use exact_linux::{Frame, Host};
use std::collections::HashMap;
use std::path::PathBuf;

const PAGES: [&str; 6] = [
    "border",
    "overlap",
    "clip",
    "round-clip",
    "hidden",
    "dashed",
];

/// Pages this host cannot draw as exact2 drew them, and what it lacks. A listed page
/// must differ; one that matches while listed fails until its entry is removed.
const AWAITED: [(&str, &str); 1] = [(
    "dashed",
    "a dashed border is drawn solid: the host does not break a side into dashes",
)];

/// A colour that fills this many pixels of exact2's image is flat; a blend along an
/// edge repeats far less.
const FLAT: usize = 16;
/// Two blends of the same colours may round one step apart in each of two stages.
const ROUNDING: i32 = 2;

fn directory() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../painted/tests/pixels")
}

/// exact2's image of `page` at one device pixel a point, as `0xFFRRGGBB` pixels.
fn image(page: &str) -> (u32, u32, Vec<u32>) {
    let file = std::fs::File::open(directory().join(format!("{page}-1x.png"))).unwrap();
    let mut reader = png::Decoder::new(std::io::BufReader::new(file))
        .read_info()
        .unwrap();
    let mut bytes = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut bytes).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgba);
    let pixel =
        |p: &[u8]| 0xff00_0000 | u32::from(p[0]) << 16 | u32::from(p[1]) << 8 | u32::from(p[2]);
    let pixels = bytes[..info.buffer_size()].chunks(4).map(pixel).collect();
    (info.width, info.height, pixels)
}

fn source(page: &str) -> String {
    std::fs::read_to_string(directory().join(format!("{page}.contract"))).unwrap()
}

fn painted(source: &str, size: (u32, u32)) -> Frame {
    let plan = contract::compile(source).unwrap_or_else(|e| panic!("{e:?}"));
    let mut host: Host = Host::boot(plan, "/", (), (), size).unwrap();
    host.frame().unwrap().clone()
}

#[test]
fn seeded_a_disabled_box_fades_unless_its_author_drew_that_state() {
    let plan = contract::compile(
        r##"component App:
  state off = true
  action turn:
    off = !off
  view:
    column align-items="start" background-color="#ffffff":
      button aria-label="Box" press=turn background-color="#0000ff" width=40 height=20 testId="turn"
      button aria-label="Box" press=turn disabled=off background-color="#0000ff" width=40 height=20 testId="plain"
      button aria-label="Box" press=turn disabled=off background-color=(off ? "#00ff00" : "#0000ff") width=40 height=20 testId="styled"
      button aria-label="Box" press=turn disabled=off opacity=1 background-color="#0000ff" width=40 height=20 testId="full"
      fieldset disabled=off:
        button aria-label="Box" press=turn background-color="#0000ff" width=40 height=20 testId="grouped"
"##,
    )
    .unwrap();
    let mut host: Host = Host::boot(plan, "/", (), (), (100, 120)).unwrap();
    let mut shown = || {
        let frame = host.frame().unwrap().clone();
        let rows = [10, 30, 50, 70, 90].map(|y| frame.pixel(20, y).unwrap() & 0xffffff);
        host.press(host.find("turn").unwrap()).unwrap();
        rows
    };
    // 45% of the box over the white ground.
    let (faded, blue) = (0x8c8cff, 0x0000ff);
    assert_eq!(shown(), [blue, faded, 0x00ff00, blue, faded]);
    assert_eq!(shown(), [blue; 5]);
    assert_eq!(shown(), [blue, faded, 0x00ff00, blue, faded]);
}

#[test]
fn a_plain_button_draws_the_same_caption_in_both_directions() {
    let drawn = |button: &str, direction: &str| {
        let source = format!(
            r#"component App:
  state saved = false
  action save:
    saved = true
  view:
    column direction="{direction}":
      {button}
"#
        );
        let frame = painted(&source, (120, 40));
        let row = |y| (0..120).map(move |x| (x, y));
        let pixels = (0..40).flat_map(row).map(|(x, y)| frame.pixel(x, y));
        pixels.collect::<Vec<_>>()
    };
    let plain = r#"button "Save" press=save width=120"#;
    assert_eq!(drawn(plain, "rtl"), drawn(plain, "ltr"));
    let start = r#"button "Save" press=save width=120 text-align="start" appearance="none""#;
    assert_ne!(drawn(start, "rtl"), drawn(start, "ltr"));
}

#[test]
fn a_right_to_left_progress_bar_fills_from_the_right() {
    let bar = |direction: &str| {
        let page = format!(
            r#"component App:
  view:
    column direction="{direction}":
      progress value=0.25 aria-label="Load" width=100 height=20
"#
        );
        let frame = painted(&page, (100, 20));
        (0..100).map(|x| frame.pixel(x, 10)).collect::<Vec<_>>()
    };
    let (mut left, right) = (bar("ltr"), bar("rtl"));
    assert_ne!(left[10], left[90], "a quarter is filled");
    left.reverse();
    assert_eq!(left, right);
}

#[test]
fn seeded_emergency_wrap_matches_line_breaks_and_the_following_row() {
    let width = exact_linux::font::width("wwwww");
    let render = |text, space, policy| {
        let source = format!(
            r#"component App:
  view:
    column:
      text "{text}" width={width} white-space="{space}" overflow-wrap="{policy}"
      text "Next"
"#
        );
        painted(&source, (160, 96))
    };
    let word = "wwwwwwwwwwww";
    let single = render(word, "normal", "normal");
    let wrapped = render("wwwww\\nwwwww\\nww", "pre-wrap", "normal");
    assert!(single != wrapped);
    for policy in ["break-word", "anywhere"] {
        for space in ["nowrap", "pre"] {
            assert!(render(word, space, policy) == single, "{policy}, {space}");
        }
        for space in ["normal", "pre-wrap", "pre-line"] {
            assert!(render(word, space, policy) == wrapped, "{policy}, {space}");
        }
    }
}

#[test]
fn seeded_a_soft_hyphen_shows_only_where_it_breaks_a_word() {
    use exact_linux::font::width;
    let page = |text: String| {
        let source =
            format!("component App:\n  view:\n    column:\n      {text}      text \"Next\"\n");
        painted(&source, (160, 96))
    };
    let label = |text: &str, styles: &str| page(format!("text \"{text}\" {styles}\n"));
    let whole = label("extraordinary", "");
    let broken = label("extra-\\nordinary", "white-space=\"pre-wrap\"");
    assert!(whole != broken);
    let narrow = format!("width={}", width("ordinary"));
    let wide = format!("width={}", width("extraordinary"));
    assert!(label("extra\u{ad}ordinary", &wide) == whole);
    assert!(label("extra\u{ad}ordinary", &narrow) == broken);
    let none = format!("{narrow} hyphens=\"none\"");
    assert!(label("extra\u{ad}ordinary", &none) == whole);
    // The hyphen has the ink of the run that it ends.
    let runs = |first: &str, second: &str, styles: &str| {
        page(format!(
            "text {styles}:\n        text \"{first}\" color=\"#ff0000\"\n        text \"{second}\"\n"
        ))
    };
    let broken = runs("extra-\\n", "ordinary", "white-space=\"pre-wrap\"");
    assert!(runs("extra\u{ad}", "ordinary", &narrow) == broken);
    assert!(runs("extra\u{ad}", "ordinary", &wide) == runs("extra", "ordinary", ""));
}

#[test]
fn a_line_shrinks_to_its_box_and_no_further_than_its_limit() {
    let text = "Wednesday";
    let width = exact_linux::font::width(text);
    let render = |styles: &str| {
        let source = format!(
            "component App:\n  view:\n    column:\n      text \"{text}\" width={width} height=40 line-height=\"40px\" white-space=\"nowrap\" overflow=\"hidden\" {styles}\n"
        );
        painted(&source, (160, 48))
    };
    // The line is as wide as its box at 16 px.
    let fits = render("font-size=16");
    assert!(render("font-size=32") != fits);
    assert!(render("font-size=32 text-fit=\"shrink 50%\"") == fits);
    assert!(render("font-size=32 text-fit=\"shrink 100%\"") == render("font-size=32"));
}

#[test]
fn seeded_joined_runs_break_and_scale_like_one_label() {
    let width = exact_linux::font::width("wwwww");
    let page = |text: String| {
        let source =
            format!("component App:\n  view:\n    column:\n      {text}      text \"Next\"\n");
        painted(&source, (160, 96))
    };
    let label =
        |text: &str, styles: &str| page(format!("text \"{text}\" width={width} {styles}\n"));
    let joined = |styles: &str, runs: &[(&str, &str)]| {
        let mut source = format!("text width={width} {styles}:\n");
        for (text, styles) in runs {
            source += &format!("        text \"{text}\" {styles}\n");
        }
        page(source)
    };
    let anywhere = "overflow-wrap=\"anywhere\"";
    assert!(joined(anywhere, &[("wwwwwww", ""), ("wwwww", "")]) == label("wwwwwwwwwwww", anywhere));
    // The accent holds on to the space, so the line breaks before both.
    assert!(
        joined(anywhere, &[("www", ""), ("ww \u{301}w", ""), ("w", "")])
            == label("wwwww \u{301}ww", anywhere)
    );
    // Layout took the font from the first run, though it shows nothing.
    for first in ["", " "] {
        assert!(
            joined("", &[(first, "font-size=16"), ("ab", "font-size=32")])
                == label("ab", "font-size=16")
        );
    }
    // A hidden first run gives neither its font nor its line height.
    let hidden = ("big", "font-size=32 display=\"none\"");
    assert!(joined("", &[hidden, ("ab", "font-size=16")]) == label("ab", "font-size=16"));
}

#[test]
fn seeded_a_run_without_display_shows_neither_text_nor_mark() {
    let page = |hidden: &str| {
        let source = format!(
            r##"component App:
  view:
    column background-color="#ffffff":
      text:
        text "Find "{hidden}
        text "home"
"##
        );
        painted(&source, (160, 32))
    };
    let mark = r##"background-color="#00ff00""##;
    let none = r#"display="none""#;
    let shown = page("");
    assert!(page(&format!("\n        text \"it\" {mark}")) != shown);
    assert!(page(&format!("\n        text \"it\" {mark} {none}")) == shown);
    assert!(
        page(&format!(
            "\n        text {none}:\n          text \"it\" {mark}"
        )) == shown
    );
}

#[test]
fn seeded_the_last_mark_of_a_line_ends_at_the_content_edge() {
    let source = r##"component App:
  view:
    column background-color="#ffffff":
      text width=100 text-align="right":
        text "Find "
        text "it" background-color="#00ff00"
"##;
    let frame = painted(source, (160, 32));
    let green = frame.pixels.iter().enumerate();
    let green = green.filter(|(_, &p)| p & 0xff_ffff == 0x00ff00);
    let right = green.map(|(i, _)| i % 160).max();
    assert_eq!(right, Some(99));
}

#[test]
fn seeded_inline_backgrounds_take_the_inherited_opacity() {
    let page = |rest: &str| {
        let source = format!(
            r##"component App:
  view:
    column background-color="#ffffff":
      text:
        text "Find "
        {rest}
"##
        );
        painted(&source, (160, 32))
    };
    let marked = |color: &str| page(&format!(r#"text "it" background-color="{color}""#));
    let green = "background-color=\"#00ff00\"";
    let faded = page(&format!(
        "text opacity=0.2:\n          text \"it\" {green} color=\"#00000000\""
    ));
    let mixed = page(r##"text "it" background-color="#00ff0033" color="#00000000""##);
    assert!(faded == mixed && faded != marked("#00ff00"));
}

#[test]
fn seeded_a_time_in_a_paragraph_hides_its_fallback() {
    let page = |rest: &str| {
        let source = format!(
            r#"component App:
  view:
    column:
      text:
        text "At "
        {rest}
"#
        );
        painted(&source, (160, 32))
    };
    let time = |fallback: &str| {
        let time = r#"time datetime=0 format="timer":"#;
        page(&format!("{time}\n          text \"{fallback}\""))
    };
    let zero = page(r#"text "00:00""#);
    assert!(time("Soon") == zero && time("Later") == zero);
    // Any other text shows its children, which layout measured.
    assert!(page("text \"Soon\":\n          text \"00:00\"") == zero);
}

#[test]
fn seeded_fractional_boxes_break_where_layout_measured() {
    let five = exact_linux::font::width("wwwww") as f32;
    // Between snapped edges, the first box is a pixel narrower than the width layout
    // offers and the second a pixel wider. The last one reaches five letters only with the
    // sixty-fourth of a pixel that layout adds.
    for (left, width, lines) in [
        (0.5, five - 0.5, "wwwww\\nwwwww"),
        (0.4, five - 0.6, "wwww\\nwwww\\nww"),
        (0.25, five - 0.515625, "wwwww\\nwwwww"),
    ] {
        let render = |text, space, policy| {
            let source = format!(
                r#"component App:
  view:
    column padding="0px 0px 0px {left}px":
      text "{text}" width={width} white-space="{space}" overflow-wrap="{policy}"
      text "Next"
"#
            );
            painted(&source, (160, 96))
        };
        let explicit = render(lines, "pre-wrap", "normal");
        for policy in ["break-word", "anywhere"] {
            let broken = render("wwwwwwwwww", "normal", policy);
            assert!(broken == explicit, "{policy} from {left}");
        }
    }
}

fn close(a: u32, b: u32) -> bool {
    (0..3).all(|c| ((a >> (8 * c) & 0xff) as i32 - (b >> (8 * c) & 0xff) as i32).abs() <= ROUNDING)
}

/// Where a frame painted from `source` disagrees with exact2's image of `page`.
fn disagreements(source: &str, page: &str) -> Vec<(u32, u32)> {
    let (width, height, theirs) = image(page);
    let frame = painted(source, (width, height));
    let mut counts = HashMap::new();
    for pixel in &theirs {
        *counts.entry(*pixel).or_insert(0usize) += 1;
    }
    let flat = |pixel: u32| counts[&pixel] >= FLAT;
    let at = |x: u32, y: u32| theirs[(y * width + x) as usize];
    let mut out = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let (mine, drawn) = (frame.pixels[(y * width + x) as usize], at(x, y));
            let beside = || {
                let columns = x.saturating_sub(1)..=(x + 1).min(width - 1);
                let rows = y.saturating_sub(1)..=(y + 1).min(height - 1);
                rows.flat_map(move |r| columns.clone().map(move |c| (c, r)))
            };
            let agrees = match flat(drawn) {
                true => close(mine, drawn),
                false => beside().any(|(c, r)| flat(at(c, r)) && close(mine, at(c, r))),
            };
            if !agrees {
                out.push((x, y));
            }
        }
    }
    out
}

// `toggles` draws a switch of its own, which `palette_tests` covers.
#[cfg(not(feature = "toggles"))]
#[test]
fn the_switch_thumb_follows_the_checked_state() {
    let source = r#"component App:
  view:
    column:
      input type="checkbox" switch checked=false aria-label="Sound" width=40 height=20
      input type="checkbox" switch checked=true aria-label="Alerts" width=40 height=20
"#;
    let host: Host = Host::boot(contract::compile(source).unwrap(), "/", (), (), (40, 40)).unwrap();
    let frame = host.stage().frame;
    let middle = |y| [frame.pixel(10, y), frame.pixel(30, y)];
    let ink = Some(0xff000000);
    let ground = Some(0xffffffff);
    assert_eq!(middle(10), [ink, ground]);
    assert_eq!(middle(30), [ground, ink]);

    let mut batch = Vec::new();
    let mut staged = host.stage_static_layers::<true>(Vec::new(), &mut batch);
    assert!(
        staged.frame.pixels.is_empty(),
        "opaque switches stay in the batch"
    );
    for fill in batch {
        fill.rasterize(&mut staged.frame);
    }
    assert_eq!(staged.frame, frame);

    let mirrored = source.replace("    column:", "    column direction=\"rtl\":");
    let host = Host::boot(contract::compile(&mirrored).unwrap(), "/", (), (), (40, 40)).unwrap();
    let frame = host.stage().frame;
    assert_eq!(frame.pixel(30, 10), ink);
    assert_eq!(frame.pixel(10, 30), ink);
}

// `toggles` draws a switch of its own, which `palette_tests` covers.
#[cfg(not(feature = "toggles"))]
#[test]
fn the_switch_thumb_shares_the_scaled_clip_and_disabled_ink() {
    use exact_linux::frame::Grid;
    use exact_linux::paint::Native;

    struct Double;
    impl Native for Double {
        fn grid(&self) -> Grid {
            Grid::new((1, 1), (2, 2))
        }
    }

    let source = r#"component App:
  view:
    column width=30 height=20 overflow="hidden":
      input type="checkbox" switch checked=true disabled=true aria-label="Sound" width=40 height=20 opacity=0.5
"#;
    let host: Host = Host::boot(contract::compile(source).unwrap(), "/", (), (), (40, 20)).unwrap();
    let mut batch = Vec::new();
    let frame = host
        .stage_native_layers::<true>(Vec::new(), &mut Double, Some(&mut batch), |_| {
            Default::default()
        })
        .frame;
    assert!(batch.is_empty());
    let border = frame.pixel(0, 20);
    assert_eq!(border, Some(0xffbfbfbf));
    assert_eq!(frame.pixel(59, 20), border);
    assert_eq!(frame.pixel(60, 20), Some(0xffffffff));

    let native = host.stage_with(|_, kind, _| kind == exact_scene::Kind::Switch);
    assert_eq!(native.frame.pixel(29, 10), Some(0xffffffff));
}

#[test]
fn frames_agree_with_exact2s_cpu_painter() {
    for page in PAGES {
        let differ = disagreements(&source(page), page);
        match AWAITED.iter().find(|(awaited, _)| *awaited == page) {
            Some((_, lacks)) => assert!(
                !differ.is_empty(),
                "`{page}` now agrees with exact2's image; remove its awaited entry ({lacks})"
            ),
            None => assert!(
                differ.is_empty(),
                "`{page}` differs from exact2's image at {} pixels, first at {:?}",
                differ.len(),
                differ[0]
            ),
        }
    }
}

/// Each page drawn with one thing changed must be refused against the image of the page
/// as written: a border one pixel wider, a colour made opaque, a clip taken away, and a
/// corner squared.
#[test]
fn seeded_a_page_drawn_differently_is_refused() {
    let seeds = [
        ("border", "border-top-width=4", "border-top-width=5"),
        ("border", "border-left-width=10", "border-left-width=9"),
        ("overlap", "#2f6f9fb3", "#2f6f9fff"),
        ("overlap", "margin-left=24", "margin-left=25"),
        ("clip", "scroll width=40", "box width=40"),
        ("hidden", r#"overflow="hidden""#, r#"overflow="visible""#),
        ("round-clip", "border-radius=16", "border-radius=0"),
    ];
    for (page, written, seeded) in seeds {
        let page_source = source(page);
        assert!(page_source.contains(written), "`{page}` holds `{written}`");
        let differ = disagreements(&page_source.replace(written, seeded), page);
        assert!(
            !differ.is_empty(),
            "`{page}` with `{seeded}` for `{written}` was not refused"
        );
    }
}

/// A denser display is given each pixel as a square of its own (D12): no pixel of the
/// frame is blended with its neighbour.
#[test]
fn a_denser_display_shows_each_pixel_as_a_square() {
    let frame = painted(&source("round-clip"), (200, 120));
    let dense = frame.scaled(3);
    assert_eq!((dense.width, dense.height), (600, 360));
    for y in 0..360 {
        for x in 0..600 {
            assert_eq!(dense.pixel(x, y), frame.pixel(x / 3, y / 3), "at {x}, {y}");
        }
    }
    assert_eq!(frame.scaled(1).pixels, frame.pixels);
}

#[test]
fn seeded_distant_text_never_computes_pixels_outside_the_clip() {
    use exact_linux::frame::Clip;
    let mut paper = Frame::new(80, 48, 0xffffffff);
    let clip = Clip::to(paper.bounds().inset([5, 5, 5, 5]));
    let blank = paper.clone();
    for (x, y) in [(0, i32::MAX), (i32::MAX, 6), (i32::MAX, -48), (i32::MIN, 6)] {
        paper.text("Ticket 9", x, y, 2, clip, 0x123456ff);
        assert_eq!(paper, blank);
    }
}

#[test]
fn partially_clipped_lines_keep_their_visible_glyphs() {
    use exact_linux::frame::Clip;
    for scale in [1, 2, 3] {
        let blank = Frame::new(116, 66, 0xffffffff);
        let whole = Clip::to(blank.bounds());
        let inner = Clip::to(blank.bounds().inset([14, 20, 14, 17]));
        for y in [-6, 6, 30, 43, 52] {
            let draw = |clip| {
                let mut frame = blank.clone();
                frame.text("Ticket 9   Guests", -6, y, scale, clip, 0x123456ff);
                frame
            };
            let full = draw(whole);
            assert!(draw(Clip::to(blank.bounds().inset([-20; 4]))) == full);
            let clipped = draw(inner);
            for y in 0..66 {
                for x in 0..116 {
                    let expected = if inner.rect.contains(x, y) {
                        &full
                    } else {
                        &blank
                    };
                    assert_eq!(clipped.pixel(x, y), expected.pixel(x, y));
                }
            }
        }
    }
}

#[test]
fn seeded_opaque_text_agrees_with_individual_clipped_dots() {
    use exact_linux::font;
    use exact_linux::frame::{Clip, Rect, SQUARE};

    let area = Rect {
        x: 3,
        y: 1,
        w: 141,
        h: 29,
    };
    let text = "Guest 718 gJy AZ! ?";
    for round in [None, Some((area, [(14, 14); 4]))] {
        let clip = Clip { rect: area, round };
        // At -16 the G is hidden, but the last column of the e reaches the clip.
        for (x, y, scale) in [
            (3, 1, 1),
            (4, 11, 1),
            (-5, -4, 1),
            (60, 3, 1),
            (-16, 1, 1),
            (-5, -4, 2),
        ] {
            for ink in [0x445566ff, 0x12345680] {
                let mut expected = Frame::new(147, 32, 0xbaf011ff);
                let mut actual = expected.clone();
                let mut pen = x;
                for c in text.chars() {
                    let (advance, rows) = font::glyph(c);
                    for (dy, bits) in rows.iter().enumerate() {
                        for dx in 0..16 {
                            if bits & (0x8000 >> dx) != 0 {
                                let dot = Rect {
                                    x: pen + dx * scale,
                                    y: y + dy as i32 * scale,
                                    w: scale,
                                    h: scale,
                                };
                                expected.fill(dot, SQUARE, clip, ink);
                            }
                        }
                    }
                    pen += advance as i32 * scale;
                }
                actual.text(text, x, y, scale as u32, clip, ink);
                assert!(
                    actual == expected,
                    "glyph mismatch at ({x}, {y}) scale {scale}, {ink:x}, {round:?}"
                );
            }
        }
    }
}

#[test]
fn seeded_corner_cuts_match_pixel_centres() {
    use exact_linux::frame::{Clip, Rect};

    for (rx, ry) in [
        (1, 1),
        (17, 17),
        (35, 12),
        (12, 35),
        (128, 128),
        (129, 129),
        (129, 13),
        (13, 129),
        (13, 65536),
        (65536, 65536),
        (65536, 48000),
    ] {
        let rect = Rect {
            x: -rx,
            y: 0,
            w: 2 * rx,
            h: 2 * ry,
        };
        let clip = Clip {
            rect,
            round: Some((rect, [(rx, ry); 4])),
        };
        let mut above = clip;
        above.rect.y = -1;
        assert_eq!(above.columns(-1, -rx, rx), (0, 0));
        for y in 0..2 * ry {
            let (left, right) = clip.columns(y, -rx, rx);
            let inside = |x: i32| {
                let dx = i128::from(2 * x + 1) * i128::from(ry);
                let dy = i128::from(2 * (y - ry) + 1) * i128::from(rx);
                dx * dx + dy * dy <= (2 * i128::from(rx) * i128::from(ry)).pow(2)
            };
            assert!((0..=rx).contains(&right));
            assert_eq!(left, -right);
            assert!(!inside(right));
            assert!(right == 0 || inside(right - 1));
        }
    }
}

#[test]
fn seeded_fill_and_inversion_cover_the_same_centres() {
    use exact_linux::frame::{Clip, Rect, SQUARE};

    let area = Rect {
        x: 2,
        y: 3,
        w: 58,
        h: 45,
    };
    let paper = Frame::new(63, 52, 0x000000ff);
    for round in [None, Some((area, [(16, 16); 4]))] {
        let clip = Clip { rect: area, round };
        for radii in [
            SQUARE,
            [(18, 18); 4],
            [(55, 32); 4],
            [(7, 20), (11, 2), (18, 4), (3, 25)],
        ] {
            for (x, y, w, h) in [
                (-4, 8, 36, 36),
                (3, 4, 45, 37),
                (41, 28, 33, 33),
                (2, -7, 6, 9),
            ] {
                let rect = Rect { x, y, w, h };
                let mut expected = paper.clone();
                expected.invert(rect, radii, clip);
                let mut actual = paper.clone();
                actual.fill(rect, radii, clip, 0xffffffff);
                assert!(
                    actual == expected,
                    "fill mismatch at {rect:?} with {radii:?} and {clip:?}"
                );
            }
        }
    }
    // Losing a rounded corner must change the covered pixels.
    let mut square = paper.clone();
    let mut rounded = paper.clone();
    square.fill(area, SQUARE, Clip::to(area), 0xffffffff);
    rounded.invert(area, [(20, 20); 4], Clip::to(area));
    assert!(square != rounded);
}

#[test]
fn seeded_sibling_ranks_change_order_but_leave_ties_in_source_order() {
    let colours = |ranks: [&str; 3]| {
        let mut source = String::from("component App:\n  view:\n    box width=64 height=48:\n");
        for (rank, colour) in ranks.into_iter().zip(["ff0000", "00ff00", "0000ff"]) {
            source.push_str(&format!(
                "      box width=8 height=8 background-color=\"#{colour}\" {rank}\n"
            ));
        }
        let plan = contract::compile(&source).unwrap();
        let host: Host = Host::boot(plan, "/", (), (), (64, 48)).unwrap();
        let mut quads = Vec::new();
        host.stage_layers::<false>(Vec::new(), &mut quads, |_| Default::default());
        quads.into_iter().map(|q| q.rgba).collect::<Vec<_>>()
    };
    let high = "position=\"relative\" z-index=2";
    let [red, green, blue] = [0xff0000ff, 0x00ff00ff, 0x0000ffff];
    assert_eq!(colours([""; 3]), [red, green, blue]);
    assert_eq!(colours(["", high, high]), [red, green, blue]);
    assert_eq!(colours([high, "", high]), [green, red, blue]);
}

#[test]
fn seeded_compact_fill_matches_full_pixels_on_read_and_partial_paint() {
    use exact_linux::frame::{opaque, Clip, Rect, SQUARE};
    let mut compact = Frame {
        width: 19,
        height: 11,
        pixels: vec![opaque(0x884422ff)],
        #[cfg(feature = "drawn-tiles")]
        drawn: Default::default(),
    };
    let mut full = Frame::new(19, 11, 0x884422ff);
    let bounds = full.bounds();
    let all = Clip::to(bounds);
    let sub = Rect {
        x: 2,
        y: 1,
        w: 13,
        h: 7,
    };
    let round = [(3, 3); 4];
    for frame in [&mut compact, &mut full] {
        frame.fill(bounds, SQUARE, all, 0x123456ff);
        frame.fill(sub, SQUARE, all, 0x12345600);
    }
    assert_eq!(compact.pixels, [0xff123456]);
    assert_eq!(compact.pixel(18, 10), full.pixel(18, 10));
    assert_eq!(compact.pixel(19, 10), None);
    assert_eq!(compact.scaled(2), full.scaled(2));
    assert_eq!(compact.ppm(), full.ppm());

    for (rect, radii, clip, rgba) in [
        (sub, SQUARE, all, 0xabcdef80),
        (bounds, SQUARE, all, 0xabcdef80),
        (bounds, SQUARE, Clip::to(sub), 0xabcdefff),
        (bounds, round, all, 0xabcdefff),
        (
            bounds,
            SQUARE,
            Clip {
                round: Some((bounds, round)),
                ..all
            },
            0xabcdefff,
        ),
    ] {
        let (mut a, mut b) = (compact.clone(), full.clone());
        a.fill(rect, radii, clip, rgba);
        b.fill(rect, radii, clip, rgba);
        assert_eq!(a, b);
    }
    compact.invert(sub, round, all);
    full.invert(sub, round, all);
    assert_eq!(compact, full);
}

/// Painting starts from one word for the whole surface. A finished frame holds each
/// pixel, whether nothing, only a background or a partial fill was drawn over it.
#[test]
fn seeded_a_frame_of_one_colour_holds_every_pixel() {
    let size = (24, 16);
    for (style, corner) in [
        ("width=24 height=16", 0xffffffff),
        (
            "width=24 height=16 background-color=\"#123456\"",
            0xff123456,
        ),
        ("width=12 height=8 background-color=\"#123456\"", 0xffffffff),
    ] {
        let source = format!("component App:\n  view:\n    column {style}:\n      view\n");
        let frame = painted(&source, size);
        assert_eq!(frame.pixels.len(), 24 * 16, "{style}");
        assert_eq!(*frame.pixels.last().unwrap(), corner, "{style}");
    }
}

#[test]
fn seeded_projected_circles_fit_before_clipping_and_preserve_empty_scrollers() {
    for (w, h, radius, fitted) in [(31, 18, 40, 9), (17, 30, 19, 8), (15, 19, 4, 4)] {
        let source = format!(
            r##"component App:
  view:
    column(width=32, height=56):
      column(width=29, height=32, position="relative", overflow="hidden"):
        box(position="absolute", left=-4, top=2, width={w}, height={h}, border-radius={radius}, background-color="#117799")
      scroll(width=22, height=18)
"##
        );
        let plan = contract::compile(&source).unwrap();
        let host = Host::boot(plan, "/", (), (), (32, 56)).unwrap();
        let expected = host.stage();
        let mut batch = Vec::new();
        let mut output = host.stage_static_layers::<true>(Vec::new(), &mut batch);
        assert_eq!(expected.scrollers.len(), 1);
        assert_eq!(output.scrollers, expected.scrollers);
        assert_eq!(batch.len(), 1);
        let mut fill = batch[0];
        assert_eq!(fill.radius, fitted);
        assert!(fill.clip.w < fill.rect.w);
        let mut square = output.frame.clone();
        fill.rasterize(&mut output.frame);
        fill.radius = 0;
        fill.rasterize(&mut square);
        assert!(square != expected.frame);
        assert!(output.frame == expected.frame);
    }
}

#[test]
fn seeded_sparse_fills_follow_their_nodes_across_a_rank_change() {
    let source = r##"component App:
  view:
    column width=64 height=64:
      box width=8 height=8 background-color="#102030"
      box width=8 height=8
      box width=8 height=8 position="relative" z-index=1 background-color="#203040"
      box width=8 height=8 background-color="#304050"
      view color-scheme="dark":
        box width=8 height=8 background-color="light-dark(#ffffff, #405060)"
      box width=8 height=8 background-color="#506070"
"##;
    let host: Host = Host::boot(contract::compile(source).unwrap(), "/", (), (), (64, 64)).unwrap();
    let mut quads = Vec::new();
    for _ in 0..2 {
        host.stage_layers::<true>(Vec::new(), &mut quads, |_| Default::default());
        let fills: Vec<_> = quads.iter().map(|q| q.rgba).collect();
        assert_eq!(
            fills,
            [0x102030ff, 0x304050ff, 0x405060ff, 0x506070ff, 0x203040ff]
        );
    }
}

#[test]
fn seeded_long_walk_keeps_the_last_fill_and_every_target() {
    let page = r##"component App:
  state batch = 0
  action replace:
    batch = batch + 257
  view:
    column width=32 height=40:
      button "New" testId="new" press=replace width=32 height=8
      scroll width=32 height=32 testId="page":
        for n in [ROWS] key=(batch + n):
          view width=8 height=2 tabindex=0 testId=`row-${n}` background-color=(n == 256 ? "#102030" : "#aabbcc")
"##;
    let rows = (0..257)
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let plan = contract::compile(&page.replace("ROWS", &rows)).unwrap();
    let mut host: Host = Host::boot(plan, "/", (), (), (32, 40)).unwrap();
    for batch in 0..3 {
        if batch > 0 {
            host.press(host.find("new").unwrap()).unwrap();
            host.frame().unwrap();
        }
        let last = host.find("row-256").unwrap();
        for offset in [0, 482] {
            let scroll = [(host.find("page").unwrap(), offset as f32)].into();
            let mut view = host.view();
            view.scroll = &scroll;
            let painted = exact_linux::paint::paint(&view);
            assert_eq!(painted.controls.len(), 258);
            let target = painted.controls.last().unwrap();
            assert_eq!((target.node, target.rect.y), (last, 520 - offset));
            assert_eq!(
                painted.frame.pixel(4, 39),
                Some(if offset == 0 { 0xffaabbcc } else { 0xff102030 })
            );
        }
    }
}

#[test]
fn seeded_pixel_snap_preserves_half_steps_and_saturates() {
    use exact_linux::Rect;

    let below = f32::from_bits(0.5_f32.to_bits() - 1);
    // Adding half a pixel in single precision puts this value on the wrong side.
    assert_eq!((below + 0.5) as i32, 1);
    // On Windows GNU, roundf can also round this neighbour up. Widen each finished edge.
    let nearest = |n: f32| f64::from(n).round() as i32;
    assert_eq!([below, -below, 0.5, -0.5].map(nearest), [0, 0, 1, -1]);
    let check = |x: f32, y: f32, w: f32, h: f32| {
        let [left, top, right, bottom] = [x, y, x + w, y + h].map(nearest);
        assert_eq!(
            Rect::snap(x, y, w, h),
            Rect {
                x: left,
                y: top,
                w: right.saturating_sub(left).max(0),
                h: bottom.saturating_sub(top).max(0),
            },
            "{x:?} {y:?} {w:?} {h:?}"
        );
    };
    for value in [
        below,
        0.0,
        f32::from_bits(1),
        f32::MIN_POSITIVE,
        0.5,
        f32::from_bits(0.5_f32.to_bits() + 1),
        1.5,
        2.5,
        8_388_607.5,
        16_777_216.0,
        i32::MAX as f32,
        f32::MAX,
        f32::INFINITY,
        f32::NAN,
    ] {
        check(value, -value, 0.5, 1.0);
        check(-value, value, value + value, -value);
        check(0.0, 0.0, value, -value);
    }
}

#[test]
fn custom_sidebar_clears_mica_resizes_and_unmounts_cleanly() {
    let plan = contract::compile(
        r##"component App:
  state show = true
  action toggle:
    show = !show
  view:
    row width="100%" height="100%":
      if show:
        aside toolbarPlacement="sidebar" aria-label="Sidebar" width=180:
          column width=40 height=20 background-color="#ff0000" testId="swatch"
      column flex=1 height="100%" background-color="#112233" testId="body":
        button press=toggle width=40 height=20 testId="toggle":
          text "T"
"##,
    )
    .unwrap();
    let mut host: Host = Host::boot(plan, "/", (), (), (500, 200)).unwrap();
    assert!(host.has_custom_sidebar());

    // Windows mode (`separated: false`): sidebar at [0..160) cleared to transparent alpha,
    // 1px divider at x=159, main content shifted to [160..500).
    host.set_custom_sidebar(Some(exact_linux::paint::SidebarHost {
        width: 160,
        height: 0,
        separated: false,
    }))
    .unwrap();
    let aside = host.companion().custom_sidebar().unwrap();
    assert_eq!(host.sidebar_beside_page(), Some((aside, 160)));
    assert_eq!(host.apart(), [aside]);
    let frame = host.frame().unwrap().clone();
    assert_eq!(
        frame.pixel(10, 10),
        Some(0xffff_0000),
        "sidebar swatch at y=0"
    );
    assert_eq!(
        frame.pixel(10, 150),
        Some(0x0000_0000),
        "empty sidebar cleared for Mica"
    );
    assert_eq!(
        frame.pixel(159, 100),
        Some(0xffe0_e0e0),
        "1px sidebar divider"
    );
    assert_eq!(
        frame.pixel(165, 100),
        Some(0xff11_2233),
        "main content starts after divider"
    );
    assert_eq!(
        frame.pixel(495, 100),
        Some(0xff11_2233),
        "main content fills right edge"
    );

    // Resizing sidebar moves divider and keeps sidebar swatch at y=0 (no phantom top inset).
    host.set_custom_sidebar(Some(exact_linux::paint::SidebarHost {
        width: 220,
        height: 0,
        separated: false,
    }))
    .unwrap();
    let frame = host.frame().unwrap().clone();
    assert_eq!(
        frame.pixel(10, 10),
        Some(0xffff_0000),
        "swatch stays at y=0 after resize"
    );
    assert_eq!(
        frame.pixel(200, 150),
        Some(0x0000_0000),
        "widened sidebar cleared for Mica"
    );
    assert_eq!(
        frame.pixel(219, 100),
        Some(0xffe0_e0e0),
        "divider moved to new width"
    );
    assert_eq!(
        frame.pixel(225, 100),
        Some(0xff11_2233),
        "main content starts after resized divider"
    );
    assert_eq!(
        frame.pixel(495, 100),
        Some(0xff11_2233),
        "main content still fills right edge"
    );

    // Unmounting `aside` via app state restores full viewport width on the very next frame.
    host.press(host.find("toggle").unwrap()).unwrap();
    let frame = host.frame().unwrap().clone();
    assert!(!host.has_custom_sidebar());
    assert_eq!((host.sidebar_beside_page(), host.apart()), (None, vec![]));
    assert_eq!(
        frame.pixel(10, 150),
        Some(0xff11_2233),
        "main content fills left edge when hidden"
    );
    assert_eq!(
        frame.pixel(495, 100),
        Some(0xff11_2233),
        "main content fills right edge when hidden"
    );

    // Remounting `aside` restores the sidebar pane and Mica clear on the very next frame.
    host.press(host.find("toggle").unwrap()).unwrap();
    let frame = host.frame().unwrap().clone();
    assert!(host.has_custom_sidebar());
    assert_eq!(
        frame.pixel(10, 10),
        Some(0xffff_0000),
        "swatch returns after remount"
    );
    assert_eq!(
        frame.pixel(200, 150),
        Some(0x0000_0000),
        "Mica clear returns after remount"
    );
    assert_eq!(
        frame.pixel(495, 100),
        Some(0xff11_2233),
        "main content fills right edge after remount"
    );

    host.set_custom_sidebar(Some(exact_linux::paint::SidebarHost::default()))
        .unwrap();
    let frame = host.frame().unwrap();
    assert_eq!(frame.pixel(10, 10), Some(0xffff_0000), "inline swatch");
    assert_eq!(frame.pixel(180, 150), Some(0xff11_2233), "beside the aside");

    // GTK paints the page alone, starting at its own left edge.
    host.set_custom_sidebar(Some(exact_linux::paint::SidebarHost {
        width: 200,
        height: 200,
        separated: true,
    }))
    .unwrap();
    let frame = host.frame().unwrap().clone();
    assert!(host.has_custom_sidebar());
    assert_eq!(
        frame.pixel(10, 10),
        Some(0xffff_ffff),
        "separated mode leaves main button at (10, 10) instead of painting sidebar swatch over it"
    );
    assert_eq!(
        frame.pixel(250, 100),
        Some(0xff11_2233),
        "separated mode keeps full main canvas"
    );
    assert_eq!(frame.width, 300);

    #[derive(Default)]
    struct Panes {
        sidebar: bool,
        nodes: Vec<u32>,
    }
    impl exact_linux::paint::Native for Panes {
        fn separates_sidebar(&self) -> bool {
            true
        }
        fn set_sidebar(&mut self, active: bool) {
            self.sidebar = active;
        }
        fn delegate(&mut self, node: u32, _: exact_scene::Kind, _: exact_linux::Rect) -> bool {
            if self.sidebar {
                self.nodes.push(node);
            }
            self.sidebar
        }
    }
    let mut panes = Panes::default();
    let painted = exact_linux::paint::paint_native(&host.view(), Default::default(), &mut panes);
    assert!(!panes.sidebar);
    assert!(panes.nodes.contains(&host.find("swatch").unwrap()));
    assert!(!panes.nodes.contains(&host.find("toggle").unwrap()));
    assert_eq!(painted.frame.pixel(10, 10), frame.pixel(10, 10));
}

#[test]
fn custom_sidebar_display_none_keeps_body_full_width() {
    let plan = contract::compile(
        r##"component App:
  state show = false
  action toggle:
    show = !show
  view:
    row width="100%" height="100%":
      aside toolbarPlacement="sidebar" appearance="none" width=0
      column display=(show ? "flex" : "none"):
        aside toolbarPlacement="sidebar" aria-label="Sidebar" width=160:
          column width=40 height=20 background-color="#ff0000" testId="swatch"
      column flex=1 height="100%" background-color="#112233" testId="body":
        button press=toggle width=40 height=20 testId="toggle":
          text "T"
"##,
    )
    .unwrap();
    let mut host: Host = Host::boot(plan, "/", (), (), (500, 200)).unwrap();
    host.set_custom_sidebar(Some(exact_linux::paint::SidebarHost {
        width: 160,
        height: 0,
        separated: false,
    }))
    .unwrap();
    assert!(!host.has_custom_sidebar());
    let frame = host.frame().unwrap().clone();
    assert_eq!(
        frame.pixel(10, 150),
        Some(0xff11_2233),
        "display=none aside must not clear the left pane to transparent"
    );

    // Showing the aside activates the sidebar pane and Mica clear.
    host.press(host.find("toggle").unwrap()).unwrap();
    assert!(host.has_custom_sidebar());
    let frame = host.frame().unwrap().clone();
    assert_eq!(frame.pixel(10, 10), Some(0xffff_0000));
    assert_eq!(frame.pixel(10, 150), Some(0x0000_0000));
    assert_eq!(frame.pixel(159, 100), Some(0xffe0_e0e0));

    // Hiding the parent restores the full body width.
    host.press(host.find("toggle").unwrap()).unwrap();
    assert!(!host.has_custom_sidebar());
    let frame = host.frame().unwrap().clone();
    assert_eq!(frame.pixel(10, 150), Some(0xff11_2233));
}

#[test]
fn custom_sidebar_projects_first_visible_aside_and_leaves_second_inline() {
    let plan = contract::compile(
        r##"component App:
  state showFirst = true
  state hit = ""
  action toggle:
    showFirst = !showFirst
  action hitFirst:
    hit = "first"
  action hitSecond:
    hit = "second"
  view:
    row width="100%" height="100%":
      aside toolbarPlacement="sidebar" aria-label="First" width=100 height=100 background-color="#ff0000" display=(showFirst ? "flex" : "none"):
        button press=hitFirst width=40 height=20 testId="first-btn":
          text "1"
      aside toolbarPlacement="sidebar" aria-label="Second" width=100 height=100 background-color="#00ff00":
        button press=hitSecond width=40 height=20 testId="second-btn":
          text "2"
      column flex=1 height="100%" background-color="#112233" testId="body":
        button press=toggle width=40 height=20 testId="toggle":
          text "T"
        text hit testId="hit"
"##,
    )
    .unwrap();
    let mut host: Host = Host::boot(plan, "/", (), (), (500, 200)).unwrap();
    host.set_custom_sidebar(Some(exact_linux::paint::SidebarHost {
        width: 160,
        height: 0,
        separated: false,
    }))
    .unwrap();
    assert!(host.has_custom_sidebar());
    let frame = host.frame().unwrap().clone();
    assert_eq!(
        frame.pixel(50, 60),
        Some(0xffff_0000),
        "first visible aside renders in the sidebar pane on row 60"
    );
    assert_eq!(
        frame.pixel(210, 60),
        Some(0xff00_ff00),
        "second aside stays inline in the main frame on row 60"
    );
    assert_eq!(
        frame.pixel(300, 60),
        Some(0xff11_2233),
        "body renders beside the inline second aside"
    );

    // Pointer clicks hit the projected first aside at sidebar coords and the inline second aside
    // at main-frame coords.
    host.pointer_down(20.0, 10.0).unwrap();
    host.pointer_up(20.0, 10.0).unwrap();
    host.frame().unwrap();
    assert_eq!(host.text("hit").as_deref(), Some("first"));
    host.pointer_down(180.0, 10.0).unwrap();
    host.pointer_up(180.0, 10.0).unwrap();
    host.frame().unwrap();
    assert_eq!(host.text("hit").as_deref(), Some("second"));

    // Hiding the first aside promotes the second aside to become the single sidebar owner.
    host.press(host.find("toggle").unwrap()).unwrap();
    assert!(host.has_custom_sidebar());
    let frame = host.frame().unwrap().clone();
    assert_eq!(
        frame.pixel(50, 60),
        Some(0xff00_ff00),
        "second aside becomes the sidebar owner when first is display=none"
    );
    assert_eq!(
        frame.pixel(210, 60),
        Some(0xff11_2233),
        "main body fills the content pane once second aside moves to sidebar"
    );
}

#[test]
fn custom_sidebar_breakpoint_uses_the_window_width() {
    let plan = contract::compile(
        r#"type Size = { width: number }
component App:
  resource size = exactViewport() as shape Size
  view:
    row width="100%" height="100%":
      if size.width >= 700:
        aside toolbarPlacement="sidebar":
          text "Filters"
      column flex=1 height="100%" testId="page"
"#,
    )
    .unwrap();
    let mut host: Host = Host::boot(plan, "/", (), (), (860, 200)).unwrap();
    assert!(host.has_custom_sidebar());
    host.set_custom_sidebar(Some(exact_linux::paint::SidebarHost {
        width: 220,
        height: 0,
        separated: false,
    }))
    .unwrap();
    for width in [860, 699, 700, 860] {
        host.resize((width, width / 2)).unwrap();
        let open = width >= 700;
        for _ in 0..2 {
            host.frame().unwrap();
            assert_eq!(host.has_custom_sidebar(), open, "{width}");
            let page = host.find("page").unwrap();
            assert_eq!(
                host.view().snapshot.item(page).unwrap().node.width,
                (width - if open { 220 } else { 0 }) as f32
            );
        }
    }
}

#[test]
fn custom_sidebar_follows_the_visible_screen_on_push_and_pop() {
    let plan = contract::compile(
        r##"routes nav:
  home "/" Home:
    item "/item" Item
component App:
  view:
    main width="100%" height="100%":
      outlet
component Home:
  action open:
    nav = push(nav, "/item")
  view:
    row:
      aside toolbarPlacement="sidebar":
        column width=40 height=40 background-color="#ff0000"
      button "Open" press=open testId="open"
component Item:
  action close:
    nav = back(nav)
  view:
    row:
      aside toolbarPlacement="sidebar":
        column width=40 height=40 background-color="#00ff00"
      button "Back" press=close testId="close"
"##,
    )
    .unwrap();
    let mut host: Host = Host::boot(plan, "/", (), (), (860, 200)).unwrap();
    host.set_custom_sidebar(Some(exact_linux::paint::SidebarHost {
        width: 220,
        height: 0,
        separated: false,
    }))
    .unwrap();
    assert_eq!(host.frame().unwrap().pixel(10, 10), Some(0xffff0000));
    host.press(host.find("open").unwrap()).unwrap();
    assert_eq!(host.frame().unwrap().pixel(10, 10), Some(0xff00ff00));
    host.press(host.find("close").unwrap()).unwrap();
    assert_eq!(host.frame().unwrap().pixel(10, 10), Some(0xffff0000));
}

#[test]
fn a_translucent_fill_rounds_every_channel_to_the_nearest_byte() {
    let mut frame = Frame::new(256, 1, 0xffff_ffff);
    let row = frame.bounds();
    // The channels of one pixel differ, so a carry from one into the next shows.
    let under = |x: u32| [x, 255 - x, x ^ 0x55, x ^ 0xaa];
    let word = |channels: [u32; 4]| channels.into_iter().fold(0, |word, c| word << 8 | c);
    for alpha in 1..255 {
        for over in (0..=255).step_by(15) {
            let ink = [over, 255 - over, over ^ 0x33];
            for (x, pixel) in (0..).zip(&mut frame.pixels) {
                *pixel = word(under(x));
            }
            let rgba = word([ink[0], ink[1], ink[2], alpha]);
            frame.fill(row, SQUARE, Clip::to(row), rgba);
            for (x, &pixel) in (0..).zip(&frame.pixels) {
                let below = under(x);
                let above = [255, ink[0], ink[1], ink[2]];
                let mixed = std::array::from_fn(|i| {
                    (above[i] * alpha + below[i] * (255 - alpha) + 127) / 255
                });
                assert_eq!(pixel, word(mixed), "{rgba:08x} over {:08x}", word(below));
            }
        }
    }
}
