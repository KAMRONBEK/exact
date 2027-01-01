#![cfg(windows)]
#[path = "field/window.rs"]
mod desktop;
#[path = "field/readback.rs"]
mod readback;
use desktop::{show, window};
use exact_windows_editor::{
    tsf::{Binding, Font, FontList, HintFace, Line, Motion, Store, Typeface},
    Document, Field,
};
use std::time::Instant;
use windows::{
    core::{w, Result, PCWSTR},
    Win32::{
        Foundation::*,
        Graphics::{DirectWrite::*, Gdi::*},
        UI::Input::KeyboardAndMouse::{GetFocus, SetFocus},
    },
};

#[test]
#[ignore = "measure the single-line editor on a dedicated Windows desktop in release mode"]
fn single_line_local_paint_cost() -> Result<()> {
    let window = window()?;
    let hwnd = window.0;
    let field = Field {
        session: 1,
        generation: 1,
        node: 1,
    };
    let store = Store::new(hwnd, Document::new(field, 1, "").unwrap());
    let binding = Binding::focus(&store)?;
    let line = Line::new()?;
    let rect = RECT {
        left: 16,
        top: 16,
        right: 464,
        bottom: 54,
    };
    show(hwnd)?;
    line.paint(&store, rect, 96)?;
    let mut timings = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    for n in 0..55 {
        for (slot, ch) in ['a', 'é', '東', '🦊'].into_iter().enumerate() {
            store.navigate(Motion::SelectAll, false)?;
            let mut encoded = [0; 2];
            let units = ch.encode_utf16(&mut encoded);
            let start = Instant::now();
            for &unit in units.iter() {
                binding.character(unit)?;
            }
            line.paint(&store, rect, 96)?;
            unsafe { windows::Win32::Graphics::Gdi::GdiFlush().ok()? };
            let elapsed = start.elapsed();
            let edits = store.take_edits();
            assert_eq!(edits.len(), 1);
            assert_eq!(edits[0].inserted, ch.to_string());
            if n == 0 {
                println!("first {ch} {elapsed:?}");
            }
            if n >= 5 {
                timings[slot].push(elapsed);
            }
        }
    }
    for (name, mut times) in ["ASCII", "accent", "CJK", "emoji"].into_iter().zip(timings) {
        times.sort_unstable();
        println!(
            "{name} n=50 p50={:?} p95={:?} max={:?}",
            times[24], times[47], times[49]
        );
    }
    Ok(())
}

/// The installed families `names` as one `font-family` list.
unsafe fn installed(names: &[PCWSTR]) -> Result<Vec<Font>> {
    let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
    let mut system = None;
    factory.GetSystemFontCollection(&mut system, false)?;
    let system = system.unwrap();
    let font = |name: &PCWSTR| {
        let (mut at, mut exists) = (0, Default::default());
        system.FindFamilyName(*name, &mut at, &mut exists)?;
        assert!(exists.as_bool(), "this computer has no {}", name.display());
        let (weight, slant) = (DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL);
        let family = system.GetFontFamily(at)?;
        Ok(Font {
            collection: system.clone(),
            family: name.to_hstring(),
            weight,
            slant,
            font: family.GetFirstMatchingFont(weight, DWRITE_FONT_STRETCH_NORMAL, slant)?,
        })
    };
    names.iter().map(font).collect()
}

#[test]
#[ignore = "requires a private Windows desktop"]
fn seeded_a_field_and_its_placeholder_take_a_lacking_letter_from_the_next_family() -> Result<()> {
    let window = window()?;
    let hwnd = window.0;
    show(hwnd)?;
    // Hide the caret. With no previous focus, SetFocus returns a null handle.
    unsafe {
        if GetFocus() == hwnd {
            SetFocus(None)?;
        }
    }
    let rect = RECT {
        left: 16,
        top: 16,
        right: 464,
        bottom: 76,
    };
    let painted = |value: &str, names: &[PCWSTR]| -> Result<Vec<u32>> {
        let field = Field {
            session: 1,
            generation: 1,
            node: 1,
        };
        let store = Store::new(hwnd, Document::new(field, 1, value).unwrap());
        store.set_typeface(Some(Typeface {
            family: w!("Segoe UI"),
            list: FontList::new(unsafe { installed(names)? }),
            size: 32.,
            weight: 400,
            italic: false,
            rtl: false,
            spacing: 0.,
            tabular: false,
            height: 44.,
            baseline: 34.,
            wrap: None,
        }))?;
        let line = Line::new()?.with_placeholder("Time", 0x000000ff)?;
        line.paint(&store, rect, 96)?;
        readback::pixels_across(hwnd, rect, rect.right - rect.left)
    };
    // This font of symbols has no letters.
    let (symbols, next) = (w!("Segoe MDL2 Assets"), w!("Georgia"));
    let lacks = |c: char| unsafe { installed(&[symbols])?[0].font.HasCharacter(c.into()) };
    assert!(!lacks('T')?.as_bool());
    for value in ["Time", ""] {
        let wanted = painted(value, &[next])?;
        assert!(wanted == painted(value, &[symbols, next])?, "{value:?}");
        assert!(wanted != painted(value, &[symbols])?, "{value:?}");
    }
    Ok(())
}

