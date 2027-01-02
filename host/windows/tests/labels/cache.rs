use crate::{Display, Input::*, Program};
use windows::core::Interface;

const MARKS: &str = r##"component App:
  state first = true
  action move:
    first = !first
  view:
    column width=300:
      button "Next" width=80 height=36 press=move
      text:
        text "Ticket" background-color=(first ? "#00ff00" : "transparent")
        text " to Ticket"
      text:
        text "Red" color="#ff0000"
        text " and black"
"##;

/// The layouts held for one text, by identity.
fn held(display: &Display, text: &str) -> Vec<*mut std::ffi::c_void> {
    let labels = display.view.labels.as_ref().unwrap();
    let held = labels.layouts.values().filter(|l| l.text.as_ref() == text);
    held.map(|l| l.layout.as_raw()).collect()
}

#[test]
fn seeded_a_moving_mark_reuses_its_layout_and_mixed_ink_stays_out() {
    let plan = contract::compile(MARKS).unwrap();
    let program = Program::decode(&plan.encode(), "/").unwrap();
    let program = program.with_directwrite();
    let mut display = Display::open(&program, (300, 120), 96, || {}).unwrap();
    let marks = |d: &Display| {
        let pixels = &d.host.presented().unwrap().frame.pixels;
        pixels.contains(&0xff00ff00)
    };
    display.dispatch(Expose, |f, _| Ok(f)).unwrap();
    let before = held(&display, "Ticket to Ticket");
    assert!(before.len() == 1 && marks(&display));
    for input in [Down(30, 18), Up(30, 18), Expose] {
        display.dispatch(input, |f, _| Ok(f)).unwrap();
    }
    assert!(!marks(&display));
    assert_eq!(held(&display, "Ticket to Ticket"), before);
    // Its brushes belong to one render target.
    assert!(held(&display, "Red and black").is_empty());
}

const ROWS: &str = r##"component App:
  state warm = false
  action mark:
    warm = !warm
  view:
    column width=500 height="100%":
      button "Mark" width=80 height=30 press=mark
      list flex-grow=1 flex-basis=0:
        for n in range(40) key=n:
          li padding-top=3 padding-bottom=3:
            text `Message ${n}` font-weight=600 color=(warm ? "#aa3300" : "#000000")
            row gap=9:
              text "Reply" color="#33445588"
              text "Reply" color="#33445588"
              text `Here is the wide body of message ${n}, past the edge` white-space="nowrap"
"##;

/// Where the pixels of each kept label are.
fn kept(display: &Display) -> Vec<*const u32> {
    let labels = display.view.labels.as_ref().unwrap();
    let kept = labels.kept.labels.values();
    kept.map(|drawn| drawn.pixels.as_ptr()).collect()
}

fn open(source: &str, size: (u32, u32), dpi: u32) -> Display {
    let plan = contract::compile(source).unwrap();
    let program = Program::decode(&plan.encode(), "/").unwrap();
    let mut display = Display::open(&program.with_directwrite(), size, dpi, || {}).unwrap();
    display.dispatch(Expose, |f, _| Ok(f)).unwrap();
    display
}

