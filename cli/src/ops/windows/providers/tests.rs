use std::fs;

const LIB: &str = "modules/meter/windows/lib.rs";
const MODULE: &str = "modules/meter/module.contract";
const READ: &str = "module:\n  async read() -> string\n";

/// Compile an app of one module, and take the identity of its program.
fn compiled(manifest: &str, files: &[(&str, &str)]) -> Result<Option<String>, String> {
    let app = tempfile::tempdir().unwrap();
    let manifest = format!(r#"{{"packages":["local/meter"],"app":{{"name":"Meter",{manifest}}}"#);
    for (name, text) in [("app.json", &*manifest)].iter().chain(files) {
        let path = app.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    super::super::compile(app.path(), true).map(|package| package.app.providers)
}

fn page(label: &str, show: bool) -> String {
    format!(
        r#"use read from "local/meter"
component App:
  view:
    Panel(show={show})
component Panel(show: bool):
  mutation reading as shape string
  action start:
    send reading = read()
  view:
    column:
      if show:
        button "{label}" press=start
"#
    )
}

#[test]
fn seeded_the_identity_follows_the_app_and_its_providers() {
    let identity = |id: &str, label: &str, provider: &str| {
        let files = [
            ("app.contract", &*page(label, true)),
            (MODULE, READ),
            (LIB, provider),
        ];
        let identity = compiled(&format!(r#""id":"{id}"}}"#), &files).unwrap();
        identity.expect("a program of its own")
    };
    let first = identity("org.exact.one", "Read", "// one");
    assert_eq!(identity("org.exact.one", "Again", "// one"), first);
    assert_ne!(identity("org.exact.two", "Read", "// one"), first);
    assert_ne!(identity("org.exact.one", "Read", "// two"), first);
}

#[test]
fn seeded_a_module_is_checked_where_the_page_never_shows_it() {
    let id = r#""id":"org.exact.one"}"#;
    let hidden = [("app.contract", &*page("Read", false)), (MODULE, READ)];
    let error = compiled(id, &hidden).unwrap_err();
    assert!(error.contains(LIB), "{error}");

    let linked = format!(r#"{id},"link":["local/meter"]"#);
    let files = [
        (
            "app.contract",
            "component App:\n  view:\n    text \"Hello\"\n",
        ),
        (
            MODULE,
            "module:\n  view meter-dial:\n    prop paused: boolean = true\n",
        ),
        (LIB, ""),
    ];
    let error = compiled(&linked, &files).unwrap_err();
    assert!(error.contains("cannot show the native views"), "{error}");
}