/// As `a_hint_with_its_own_size_sits_where_chromium_draws_it`, in the editor.
#[test]
#[ignore = "requires a private Windows desktop"]
fn a_hint_with_its_own_size_leaves_the_line_and_the_caret_to_the_text() -> Result<()> {
    let window = window()?;
    let hwnd = window.0;
    show(hwnd)?;
    let rect = RECT {
        left: 16,
        top: 16,
        right: 236,
        bottom: 64,
    };
    let field = Field {
        session: 1,
        generation: 1,
        node: 1,
    };
    // Segoe UI ascends 1.079 em and descends 0.251 em.
    let line_box = |size: f32| (size * 1.33, size * 1.079);
    // The rows of the ink of "HH": the first, and the one after the last. Then the caret.
    let paint = |multiline: bool, size: f32, hint: f32, value: &str, scale: f32| -> Result<_> {
        let document = Document::new(field, 1, value).unwrap();
        let store = match multiline {
            true => Store::multiline(hwnd, document),
            false => Store::new(hwnd, document),
        };
        store.navigate(Motion::Home, false)?;
        store.set_text_scale(scale)?;
        let (height, baseline) = line_box(size);
        store.set_typeface(Some(Typeface {
            family: w!("Segoe UI"),
            list: None,
            size,
            weight: 400,
            italic: false,
            rtl: false,
            spacing: 0.,
            tabular: false,
            height,
            baseline,
            wrap: multiline.then_some(220.),
        }))?;
        let line = Line::new()?.with_placeholder("HH", 0x000000ff)?;
        line.set_hint_face(Some(HintFace {
            size: hint,
            list: None,
            line: multiline.then(|| line_box(hint)),
        }));
        line.paint(&store, rect, 96)?;
        let caret = store.field_caret()?.unwrap();
        // Hide the caret before reading the pixels.
        store.clear_caret()?;
        let width = (rect.right - rect.left) as usize;
        let pixels = readback::pixels_across(hwnd, rect, width as i32)?;
        let dark = |row: &[u32]| row[2..].iter().any(|p| p & 255 < 128);
        let rows = (0..).zip(pixels.chunks(width));
        let rows: Vec<i32> = rows.filter(|r| dark(r.1)).map(|r| r.0).collect();
        Ok(([rows[0], rows[rows.len() - 1] + 1], caret))
    };
    let near = |a: i32, b: i32| (a - b).abs() <= 1;
    for scale in [1., 1.25] {
        for size in [16., 22.] {
            for hint in [12., 28.] {
                let (shown, caret) = paint(false, size, hint, "", scale)?;
                let (typed, after) = paint(false, size, hint, "HH", scale)?;
                assert!(
                    near(shown[1], typed[1]),
                    "{size} {hint}: {shown:?} {typed:?}"
                );
                let cap = (hint * 0.7 * scale).round() as i32;
                assert!(near(shown[1] - shown[0], cap), "{size} {hint}: {shown:?}");
                assert_eq!(caret, after, "{size} {hint}");
                let (shown, caret) = paint(true, size, hint, "", scale)?;
                let (same, _) = paint(true, hint, hint, "HH", scale)?;
                let (_, after) = paint(true, size, hint, "HH", scale)?;
                assert!(
                    near(shown[0], same[0]) && near(shown[1], same[1]),
                    "textarea {size} {hint}: {shown:?} {same:?}"
                );
                assert_eq!(caret, after, "textarea {size} {hint}");
            }
        }
    }
    Ok(())
}
