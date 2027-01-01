use exact_windows::Program;

/// A plan compiled for Windows alone, which takes values that other hosts refuse.
fn for_windows(source: &str) -> exact_plan::Plan {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("app.contract");
    std::fs::write(&path, source).unwrap();
    match contract::compile_path_ported_for_target(&path, "windows") {
        Ok(contract::PortCompiled::Ordinary(plan, _)) => plan,
        Ok(_) => panic!("the app has no collection"),
        Err(errors) => panic!("{}", contract::format_compile_errors(&errors)),
    }
}

const BLOCKS: &str = r##"component App:
  view:
    column(testId="base", width=360, height=48, position="relative", overflow="hidden", background-color="#ffffff", border-radius=0):
      text("██████████████████", position="absolute", left=-3, top=-20, width=900, font-size=72, opacity=0.5, color="#ff0000")
      box(testId="toolbar", position="absolute", left=92, top=0, width=22, height=48, background-color="#0000ff")
"##;

fn program() -> Program {
    compile(include_str!("labels.contract"))
}

fn compile(source: &str) -> Program {
    let plan = contract::compile(source).unwrap();
    Program::decode(&plan.encode(), "/").unwrap()
}

#[test]
fn hello_admits_a_wide_colour_in_the_embedded_theme() {
    let source = r#"theme:
  brand="oklch(0 0 0)"
component Hello:
  view:
    text "Hello world" color="brand"
"#;
    // The engine resolves a fixed CSS colour that the compiler left as written.
    for compiled in [contract::compile(source), contract::compile_native(source)] {
        Program::decode(&compiled.unwrap().encode(), "/").unwrap();
    }
}

#[test]
fn multilingual_plan_is_admitted() {
    program();
    compile(BLOCKS);
    compile(SEGMENTS);
}

#[test]
fn seeded_physical_clicks_hit_the_painted_cell() {
    use display::{frame::Grid, Rect};
    for (size, pixels) in [
        ((320, 240), (400, 300)),
        ((321, 239), (401, 299)),
        ((320, 240), (480, 360)),
        ((320, 240), (640, 480)),
    ] {
        let grid = Grid::new(size, pixels);
        for i in 0..size.0.max(size.1) as i32 {
            let r = grid.rect(Rect {
                x: i,
                y: i,
                w: 1,
                h: 1,
            });
            for x in r.x..r.x + r.w {
                assert_eq!(grid.logical(x, 0).0, i as f32);
            }
            for y in r.y..r.y + r.h {
                assert_eq!(grid.logical(0, y).1, i as f32);
            }
        }
        assert_eq!(grid.logical(-1, -1), (-1., -1.));
        assert_eq!(
            grid.logical(pixels.0 as i32, pixels.1 as i32),
            (size.0 as f32, size.1 as f32)
        );
    }
}

#[test]
fn seeded_intrinsic_minimum_uses_the_whole_word_across_runs_except_for_anywhere() {
    use exact_scene::text::{
        AxisOffer::*, Measurement, Paragraph, ResolvedStyle, StyledPlatform, TextRun, WhiteSpace,
    };
    use exact_schema::OverflowWrap::*;

    #[cfg(all(windows, feature = "directwrite"))]
    let platform = exact_windows::LabelMeasurer::new().unwrap();
    #[cfg(not(all(windows, feature = "directwrite")))]
    let platform = display::font::Measurer;
    let style = ResolvedStyle::initial();
    let bold = ResolvedStyle {
        font_weight: 700,
        ..style
    };
    let runs = [TextRun::new("WW", style), TextRun::new("WW", bold)];
    let measure = |overflow_wrap, width| {
        platform.measure(&Measurement {
            runs: &runs,
            paragraph: Paragraph {
                overflow_wrap,
                white_space: WhiteSpace::PreWrap,
                ..Paragraph::initial(style)
            },
            width,
            height: MaxContent,
            exclusions: &[],
            atoms: Default::default(),
        })
    };
    let word = measure(Normal, MaxContent);
    for policy in [Normal, BreakWord] {
        let min = measure(policy, MinContent);
        assert_eq!((min.width, min.height), (word.width, word.height));
    }
    let min = measure(Anywhere, MinContent);
    assert!(min.width > 0. && min.width < word.width && min.height > word.height);
    #[cfg(all(windows, feature = "directwrite"))]
    platform.check().unwrap();
}

#[cfg(all(windows, feature = "directwrite"))]
mod native {
    use super::{compile, program, BLOCKS};
    use exact_windows::{Display, Frame, Input::*};

    #[track_caller]
    fn show(display: &mut Display, input: exact_windows::Input) -> &display::paint::Painted {
        display.dispatch(input, |f, _| Ok(f)).unwrap();
        display.host.presented().unwrap()
    }

    fn click(display: &mut Display, x: i32, y: i32) {
        show(display, Down(x, y));
        show(display, Up(x, y));
    }

    #[test]
    fn seeded_underlines_survive_display_scaling() {
        let source = r#"component App:
  view:
    column padding=20:
      text "Remove" font-size=15 text-decoration="underline"
"#;
        let inline = r#"component App:
  view:
    column padding=20:
      text font-size=15:
        text "Item "
        text "Remove" text-decoration="underline"
"#;
        for (source, dpi) in [(source, 96), (source, 144), (source, 240), (inline, 240)] {
            let size = (dpi * 2, dpi);
            let plain = render_at(&source.replace("underline", "none"), size, dpi);
            let marked = render_at(source, size, dpi);
            let width = size.0 as usize;
            let stroke = plain
                .pixels
                .chunks_exact(width)
                .zip(marked.pixels.chunks_exact(width))
                .map(|(a, b)| a.iter().zip(b).filter(|(x, y)| x != y).count())
                .max()
                .unwrap();
            // The stroke should span at least 32 of the word's 53 logical pixels.
            assert!(stroke >= dpi as usize / 3, "{stroke} pixels at {dpi} DPI");
        }
    }

    /// The top and height of each band of rows that a channel leads in.
    #[cfg(feature = "forms")]
    fn bands(frame: &Frame, lead: usize) -> Vec<[i32; 2]> {
        let mut bands: Vec<[i32; 2]> = Vec::new();
        for (y, row) in (0..).zip(frame.pixels.chunks_exact(frame.width as usize)) {
            let leads = |p: &&u32| {
                let p = p.to_le_bytes();
                let mut others = (0..3).filter(|&i| i != lead);
                others.all(|i| p[lead] > p[i].saturating_add(60))
            };
            if row.iter().filter(leads).count() < 6 {
                continue;
            }
            match bands.last_mut() {
                Some([top, height]) if *top + *height == y => *height += 1,
                _ => bands.push([y, 1]),
            }
        }
        bands
    }

