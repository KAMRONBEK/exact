//! The hint of an empty field.
use super::*;

/// The editor shows the same hint as the painter, and its help text is that hint.
#[test]
fn the_editor_gets_the_first_hint_that_fits() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::create_dir(folder.path().join("strings")).unwrap();
    for (language, words) in [
        ("en", r#"{"long":"Find books","short":"Find"}"#),
        (
            "de",
            r#"{"long":"Nach Titel oder Autor in allen Regalen suchen","short":"Suchen"}"#,
        ),
        ("it", r#"{"long":"","short":""}"#),
    ] {
        let path = folder.path().join(format!("strings/{language}.json"));
        std::fs::write(path, words).unwrap();
    }
    let path = folder.path().join("app.contract");
    let source = r#"component App:
  state query = ""
  action type(value: string):
    query = value
  action german:
    setLocale("de")
  action english:
    setLocale("en")
  action italian:
    setLocale("it")
  view:
    column align-items="stretch":
      input type="search" value=query input=type aria-label="Catalog" placeholder=[t("long"), t("short")] testId="query"
      button "Deutsch" press=german testId="de"
      button "English" press=english testId="en"
      button "Italiano" press=italian testId="it"
"#;
    std::fs::write(&path, source).unwrap();
    let compiled = contract::compile_path_ported_for_target(&path, "windows");
    let Ok(contract::PortCompiled::Ordinary(plan, _)) = compiled else {
        panic!("{:?}", compiled.err());
    };
    exact_windows_api::admit(&plan, &Default::default()).unwrap();
    let display = Display::with_calls(plan, Page, (240, 200), 96, || {}).unwrap();
    let mut window = Window::of(display);
    window.click("query");
    let field = window.active().face.field;
    let shows = |window: &mut Window, expected: &str| {
        let face = window.active().face;
        assert_eq!(
            face.placeholder.map_or(String::new(), |hint| hint.text),
            expected
        );
        assert_eq!(face.field, field);
    };
    shows(&mut window, "Find books");
    for (language, expected) in [("de", "Suchen"), ("it", ""), ("en", "Find books")] {
        let button = window.node(language);
        window.display.host.press(button).unwrap();
        window.send(Input::Expose);
        shows(&mut window, expected);
    }
    for (width, expected) in [(70, "Find"), (240, "Find books")] {
        window.send(Input::Resize((width, 200), 96));
        window.send(Input::Expose);
        shows(&mut window, expected);
    }
}

/// A field leaves eight pixels on each side of its text, so a padding of eight changes no choice.
#[test]
fn a_hint_gets_the_room_that_the_painter_gives_it() {
    let chosen = |padding: &str| {
        let source = format!("component App:\n  state note = \"\"\n  view:\n    column align-items=\"stretch\":\n      input bind=note aria-label=\"Note\" testId=\"note\" placeholder=[\"Find books\", \"Find\"]{padding}\n");
        let mut window = Window::open(&source);
        let node = window.node("note");
        let widths = 50..160;
        let hints = widths.map(|width| {
            window.send(Input::Resize((width, 200), 96));
            window.send(Input::Expose);
            let meta = window.display.host.companion().node(node).unwrap();
            meta.placeholder.clone().unwrap()
        });
        hints.collect::<Vec<_>>()
    };
    let hints = chosen("");
    assert_eq!((&*hints[0], &*hints[109]), ("Find", "Find books"));
    assert_eq!(hints, chosen(" padding=\"4px 8px\""));
}

#[test]
fn the_editor_gets_the_size_of_the_hint_beside_its_own() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("app.contract");
    for (tag, hint, several, height) in [
        ("input", r#""Hint""#, false, None),
        ("input", r#"["Hint", "H"]"#, false, None),
        ("textarea", r#""Hint""#, true, None),
        // The hint keeps the line height of a Markdown field.
        (
            "textarea markup=\"markdown\"",
            r#""Hint""#,
            true,
            Some(2.1 * 22.),
        ),
    ] {
        let source = THREE.replace(
            r#"input testId="c" aria-label="C" placeholder="Hint" width=200 height=32"#,
            &format!("{tag} testId=\"c\" aria-label=\"C\" placeholder={hint} font-size=22 width=200 height=32:\n        ::placeholder:\n          font-size=16"),
        );
        std::fs::write(&path, source).unwrap();
        let compiled = contract::compile_path_ported_for_target(&path, "windows");
        let Ok(contract::PortCompiled::Ordinary(plan, _)) = compiled else {
            panic!("{tag} does not compile for Windows");
        };
        exact_windows_api::admit(&plan, &Default::default()).unwrap();
        let display = Display::with_calls(plan, Page, (300, 200), 96, || {}).unwrap();
        let mut window = Window::of(display);
        window.click("c");
        let active = window.active();
        let shown = active.face.placeholder.unwrap();
        assert_eq!((&*shown.text, shown.size), ("Hint", Some(16)));
        assert_eq!((active.style.size, active.face.multiline), (22., several));
        assert_eq!(active.style.line_height, height, "{tag}");
        window.click("a");
        assert_eq!(window.active().style.size, 16.);
    }
}
