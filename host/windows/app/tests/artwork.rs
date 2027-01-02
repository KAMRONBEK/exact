//! Pictures, symbols and drawings in the painted window (LLP 1271.003).
#![cfg(feature = "standard")]
#[path = "../../../../vector/tests/loops/desktop.rs"]
mod chart;
#[path = "../../../../vector/tests/dashes/desktop.rs"]
mod dashes;
#[path = "../../../linux/tests/photos/large.rs"]
mod large;
mod support;
use exact_linux::frame::Grid;
use exact_windows::Display;
use exact_windows_api::{describe, encode, Art, Runner};
use exact_windows_app::{check, Standard};
use large::{framed, jpeg, near, padded, png, striped, turned, TURNED};
use std::path::Path;
use support::*;

const GREEN: u32 = 0x008000;
const RED: u32 = 0xff0000;

#[test]
fn seeded_a_packed_picture_is_in_the_first_frame_at_its_own_size() {
    let source = r##"component App:
  state loads = 0
  state failures = 0
  state other = 0
  action loaded:
    loads = loads + 1
  action failed(reason: string):
    failures = failures + 1
  action bump:
    other = other + 1
  view:
    column width=200 align-items="start":
      image "assets/sample.png" testId="picture" load=loaded error=failed
      image "assets/sample.png" width=30 height=30 object-fit="contain" testId="fitted"
      text `${loads} ${failures} ${other}` testId="told"
      button press=bump testId="bump":
        text "Bump"
"##;
    let mut display = open(source);
    // Three bands of the test picture.
    assert_eq!(bounds(&display, "picture"), [0, 0, 40, 20]);
    assert_eq!(count(&display, "picture", RED), 400);
    // Fifteen rows of thirty, centred.
    assert_eq!(pixel(&display, 1, 21), 0xffffff);
    assert_ne!(pixel(&display, 1, 35), 0xffffff);
    assert_eq!(display.host.text("told").as_deref(), Some("1 0 0"));
    for _ in 0..2 {
        click(&mut display, "bump");
    }
    assert_eq!(display.host.text("told").as_deref(), Some("1 0 2"));
}

#[test]
fn seeded_a_picture_that_cannot_load_reports_one_error() {
    // Nothing listens on this port.
    let source = r##"component App:
  state address = "http://127.0.0.1:1/a.png"
  state failures = ""
  action failed(reason: string):
    failures = `${failures}${reason}.`
  action change:
    address = "http://127.0.0.1:1/b.png"
  view:
    column width=200 align-items="start":
      image `${address}` width=20 height=20 testId="picture" error=failed
      text failures testId="told"
      button press=change testId="change":
        text "Change"
"##;
    let (woke, wakes) = std::sync::mpsc::channel();
    let mut display = waking(source, move || woke.send(()).unwrap_or_default());
    let settle = |display: &mut Display<Standard>, told: &str| {
        while display.host.text("told").as_deref() != Some(told) {
            let limit = std::time::Duration::from_secs(20);
            wakes.recv_timeout(limit).expect("the picture's result");
            show(display);
        }
    };
    settle(&mut display, "error.");
    click(&mut display, "change");
    settle(&mut display, "error.error.");
}

#[test]
fn seeded_a_symbol_takes_its_size_from_font_and_its_colour_from_the_page() {
    let source = r##"component App:
  state on = false
  action flip:
    on = !on
  view:
    column width=200 align-items="start" color="light-dark(#008000,#ff0000)":
      image "symbol:sf/star.fill" font-size=(on ? 40 : 20) testId="inherits"
      image "symbol:sf/star.fill" color="#0000ff" width=30 height=30 testId="own"
      button press=flip testId="flip":
        text "Flip"
"##;
    let mut display = open(source);
    let shape = |display: &Display<Standard>, name: &str| {
        let all = colours(display, bounds(display, name));
        all.iter().map(|(_, n)| *n).sum::<usize>() - count(display, name, 0xffffff)
    };
    assert_eq!(bounds(&display, "inherits"), [0, 0, 20, 20]);
    assert!(count(&display, "inherits", GREEN) > 10);
    assert!(count(&display, "own", 0x0000ff) > 20);
    let ink = shape(&display, "inherits");
    display.host.set_dark(true);
    show(&mut display);
    assert!(count(&display, "inherits", RED) > 10);
    assert_eq!(count(&display, "inherits", GREEN), 0);
    display.host.set_dark(false);
    show(&mut display);
    assert_eq!(shape(&display, "inherits"), ink);
    click(&mut display, "flip");
    assert_eq!(bounds(&display, "inherits"), [0, 0, 40, 40]);
}