    /// Chrome draws the line in the same rows.
    #[cfg(feature = "forms")]
    #[test]
    fn seeded_an_underline_keeps_its_distance_and_each_line_its_colour() {
        let shown = |text: &str, style: &str, dpi: u32| {
            let source = format!(
                r##"component App:
  view:
    column width=200 height=160 background-color="#ffffff" color="#ff0000" font-size=20 line-height="40px":
{}
"##,
                text.replace("{}", style)
            );
            let frame = render_at(&source, (200 * dpi / 96, 160 * dpi / 96), dpi);
            [1, 2].map(|lead| bands(&frame, lead))
        };
        for (text, lines) in [
            ("      text \"HHHHH\" {}", 1),
            ("      text \"HHHHH HHHHH\" width=100 {}", 2),
            (
                "      text \"םםםםם םםםםם\" width=80 direction=\"rtl\" {}",
                2,
            ),
            (
                "      text:\n        text \"HHH \"\n        text \"HHHHH\" {}",
                1,
            ),
        ] {
            for dpi in [96, 192] {
                let [_, letters] = shown(text, "", dpi);
                assert_eq!(letters.len(), lines, "{text}");
                for (offset, points) in [("0", 0), ("4px", 4), ("10%", 2), ("-25px", -25)] {
                    let style = format!(
                        "text-decoration=\"underline #00ff00\" text-underline-offset=\"{offset}\""
                    );
                    let [under, _] = shown(text, &style, dpi);
                    let tops: Vec<_> = under.iter().map(|band| band[0]).collect();
                    let move_by = points * dpi as i32 / 96;
                    let wanted = letters.iter().map(|[top, height]| top + height + move_by);
                    assert_eq!(
                        tops,
                        wanted.collect::<Vec<_>>(),
                        "{offset} at {dpi}: {text}"
                    );
                }
                let style = "text-decoration=\"line-through #00ff00\"";
                let [through, _] = shown(text, style, dpi);
                assert_eq!(through.len(), lines, "{text}");
                for ([top, _], [letters, height]) in through.iter().zip(&letters) {
                    assert!((letters + 1..letters + height).contains(top), "{text}");
                }
            }
        }
    }

    /// The first and last column of the pixels that green leads in.
    #[cfg(feature = "forms")]
    fn greens(frame: &Frame) -> [usize; 2] {
        let found = frame.pixels.iter().enumerate().filter(|(_, p)| {
            let [b, g, r, _] = p.to_le_bytes();
            g > b.max(r).saturating_add(60)
        });
        let columns = found.map(|(i, _)| i % frame.width as usize);
        columns.fold([usize::MAX, 0], |[a, b], x| [a.min(x), b.max(x)])
    }

    #[cfg(feature = "forms")]
    #[test]
    fn seeded_the_underline_of_a_balanced_text_reaches_its_end_at_every_alignment() {
        let shown = |align: &str| {
            let source = format!(
                r##"component App:
  view:
    column width=300 height=160 background-color="#ffffff" color="#ff0000" font-size=20 line-height="40px":
      text "HHHH HHHH HHHH HHHH" width=240 text-wrap="balance" {align} text-decoration="underline #00ff00" text-underline-offset="6px"
"##
            );
            let [left, right] = greens(&render_at(&source, (300, 160), 96));
            (right - left, right)
        };
        let (width, _) = shown("text-align=\"left\"");
        for align in ["text-align=\"right\"", "direction=\"rtl\""] {
            let (found, right) = shown(align);
            assert!(found + 1 >= width, "{align}: {found} {width}");
            assert!(right >= 238, "{align}: {right}");
        }
        assert!(shown("text-align=\"center\"").0 + 1 >= width);
    }

    #[cfg(feature = "forms")]
    #[test]
    fn seeded_a_line_takes_neither_the_lines_of_other_runs_nor_those_of_another_kind() {
        let shown = |first: &str, second: &str| {
            let source = format!(
                r##"component App:
  view:
    column width=300 height=80 background-color="#ffffff" color="#ff0000" font-size=20 line-height="40px":
      text:
        text "HHHHH" {first}
        text "HHHHH" {second}
"##
            );
            render_at(&source, (300, 80), 96)
        };
        let strike = "text-decoration=\"line-through #00ff00\"";
        let alone = shown("", strike);
        assert_eq!(bands(&alone, 1).len(), 1);
        for other in ["underline", "line-through", "underline line-through"] {
            let beside = shown(&format!("text-decoration=\"{other}\""), strike);
            assert_eq!(bands(&beside, 1), bands(&alone, 1), "{other}");
            assert_eq!(greens(&beside), greens(&alone), "{other}");
        }
    }

    #[test]
    fn seeded_directwrite_repaints_ranges_on_cached_text() {
        let program = compile(super::MATCHES).with_directwrite();
        let mut view = Display::open(&program, (380, 140), 96, || {}).unwrap();
        for (dark, color) in [(false, 0xff00ff00), (true, 0xffff0000)] {
            view.host.set_dark(dark);
            let marked = |v: &mut Display| {
                let pixels = &show(v, Expose).frame.pixels;
                let (marked, plain) = pixels[380 * 36..].split_at(380 * 52);
                assert!(!plain.contains(&color));
                // The fill and the white ground agree in one colour channel.
                // Glyph coverage in that channel must match the plain paragraph.
                assert!(marked.iter().zip(plain).all(|(a, b)| (a ^ b) & color == 0));
                marked.iter().position(|&p| p == color).unwrap() % 380
            };
            let first = marked(&mut view);
            click(&mut view, 30, 18);
            assert!(marked(&mut view) > first);
            click(&mut view, 30, 18);
        }
    }

    #[test]
    fn seeded_text_transform_draws_as_text_written_in_that_case() {
        let open = |transform: &str, [title, one, two]: [&str; 3]| {
            let source = format!(
                r##"component App:
  view:
    column align-items="flex-start" text-transform="{transform}":
      text "{title}" testId="title"
      text:
        text "{one} "
        strong "{two}"
      button "{title}"
"##
            );
            let program = compile(&source).with_directwrite();
            let mut display = Display::open(&program, (300, 160), 96, || {}).unwrap();
            let frame = show(&mut display, Expose).frame.clone();
            (display.host.text("title"), frame)
        };
        for (transform, written) in [
            ("uppercase", ["STRASSE AND A TITLE", "ONE", "TWO"]),
            ("lowercase", ["straße and a title", "one", "two"]),
            ("capitalize", ["Straße And A Title", "One", "TWo"]),
        ] {
            let shown = open(transform, ["Straße and a title", "one", "tWo"]);
            assert_eq!(shown.0.as_deref(), Some(written[0]));
            assert!(shown == open("none", written), "{transform}");
        }
    }

