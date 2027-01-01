//! A field that offers several hints shows the first that fits (LLP 1172.001).
use exact_linux::Host;

const SEARCH: &str = r#"component App:
  action german:
    setLocale("de")
  action english:
    setLocale("en")
  view:
    column align-items="stretch":
      Search(name="Catalog", longHint=t("long"), shortHint=t("short"))
      button "Deutsch" press=german testId="de"
      button "English" press=english testId="en"
component Search(name: string, longHint: string, shortHint: string):
  view:
    input type="search" aria-label=name placeholder=[longHint, shortHint] testId="query"
"#;

fn open(source: &str, size: (u32, u32)) -> Host {
    let folder = tempfile::tempdir().unwrap();
    let strings = folder.path().join("strings");
    std::fs::create_dir(&strings).unwrap();
    for (language, words) in [
        ("en", r#"{"long":"Find books","short":"Find"}"#),
        (
            "de",
            r#"{"long":"Nach Titel oder Autor suchen","short":"Suchen"}"#,
        ),
    ] {
        std::fs::write(strings.join(format!("{language}.json")), words).unwrap();
    }
    let path = folder.path().join("app.contract");
    std::fs::write(&path, source).unwrap();
    let plan = contract::compile_path_ported_for_target(&path, "linux");
    let Ok(contract::PortCompiled::Ordinary(plan, _)) = plan else {
        panic!("{:?}", plan.err());
    };
    let mut host = Host::boot(plan, "/", (), (), size).unwrap();
    host.frame().unwrap();
    host
}

fn hint(host: &Host) -> Option<&str> {
    let field = host.find("query").unwrap();
    host.companion().node(field)?.placeholder.as_deref()
}

fn press(host: &mut Host, button: &str) {
    let button = host.find(button).unwrap();
    host.press(button).unwrap();
    host.frame().unwrap();
}

#[test]
fn a_field_chooses_its_hint_again_for_a_language_and_a_width() {
    // The bitmap font gives "Find books" 63 of the 104 pixels inside the field's margins.
    let mut host = open(SEARCH, (120, 100));
    let field = host.find("query");
    assert_eq!(hint(&host), Some("Find books"));
    let painted = |host: &Host| host.presented().unwrap().frame.clone();
    let long = painted(&host);
    press(&mut host, "de");
    assert_eq!(hint(&host), Some("Suchen"));
    assert_ne!(painted(&host).pixels, long.pixels);
    press(&mut host, "en");
    assert_eq!(hint(&host), Some("Find books"));
    for (width, expected) in [(70, "Find"), (120, "Find books"), (20, "Find")] {
        host.resize((width, 100)).unwrap();
        host.frame().unwrap();
        assert_eq!(hint(&host), Some(expected), "{width}");
    }
    assert_eq!(host.find("query"), field);
}

#[test]
fn a_hint_is_measured_in_its_own_size_inside_the_padding() {
    for (style, expected) in [
        ("", "Find books"),
        (" padding=\"4px 40px\"", "Find"),
        (" font-size=40", "Find"),
        (":\n      ::placeholder:\n        font-size=40", "Find"),
        (
            " font-size=40:\n      ::placeholder:\n        font-size=12",
            "Find books",
        ),
    ] {
        let source = SEARCH.replace(" testId=\"query\"", &format!(" testId=\"query\"{style}"));
        let host = open(&source, (120, 100));
        assert_eq!(hint(&host), Some(expected), "{style}");
    }
}

/// A painted field without a padding keeps eight pixels free on each side of its text.
#[test]
fn a_hint_that_just_fits_the_painted_text_is_shown() {
    for (width, expected) in [(79, "Find books"), (78, "Find")] {
        let host = open(SEARCH, (width, 100));
        assert_eq!(hint(&host), Some(expected), "{width}");
    }
}