#[test]
fn seeded_a_plain_button_fits_its_caption_and_symbol() {
    let source = r##"component App:
  state on = false
  action flip:
    on = !on
  view:
    column width=200 align-items="start":
      button testId="text":
        text "Add"
      button testId="both":
        image "symbol:add"
        text "Add"
      button testId="after":
        text "Add"
        image "symbol:add"
      button testId="blank":
        text (on ? "New" : "")
        image "symbol:add"
        text "Add"
      button testId="icon" aria-label="Add one":
        image "symbol:add"
      button press=flip testId="long":
        text "A much longer caption"
"##;
    let display = open(source);
    let width = |name| bounds(&display, name)[2];
    assert_eq!(width("both"), width("text") + 16);
    assert!(width("long") > 2 * width("text"));
    // The caption is dark in both. The symbol adds its strokes on the left.
    let dark = |area| {
        let all = colours(&display, area);
        let ink = all.iter().filter(|(colour, _)| colour & 0xff < 0x60);
        ink.map(|(_, count)| count).sum::<usize>()
    };
    let (both, text) = (bounds(&display, "both"), bounds(&display, "text"));
    assert!(dark(both) > dark(text) + 20);
    let [x, y, w, h] = bounds(&display, "icon");
    let marks = |x, w| dark([x, y + 4, w, h - 8]);
    assert_eq!(marks(x + 4, w / 2 - 4), marks(x + w / 2, w / 2 - 4));
    assert!(marks(x + 4, w / 2 - 4) > 10);
    // The symbol stays on its side of the text.
    let columns = |name| {
        let [x, y, w, h] = bounds(&display, name);
        let ink = |at| dark([at, y + 4, 1, h - 8]);
        let all: Vec<_> = (x + 4..x + w - 4).map(ink).collect();
        let from = all.iter().position(|&n| n > 0).unwrap();
        let to = all.iter().rposition(|&n| n > 0).unwrap();
        all[from..=to].to_vec()
    };
    let icon = columns("icon");
    assert!(columns("both").starts_with(&icon));
    assert!(columns("blank").starts_with(&icon));
    assert!(columns("after").ends_with(&icon));
}