    #[test]
    fn seeded_directwrite_marks_each_visual_segment_after_an_emoji() -> windows::core::Result<()> {
        use windows::Win32::Graphics::DirectWrite::*;
        let frame = render_at(super::SEGMENTS, (156, 320), 96);
        let factory: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
        let format = exact_windows::LabelStyle {
            face: exact_windows::LabelFace {
                size: 24.,
                weight: 400,
                italic: false,
                family: 0,
                spacing: 0.,
                tabular: false,
                decoration: 0,
            },
            rtl: false,
            space: exact_scene::text::WhiteSpace::PreWrap,
            break_words: false,
            clamp: 0,
            balance: false,
            height: None,
        }
        .format(&factory)?;
        let text: Vec<_> = "🌊WWאבג\nWWWW WWWW WWWW WWWW WWWW WWWW"
            .encode_utf16()
            .collect();
        let layout = unsafe { factory.CreateTextLayout(&text, &format, 156., 320.)? };
        let mut lines = DWRITE_TEXT_METRICS::default();
        unsafe { layout.GetMetrics(&mut lines)? };
        assert!(lines.lineCount > 5);
        // Each cell centre is independent of the painter's range query.
        // The second W and the first Hebrew letter are visually separated.
        for at in (2..7).chain((8..text.len() as u32).step_by(5)) {
            let (mut x, mut y) = (0., 0.);
            let mut hit = DWRITE_HIT_TEST_METRICS::default();
            unsafe { layout.HitTestTextPosition(at, false, &mut x, &mut y, &mut hit)? };
            let x = (hit.left + hit.width * 0.5) as i32;
            let y = (hit.top + hit.height * 0.5) as i32;
            let marked = matches!(at, 3 | 4 | 8..);
            assert_eq!(
                frame.pixel(x, y),
                Some(if marked { 0xff00ff00 } else { 0xffffffff }),
                "unit {at}"
            );
        }
        Ok(())
    }

    #[test]
    fn seeded_directwrite_takes_the_direction_from_the_paragraph() {
        let page = |own: &str, first: &str| {
            render(&format!(
                r##"component App:
  view:
    column width=372 background-color="#ffffff":
      text width=372 font-size=24 {own}:
        text "אבג" {first}
        text " and more"
"##
            ))
        };
        let rtl = r#"direction="rtl""#;
        assert!(page("", rtl) == page("", ""));
        assert!(page(rtl, "") != page("", ""));
    }

    #[cfg(feature = "quads")]
    #[test]
    fn seeded_joined_runs_reach_the_device_in_order() {
        for source in [super::MATCHES, super::STYLED] {
            let program = compile(source).with_directwrite();
            let mut device = Display::open(&program, (380, 162), 96, || {}).unwrap();
            let message = device.targets().capture(Expose);
            let check = |base: Frame,
                         quads: Vec<display::paint::Quad>,
                         _,
                         text: exact_windows::TextLayer| {
                assert!(text.len() > 0);
                assert!(quads.iter().any(|q| q.rgba == 0x00ff00ff), "missing mark");
                Ok((base, quads))
            };
            device.composed_text(message, None, check).unwrap();
        }
    }

    #[test]
    fn seeded_directwrite_keeps_inline_ink_separate_from_backgrounds() {
        let frame = render_at(super::STYLED, (240, 162), 96);
        let (first, rest) = frame.pixels.split_at(240 * 36);
        // The red A and black C flank a green space and the invisible B.
        let red = first
            .iter()
            .position(|&p| p >> 16 == 0xffff && p & 255 < 200)
            .unwrap()
            % 240;
        let gap = first.iter().position(|&p| p == 0xff00ff00).unwrap() % 240;
        let black = first
            .iter()
            .position(|&p| p < 0xffc80000 && p & 255 == p >> 8 & 255)
            .unwrap()
            % 240;
        assert!(red < gap && gap < black);
        let transparent = &rest[..240 * 36];
        assert!(transparent.contains(&0xff00ff00));
        assert!(transparent
            .iter()
            .all(|&p| matches!(p, 0xff00ff00 | 0xffffffff)));
    }