#[test]
fn seeded_a_kept_label_shows_what_a_new_window_draws() {
    for (size, wide, dpi) in [
        ((260, 200), (420, 200), 96),
        ((325, 250), (525, 250), 120),
        ((520, 400), (840, 400), 192),
    ] {
        let act = |display: &mut Display, inputs: &[crate::Input]| {
            for &input in inputs {
                display.dispatch(input, |f, _| Ok(f)).unwrap();
            }
        };
        let press = [Down(20, 12), Up(20, 12)];
        let mut display = open(ROWS, size, dpi);
        let mut offset = 0.;
        let same = |display: &Display, (size, dpi), offset, warm: bool| {
            let mut fresh = open(ROWS, size, dpi);
            act(&mut fresh, if warm { &press } else { &[] });
            act(&mut fresh, &[Wheel(100, 150, offset)]);
            let [shown, fresh] = [display, &fresh].map(|d| d.host.presented().unwrap());
            assert_eq!(shown.scrollers, fresh.scrollers);
            assert!(shown.frame == fresh.frame, "{offset} at {dpi}, {warm}");
        };
        for step in [5., 38., 200., -23., 0.5] {
            let before = kept(&display);
            act(&mut display, &[Wheel(100, 150, step)]);
            offset += step;
            same(&display, (size, dpi), offset, false);
            if step == 5. {
                let after = kept(&display);
                let stay = before.iter().filter(|label| after.contains(label));
                assert_eq!(stay.count(), before.len(), "drawn again at {dpi}");
            }
        }
        act(&mut display, &press);
        same(&display, (size, dpi), offset, true);
        // At so near a scale, a label at the left edge still covers the same pixels.
        for (size, dpi) in [(wide, dpi), (wide, dpi - 1)] {
            act(&mut display, &[Resize(size, dpi)]);
            same(&display, (size, dpi), offset, true);
        }
    }
}

#[test]
fn seeded_a_label_larger_than_the_frame_is_drawn_without_being_kept() {
    // Some lines have ink at both edges of the frame, so a run could go on into the next line.
    for (ink, dpi) in [("#223344", 96), ("#22334480", 96), ("#223344", 192)] {
        let source = format!(
            r#"component App:
  view:
    column width=200 height=120:
      text "mil ———" font-size=72 line-height="60px" white-space="nowrap" color="{ink}"
"#
        );
        let [short, tall] =
            [50, 120].map(|height| open(&source, (200 * dpi / 96, height * dpi / 96), dpi));
        assert!(kept(&short).is_empty() && kept(&tall).len() == 1);
        let [short, tall] = [&short, &tall].map(|d| &d.host.presented().unwrap().frame.pixels);
        assert!(short.iter().any(|&p| p != short[0]));
        assert!(short[..] == tall[..short.len()], "{ink} at {dpi}");
    }
}

#[test]
fn seeded_the_quick_blend_gives_the_pixels_of_the_exact_one() {
    for alpha in 0..=255 {
        for under in 0..=255 {
            for ink in [
                alpha << 24,
                alpha * 0x0101_0101,
                alpha << 24 | alpha / 2 << 8,
            ] {
                let pixel = 0xff00_0000 | under << 16 | (255 - under) << 8 | under;
                let mut exact = pixel;
                super::blend(&mut exact, ink, 255);
                assert_eq!(super::cover(pixel, ink), exact, "{ink:x} over {pixel:x}");
            }
        }
    }
}

#[test]
fn seeded_the_labels_that_enter_take_one_drawing() {
    // The CPU draws the button itself, and the walk records the labels after it.
    let source = r##"component App:
  view:
    column width=300 height="100%":
      text "Head"
      button "Next" width=80 height=30
      list flex-grow=1 flex-basis=0:
        for n in range(200) key=n:
          li height=24:
            text `Message ${n}` white-space="nowrap"
"##;
    let mut display = open(source, (300, 400), 96);
    let drawings = |display: &Display| {
        let labels = display.view.labels.as_ref().unwrap();
        labels.software.as_ref().unwrap().drawings
    };
    let before = (kept(&display).len(), drawings(&display));
    let wheel = Wheel(100, 200, 96.);
    display.dispatch(wheel, |f, _| Ok(f)).unwrap();
    assert!(kept(&display).len() >= before.0 + 4);
    assert_eq!(drawings(&display), before.1 + 1);
}

