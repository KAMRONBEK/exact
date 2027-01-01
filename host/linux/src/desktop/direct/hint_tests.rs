//! The size of `::placeholder` in a window that paints its fields itself (LLP 1231.000 D3).
use super::*;

/// The rows that the hint, the text and the caret have in the field with the focus, each as the
/// first and the one after the last.
type Rows = [Option<[i32; 2]>; 3];

fn rows(window: &Window, field: (i32, i32)) -> Rows {
    let caret = window.host.editor.as_ref().unwrap().caret.get();
    let top = caret.y - field.0;
    let mut found: Rows = [None, None, Some([top, top + caret.h])];
    for y in 0..field.1 {
        for x in (8..160).filter(|x| *x != caret.x) {
            let pixel = window.pixel(x as usize, (field.0 + y) as usize);
            let [_, r, g, b] = pixel.to_be_bytes();
            // Subpixel rendering gives black letters red and blue edges.
            let kind = match (r, g, b) {
                (200.., ..=100, ..=100) => 0,
                (..=100, ..=100, ..=100) => 1,
                _ => continue,
            };
            let rows = found[kind].get_or_insert([y, y + 1]);
            *rows = [rows[0].min(y), rows[1].max(y + 1)];
        }
    }
    found
}

/// In Chromium a hint also stands on the baseline of the text, and the caret is a line of the text.
#[test]
fn seeded_a_painted_hint_has_its_size_on_the_baseline_of_the_text() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("app.contract");
    let key = |symbol, text| keyboard::Key {
        symbol,
        text,
        shift: false,
        control: false,
        reserved: false,
    };
    // The last border, as white as the field, cuts the largest hint.
    for (size, padding, border, height) in [
        (16, 6, 0, 48),
        (22, 6, 0, 48),
        (16, 6, 0, 31),
        (16, 2, 4, 32),
    ] {
        let fields: String = [0, 12, 16, 20, 28]
            .iter()
            .map(|hint| {
                let hint = match hint {
                    0 => String::new(),
                    hint => format!("            font-size={hint}\n"),
                };
                format!("        input value=note input=edit placeholder=\"HH\" aria-label=\"Note\" width=200 height={} padding=\"{padding}px 8px\" border-width={border} border-style=\"solid\" border-color=\"#ffffff\" font-size={size} color=\"#000000\" background-color=\"#ffffff\":\n          ::placeholder:\n            color=\"#ff0000\"\n{hint}", height - 2 * (padding + border))
            })
            .collect();
        std::fs::write(&path, format!("component App:\n  state note = \"\"\n  action edit(next: string):\n    note = next\n  view:\n    column width=\"100%\" height=\"100%\" background-color=\"#ffffff\":\n      column:\n{fields}")).unwrap();
        let plan = contract::compile_path_ported_for_target(&path, "linux");
        let Ok(contract::PortCompiled::Ordinary(plan, _)) = plan else {
            panic!("{:?}", plan.err());
        };
        let mut window = Window::start(plan, ONE, None);
        let mut tops = Vec::new();
        for i in 0..5 {
            let field = (i * height, height);
            let (x, y) = (100., (field.0 + height / 2) as f32);
            window.host.press(x, y, true);
            window.host.press(x, y, false);
            window.paint();
            let empty = rows(&window, field);
            for _ in 0..2 {
                window.host.stroke(key(104, Some('H')), 0, false);
                window.next();
            }
            let filled = rows(&window, field);
            for _ in 0..2 {
                window.host.stroke(key(0xff08, None), 0, false);
                window.next();
            }
            let cleared = rows(&window, field);
            let case = format!("{size}px text, hint {i}: {empty:?} {filled:?}");
            let (hint, text) = (empty[0].expect(&case), filled[1].expect(&case));
            assert_eq!(hint[1], text[1], "{case}");
            assert_eq!(filled[0], None, "{case}");
            assert_eq!(cleared, empty, "{case}");
            tops.push((hint[0], empty[2]));
        }
        // Each caret is that of the field whose hint has no size of its own.
        assert!(tops.iter().all(|top| top.1 == tops[0].1), "{tops:?}");
        if border != 0 {
            // It reaches through the padding, as far as the border.
            assert_eq!(tops[4].0, border, "{tops:?}");
        }
        // A larger hint starts higher, by about 0.73 of the difference in size.
        for (at, from) in [(2, 1), (3, 2), (4, 3)] {
            assert!(tops[at].0 < tops[from].0, "{size}: {tops:?}");
        }
    }
}