#[test]
fn a_symbol_and_its_title_stand_where_layout_counts_them() {
    let green = r##"image "symbol:add" -exact-tint-color="#008000""##;
    let button = |name: &str, styles: &str, children: [&str; 2]| {
        let [first, second] = children;
        format!("        button testId=\"{name}\" aria-label=\"Add\" {styles}:\n          {first}\n          {second}\n")
    };
    let title = r#"text "Add""#;
    let source = [
        "component App:\n  view:\n    column width=300 align-items=\"start\":\n".to_owned(),
        "      column align-items=\"start\":\n".to_owned(),
        button("title", "", [title, ""]),
        button("icon", "", [green, ""]),
        button("row", "", [green, title]),
        button("spaced", "gap=20", [green, title]),
        button("after", "gap=20", [title, green]),
        button("column", r#"flex-direction="column""#, [green, title]),
        button("tall", r#"flex-direction="column" gap=10"#, [green, title]),
        "      view direction=\"rtl\":\n".to_owned(),
        button("mirrored", r#"text-align="center" gap=20"#, [green, title]),
    ]
    .concat();
    let display = open(&source);
    // The left and top of the ink inside the border, from the middle of the button.
    let ink = |name: &str, symbol: bool| {
        let [x, y, w, h] = bounds(&display, name);
        let inked = |x, y| {
            let [_, r, g, b] = pixel(&display, x, y).to_be_bytes();
            r < 0x60 && b < 0x60 && (g >= r + 0x20) == symbol
        };
        let (xs, ys) = (x + 4..x + w - 4, y + 4..y + h - 4);
        let left = xs.clone().find(|&x| ys.clone().any(|y| inked(x, y)));
        let top = ys.clone().find(|&y| xs.clone().any(|x| inked(x, y)));
        [left.unwrap() - x - w / 2, top.unwrap() - y - h / 2]
    };
    // How far each part stands from where it is alone in a button.
    let moved = |name| {
        [(true, "icon"), (false, "title")].map(|(symbol, alone)| {
            let ([x, y], [from_x, from_y]) = (ink(name, symbol), ink(alone, symbol));
            [x - from_x, y - from_y]
        })
    };
    let width = bounds(&display, "title")[2] - 24;
    let height = 2 * moved("column")[0][1].abs();
    let near = |name, symbol: [i32; 2], title: [i32; 2]| {
        let found = moved(name).concat();
        let expected = [symbol, title].concat();
        let off = found.iter().zip(&expected).map(|(a, b)| (a - b).abs());
        assert!(off.max() <= Some(1), "{name}: {found:?}, not {expected:?}");
    };
    // The symbol is 16 pixels wide and high.
    near("row", [-width / 2, 0], [8, 0]);
    near("spaced", [-width / 2 - 10, 0], [18, 0]);
    for name in ["after", "mirrored"] {
        near(name, [width / 2 + 10, 0], [-18, 0]);
    }
    assert!((8..=24).contains(&height), "{height}");
    near("column", [0, -height / 2], [0, 8]);
    near("tall", [0, -height / 2 - 5], [0, 13]);
}

#[test]
fn a_gap_that_changes_in_a_button_of_fixed_width_moves_the_symbol() {
    let source = r##"component App:
  state apart = false
  action part:
    apart = true
  view:
    button press=part testId="add" width=200 gap=(apart ? 40 : 0):
      image "symbol:add"
      text "Add"
"##;
    let mut display = open(source);
    let left = |display: &Display<Standard>| {
        let [x, y, w, h] = bounds(display, "add");
        let ink = |x: i32| (y + 4..y + h - 4).any(|y| pixel(display, x, y) & 0xff < 0x60);
        (x + 4..x + w - 4).find(|&x| ink(x)).unwrap()
    };
    let together = left(&display);
    click(&mut display, "add");
    show(&mut display);
    assert!((left(&display) - (together - 20)).abs() <= 1);
}

#[test]
fn a_button_keeps_the_width_of_the_longest_title_it_names() {
    let mut display = open(
        r##"component App:
  state shown = false
  action flip:
    shown = !shown
  view:
    column width=300 align-items="start":
      button (shown ? "Hide" : "Reveal character") press=flip testId="kept" -exact-sizing-titles=["Hide", "Reveal character"]
      button (shown ? "Hide" : "Reveal character") testId="plain"
      button testId="marked" -exact-sizing-titles=["Hide", "Reveal character"]:
        image "symbol:search"
        text (shown ? "Hide" : "Reveal character")
      button testId="plain-marked":
        image "symbol:search"
        text (shown ? "Hide" : "Reveal character")
"##,
    );
    let long = bounds(&display, "kept")[2];
    assert_eq!(long, bounds(&display, "plain")[2]);
    let marked = bounds(&display, "marked")[2];
    assert_eq!(marked, bounds(&display, "plain-marked")[2]);
    assert!(marked > long);
    click(&mut display, "kept");
    assert_eq!(bounds(&display, "kept")[2], long);
    assert_eq!(bounds(&display, "marked")[2], marked);
    assert!(bounds(&display, "plain-marked")[2] < marked);
    assert!(bounds(&display, "plain")[2] < long);
}

#[test]
fn seeded_a_symbol_in_a_dark_button_uses_the_dark_colour() {
    let source = r##"component App:
  view:
    column width=200 align-items="start":
      button testId="icon" aria-label="Add one":
        image "symbol:sf/star.fill" -exact-tint-color="light-dark(#008000,#ff0000)"
"##;
    let mut display = open(source);
    assert!(count(&display, "icon", GREEN) > 10);
    display.host.set_dark(true);
    show(&mut display);
    assert!(count(&display, "icon", RED) > 10);
}

#[test]
fn seeded_state_recolours_one_drawing_and_leaves_its_neighbour() {
    let source = r##"component App:
  state on = false
  action flip:
    on = !on
  view:
    column width=200 align-items="start":
      for i in range(2) key=i:
        svg width=24 height=24 viewBox="0 0 24 24" fill=(on && i == 1 ? "red" : "green") testId=`mark-${i}`:
          path d="M4 4H20V20H4Z"
      row color="AccentColor":
        svg width=24 height=24 viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width=2 testId="accent":
          path d="M2 12H22"
      button press=flip testId="flip":
        text "Flip"
"##;
    let mut display = open(source);
    assert_eq!(count(&display, "mark-0", GREEN), 256);
    assert_eq!(count(&display, "mark-1", GREEN), 256);
    assert_eq!(count(&display, "accent", 0xffffff), 24 * 24 - 40);
    click(&mut display, "flip");
    assert_eq!(count(&display, "mark-0", GREEN), 256);
    assert_eq!(count(&display, "mark-1", RED), 256);
}

#[test]
fn seeded_a_package_without_a_picture_is_refused() {
    let source = r##"component App:
  view:
    column:
      image "assets/sample.png" testId="picture"
"##;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../apps/apple-images");
    let plan = contract::compile(source).unwrap();
    let bytes = encode(&describe(&root, false).unwrap(), &plan, &Art::default()).unwrap();
    let error = check(&bytes, Runner::Standard).err().unwrap();
    assert!(error.contains("assets/sample.png"), "{error}");
}

/// The window at twice the usual scale.
fn doubled(display: &Display<Standard>) -> exact_windows::Frame {
    struct Double;
    impl exact_windows::paint::Native for Double {
        fn grid(&self) -> Grid {
            Grid::new(SIZE, (SIZE.0 * 2, SIZE.1 * 2))
        }
    }
    display
        .host
        .stage_native(Vec::new(), &mut Double, |_| Default::default())
        .frame
}

#[test]
fn bound_shapes_and_their_dashes_agree_with_the_browser() {
    dashes::agrees_with_the_browser(|source| {
        let frame = doubled(&open(source));
        // Each drawing begins at the corner of the window.
        let (width, height) = (dashes::SIZE.0 as i32, dashes::SIZE.1 as i32);
        let places = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
        places
            .map(|(x, y)| frame.pixel(x, y).unwrap() as u8)
            .collect()
    });
}

#[test]
fn a_loop_paints_the_items_it_has_now_and_no_others() {
    let chart = |display: &Display<Standard>| -> Vec<_> {
        let places = (0..80).flat_map(|y| (0..120).map(move |x| (x, y)));
        places.map(|(x, y)| pixel(display, x, y)).collect()
    };
    let mut display = open(&chart::app());
    let mut before = Vec::new();
    for (i, still) in chart::stills().iter().enumerate() {
        if i > 0 {
            click(&mut display, &format!("show{i}"));
        }
        let shown = chart(&display);
        assert!(shown == chart(&open(still)), "state {i}");
        assert!(shown != before, "each state differs from the one before");
        before = shown;
    }
}

#[test]
fn a_shape_that_follows_state_is_drawn_again() {
    let source = r##"component App:
  state n = 2
  action flip:
    n = 6 - n
  view:
    column width=200 align-items="start":
      for i in range(2) key=i:
        svg width=24 height=24 viewBox="0 0 24 24" fill="red" testId=`bar-${i}`:
          rect x=4 y=4 width=(i == 1 ? 4 * n : 4) height=4
      svg width=24 height=24 viewBox="0 0 24 24" stroke="red" stroke-width=4 testId="dash":
        path d="M0 12H24" pathLength=6 stroke-dasharray=`${n} 6`
      button press=flip testId="flip":
        text "Flip"
"##;
    let mut display = open(source);
    for n in [2, 4, 2] {
        assert_eq!(count(&display, "bar-0", RED), 16);
        assert_eq!(count(&display, "bar-1", RED), 16 * n);
        assert_eq!(count(&display, "dash", RED), 16 * n);
        click(&mut display, "flip");
    }
}

#[test]
fn seeded_a_symbol_shows_everywhere_in_the_window_at_every_scale() {
    let source = r##"component App:
  view:
    column width=400 align-items="end":
      image "symbol:sf/star.fill" color="#0000ff" width=30 height=30 testId="far"
"##;
    let display = open(source);
    let ink = |frame: &exact_windows::Frame| {
        let blue = |p: &&u32| **p == 0xff0000ff;
        frame.pixels.iter().filter(blue).count()
    };
    let small = ink(&display.host.presented().unwrap().frame);
    assert!(small > 100, "{small}");
    let large = ink(&doubled(&display));
    assert!(large > small * 3, "{large} after {small}");
}

/// Open a page whose package holds `photo` as `assets/photo.jpg`, in a box that grows.
fn photo_page(photo: &[u8], source: &str) -> Page {
    photo_app(photo, &PHOTO.replace("SOURCE", source))
}

fn photo_app(photo: &[u8], source: &str) -> Page {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("assets")).unwrap();
    std::fs::write(root.path().join("assets/photo.jpg"), photo).unwrap();
    let app = describe(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../apps/apple-images"),
        false,
    );
    let plan = contract::compile(source).unwrap();
    Page::open(|wake| launch(root.path(), app.unwrap(), plan, None, wake))
}

const PHOTO: &str = r##"component App:
  state wide = false
  state told = ""
  action loaded:
    told = `${told}loaded.`
  action failed(reason: string):
    told = `${told}${reason}.`
  action grow:
    wide = true
  view:
    column align-items="start":
      button press=grow testId="grow":
        text "Grow"
      image "SOURCE" width=(wide ? 2000 : 80) height=(wide ? 1500 : 60) testId="photo" load=loaded error=failed
      text `told ${told}` testId="told"
"##;

fn corners_are(display: &Display<Standard>, expected: [[u8; 3]; 4], of: &str) {
    let [x, y, w, h] = bounds(display, "photo");
    let ends = [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)];
    for ((dx, dy), corner) in ends.into_iter().zip(expected) {
        let [_, r, g, b] = pixel(display, x + dx, y + dy).to_be_bytes();
        assert!(near([r, g, b], corner), "{of} at {dx},{dy}: {r},{g},{b}");
    }
}