#[test]
fn seeded_each_way_to_draw_says_where() {
    use display::frame::{Clip, Drawn, Picture};
    use display::{Frame, Rect};
    let ground = 0xff10_2030;
    let picture = Picture {
        width: 2,
        height: 2,
        pixels: vec![0xff0000ff; 4],
    };
    let (round, square) = ([(9, 9); 4], [(0, 0); 4]);
    for (width, height) in [(1203, 611), (40, 50)] {
        let all = Clip::to(Frame::new(width as u32, height as u32, 0).bounds());
        let rect = Rect {
            x: width - 37,
            y: height - 45,
            w: 60,
            h: 30,
        };
        let draw: [&dyn Fn(&mut Frame); 7] = [
            &|f| f.fill(rect, square, all, 0xff0000ff),
            &|f| f.fill(rect, round, all, 0xff000080),
            &|f| f.border(rect, round, [2; 4], [0xff0000ff; 4], all),
            &|f| f.invert(rect, round, all),
            &|f| f.text("ab", 3, 17, 1, all, 0xff0000ff),
            &|f| f.text("ab", 3, 17, 2, all, 0xff000080),
            &|f| f.picture(&picture, rect, all),
        ];
        for (way, draw) in draw.iter().enumerate() {
            let mut frame = Frame::new(width as u32, height as u32, 0x102030ff);
            frame.drawn = Drawn::new(frame.width, frame.height);
            draw(&mut frame);
            assert!(frame.pixels.iter().any(|&p| p != ground), "{way}");
            let restored = frame.drawn.restore(&mut frame.pixels, ground);
            assert!(frame.pixels.iter().all(|&p| p == ground), "{way}");
            assert!(width == 40 || restored < 9000, "{way}: {restored}");
        }
    }
}

#[test]
fn seeded_a_frame_restores_only_what_an_earlier_one_drew() {
    let list = r##"
      list flex-grow=1 flex-basis=0:
        for n in range(200) key=n:
          li height=60 padding=8:
            row gap=9:
              box width=30 height=30 border-radius=15 background-color="#5856d680"
              text `Message ${n}` white-space="nowrap" color="#667788c0"
"##;
    // The CPU draws these itself.
    let controls = r##"
      row gap=9:
        button "Next" width=80 height=30
        box width=50 height=30 border-width=2 border-color="#ff3b30" border-radius=8
"##;
    let step = |display: &mut Display, dark, by| {
        display.host.set_dark(dark);
        display.dispatch(Wheel(100, 200, by), |f, _| Ok(f)).unwrap();
        let shown = display.host.presented().unwrap().frame.clone();
        let filled = display.view.labels.as_ref().unwrap().ground.filled;
        (filled as f32 / shown.pixels.len() as f32, shown)
    };
    for head in ["\n", controls] {
        let source = format!(
            "component App:\n  view:\n    column width=\"100%\" height=\"100%\":{head}{}",
            &list[1..]
        );
        for (size, dpi) in [((901, 603), 96), ((1801, 1203), 192)] {
            let mut display = open(&source, size, dpi);
            let mut offset = 0.;
            // A frame uses the memory of the one before the last, if that has the same ground.
            for (by, dark, known) in [
                (40., false, false),
                (7., false, true),
                (300., false, true),
                (-90., true, false),
                (0.5, true, false),
                (33., true, true),
            ] {
                offset += by;
                let (share, shown) = step(&mut display, dark, by);
                let (_, fresh) = step(&mut open(&source, size, dpi), dark, offset);
                assert!(shown == fresh, "{offset} at {dpi}, {dark}");
                assert_eq!(share < 0.4, known, "{share} for {offset} at {dpi}, {dark}");
                assert!(share > 0.);
            }
        }
    }
}

