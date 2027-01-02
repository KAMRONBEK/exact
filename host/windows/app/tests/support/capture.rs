//! The guide's screen capture example, with drawn displays.
use super::*;

/// The page of the guide shows the stills and names the pixel that is pressed, and says so when a
/// capture is refused.
/// A stand-in draws the displays, so the test takes no picture of a real one.
#[test]
#[ignore = "compiles a program with the exact.exe beside this test's programs"]
fn seeded_a_pressed_pixel_of_a_still_is_the_pixel_of_the_display() -> Result<()> {
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let window = Window::open(desktop, program)?;
        let folder = kept(&id()).join("modules/screen-capture");
        let files = || {
            let list = std::fs::read_dir(&folder).into_iter().flatten().flatten();
            let mut names: Vec<_> = list.map(|f| f.file_name().into_string().unwrap()).collect();
            names.sort();
            names
        };
        window.shows("Press Done. Then press Ctrl+Shift+F9 at any time.");
        window.press("Done")?;
        window.wait_visible(false);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("left by a power cut.png"), "").unwrap();
        chord(&window);
        window.wait_visible(true);
        window.shows("Pointer -60, 40");
        window.shows("2 shown");
        assert_eq!(files(), ["1-0.png", "1-1.png"]);
        for (name, left, top, size) in [
            ("1-0.png", 0, 0, (200, 160)),
            ("1-1.png", -120, -20, (120, 90)),
        ] {
            let file = std::fs::File::open(folder.join(name)).unwrap();
            let mut png = png::Decoder::new(std::io::BufReader::new(file))
                .read_info()
                .unwrap();
            assert_eq!(png.info().size(), size, "{name}");
            let mut row = 0;
            while let Some(pixels) = png.next_row().unwrap() {
                for (x, pixel) in pixels
                    .data()
                    .chunks(pixels.data().len() / size.0 as usize)
                    .enumerate()
                {
                    let (x, y) = (x as i32 + left + 120, row + top + 20);
                    let color = (x << 16 | y << 4).to_be_bytes();
                    assert_eq!(pixel[..3], color[1..], "{name} {x} {y}");
                }
                row += 1;
            }
        }

        // The overlay is as wide as all displays, and the drawn ones are 320 pixels wide.
        let scale = f64::from(GetSystemMetrics(SM_CXVIRTUALSCREEN)) / 320.;
        for (x, y) in [(150, 30), (-100, 25)] {
            let at = |n: i32| ((f64::from(n) + 0.5) * scale) as isize;
            let point = LPARAM(at(y + 20) << 16 | at(x + 120));
            PostMessageW(Some(window.hwnd), WM_LBUTTONDOWN, WPARAM(1), point)?;
            PostMessageW(Some(window.hwnd), WM_LBUTTONUP, WPARAM(0), point)?;
            window.shows(&format!("Pixel {x}, {y}"));
        }

        window.press("Done")?;
        window.wait_visible(false);
        until("Done to release both stills", || {
            files().is_empty().then_some(())
        });

        chord(&window);
        window.wait_visible(true);
        window.shows("4 shown");
        assert_eq!(files(), ["2-0.png", "2-1.png"]);

        // A refused capture must also discard stills the page did not release.
        window.press("Hide")?;
        window.wait_visible(false);
        chord(&window);
        window.wait_visible(true);
        window.shows("Windows gave no picture");
        assert!(window.find("Pointer -60, 40").is_none());
        assert!(files().is_empty(), "the last stills are still there");

        window.press("Done")?;
        window.wait_visible(false);
        chord(&window);
        window.wait_visible(true);
        window.shows("6 shown");
        assert_eq!(files(), ["3-0.png", "3-1.png"]);
        TerminateProcess(*window.process.0, 0)?;
        ended(&window.process)?;
        until("the files to go", || files().is_empty().then_some(()));
        Ok(())
    }
    fn id() -> String {
        format!("test.exact.capture{}", std::process::id())
    }
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    let manifest = serde_json::json!({
        "app": { "id": id(), "name": "Capture" },
        "grants": ["device.global-shortcuts", "device.screen-capture"],
        "host": { "windows": { "window": { "kind": "overlay", "keepRunning": true } } },
    });
    std::fs::write(root.join("app.json"), manifest.to_string()).unwrap();
    for module in ["global-shortcuts", "screen-capture"] {
        let (installed, said) = exact(root, &format!("module install {module}"));
        assert!(installed, "{said}");
    }
    let provider = root.join("modules/screen-capture/windows/capture.rs");
    let source = std::fs::read_to_string(&provider).unwrap();
    let (source, _) = source.split_once("unsafe fn take(").unwrap();
    let source = source.replace("unsafe fn displays(", "unsafe fn connected(");
    // Refuse the initial Done before the first shortcut.
    let source = source
        .replace(
            "pub fn release(&mut self) -> bool",
            "pub fn release(&mut self) -> Result<bool,String>",
        )
        .replace("        held\n", "        Ok(held)\n");
    let entry = provider.with_file_name("app.rs");
    let code = std::fs::read_to_string(&entry).unwrap().replace(
        "release()).await",
        "release()).await?.map_err(|e| Error::code(\"E_RELEASE\",e))",
    );
    std::fs::write(entry, code).unwrap();
    let (before, after) = source.split_once("let held =").unwrap();
    let source = format!(
        r#"{before}if self.calls == 0 {{
            return Err("Release refused".into());
        }}
        let held ={after}"#
    );
    let double = include_str!("../fixtures/capture_double.rs");
    std::fs::write(&provider, source + double).unwrap();
    let page = include_str!("../fixtures/capture.contract")
        .replace(
            "  action leave:",
            "  action count:\n    loaded = loaded + 1\n  action leave:",
        )
        .replace("  resource keys", "  state loaded = 0\n  resource keys")
        .replace(
            "      button \"Done\"",
            "      button \"Hide\" press=dismiss\n      button \"Done\"",
        )
        .replace("alt=\"A display\"", "alt=\"A display\" load=count")
        .replace(
            "text picked",
            "text picked\n            text `${loaded} shown`",
        );
    std::fs::write(root.join("app.contract"), page).unwrap();
    let (built, said) = exact(root, "build windows");
    assert!(built, "{said}");
    let program = root.join("target/exact-windows/build/Capture/Capture.exe");
    operated(&program, &id(), check)
}