#[test]
fn seeded_a_phones_photo_shows_upright_from_the_package_and_the_network() {
    let photo = jpeg(4000, 3000);
    for (orientation, corners) in (1..).zip(TURNED) {
        for bytes in [turned(&photo, orientation), png(400, 300, orientation)] {
            let web = serve(bytes.clone());
            for source in ["assets/photo.jpg", web.as_str()] {
                let mut page = photo_page(&bytes, source);
                page.says("told loaded.");
                show(&mut page.display);
                corners_are(&page.display, corners, &format!("{source} {orientation}"));
                assert_eq!(page.display.host.text("told").unwrap(), "told loaded.");
            }
        }
    }
}

#[test]
fn an_image_load_reports_each_upright_source_once_in_a_fixed_box() {
    let source = r#"component App:
  state second = false
  state told = ""
  action loaded(e: ImageLoadEvent):
    told = `${told}${e.naturalWidth}x${e.naturalHeight}.`
  action change:
    second = true
  view:
    column:
      image (second ? "NEXT" : "assets/photo.jpg") width=100 height=100 load=loaded
      button "Change" press=change testId="change"
      text told testId="told"
"#;
    let next = serve(png(40, 20, 1));
    let mut page = photo_app(
        &turned(&jpeg(4032, 3024), 6),
        &source.replace("NEXT", &next),
    );
    page.says("3024x4032.");
    click(&mut page.display, "change");
    page.says("40x20.");
    show(&mut page.display);
    assert_eq!(page.display.host.text("told").unwrap(), "3024x4032.40x20.");
}