#[test]
fn a_button_places_its_wrapped_title_and_updates_its_subtitle_once() {
    use windows::Win32::Graphics::DirectWrite::*;
    let source = r#"component App:
  state n = 0
  action grade:
    n = n + 1
  view:
    column:
      button width=120 press=grade flex-direction="column" text-align="left":
        text "Good work today" font-size=20
        text (n == 0 ? "4 days" : (n == 1 ? "9 days" : "twice"))
      button "Good" width=120 press=grade text-align="right"
"#;
    let mut d = open(source, (200, 240), 96);
    let metrics = |d: &Display, text: &str| {
        let labels = d.view.labels.as_ref().unwrap();
        let row = labels
            .layouts
            .values()
            .find(|r| r.text.as_ref() == text && r.frame == labels.frame)
            .unwrap();
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe { row.layout.GetMetrics(&mut m).unwrap() };
        m
    };
    let title = metrics(&d, "Good work today");
    assert!(title.lineCount > 1);
    assert!(metrics(&d, "Good").left > title.left);
    let controls = &d.host.presented().unwrap().controls;
    assert_eq!(controls.len(), 2);
    let rect = controls[0].rect;
    assert!(title.height + metrics(&d, "4 days").height + 1. <= rect.h as f32);
    let (x, y) = (rect.x + 10, rect.y + rect.h - 8);
    for input in [Down(x, y), Up(x, y), Expose] {
        d.dispatch(input, |f, _| Ok(f)).unwrap();
    }
    assert!(title.height + metrics(&d, "9 days").height + 1. <= rect.h as f32);
}

#[test]
fn locale_ranges_follow_the_run_after_collapsing_spaces() -> windows::core::Result<()> {
    use super::*;
    let measure = Measurer::new()?;
    let face = Face::styled(&exact_scene::text::ResolvedStyle::initial());
    let style = Style {
        face,
        space: WhiteSpace::Normal,
        rtl: false,
        break_words: false,
        balance: false,
        clamp: 0,
        height: None,
    };
    for inner in ["ja", "en"] {
        let mut runs = Runs::default();
        for (text, tag) in [("Read  ", "en"), (" 骨", inner)] {
            runs.push(text, style.space, face, None, Language::parse(tag));
        }
        assert_eq!(runs.plain(), inner == "en");
        let (layout, _) = measure.layout(&runs, &style, (200., 80.))?;
        for (pos, tag) in [(0, "en"), (5, inner)] {
            let mut locale = [0; 85];
            let mut range = DWRITE_TEXT_RANGE::default();
            unsafe { layout.GetLocaleName(pos, &mut locale, Some(&mut range))? };
            let end = locale.iter().position(|&c| c == 0).unwrap();
            assert_eq!(String::from_utf16(&locale[..end]).unwrap(), tag);
            if inner == "ja" {
                assert_eq!(
                    (range.startPosition, range.length),
                    (pos, if pos == 0 { 5 } else { 1 })
                );
            }
        }
    }
    Ok(())
}

#[test]
fn removing_the_inner_language_restores_the_paragraph_language() {
    let source = r#"component App:
  state own = true
  state seen = ""
  action read:
    seen = langOf("outer") + langOf("inner")
    own = false
  view:
    column:
      button "Read" width=100 height=40 press=read
      text lang="en" id="outer":
        text "Read "
        if own:
          text "骨" lang="ja" id="inner"
        else:
          text "骨" id="inner"
      text seen
"#;
    let mut d = open(source, (200, 180), 96);
    assert!(held(&d, "Read 骨").is_empty());
    for seen in ["enja", "enen"] {
        for input in [Down(10, 10), Up(10, 10), Expose] {
            d.dispatch(input, |f, _| Ok(f)).unwrap();
        }
        assert_eq!(held(&d, seen).len(), 1);
        assert_eq!(held(&d, "Read 骨").len(), 1);
    }
}

