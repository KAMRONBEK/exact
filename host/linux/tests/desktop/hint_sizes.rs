//! The size of `::placeholder` in an entry and a text area (LLP 1231.000 D3).
use super::*;

/// Chromium's rows from the top of the box, in this font: the box, the caret, the ink of the text
/// and that of the hint in the size of the field and in each of `HINTS`.
struct Case {
    field: &'static str,
    height: i32,
    caret: [i32; 2],
    text: [i32; 2],
    hints: [[i32; 2]; 5],
}

const HINTS: [u8; 4] = [12, 16, 20, 28];

#[rustfmt::skip]
const CASES: [Case; 9] = [
    Case { field: r#"input height=36 padding="6px 8px" font-size=16"#, height: 48, caret: [15, 34], text: [19, 30], hints: [[19, 30], [22, 30], [19, 30], [16, 30], [10, 30]] },
    Case { field: r#"input height=36 padding="6px 8px" font-size=22"#, height: 48, caret: [11, 38], text: [17, 32], hints: [[17, 32], [24, 32], [21, 32], [18, 32], [12, 32]] },
    Case { field: r#"input height=24 padding="6px 8px" font-size=16"#, height: 36, caret: [9, 28], text: [13, 24], hints: [[13, 24], [16, 24], [13, 24], [10, 24], [4, 24]] },
    Case { field: r#"input height=32 padding="6px 8px" font-size=22"#, height: 44, caret: [9, 36], text: [15, 30], hints: [[15, 30], [22, 30], [19, 30], [16, 30], [10, 30]] },
    // The edge of the box cuts the largest hint.
    Case { field: r#"input height=24 padding="0 8px" font-size=16"#, height: 24, caret: [3, 22], text: [7, 18], hints: [[7, 18], [10, 18], [7, 18], [4, 18], [0, 18]] },
    Case { field: r#"input height=32 padding="0 8px" font-size=22"#, height: 32, caret: [3, 30], text: [9, 24], hints: [[9, 24], [16, 24], [13, 24], [10, 24], [4, 24]] },
    Case { field: r#"textarea height=44 padding="6px 8px" font-size=16"#, height: 56, caret: [6, 25], text: [10, 21], hints: [[10, 21], [10, 18], [10, 21], [11, 25], [13, 33]] },
    Case { field: r#"textarea height=44 padding="6px 8px" font-size=22"#, height: 56, caret: [6, 33], text: [12, 27], hints: [[12, 27], [10, 18], [10, 21], [11, 25], [13, 33]] },
    // A border as white as the field still cuts the largest hint.
    Case { field: r##"input height=22 padding="0 8px" border-width=4 border-style="solid" border-color="#ffffff" font-size=16"##, height: 30, caret: [6, 25], text: [10, 21], hints: [[10, 21], [13, 21], [10, 21], [7, 21], [4, 21]] },
];

fn compile(folder: &std::path::Path, body: &str) -> exact_plan::Plan {
    let path = folder.join("app.contract");
    std::fs::write(&path, body).unwrap();
    match contract::compile_path_ported_for_target(&path, "linux") {
        Ok(contract::PortCompiled::Ordinary(plan, _)) => plan,
        other => panic!("{:?}", other.err()),
    }
}

const WIDTH: usize = 120;

/// A window with these elements, and the folder of the font that they can use.
fn show(elements: &str) -> (tempfile::TempDir, Shown) {
    let folder = tempfile::tempdir().unwrap();
    let font = include_bytes!("../../../../fonts/exeter/Exeter-Regular.ttf");
    std::fs::create_dir(folder.path().join("assets")).unwrap();
    std::fs::write(folder.path().join("assets/Exeter.ttf"), font).unwrap();
    let source = format!(
        "font \"Exeter\" = \"assets/Exeter.ttf\"\ncomponent App:\n  state note = \"\"\n  view:\n    column align-items=\"start\" background-color=\"#ffffff\":\n{elements}"
    );
    let plan = compile(folder.path(), &source);
    fonts::register(&plan, folder.path()).unwrap();
    (folder, Shown::plan(plan))
}

/// The rows inside the outermost pixels that have ink, as the first and the one after the last.
fn rows(ink: &[u8], width: usize) -> [i32; 2] {
    let inked = |row: &[u8]| row[4..width - 4].iter().any(|ink| *ink > 64);
    let mut rows: Vec<bool> = ink.chunks(width).map(inked).collect();
    rows[0] = false;
    *rows.last_mut().unwrap() = false;
    let first = rows.iter().position(|ink| *ink);
    let last = rows.iter().rposition(|ink| *ink);
    // A field without ink has a row that no other has.
    first
        .zip(last)
        .map_or([-9; 2], |(first, last)| [first as i32, last as i32 + 1])
}

/// How far the box starts above the widget's content. The content of an entry is inside its border
/// and padding. The theme's frame is around the box of a text area.
fn edge(widget: &Widget) -> f32 {
    match native::editor(widget) {
        Some(_) => 0.,
        None => widget.compute_bounds(widget).unwrap().y(),
    }
}

fn near(got: [i32; 2], want: [i32; 2]) -> bool {
    got.iter()
        .zip(want)
        .all(|(got, want)| got.abs_diff(want) <= 1)
}

fn write(widget: &Widget, text: &str) {
    match native::editor(widget) {
        Some(area) => area.buffer().set_text(text),
        None => widget.downcast_ref::<Entry>().unwrap().set_text(text),
    }
}

/// The rows of the caret in an empty or a filled field.
fn caret(widget: &Widget) -> [i32; 2] {
    let (inner, y, height): (Widget, _, _) = match native::editor(widget) {
        Some(area) => {
            let at = area.iter_location(&area.buffer().start_iter());
            let (_, y) = area.buffer_to_window_coords(gtk4::TextWindowType::Widget, 0, at.y());
            (area.upcast(), y as f32, at.height())
        }
        None => {
            let entry = widget.downcast_ref::<Entry>().unwrap();
            let text = entry.delegate().and_downcast::<gtk4::Text>().unwrap();
            let (strong, _) = text.compute_cursor_extents(0);
            (text.upcast(), strong.y(), strong.height() as i32)
        }
    };
    let at = inner.compute_point(widget, &graphene::Point::new(0., y));
    let top = (at.unwrap().y() - edge(widget)).round() as i32;
    [top, top + height]
}

/// Turns the animations of the theme off, and back to what they were.
struct Still(gtk4::Settings, bool);

impl Still {
    fn new() -> Self {
        let settings = gtk4::Settings::default().unwrap();
        let animated = settings.is_gtk_enable_animations();
        settings.set_gtk_enable_animations(false);
        Self(settings, animated)
    }
}

impl Drop for Still {
    fn drop(&mut self) {
        self.0.set_gtk_enable_animations(self.1);
    }
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_sized_hints_stand_where_chromium_has_them() {
    let _still = Still::new();
    let mut failures = Vec::new();
    // A window has room for eight rows of fields.
    for cases in [&CASES[..8], &CASES[8..]] {
        compare(cases, &mut failures);
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn compare(cases: &[Case], failures: &mut Vec<String>) {
    let mut source = String::new();
    for (i, case) in cases.iter().enumerate() {
        source += "      row align-items=\"start\":\n";
        for (j, size) in [0].iter().chain(&HINTS).enumerate() {
            source += &format!(
                "        {} bind=note placeholder=\"HH\" aria-label=\"Note\" testId=\"{i}/{j}\" width={WIDTH} font-family=\"Exeter\" color=\"#000000\" background-color=\"#ffffff\" border-radius=0 caret-color=\"#ffffff\":\n          ::placeholder:\n            color=\"#ff0000\"\n",
                case.field
            );
            if *size != 0 {
                source += &format!("            font-size={size}\n");
            }
        }
    }
    let (_folder, shown) = show(&source);
    // The display can make the window active between two pictures, and GTK then draws a ring around
    // the field that has the focus.
    gtk4::prelude::GtkWindowExt::set_focus(&shown.state.window, None::<&Widget>);
    for (i, case) in cases.iter().enumerate() {
        for (j, hint) in case.hints.iter().enumerate() {
            let id = format!("{i}/{j}");
            let widget = shown.widget(&id);
            let size = (WIDTH, case.height as usize);
            let look = |text: &str| {
                write(&widget, text);
                composition::wait_for_editor_frame(&shown.state.window);
                let origin = graphene::Point::new(0., edge(&widget));
                let at = widget.compute_point(&shown.state.fixed, &origin);
                (shown.ink_at(at.unwrap(), size.0, size.1), caret(&widget))
            };
            let (empty, filled, cleared) = (look(""), look("HH"), look(""));
            let got = (rows(&empty.0, size.0), rows(&filled.0, size.0));
            let bounds = widget.compute_bounds(&widget).unwrap();
            let heights = (shown.controls[&id].1.h, bounds.height() as i32);
            let same_line = case.field.starts_with("textarea") || got.0[1] == got.1[1];
            let right = near(got.0, *hint)
                && near(got.1, case.text)
                && near(empty.1, case.caret)
                && same_line
                && heights == (case.height, case.height)
                && empty.1 == filled.1
                && cleared == empty;
            if !right {
                failures.push(format!(
                    "{} hint {j}: hint {:?} for {hint:?}, text {:?} for {:?}, caret {:?} {:?} for {:?}, heights {heights:?}, cleared {}",
                    case.field, got.0, got.1, case.text, empty.1, filled.1, case.caret, cleared == empty
                ));
            }
        }
    }
}

/// Words that fit on one line in one size take two in another, as in Chromium.
#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_sized_hints_wrap_in_a_textarea() {
    let sizes = [(12, [10, 18]), (28, [14, 67])];
    let fields: String = sizes
        .iter()
        .map(|(size, _)| format!("      textarea bind=note placeholder=\"HHH HHH\" aria-label=\"Note\" testId=\"{size}\" width={WIDTH} height=100 padding=\"6px 8px\" font-family=\"Exeter\" font-size=16 color=\"#000000\" background-color=\"#ffffff\" border-radius=0 caret-color=\"#ffffff\":\n        ::placeholder:\n          color=\"#ff0000\"\n          font-size={size}\n"))
        .collect();
    let (_folder, shown) = show(&fields);
    let settings = gtk4::Settings::default().unwrap();
    let before = settings.gtk_xft_dpi();
    // The system's text size leaves the hint alone.
    let got = [96, 192].map(|dpi| {
        settings.set_gtk_xft_dpi(dpi * 1024);
        composition::wait_for_editor_frame(&shown.state.window);
        sizes.map(|(size, _)| {
            let widget = shown.widget(&size.to_string());
            let origin = graphene::Point::new(0., edge(&widget));
            let at = widget.compute_point(&shown.state.fixed, &origin);
            rows(&shown.ink_at(at.unwrap(), WIDTH, 112), WIDTH)
        })
    });
    settings.set_gtk_xft_dpi(before);
    for got in got {
        assert!(
            sizes.iter().zip(got).all(|(want, got)| near(got, want.1)),
            "{got:?}"
        );
    }
}

/// The system's text size changes the theme's font and not a hint with a size of its own.
#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_a_sized_hint_follows_the_line_of_the_systems_text() {
    let folder = tempfile::tempdir().unwrap();
    let source = "component App:\n  state note = \"\"\n  view:\n    column:\n      input bind=note placeholder=\"HH\" aria-label=\"Note\" height=90:\n        ::placeholder:\n          font-size=12\n";
    let plan = compile(folder.path(), source);
    let host: Host = Host::boot(plan, "/", (), (), (400, 300)).unwrap();
    let mut frames = replies(host, [Action::End]);
    let field = |c: &&mut Control| c.kind == Kind::Field;
    let c = frames[0].controls.iter_mut().find(field).unwrap();
    // The field takes the theme's font.
    c.font = None;
    let native = semantics::mount(c);
    let window = Window::builder().child(&native.widget).build();
    window.present();
    let entry = native.widget.downcast_ref::<Entry>().unwrap();
    let text = entry.delegate().and_downcast::<gtk4::Text>().unwrap();
    let label = text.first_child().and_downcast::<Label>().unwrap();
    let settings = gtk4::Settings::default().unwrap();
    let before = settings.gtk_xft_dpi();
    let lines = [96, 192].map(|dpi| {
        settings.set_gtk_xft_dpi(dpi * 1024);
        composition::wait_for_editor_frame(&window);
        let layout = text.create_pango_layout(Some("HH"));
        let (caret, _) = text.compute_cursor_extents(0);
        let (_, y) = label.layout_offsets();
        let at = label.compute_point(&text, &graphene::Point::new(0., y as f32));
        let hint = at.unwrap().y() as i32 + label.layout().baseline() / pango::SCALE;
        let line = caret.y() as i32 + layout.baseline() / pango::SCALE;
        assert!(hint.abs_diff(line) <= 1, "{dpi}: {hint} {line}");
        (caret.height(), label.layout().pixel_size())
    });
    settings.set_gtk_xft_dpi(before);
    assert!(lines[1].0 > 1.5 * lines[0].0, "{lines:?}");
    assert_eq!(lines[0].1, lines[1].1);
    window.close();
}

/// GTK cuts a hint that is wider than the entry's text. The widths around the one where the longer
/// hint starts to fit find a margin or a font that the choice did not count.
#[gtk4::test]
#[ignore = "requires a GTK display"]
fn an_entry_shows_the_first_hint_that_gtk_does_not_cut() {
    const LONG: &str = "Search by title";
    for style in [
        "",
        " font-family=\"Exeter\"",
        " padding=\"6px 20px\" border-width=3 border-style=\"solid\"",
        " padding=\"6px 8px\" font-family=\"Exeter\" font-size=22 letter-spacing=1",
        " padding=\"6px 8px\":\n          ::placeholder:\n            font-size=12",
    ] {
        let widths = (60..260).step_by(4);
        let fields: Vec<String> = widths
            .map(|width| format!("        input bind=note placeholder=[\"{LONG}\", \"Find\"] aria-label=\"Note\" testId=\"{width}\" width={width}{style}\n"))
            .collect();
        let mut found = [0; 2];
        for some in fields.chunks(10) {
            let (_folder, shown) = show(&format!("      column:\n{}", some.concat()));
            composition::wait_for_editor_frame(&shown.state.window);
            for id in shown.controls.keys() {
                let widget = shown.widget(id);
                let entry = widget.downcast_ref::<Entry>().unwrap();
                let text = entry.delegate().and_downcast::<gtk4::Text>().unwrap();
                let label = text.first_child().and_downcast::<Label>().unwrap();
                let (said, room) = (label.text(), text.width());
                assert_eq!(entry.placeholder_text(), Some(said.clone()));
                assert!(!label.layout().is_ellipsized(), "{style} {id}: {said}");
                let long = label.layout().copy();
                long.set_width(-1);
                long.set_text(LONG);
                let fits = long.pixel_size().0 <= room;
                assert!(said == LONG || !fits, "{style} {id}: {said} in {room}");
                found[usize::from(said == LONG)] += 1;
            }
        }
        assert!(found[0] > 2 && found[1] > 2, "{style}: {found:?}");
    }
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn an_entry_chooses_its_hint_again_when_the_theme_font_grows() {
    // GTK keeps the hint while the field has a text.
    for text in ["", "typed"] {
        let field = format!("      input value=\"{text}\" placeholder=[\"Search by title\", \"Find\"] aria-label=\"Note\" testId=\"field\" width=140\n");
        let (_folder, shown) = show(&field);
        composition::wait_for_editor_frame(&shown.state.window);
        let widget = shown.widget("field");
        let entry = widget.downcast_ref::<Entry>().unwrap();
        assert_eq!(entry.text(), text);
        let says = |hint: &str| entry.placeholder_text().as_deref() == Some(hint);
        assert!(says("Search by title"));
        let settings = entry.settings();
        let font = settings.gtk_font_name();
        settings.set_gtk_font_name(Some("Sans 20"));
        let grown = says("Find");
        settings.set_gtk_font_name(font.as_deref());
        assert!(grown && says("Search by title"), "{text}");
    }
}

/// The entry's attributes hold its language, and GTK draws the hint with them.
#[gtk4::test]
#[ignore = "requires a GTK display"]
fn an_entry_measures_its_hint_with_its_attributes() {
    let field = "      input bind=note placeholder=[\"Search by title\", \"Find\"] aria-label=\"Note\" testId=\"field\" width=140\n";
    let (_folder, shown) = show(field);
    let widget = shown.widget("field");
    let entry = widget.downcast_ref::<Entry>().unwrap();
    assert_eq!(entry.placeholder_text().as_deref(), Some("Search by title"));
    let attrs = pango::AttrList::new();
    attrs.insert(pango::AttrInt::new_letter_spacing(10 * pango::SCALE));
    entry.set_attributes(&attrs);
    let settings = entry.settings();
    let font = settings.gtk_font_name();
    settings.set_gtk_font_name(Some("Sans 9"));
    let hint = entry.placeholder_text();
    settings.set_gtk_font_name(font.as_deref());
    assert_eq!(hint.as_deref(), Some("Find"));
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn an_entry_chooses_its_hint_again_when_its_width_changes() {
    let app = "component App:\n  state note = \"\"\n  view:\n    column:\n      input bind=note placeholder=[\"Search by title\", \"Find\"] aria-label=\"Note\" testId=\"field\" width=\"20%\"\n";
    let folder = tempfile::tempdir().unwrap();
    let host = Host::boot(compile(folder.path(), app), "/", (), (), (800, 400)).unwrap();
    let sizes = [(1, 400), (2, 800)];
    let steps = sizes.map(|(shown, width)| [Action::Presented(shown), Action::Size(width, 400)]);
    let frames = replies(host, steps.into_iter().flatten().chain([Action::End]));
    let mut state = super::super::semantics::button_window(mpsc::channel().0);
    let hints = frames.into_iter().map(|frame| {
        let is_field = |c: &&Control| c.kind == Kind::Field;
        let target = frame.controls.iter().find(is_field).unwrap().target;
        state.present(frame).unwrap();
        let entry = state.widgets[&target].widget.downcast_ref::<Entry>();
        entry.unwrap().placeholder_text().unwrap().to_string()
    });
    let hints: Vec<String> = hints.collect();
    assert_eq!(hints, ["Search by title", "Find", "Search by title"]);
}