#[test]
fn seeded_a_photo_keeps_the_size_of_its_file_in_the_layout() {
    let source = PHOTO.replace(
        "width=(wide ? 2000 : 80) height=(wide ? 1500 : 60) ",
        "width=80 ",
    );
    let apps = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../apps/apple-images");
    for (name, bytes) in [
        ("assets/photo.jpg", turned(&jpeg(4000, 3000), 6)),
        ("assets/photo.png", png(400, 300, 6)),
    ] {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("assets")).unwrap();
        std::fs::write(root.path().join(name), bytes).unwrap();
        let plan = contract::compile(&source.replace("SOURCE", name)).unwrap();
        let app = describe(&apps, false).unwrap();
        let mut page = Page::open(|wake| launch(root.path(), app, plan, None, wake));
        page.says("told loaded.");
        let [_, _, w, h] = bounds(&page.display, "photo");
        assert_eq!((w, h), (80, 107), "{name}");
    }
}

#[test]
fn seeded_a_picture_over_the_limit_reports_the_reason_once() {
    let photo = jpeg(4000, 3000);
    for (bytes, limit) in [
        (framed(&photo, 0xc0, 9000, 9000), "64 megapixels"),
        (framed(&photo, 0xc2, 4000, 3000), "and 4 megapixels"),
        (padded(&photo, 33 << 20), "larger than 32 MiB"),
    ] {
        let mut page = photo_page(&jpeg(8, 8), &serve(bytes));
        page.says(limit);
        for _ in 0..3 {
            show(&mut page.display);
        }
        let told = page.display.host.text("told").unwrap();
        assert_eq!(told.matches(limit).count(), 1, "{told}");
        assert!(!told.contains("loaded"));
    }
}

#[test]
fn seeded_a_photo_gets_more_pixels_when_its_box_grows() {
    let photo = striped(4000, 3000);
    let (asked, requests) = std::sync::mpsc::channel();
    let sent = photo.clone();
    let web = serve_each(move |turn| {
        asked.send(turn).unwrap();
        sent.clone()
    });
    for source in ["assets/photo.jpg", &web] {
        let mut page = photo_page(&photo, source);
        page.says("told loaded.");
        show(&mut page.display);
        click(&mut page.display, "grow");
        sharpens(&mut page, source);
        assert_eq!(page.display.host.text("told").unwrap(), "told loaded.");
    }
    // The larger picture comes from the file that the window kept.
    assert_eq!(requests.try_iter().collect::<Vec<_>>(), [0]);
}