    #[test]
    fn seeded_directwrite_keeps_the_opacity_of_each_run() {
        let page = |middle: &str| {
            render(&format!(
                r##"component App:
  view:
    column width=372 background-color="#ffffff":
      text width=372 font-size=24:
        text "Red " color="#ff0000"
        text "dim" {middle}
        text " black"
"##
            ))
        };
        let solid = page("");
        for (opacity, color) in [("0", "#00000000"), ("0.2", "#00000033")] {
            let faded = page(&format!("opacity={opacity}"));
            assert!(faded != solid);
            assert!(faded == page(&format!(r#"color="{color}""#)), "{opacity}");
        }
    }

    #[test]
    fn seeded_directwrite_paints_the_implied_weight_that_layout_measured() {
        let page = |text: &str| {
            render(&format!(
                "component App:\n  view:\n    column width=372 background-color=\"#ffffff\":\n      {text}\n"
            ))
        };
        let paragraph = |first: &str| {
            page(&format!(
                "text width=372 font-size=24:\n        {first}\n        text \"Ticket\""
            ))
        };
        let strong = paragraph("strong \"Find \"");
        assert!(strong == paragraph("text \"Find \" font-weight=700"));
        assert!(strong != paragraph("text \"Find \""));
    }

    #[test]
    fn seeded_directwrite_marks_only_the_lines_that_a_clamp_shows() {
        let page = |clamp: &str| {
            let frame = render(&format!(
                r##"component App:
  view:
    column width=372 background-color="#ffffff":
      text width=120 font-size=24 color="transparent" {clamp}:
        text "one two three "
        text "four five six" background-color="#00ff00"
"##
            ));
            frame.pixels.contains(&0xff00ff00)
        };
        assert!(page("") && !page("line-clamp=1"));
    }

    #[test]
    fn seeded_directwrite_evens_out_lines_only_for_balance() {
        let page = |wrap: &str| {
            render(&format!(
                r##"component App:
  view:
    column width=372 background-color="#ffffff":
      text "Balanced headlines avoid an awkward short orphan word" width=240 font-size=16 text-wrap="{wrap}"
"##
            ))
        };
        let ordinary = page("auto");
        assert!(page("pretty") == ordinary);
        assert!(page("balance") != ordinary);
    }

    #[test]
    fn seeded_directwrite_takes_the_line_height_of_an_empty_first_run() {
        let page = |text: &str| {
            render(&format!(
                "component App:\n  view:\n    column width=372 background-color=\"#ffffff\":\n      text {text}\n"
            ))
        };
        let joined = page("width=372:\n        text \"\" line-height=3\n        text \"Ticket\"");
        assert!(joined == page("\"Ticket\" width=372 line-height=3"));
        assert!(joined != page("\"Ticket\" width=372"));
    }

    fn colored(frame: &Frame) -> bool {
        frame.pixels.iter().any(|pixel| {
            let [_, r, g, b] = pixel.to_be_bytes();
            r != g || g != b
        })
    }

    #[cfg(exact_markdown_labels)]
    #[test]
    fn seeded_markdown_styles_follow_the_displayed_utf16_ranges() {
        for marked in ["**Ticket**", "*Ticket*", "`Ticket`", "~~Ticket~~"] {
            let program = compile(&format!(r##"component App:
  state rich = false
  action toggle:
    rich = !rich
  view:
    column width=380 background-color="#ffffff":
      button "Switch" width=72 height=32 press=toggle
      text (rich ? "🌊 {marked} for two" : "🌊 Ticket for two") testId="words" markup="markdown" width=360 height=48 font-size=22 white-space="pre-wrap"
"##)).with_directwrite();
            let mut view = Display::open(&program, (380, 120), 96, || {}).unwrap();
            let ink = |display: &mut Display| {
                let frame = show(display, Expose).frame.clone();
                assert_eq!(
                    display.host.text("words").as_deref(),
                    Some("🌊 Ticket for two")
                );
                frame.pixels[32 * 380..80 * 380].to_vec()
            };
            let plain = ink(&mut view);
            click(&mut view, 30, 18);
            let styled = ink(&mut view);
            assert!(plain != styled, "missing style in {marked}");
            assert!(
                plain
                    .chunks(380)
                    .zip(styled.chunks(380))
                    .all(|(a, b)| a[..24] == b[..24]),
                "emoji changed in {marked}"
            );
            click(&mut view, 30, 18);
            assert!(ink(&mut view) == plain, "kept {marked}");
        }
    }

    #[cfg(exact_markdown_labels)]
    #[test]
    fn seeded_markdown_measurement_tracks_headings_and_wrapping() {
        let app = compile(
            r##"component App:
  view:
    column width=200 background-color="#ffffff":
      head title="Arrivals"
      text "Next train" testId="plain" markup="markdown" font-size=20
      text "# Next train" testId="heading" markup="markdown" font-size=20
      text "File iiiiiiii" testId="body" markup="markdown" font-size=20 width=98
      text "File `iiiiiiii`" testId="code" markup="markdown" font-size=20 width=98
"##,
        )
        .with_directwrite();
        let mut view = Display::open(&app, (200, 200), 96, || {}).unwrap();
        show(&mut view, Expose);
        assert_eq!(view.host.title(), Some("Arrivals"));
        let height = |id| {
            let node = view.host.find(id).unwrap();
            view.host.snapshot().window_frame(node).unwrap().3
        };
        for (before, after) in [("plain", "heading"), ("body", "code")] {
            assert_eq!(view.host.text(before), view.host.text(after));
            assert!(height(after) > height(before), "{after}");
        }
    }

    #[test]
    fn seeded_focus_outlines_preserve_the_label_and_fill() {
        let app = compile(r##"component App:
  view:
    column background-color="#814097" width="100%" height="100%":
      box tabindex=0 display="flex" align-items="center" justify-content="center" width=100 height=32 border-radius=8 background-color="light-dark(#dee8fc,#283447)":
        text "B2" color="light-dark(#244996,#b3d1ff)" font-size=16
      button "Next" tabindex=0 appearance="none" width=100 height=32 background-color="#158970"
"##).with_directwrite();
        for (dpi, w, h) in [
            (96, 100, 32),
            (120, 125, 40),
            (144, 150, 48),
            (192, 200, 64),
        ] {
            for dark in [false, true] {
                let mut display = Display::open(&app, (w * 2, h * 3), dpi, || {}).unwrap();
                display.host.set_dark(dark);
                let before = show(&mut display, Expose).frame.clone();
                let tab = Stroke("Tab", Default::default(), false);
                let after = &show(&mut display, tab).frame;
                let (outer, inner) = if dark {
                    (0xffffffff, 0xff000000)
                } else {
                    (0xff000000, 0xffffffff)
                };
                let (x, y) = (w as i32 / 2, h as i32 / 2);
                let edge = (dpi as f32 / 48.).round() as i32;
                assert_eq!(after.pixel(x, 0), Some(outer));
                assert_eq!(after.pixel(x, edge), Some(inner));
                assert_eq!(after.pixel(0, 0), before.pixel(0, 0));
                for row in y / 2..3 * y / 2 {
                    for col in 10..2 * x - 10 {
                        assert_eq!(after.pixel(col, row), before.pixel(col, row));
                    }
                }
                let moved = &show(&mut display, tab).frame;
                assert_eq!(moved.pixel(x, 0), before.pixel(x, 0));
                assert_eq!(moved.pixel(x, 2 * y), Some(outer));
            }
        }
    }

    #[test]
    fn seeded_color_glyph_and_click_after_reflow() {
        let open = |plan: &_| Display::open(plan, (620, 460), 96, || {}).unwrap();
        let mut bitmap = open(&program());
        assert!(!colored(&show(&mut bitmap, Expose).frame));
        let mut display = open(&program().with_directwrite());
        let mut send = |input| {
            let image = show(&mut display, input);
            assert!(colored(&image.frame), "lost the color globe");
            image.controls[0].rect
        };
        let wide = send(Expose);
        let narrow = send(Resize((360, 660), 144));
        assert!(narrow.y > wide.y);
        assert_eq!(send(Expose), narrow);
        let x = (narrow.x + 8) * 3 / 2;
        let y = (narrow.y + 8) * 3 / 2;
        send(Down(x, y));
        send(Up(x, y));
        assert_eq!(display.host.text("status").as_deref(), Some("أهلاً وسهلاً"));
    }

    fn render(source: &str) -> Frame {
        render_at(source, (372, 320), 96)
    }

    #[track_caller]
    fn render_at(source: &str, pixels: (u32, u32), dpi: u32) -> Frame {
        let program = compile(source).with_directwrite();
        let mut display = Display::open(&program, pixels, dpi, || {}).unwrap();
        let mut shown = None;
        display
            .composed(
                display.targets().capture(Expose),
                None,
                |base, commands, dest| {
                    assert_eq!((base.width, base.height), dest);
                    assert!(commands.is_empty());
                    shown = Some(base.clone());
                    Ok((base, commands))
                },
            )
            .unwrap();
        shown.unwrap()
    }

    #[cfg(feature = "quads")]
    #[test]
    fn seeded_an_animated_window_measures_with_directwrite() {
        let source = r#"component App:
  view:
    column width=200 height=80 align-items="flex-start":
      text "iiii" testId="word" font-size=20
"#;
        let width = |host: &display::Host| {
            let node = host.find("word").unwrap();
            host.snapshot().window_frame(node).unwrap().2.to_string()
        };
        let program = compile(source).with_directwrite();
        let still = Display::open(&program, (200, 80), 96, || {}).unwrap();
        // The error of its first sample ends the window.
        let animation = exact_windows::Animation::new(move |host, _, _| Err(width(host)));
        let plan = contract::compile(source).unwrap();
        let animated = exact_windows::run_animated(plan, animation);
        assert_eq!(animated, Err(width(&still.host)));
    }

    #[test]
    fn seeded_emergency_break_moves_the_next_row_and_paints_the_suffix() {
        let lines = |space, wrap| {
            let frame = render(&format!(
                r##"component App:
  view:
    column width=200 height=300 background-color="#ffffff":
      text "WWWWWWWWWWWW" width=64 font-size=20 white-space="{space}" overflow-wrap="{wrap}"
      box width=64 height=4 background-color="#0000ff"
"##
            ));
            let rows = frame.pixels.chunks_exact(frame.width as usize);
            let next = rows
                .clone()
                .position(|row| row.contains(&0xff0000ff))
                .unwrap();
            let ink = rows
                .take(next)
                .rposition(|row| row[..64].iter().any(|&px| px != 0xffffffff))
                .unwrap();
            (next, ink)
        };
        let single = lines("normal", "normal");
        for (space, wrap) in [("normal", "break-word"), ("pre-wrap", "anywhere")] {
            let (next, ink) = lines(space, wrap);
            assert!(next > single.0 && ink > single.0, "{space} {wrap}");
        }
        assert_eq!(lines("nowrap", "break-word"), single);
        assert_eq!(lines("pre", "anywhere"), single);
    }

    #[test]
    fn seeded_fractional_boxes_paint_the_lines_layout_measured() {
        // One of these widths rounds up to fit a letter that its snapped edges do not.
        for width in (56..96).map(|w| w as f32 + 0.5) {
            let frame = render(&format!(
                r##"component App:
  view:
    column width=200 height=300 box-sizing="border-box" padding="0px 0px 0px 0.5px" background-color="#ffffff":
      text "WWWWWWWWWWWW" width={width} font-size=20 overflow-wrap="break-word"
      box width=64 height=4 background-color="#0000ff"
"##
            ));
            let rows = frame.pixels.chunks_exact(frame.width as usize).take(300);
            let bar = rows.clone().filter(|row| row[32] == 0xff0000ff).count();
            assert_eq!(bar, 4, "text covers the next row at {width}");
            let mut below = rows.skip_while(|row| row[32] != 0xff0000ff).skip(4);
            assert!(
                below.all(|row| row[..200].iter().all(|&px| px == 0xffffffff)),
                "a line of {width} was painted below the box layout gave it"
            );
        }
    }

    #[test]
    fn seeded_a_word_wider_than_its_box_breaks_only_when_asked() {
        let source = |wrap: &str| {
            format!(
                r##"component App:
  view:
    column width=240 height=200 background-color="#ffffff" align-items="start":
      text "WWWWWWWWWWWWWWWWWWWWWWWW" width=100 font-size=21 {wrap} testId="word"
"##
            )
        };
        let height = |wrap: &str| {
            let app = compile(&source(wrap)).with_directwrite();
            let mut view = Display::open(&app, (240, 200), 96, || {}).unwrap();
            show(&mut view, Expose);
            let node = view.host.find("word").unwrap();
            view.host.snapshot().window_frame(node).unwrap().3
        };
        let whole = height("");
        for wrap in ["break-word", "anywhere"] {
            assert!(height(&format!("overflow-wrap=\"{wrap}\"")) >= 3. * whole);
        }
        // Painting breaks it where measuring did.
        let frame = render_at(&source("overflow-wrap=\"anywhere\""), (240, 200), 96);
        let inked = |x: usize| (0..200).any(|y| frame.pixels[y * 240 + x] != 0xffffffff);
        assert!(inked(50) && !(102..240).any(inked));
    }

    #[test]
    fn seeded_ellipsis_is_distinct_from_clipping_in_the_same_cache() {
        let source = r##"component App:
  view:
    column width=240 height=120 background-color="#ffffff":
      text "WWWWWWWWWWWWWWWWWWWWWWWW" width=150 height=40 font-size=21 white-space="nowrap" overflow="hidden"
      text "WWWWWWWWWWWWWWWWWWWWWWWW" width=150 height=40 font-size=21 white-space="nowrap" overflow="hidden" text-overflow="ellipsis"
      text "WWWWWWWWWWWWWWWWWWWWWWWW" width=150 height=40 font-size=21 white-space="nowrap" overflow="hidden"
"##;
        for scale in [1, 2] {
            let frame = render_at(source, (240 * scale, 120 * scale), 96 * scale);
            let strip = (frame.width * 40 * scale) as usize;
            let (clip, rest) = frame.pixels.split_at(strip);
            let (short, again) = rest.split_at(strip);
            assert!(clip == again);
            let different = clip
                .iter()
                .zip(short)
                .enumerate()
                .filter_map(|(i, (a, b))| (a != b).then_some(i as u32 % frame.width))
                .collect::<Vec<_>>();
            assert!(!different.is_empty(), "missing ellipsis at scale {scale}");
            let extent = |pixels: &[u32]| {
                pixels
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| **p != 0xffffffff)
                    .map(|(i, _)| i as u32 % frame.width)
                    .max()
            };
            assert!(
                different
                    .iter()
                    .all(|x| (80 * scale..150 * scale).contains(x)),
                "scale {scale}, differing {:?} to {:?}, last ink {:?} vs {:?}",
                different.iter().min(),
                different.iter().max(),
                extent(clip),
                extent(short)
            );
        }
    }

    #[test]
    fn a_line_shrinks_to_its_box_before_it_is_cut_off() {
        let line = |styles: &str| {
            render(&format!(
                r##"component App:
  view:
    column width=372 background-color="#ffffff":
      text "WWWWWWWWWWWW" width=150 height=40 font-size=21 white-space="nowrap" {styles}
"##
            ))
        };
        let extent = |frame: &Frame| {
            let inked = frame.pixels.iter().enumerate();
            let inked = inked.filter(|(_, pixel)| **pixel != 0xffffffff);
            inked.map(|(i, _)| i as u32 % frame.width).max().unwrap()
        };
        let cut = r#"overflow="hidden" text-overflow="ellipsis""#;
        assert!(extent(&line("")) > 150);
        let shrunk = line(r#"text-fit="shrink 30%""#);
        assert!(
            (140..=150).contains(&extent(&shrunk)),
            "{}",
            extent(&shrunk)
        );
        assert!(line(&format!(r#"{cut} text-fit="shrink 30%""#)) == shrunk);
        // Still too wide at its limit, so it is cut off there.
        let limit = line(&format!(r#"{cut} text-fit="shrink 90%""#));
        assert!(limit != shrunk && limit != line(cut));
    }

    #[test]
    fn measured_and_painted_lines_share_the_authored_height() {
        let source = r##"component App:
  view:
    column(font-size=14, white-space="pre", color="#000000"):
      text("Oak\nOak", height=64, line-height="19px")
      text("Oak\nOak", height=64, line-height="27px")
      text("Oak\nOak", line-height="22px")
      box(width=1, height=1, background-color="#0000ff")
"##;
        let frame = render(source);
        let ink = |y| (0..40).any(|x| frame.pixel(x, y).unwrap() & 0xff < 128);
        let tops: Vec<_> = (0..172)
            .filter(|&y| ink(y) && (y == 0 || !ink(y - 1)))
            .collect();
        assert_eq!(tops.len(), 6);
        for (pair, height) in tops.chunks_exact(2).zip([19, 27, 22]) {
            assert_eq!(pair[1] - pair[0], height);
        }
        assert_eq!(frame.pixel(0, 172), Some(0xff0000ff));
    }

    #[test]
    fn seeded_same_text_keeps_its_own_style_alignment_and_bounds() {
        let rows = [
            ("Ticket", 20, "left", 220, "#000000"),
            ("Ticket", 20, "right", 220, "#000000"),
            ("Ticket", 28, "right", 220, "#000000"),
            ("Ticket", 28, "right", 160, "#000000"),
            ("Ticket", 28, "right", 160, "#ff0000"),
            ("Guest", 28, "right", 160, "#ff0000"),
        ];
        let source = |first: usize| {
            let mut s = String::from("component App:\n  view:\n    column:\n");
            for &(text, size, align, width, color) in &rows[first..] {
                s.push_str(&format!(
                    "      text(\"{text}\", height=48, width={width}, font-size={size}, text-align=\"{align}\", color=\"{color}\")\n"
                ));
            }
            s
        };
        let full = render(&source(0));
        let line = 372 * 48;
        for i in 1..rows.len() {
            let fresh = render(&source(i));
            let expected = &fresh.pixels[..line];
            assert!(expected.iter().any(|&p| p != 0xffffffff));
            assert!(expected == &full.pixels[i * line..][..line], "row {i}");
        }
    }

    #[test]
    fn a_hidden_run_is_not_painted_with_its_paragraph() {
        let paragraph = |run: &str| {
            render(&format!(
                r##"component App:
  view:
    column align-items="flex-start" background-color="#ffffff":
      text font-size=22:
        text "Ticket "
        {run}
        text "two"
"##
            ))
        };
        let plain = paragraph("text \"for \"");
        let hidden = paragraph("text \"for \"\n        text \"nobody or \" display=\"none\"");
        assert!(plain.pixels == hidden.pixels);
        let shown = paragraph("text \"for \"\n        text \"nobody or \"");
        assert!(plain.pixels != shown.pixels);
    }

    #[test]
    fn seeded_field_stays_centered_after_matching_text() {
        use display::paint::{paint_native, Surface};
        use exact_windows::{Host, Labels};

        let source = r#"component App:
  view:
    column:
      text("Ticket", white-space="pre", font-size=16, width=112, height=46)
      input placeholder="Ticket" aria-label="Ticket" font-size=16 width=120 height=48
"#;
        let mut labels = Labels::new().unwrap();
        let plan = contract::compile(source).unwrap();
        let host: Host = Host::boot(plan, "/", (), Default::default(), (120, 94)).unwrap();
        let frame = paint_native(&host.view(), Surface::default(), &mut labels).frame;
        labels.check().unwrap();
        let first_ink = |y| {
            (0..46)
                .position(|dy| (12..80).any(|x| frame.pixel(x, y + dy) != frame.pixel(97, y + dy)))
                .unwrap()
        };
        assert!(first_ink(47) > first_ink(0) + 5);
    }

    /// Chromium places both hints this way at every size here, with and without a line height.
    #[cfg(feature = "forms")]
    #[test]
    fn a_hint_with_its_own_size_sits_where_chromium_draws_it() {
        use display::paint::{paint_native, Surface};
        use exact_windows::{Host, Labels};

        let mut labels = Labels::new().unwrap();
        // The rows of the ink of "HH": the first, and the one after the last.
        let mut ink = |tag: &str, line: &str, size: u8, hint: u8, value: &str| {
            let source = format!(
                r##"component App:
  view:
    {tag} value="{value}" placeholder="HH" aria-label="Words" font-size={size}{line} color="#000000" background-color="#ffffff" border="0px solid #ffffff" padding=0 width=220 height=48:
      ::placeholder:
        color="#000000"
        font-size={hint}
"##
            );
            let plan = super::for_windows(&source);
            let host: Host = Host::boot(plan, "/", (), Default::default(), (220, 48)).unwrap();
            let frame = paint_native(&host.view(), Surface::default(), &mut labels).frame;
            labels.check().unwrap();
            let dark = |y: &i32| (0..220).any(|x| frame.pixel(x, *y).unwrap() & 255 < 128);
            let rows: Vec<_> = (0..48).filter(dark).collect();
            [rows[0], rows[rows.len() - 1] + 1]
        };
        let near = |a: i32, b: i32| (a - b).abs() <= 1;
        for line in ["", " line-height=\"24px\""] {
            for size in [16, 22] {
                for hint in [12, 28] {
                    let shown = ink("input", line, size, hint, "");
                    let typed = ink("input", line, size, hint, "HH");
                    assert!(
                        near(shown[1], typed[1]),
                        "{line} {size} {hint}: {shown:?} {typed:?}"
                    );
                    let cap = if hint == 12 { 9 } else { 20 };
                    assert!(near(shown[1] - shown[0], cap), "{size} {hint}: {shown:?}");
                    let shown = ink("textarea", line, size, hint, "");
                    let typed = ink("textarea", line, hint, hint, "HH");
                    assert!(
                        near(shown[0], typed[0]) && near(shown[1], typed[1]),
                        "textarea {line} {size} {hint}: {shown:?} {typed:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn seeded_native_ink_preserves_coverage_over_a_backdrop() {
        use display::paint::{paint_native, Surface};
        use exact_windows::{Host, Labels};

        let mut labels = Labels::new().unwrap();
        let plan = contract::compile(BLOCKS).unwrap();
        let size = (372, 320);
        let links = exact_core_link::dynamic_images(exact_core_plan::StyleColumn::Neutral);
        let host: Host = Host::boot_measured(
            plan,
            "/",
            (),
            Default::default(),
            size,
            links,
            labels.platform(),
        )
        .unwrap();
        let surface = Surface {
            backdrop: Some(host.find("base").unwrap()),
            dark: false,
        };
        let frame = paint_native(&host.view(), surface, &mut labels).frame;
        labels.check().unwrap();
        let [a, r, g, b] = frame.pixel(8, 24).unwrap().to_be_bytes();
        assert_eq!((a, g, b), (r, 0, 0));
        assert!((126..=130).contains(&a));
        assert_eq!(frame.pixel(100, 24), Some(0xff0000ff));
        assert_eq!(frame.pixel(365, 24), Some(0xffffffff));
        #[cfg(feature = "titlebar")]
        {
            labels.toolbar = Some(host.find("toolbar").unwrap());
            let shared = paint_native(&host.view(), surface, &mut labels).frame;
            assert_eq!(shared.pixel(100, 24), Some(0));
            let opaque = paint_native(&host.view(), Surface::default(), &mut labels).frame;
            assert_eq!(opaque.pixel(100, 24), Some(0xff0000ff));
            labels.check().unwrap();
        }
    }

    #[test]
    fn seeded_native_ink_respects_clip_opacity_and_paint_order() {
        let open = render(BLOCKS);
        let clipped = render(&BLOCKS.replace("border-radius=0", "border-radius=24"));
        let mut cut = 0;
        for y in 0..48 {
            for x in 0..360 {
                let before = open.pixel(x, y).unwrap();
                let after = clipped.pixel(x, y).unwrap();
                if (92..114).contains(&x) {
                    assert_eq!(after, 0xff0000ff);
                    continue;
                }
                if after != before {
                    assert_eq!(after, 0xffffffff);
                    assert!(!(24..336).contains(&x));
                    cut += 1;
                }
            }
        }
        assert!(cut > 40);
        for x in [8, 88, 120, 254, 255, 256, 257, 352] {
            let [alpha, red, green, blue] = clipped.pixel(x, 24).unwrap().to_be_bytes();
            assert_eq!((alpha, red, green), (255, 255, blue));
            assert!((126..=130).contains(&green), "column {x} has green {green}");
        }
        assert!(clipped
            .pixels
            .iter()
            .skip(48 * 372)
            .all(|&v| v == 0xffffffff));
    }

    #[test]
    fn seeded_native_label_and_title_each_reject_question_marks() {
        let source = include_str!("labels.contract");
        let actual = render(source);
        for (word, missing) in [("مرحبا", "?????"), ("שלום", "????")] {
            let replacement = render(&source.replace(word, missing));
            assert!(actual != replacement, "missing {word}");
        }
    }

    #[test]
    fn seeded_dpi_changes_repaint_from_layout_and_commit_on_success() {
        let program = compile(include_str!("tally.contract")).with_directwrite();
        let mut display = Display::open(&program, (320, 240), 96, || {}).unwrap();
        let first = show(&mut display, Expose).clone();
        let button = first.controls[0].rect;
        let old = display
            .targets()
            .capture(Down(2 * (button.x + 8), 2 * (button.y + 8)));
        let lost = display.dispatch(Resize((400, 300), 120), |frame, dest| {
            assert_eq!(
                (frame.width, frame.height),
                dest,
                "stretched a logical bitmap"
            );
            Err("refuse frame".into())
        });
        assert_eq!(lost.unwrap_err(), "refuse frame");
        assert!(display.host.presented().unwrap().frame == first.frame);
        for (pixels, dpi) in [((400, 300), 120), ((480, 360), 144), ((640, 480), 192)] {
            let mut seen = 0;
            display
                .dispatch(Resize(pixels, dpi), |frame, dest| {
                    seen += 1;
                    assert_eq!(dest, pixels);
                    assert_eq!((frame.width, frame.height), pixels);
                    if dpi == 192 {
                        let scaled = first.frame.scaled(2);
                        let heading = 100 * frame.width as usize;
                        assert!(scaled.pixels[..heading] != frame.pixels[..heading]);
                        assert!(frame.pixels[..heading].iter().any(|p| *p != 0xffffffff));
                    }
                    Ok(frame)
                })
                .unwrap();
            assert_eq!(seen, 1);
            assert_eq!(display.host.presented().unwrap().controls, first.controls);
            display
                .dispatch(Resize(pixels, dpi), |_, _| panic!("duplicate scale"))
                .unwrap();
        }
        let high = display.host.presented().unwrap().frame.clone();
        display
            .dispatch(Expose, |frame, _| {
                assert!(frame == high);
                Ok(frame)
            })
            .unwrap();
        display.deliver(old, |f, _| Ok(f)).unwrap();
        show(&mut display, Up((button.x + 8) * 2, (button.y + 8) * 2));
        assert_eq!(display.host.text("total").as_deref(), Some("Total: 0"));
        click(&mut display, 2 * (button.x + 12), 2 * (button.y + 10));
        assert_eq!(display.host.text("total").as_deref(), Some("Total: 1"));
    }

    #[test]
    fn seeded_fractional_border_is_a_hit_and_focus_covers_the_title() {
        use exact_windows::Held;
        let source = include_str!("tally.contract").replace("padding=16", "padding=5");
        let program = compile(&source).with_directwrite();
        let mut display = Display::open(&program, (401, 299), 120, || {}).unwrap();
        show(&mut display, Expose);
        assert_eq!(display.host.size(), (321, 239));
        let first = display.host.presented().unwrap();
        let button = first.controls[0].rect;
        assert_eq!(button.x, 5);
        let y = ((button.y + 24) * 299 + 119) / 239;
        let normal = first.frame.clone();
        assert_eq!((normal.width, normal.height), (401, 299));
        assert_eq!(normal.pixel(5, y), Some(0xffffffff));
        assert_eq!(normal.pixel(6, y), Some(0xff000000));
        let focused = &show(&mut display, Stroke("Tab", Held::default(), false)).frame;
        let mut title = 0;
        for x in 0..401 {
            let pixel = normal.pixel(x, y).unwrap();
            let diff = pixel ^ focused.pixel(x, y).unwrap();
            assert_eq!(diff, if (6..206).contains(&x) { 0xffffff } else { 0 });
            if (18..194).contains(&x) && pixel != 0xffffffff {
                title += 1;
            }
        }
        assert!(title > 0);
        for (x, expected) in [(5, "Total: 0"), (6, "Total: 1")] {
            click(&mut display, x, y);
            assert_eq!(display.host.text("total").as_deref(), Some(expected));
        }
    }

    #[test]
    fn seeded_scaled_tiles_keep_their_origin_under_a_clip() {
        let source = BLOCKS
            .replace("border-radius=0", "border-radius=24")
            .replace("width=360", "width=1440")
            .replace("width=900", "width=1800")
            .replace('█', "██");
        let frame = render_at(&source, (2196, 480), 144);
        assert_eq!(frame.pixel(1, 1), Some(0xffffffff));
        for x in [
            137, 138, 170, 171, 254, 255, 256, 257, 510, 511, 512, 513, 1022, 1023, 1024, 1025,
            2046, 2047, 2048, 2049,
        ] {
            let [_, r, g, b] = frame.pixel(x, 36).unwrap().to_be_bytes();
            if (138..171).contains(&x) {
                assert_eq!([r, g, b], [0, 0, 255]);
            } else {
                assert!(
                    r == 255 && g == b && (126..=130).contains(&g),
                    "blank at {x}"
                );
            }
        }
        assert_eq!(frame.pixel(270, 72), Some(0xffffffff));
    }
}

#[test]
fn seeded_hidden_text_clips_its_own_ink() {
    use display::{
        frame::Frame,
        paint::{Label, Native, Quad, View},
    };
    struct Capture(Vec<(i32, i32)>);
    impl Native for Capture {
        fn label(
            &mut self,
            _: &View<'_>,
            _: &mut Frame,
            label: Label<'_>,
            _: &mut Option<&mut Vec<Quad>>,
        ) -> bool {
            self.0.push((label.rect.w, label.clip.rect.w));
            true
        }
    }
    let source = r#"component App:
  view:
    column width=240 height=120:
      text "WWWWWWWWWWWWWWWWWWWWWWWW" width=150 height=40 font-size=21 white-space="nowrap" overflow="hidden" testId="clipped"
      text "WWWWWWWWWWWWWWWWWWWWWWWW" width=150 height=40 font-size=21 white-space="nowrap" testId="visible"
"#;
    let mut display =
        exact_windows::Display::open(&compile(source), (240, 120), 96, || {}).unwrap();
    display
        .dispatch(exact_windows::Input::Expose, |f, _| Ok(f))
        .unwrap();
    let mut capture = Capture(Vec::new());
    display
        .host
        .stage_native(Vec::new(), &mut capture, |_| Default::default());
    assert_eq!(capture.0, [(150, 150), (150, 240)]);
}

#[cfg(feature = "forms")]
#[test]
fn only_the_hint_of_an_empty_field_has_its_own_size() {
    use display::{
        frame::Frame,
        paint::{paint_native, Label, Native, Quad, Surface, View},
    };
    #[derive(Default)]
    struct Sizes(Vec<(String, Option<u8>)>);
    impl Native for Sizes {
        fn label(
            &mut self,
            view: &View<'_>,
            _: &mut Frame,
            label: Label<'_>,
            _: &mut Option<&mut Vec<Quad>>,
        ) -> bool {
            self.0.push((
                label.text.into(),
                label.hint_size(view, view.companion.node(label.id).unwrap()),
            ));
            true
        }
    }
    for tag in ["input", "textarea"] {
        let plan = for_windows(&format!(
            r#"component App:
  state words = ""
  action type(value: string):
    words = value
  view:
    {tag} value=words input=type placeholder="Hint" aria-label="Words" testId="words" font-size=22 width=200 height=48:
      ::placeholder:
        font-size=12
"#
        ));
        let mut host: exact_windows::Host =
            exact_windows::Host::boot(plan, "/", (), Default::default(), (200, 48)).unwrap();
        let words = host.find("words").unwrap();
        for (value, shown) in [
            ("", ("Hint", Some(12))),
            ("a", ("a", None)),
            ("", ("Hint", Some(12))),
        ] {
            host.enter(words, value.into()).unwrap();
            let mut sizes = Sizes::default();
            paint_native(&host.view(), Surface::default(), &mut sizes);
            assert_eq!(sizes.0, [(shown.0.to_owned(), shown.1)], "{tag}");
        }
    }
}

const SEGMENTS: &str = r##"component App:
  view:
    column background-color="#ffffff" width=156:
      text height=320 width=156 font-size=24 white-space="pre-wrap" color="transparent":
        text "🌊W"
        text "Wא" background-color="#00ff00"
        text "בג\n"
        text "WWWW WWWW WWWW WWWW WWWW WWWW" background-color="#00ff00"
"##;

const MATCHES: &str = r##"component App:
  state first = true
  action move:
    first = !first
  view:
    column background-color="#ffffff" width=380:
      button "Next" width=80 height=36 press=move
      text width=356 height=52 font-size=18 white-space="pre-wrap":
        text "🌊 "
        text "Ticket" background-color=(first ? "light-dark(#00ff00,#ff0000)" : "transparent")
        text " to town, "
        text "Ticket" background-color=(first ? "transparent" : "light-dark(#00ff00,#ff0000)")
      text "🌊 Ticket to town, Ticket" width=356 height=52 font-size=18 white-space="pre-wrap"
"##;

#[test]
fn seeded_inline_background_moves_without_reflow() {
    use exact_windows::{Display, Input::*};
    let wrapped = MATCHES
        .replace("pre-wrap", "normal")
        .replace("356", "128")
        .replace("🌊 ", "🌊   ");
    for source in [MATCHES, &wrapped] {
        let program = compile(source);

        let mut view = Display::open(&program, (380, 140), 96, || {}).unwrap();
        let paint = |v: &mut Display| {
            v.dispatch(Expose, |f, _| Ok(f)).unwrap();
            let pixels = &v.host.presented().unwrap().frame.pixels;
            let (marked, plain) = pixels[380 * 36..].split_at(380 * 52);
            assert!(plain.contains(&0xff000000));
            assert!(marked
                .iter()
                .zip(plain)
                .all(|(&a, &b)| a == b || (a == 0xff00ff00 && b == 0xffffffff)));
            marked
                .iter()
                .position(|&p| p == 0xff00ff00)
                .expect("missing inline background")
        };
        let first = paint(&mut view);
        for input in [Down(30, 18), Up(30, 18)] {
            view.dispatch(input, |f, _| Ok(f)).unwrap();
        }
        assert!(paint(&mut view) > first);
    }
}

const STYLED: &str = r##"component App:
  view:
    column width=240 background-color="#ffffff":
      text height=36:
        text ""
        text "A" color="#ff0000"
        text "   " background-color="#00ff00"
        text "B" opacity=0
        text "C"
      text height=36 color="transparent":
        text "🌊 "
        text background-color="#00ff00":
          text "Ticket "
        text " home"
      text height=36:
        text "Ticket" background-color="#00ff00"
        text ""
      text height=54 white-space="pre-wrap" color="transparent":
        text "A\n\nB" background-color="#00ff00"
"##;

#[test]
fn seeded_inline_runs_keep_ink_opacity_and_interior_space() {
    use display::{
        font,
        frame::{Clip, Frame, Rect, SQUARE},
    };
    use exact_windows::{Display, Input::Expose};
    let mut view = Display::open(&compile(STYLED), (240, 162), 96, || {}).unwrap();
    view.dispatch(Expose, |f, _| Ok(f)).unwrap();
    let actual = &view.host.presented().unwrap().frame;
    let mut expected = Frame::new(240, 162, 0xffffffff);
    let clip = Clip::to(expected.bounds());
    let advance = |s: &str| (font::width(s) + 1) as i32;
    let width = |s: &str| font::width(s) as i32;
    // Only a mark that ends its line leaves out the space after its last glyph.
    for (x, y, w) in [
        (advance("A"), 0, advance(" ")),
        (advance("🌊 "), 36, advance("Ticket ")),
        (0, 72, width("Ticket")),
        (0, 108, width("A")),
        (0, 144, width("B")),
    ] {
        expected.fill(
            Rect {
                x,
                y,
                w,
                h: font::LINE as i32,
            },
            SQUARE,
            clip,
            0x00ff00ff,
        );
    }
    for (x, y, text, ink) in [
        (0, 0, "A", 0xff0000ff),
        (advance("A B"), 0, "C", 0x000000ff),
        (0, 72, "Ticket", 0x000000ff),
    ] {
        expected.text(text, x, y, 1, clip, ink);
    }
    assert!(actual == &expected);
    let mut batch = Vec::new();
    let out = view
        .host
        .stage_static_layers::<true>(Vec::new(), &mut batch);
    assert!(out.frame.pixels.is_empty());
    let mut replay = Frame::new(240, 162, 0xffffffff);
    for q in batch {
        q.rasterize(&mut replay);
    }
    assert!(replay == expected);
}

#[cfg(windows)]
#[test]
fn a_prominent_button_paints_with_the_accent_and_its_contrasting_ink() {
    use exact_windows::{Display, Input::Expose};
    for (accent, fill, ink) in [
        ("#0000ff", 0xff0000ff, 0xffffffff),
        ("#00ff00", 0xff00ff00, 0xff000000),
    ] {
        let source = format!(
            r#"component App:
  view:
    column accent-color="{accent}":
      button "Go" buttonStyle="bordered-prominent" width=120 height=40
"#
        );
        let mut d = Display::open(&compile(&source), (120, 40), 96, || {}).unwrap();
        d.dispatch(Expose, |f, _| Ok(f)).unwrap();
        let frame = &d.host.presented().unwrap().frame;
        assert_eq!(frame.pixel(10, 20), Some(fill));
        assert!(frame
            .pixels
            .chunks_exact(120)
            .any(|row| row[40..80].contains(&ink)));
    }
}

#[cfg(windows)]
#[test]
fn captions_skip_hidden_subtrees_and_use_only_the_first_visible_alignment() {
    use exact_windows::{Display, Input::Expose};
    let source = r#"component App:
  view:
    column testId="root" direction="rtl":
      column display="none":
        text "Hidden"
      button flex-direction="column" width=180 testId="grade":
        text "   Title  "
        text "  שלום   " text-align="right"
"#;
    let mut d = Display::open(&compile(source), (200, 180), 96, || {}).unwrap();
    d.dispatch(Expose, |f, _| Ok(f)).unwrap();
    let view = d.host.view();
    let grade = d.host.find("grade").unwrap();
    let root = d.host.find("root").unwrap();
    for owner in [root, grade] {
        let words: Vec<_> = view.captions(owner).map(|(_, text)| text).collect();
        assert_eq!(words, ["Title", "שלום"]);
        assert_eq!(view.caption_alignment(owner), 2);
    }
    for (node, _) in view.captions(grade) {
        let facts = view.companion.node(node).unwrap().paragraph.unwrap();
        assert_eq!(facts.rtl, Some(true));
    }
}