#[test]
fn a_line_gap_advances_only_the_baselines_after_the_first() {
    use windows::Win32::Graphics::DirectWrite::*;
    for text in ["山", "山\\n川\\n海"] {
        let measure = |style: &str| {
            let source = format!(
                "component App:\n  view:\n    text \"{text}\" white-space=\"pre-line\" {style}\n"
            );
            let display = open(&source, (200, 240), 96);
            let labels = display.view.labels.as_ref().unwrap();
            let layout = &labels.layouts.values().next().unwrap().layout;
            let mut lines = [DWRITE_LINE_METRICS::default(); 3];
            let mut count = 0;
            unsafe { layout.GetLineMetrics(Some(&mut lines), &mut count).unwrap() };
            assert_eq!(count, if text == "山" { 1 } else { 3 });
            (
                unsafe { layout.GetMaxHeight() },
                lines[0].baseline,
                lines[0].height,
            )
        };
        let (height, base, advance) = measure("");
        for style in [
            r#"line-height="calc(1lh + 4px)""#,
            r#"line-height="-exact-gap(4px)""#,
        ] {
            let extra = if text == "山" { 0. } else { 8. };
            assert_eq!(measure(style), (height + extra, base, advance + 4.));
        }
    }
}

#[test]
fn a_gap_stops_at_the_last_visible_line_with_a_clamp() {
    for (words, visible) in [("HH", 1), ("HH\\nHH", 2), ("HH\\nHH\\nHH", 2)] {
        let measure = |height: &str, dpi: u32| {
            let source = format!(
                r##"component App:
  view:
    column background-color="#ffffff":
      text "{words}" white-space="pre-line" line-clamp=2 color="#000000" {height}
"##
            );
            let width = 160 * dpi / 96;
            let d = open(&source, (width, 140 * dpi / 96), dpi);
            let row = d
                .view
                .labels
                .as_ref()
                .unwrap()
                .layouts
                .values()
                .next()
                .unwrap();
            let frame = &d.host.presented().unwrap().frame;
            let ink: Vec<_> = frame
                .pixels
                .chunks_exact(width as usize)
                .enumerate()
                .filter(|(_, row)| row.iter().any(|&p| p != 0xffffffff))
                .map(|(y, _)| y as i32)
                .collect();
            (row.shape.2, ink[0], *ink.last().unwrap())
        };
        let extra = 4 * (visible - 1);
        for dpi in [96, 120, 192] {
            let (height, top, bottom) = measure("", dpi);
            assert_eq!(
                measure(r#"line-height="calc(1lh + 4px)""#, dpi),
                (height + extra, top, bottom + extra * dpi as i32 / 96),
                "{words} at {dpi} DPI"
            );
        }
    }
}

#[test]
fn a_title_on_the_button_and_a_text_child_get_the_same_insets() {
    let show = |button: &str| {
        let source = format!("component App:\n  view:\n    column:\n      {button}\n");
        let d = open(&source, (160, 200), 96);
        let row = d
            .view
            .labels
            .as_ref()
            .unwrap()
            .layouts
            .values()
            .next()
            .unwrap();
        let mut metrics = super::DWRITE_TEXT_METRICS::default();
        unsafe { row.layout.GetMetrics(&mut metrics).unwrap() };
        assert_eq!(metrics.layoutWidth, 96.);
        assert!(metrics.lineCount > 1 && metrics.height <= metrics.layoutHeight);
        d.host.presented().unwrap().frame.clone()
    };
    let direct = show(r#"button "Go on without an account" width=120"#);
    let child = show("button width=120:\n        text \"Go on without an account\"");
    assert!(direct == child);
}

#[test]
fn a_stacked_caption_measures_collapsed_words_in_the_inherited_direction() {
    let source = r#"component App:
  view:
    column direction="rtl":
      button flex-direction="column" width=180:
        text "   Title  "
        text "  שלום   " text-align="right"
"#;
    let d = open(source, (200, 180), 96);
    let labels = d.view.labels.as_ref().unwrap();
    for text in ["Title", "שלום"] {
        let row = labels
            .layouts
            .values()
            .find(|r| r.text.as_ref() == text)
            .unwrap();
        let mut metrics = super::DWRITE_TEXT_METRICS::default();
        unsafe { row.layout.GetMetrics(&mut metrics).unwrap() };
        assert!(row.shape.0.rtl);
        assert_eq!(row.shape.4, 2);
        assert_eq!(row.shape.2, metrics.height.ceil() as i32);
    }
}