#[test]
fn seeded_a_photo_stays_when_its_file_is_evicted_and_cannot_load_again() {
    // The window keeps 64 MiB of files, which is less than three of these.
    const SECOND: &str = r#"
      button press=add testId="add":
        text "Add"
      if more:
        image "SOURCE?second" width=8 height=8 load=loaded
        image "SOURCE?third" width=8 height=8 load=loaded
"#;
    let source = PHOTO.replace(
        "  action grow:",
        "  state more = false\n  action add:\n    more = true\n  action grow:",
    ) + SECOND;
    let photo = padded(&jpeg(4000, 3000), 25 << 20);
    let (asked, requests) = std::sync::mpsc::channel();
    let web = serve_each(move |turn| {
        asked.send(turn).unwrap();
        if turn < 3 {
            photo.clone()
        } else {
            b"gone".to_vec()
        }
    });
    let mut page = photo_app(&jpeg(8, 8), &source.replace("SOURCE", &web));
    page.says("told loaded.");
    show(&mut page.display);
    click(&mut page.display, "add");
    page.says("told loaded.loaded.loaded.");
    show(&mut page.display);
    while page.woken.try_recv().is_ok() {}
    click(&mut page.display, "grow");
    let limit = std::time::Duration::from_secs(20);
    for turn in 0..4 {
        assert_eq!(requests.recv_timeout(limit), Ok(turn));
    }
    page.woken.recv_timeout(limit).unwrap();
    // A picture that wanted more again would ask at once.
    while page.woken.recv_timeout(limit / 100).is_ok() {
        send(&mut page.display, exact_windows::Input::Tick);
        show(&mut page.display);
    }
    assert!(requests.try_recv().is_err());
    let [x, y, ..] = bounds(&page.display, "photo");
    let [_, r, g, b] = pixel(&page.display, x, y).to_be_bytes();
    assert!(near([r, g, b], TURNED[0][0]), "{r},{g},{b}");
    assert_eq!(
        page.display.host.text("told").unwrap(),
        "told loaded.loaded.loaded."
    );
}

#[test]
fn seeded_a_photo_of_any_shape_or_length_settles_when_its_box_grows() {
    const MIB: usize = 1 << 20;
    for (photo, of) in [
        (jpeg(9000, 400), "a panorama below 4 megapixels"),
        (padded(&jpeg(2400, 1600), 9 * MIB), "a file above 8 MiB"),
        (padded(&jpeg(4000, 3000), 20 * MIB), "a photo above both"),
    ] {
        let (asked, requests) = std::sync::mpsc::channel();
        let web = serve_each(move |turn| {
            asked.send(turn).unwrap();
            photo.clone()
        });
        let mut page = photo_page(&jpeg(8, 8), &web);
        page.says("told loaded.");
        show(&mut page.display);
        click(&mut page.display, "grow");
        let quiet = std::time::Duration::from_secs(1);
        let mut woken = 0;
        while page.woken.recv_timeout(quiet).is_ok() {
            send(&mut page.display, exact_windows::Input::Tick);
            show(&mut page.display);
            woken += 1;
            assert!(woken < 9, "{of} never settles");
        }
        assert_eq!(requests.try_iter().collect::<Vec<_>>(), [0], "{of}");
        assert_eq!(page.display.host.text("told").unwrap(), "told loaded.");
    }
}

#[test]
fn record_icons_paint_the_portable_role() {
    let root = tempfile::tempdir().unwrap();
    let entry = root.path().join("app.contract");
    std::fs::write(
        root.path().join("app.forma"),
        "forma editor\nicons\n  icon.gestures = icon(sf \"hand.tap\", role \"pencil\")\n",
    )
    .unwrap();
    for list in ["state entries: Entry[]", "derive entries"] {
        let source = format!(
            r##"type Entry = {{ icon: string }}
component App:
  {list} = [Entry(icon="symbol:icon.gestures")]
  view:
    column align-items="start" color="#008000":
      image "symbol:pencil" width=32 height=32 testId="control"
      for entry in entries key=entry.icon:
        image entry.icon width=32 height=32 testId="token"
"##
        );
        std::fs::write(&entry, source).unwrap();
        let plan = contract::compile_path(&entry).unwrap();
        let app = Default::default();
        let mut art = Art::collect(root.path(), &plan).unwrap();
        let key = "icon|hand.tap||role:pencil|";
        assert_eq!(art.symbols.get(key), Some(&art.symbols["pencil"]), "{list}");
        art.symbols.remove(key);
        let bytes = encode(&app, &plan, &art).unwrap();
        assert!(check(&bytes, Runner::Standard).is_err(), "{list}");
        let display = launch(root.path(), app, plan, None, || {});
        let ink = count(&display, "control", GREEN);
        assert!(ink > 10);
        assert_eq!(count(&display, "token", GREEN), ink, "{list}");
    }
}

#[cfg(feature = "picture-cache")]
#[test]
fn a_cached_picture_reopens_for_its_account_only() {
    let root = tempfile::tempdir().unwrap();
    let json = r#"{"app":{"id":"org.example.photos","name":"Photos"},"host":{"windows":{"pictureCache":{"account":"userId","sources":["thumb"]}}}}"#;
    std::fs::write(root.path().join("app.json"), json).unwrap();
    let app = describe(root.path(), false).unwrap();
    let folder = root.path().join("data");
    let (seen, requests) = std::sync::mpsc::channel();
    let url = serve_each(move |i| {
        seen.send(i).unwrap();
        png(40, 20, (i + 1) as u8)
    });
    let source = r#"source thumb(id: string, token: string) -> Image:
  url "ORIGIN/{id}"
  header "Authorization" "Bearer {token}"

component App:
  state userId = "USER"
  state token = "TOKEN"
  resource cover = thumb("a1", token) when userId != ""
  state loaded = false
  action ready:
    loaded = true
  action leave:
    userId = ""
    token = ""
  view:
    column align-items="start":
      image cover.src alt="Cover" width=40 height=20 load=ready testId="photo"
      text (loaded ? "Ready" : "Waiting")
      button "Sign out" press=leave testId="leave"
"#;
    let open = |user: &str, token: &str, corners, gets| {
        let source = source
            .replace("ORIGIN", &url)
            .replace("USER", user)
            .replace("TOKEN", token);
        let plan = contract::compile(&source).unwrap();
        assert_eq!(
            exact_windows_api::admit(&plan, &app).unwrap(),
            Runner::PictureCache
        );
        let mut page = Page::open(|wake| {
            launch(
                root.path(),
                app.clone(),
                plan,
                Some((&folder, |e| panic!("{e}"))),
                wake,
            )
        });
        page.says("Ready");
        corners_are(&page.display, corners, user);
        assert_eq!(requests.try_iter().count(), gets);
        page
    };
    drop(open("one", "first", TURNED[0], 1));
    drop(open("one", "next", TURNED[0], 0));
    drop(open("two", "next", TURNED[1], 1));
    let mut page = open("one", "next", TURNED[0], 0);
    click(&mut page.display, "leave");
    drop(page);
    drop(open("one", "first", TURNED[2], 1));
}

/// Photographs in rows of five, in a window that shows the first few rows.
const GALLERY: &str = r##"component App:
  state told = 0
  action loaded:
    told = told + 1
  view:
    column:
      text `told ${told}.` testId="told"
      scroll width=300 height=100 testId="page":
        column gap=10:
          for row in range(20) key=row:
            row gap=10:
              for column in range(5) key=column:
                image `ORIGIN${row * 5 + column}` width=40 height=40 object-fit="cover" testId=`photo${row * 5 + column}` alt="" load=loaded
"##;

#[test]
fn a_photo_far_from_the_view_reports_its_load_and_is_there_when_it_scrolls_in() {
    let photo = jpeg(4000, 3000);
    let (asked, requests) = std::sync::mpsc::channel();
    let web = serve_each(move |turn| {
        asked.send(turn).unwrap();
        photo.clone()
    });
    let source = GALLERY.replace("ORIGIN", &format!("{web}?"));
    let mut page = photo_app(&jpeg(8, 8), &source);
    let limit = std::time::Duration::from_secs(20);
    // How long all of them take depends on the computer, so the limit is for the next one.
    let (mut told, mut since) = (None, std::time::Instant::now());
    while told.as_deref() != Some("told 100.") {
        assert!(since.elapsed() < limit, "no photo after {told:?}");
        let _ = page.woken.recv_timeout(limit / 100);
        send(&mut page.display, exact_windows::Input::Tick);
        show(&mut page.display);
        let now = page.display.host.text("told");
        if now != told {
            (told, since) = (now, std::time::Instant::now());
        }
    }
    let [x, y, ..] = bounds(&page.display, "page");
    send(
        &mut page.display,
        exact_windows::Input::Wheel(x + 20, y + 20, 5000.),
    );
    // The last row ends at the bottom of the scroller.
    let start = std::time::Instant::now();
    let shown = |page: &Page| {
        (0..5).all(|column| {
            let [_, r, g, b] = pixel(&page.display, x + column * 50, y + 60).to_be_bytes();
            near([r, g, b], TURNED[0][0])
        })
    };
    while !shown(&page) {
        assert!(start.elapsed() < limit, "the last row has no photos");
        let _ = page.woken.recv_timeout(limit / 100);
        send(&mut page.display, exact_windows::Input::Tick);
        show(&mut page.display);
    }
    assert_eq!(page.display.host.text("told").unwrap(), "told 100.");
    assert_eq!(requests.try_iter().count(), 100);
}

#[cfg(feature = "video")]
#[test]
fn packaged_video_refreshes_beside_a_picture_and_an_icon() {
    use exact_windows::AudioEvent;
    let root = tempfile::tempdir().unwrap();
    let assets = root.path().join("assets");
    std::fs::create_dir(&assets).unwrap();
    std::fs::write(
        assets.join("clip.mp4"),
        include_bytes!("../../tests/player/lines.mp4"),
    )
    .unwrap();
    std::fs::write(
        assets.join("sample.png"),
        include_bytes!("../../../../apps/apple-images/assets/sample.png"),
    )
    .unwrap();
    let plan = contract::compile(
        r#"component App:
  state events = ""
  state visible = false
  action start:
    visible = true
    events = events + "play "
  action run(seconds: number):
    events = events + `playing ${seconds} `
  action stop:
    events = events + "pause "
  action moved:
    events = events + "seeked"
  view:
    column align-items="start":
      video "assets/clip.mp4" width=40 height=40 play=start playing=run pause=stop seeked=moved
      if visible:
        image "assets/sample.png" alt="" testId="photo"
      svg width=16 height=16 viewBox="0 0 16 16":
        path d="M0 0H16V16H0Z" fill="green"
      text events testId="events"
"#,
    )
    .unwrap();
    let mut app = launch(root.path(), Default::default(), plan, None, || {});
    let next = std::rc::Rc::new(std::cell::Cell::new(Some(0x0000ffff)));
    let frame = next.clone();
    let movie = |key: &str| key.starts_with("\0video/") && key.ends_with("/assets/clip.mp4");
    app.host.video_pictures_with(
        movie,
        Box::new(move |key| {
            assert!(movie(key));
            Some(exact_linux::Picture {
                width: 1,
                height: 1,
                pixels: vec![frame.take()?],
            })
        }),
    );
    show(&mut app);
    assert_eq!(pixel(&app, 20, 20), 0xff);
    next.set(Some(0xff0000ff));
    let track = app.host.companion().audio.values().next().unwrap().clone();
    for event in [
        AudioEvent::Play,
        AudioEvent::Playing(2.5),
        AudioEvent::Pause,
        AudioEvent::Seeked,
    ] {
        app.host.audio_event(&track, event).unwrap();
    }
    show(&mut app);
    assert_eq!(pixel(&app, 20, 20), RED);
    assert_eq!(count(&app, "photo", RED), 400);
    assert_eq!(pixel(&app, 8, 68), GREEN);
    assert_eq!(
        app.host.text("events").as_deref(),
        Some("play playing 2.5 pause seeked")
    );

    let idle = std::rc::Rc::new(std::cell::Cell::new(false));
    let checking = idle.clone();
    app.host.pictures_with(Box::new(move |key| {
        assert!(!checking.get() || !movie(key));
        None
    }));
    idle.set(true);
    app.host.video_pictures_with(movie, Box::new(|_| None));
    show(&mut app);
}

#[cfg(feature = "video")]
#[test]
fn a_poster_gets_more_pixels_when_its_video_grows() {
    let source = PHOTO.replace(
        r#"image "SOURCE" "#,
        r#"video "https://example.com/film.mp4" poster="assets/photo.jpg" "#,
    );
    let source = source.replace(" load=loaded", "");
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("assets")).unwrap();
    std::fs::write(root.path().join("assets/photo.jpg"), striped(4000, 3000)).unwrap();
    let app = exact_windows_api::App {
        grants: vec!["net.fetch https://example.com".into()],
        ..Default::default()
    };
    let plan = contract::compile(&source).unwrap();
    let mut page = Page::open(|wake| launch(root.path(), app, plan, None, wake));
    let [x, y, ..] = bounds(&page.display, "photo");
    while pixel(&page.display, x + 40, y + 30) == 0xffffff {
        let limit = std::time::Duration::from_secs(20);
        page.woken.recv_timeout(limit).expect("the first poster");
        send(&mut page.display, exact_windows::Input::Tick);
        show(&mut page.display);
    }
    click(&mut page.display, "grow");
    sharpens(&mut page, "poster");
}

#[cfg(feature = "video")]
#[test]
fn a_loaded_poster_does_not_suppress_an_image_error() {
    let plan = contract::compile(
        r#"component App:
  state failures = 0
  action failed(reason: string):
    failures = failures + 1
  view:
    column align-items="start":
      video "https://example.com/clip.mp4" poster="assets/sample.png" width=40 height=20
      image "http://127.0.0.1:1/missing.png" width=20 height=20 error=failed
      text `failures ${failures}` testId="told"
"#,
    )
    .unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../apps/apple-images");
    let app = exact_windows_api::App {
        grants: vec!["net.fetch https://example.com".into()],
        ..Default::default()
    };
    let mut page = Page::open(|wake| launch(&root, app, plan, None, wake));
    assert_eq!(pixel(&page.display, 20, 10), RED);
    page.says("failures 1");
    show(&mut page.display);
    assert_eq!(
        page.display.host.text("told").as_deref(),
        Some("failures 1")
    );
}
