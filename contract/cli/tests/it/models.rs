//! `send shown = loadModel("world", place, url)` and `unloadModel("world", place)` (LLP 1183.007 L6).
use exact_plan::{LOAD_MODEL_SEND, UNLOAD_MODEL_SEND};
use std::path::Path;

const APP: &str = r#"type Page = { platform: string }
component App:
  resource page = exactPage() as shape Page
  mutation shown as shape bool
  action load(url: string):
    send shown = loadModel("world", "stage", url)
  action clear:
    send shown = unloadModel("world", "stage")
  view:
    column:
      canvas surface=world() width=80 height=48
      button "Load" press=load("/chair.model")
      button "Clear" press=clear
      text match failure(shown) { case some(why) => why.message, case none => page.platform }
"#;

fn holds(source: &str, names: [&str; 2]) -> [bool; 2] {
    let plan = contract::compile(source).unwrap();
    let sources: Vec<_> = plan.sources.iter().map(|s| plan.str(s.name)).collect();
    names.map(|name| sources.contains(&name))
}

#[test]
fn a_mutation_fills_and_empties_a_place_of_a_canvas() {
    let own = [LOAD_MODEL_SEND, UNLOAD_MODEL_SEND];
    assert_eq!(holds(APP, own), [true, true]);
    let dynamic = APP.replace(r#""world", "stage", url"#, r#""world", page.platform, url"#);
    assert_eq!(holds(&dynamic, own), [true, true]);
    for (old, new, part) in [
        (r#""stage", url"#, "1, url", "the name of a place"),
        (r#""stage")"#, "2)", "the name of a place"),
        ("shape bool", "shape string", "mutation shown as shape bool"),
        (
            r#""world", "stage", url"#,
            r#""moon", "stage", url"#,
            "moon",
        ),
        (r#""world", "stage")"#, r#""moon", "stage")"#, "moon"),
    ] {
        let error = contract::compile(&APP.replace(old, new)).unwrap_err();
        assert_eq!(error.id, "type-model-argument", "{new}: {error}");
        assert!(error.message.contains(part), "{new}: {error}");
    }
}

#[test]
fn an_app_keeps_its_own_source_of_that_name() {
    let declared = format!(
        "source loadModel(shop: string, id: string, url: string) -> bool:\n  url \"https://api.example.com/{{shop}}/{{id}}/{{url}}\"\n{APP}"
    );
    let names = [LOAD_MODEL_SEND, UNLOAD_MODEL_SEND];
    assert_eq!(holds(&declared, names), [false, true]);
    let shorter = APP.replace(r#""world", "stage", url"#, "url");
    assert_eq!(
        holds(&shorter, ["loadModel", LOAD_MODEL_SEND]),
        [true, false]
    );
}

#[test]
fn a_host_without_uploads_refuses_each_send_that_can_run_there() {
    let path = Path::new("app.contract");
    let refused = |source: &str, host: &str| {
        let (plan, map) = contract::compile_path_source_mapped(path, source).unwrap();
        let errors = contract::check_plan_target(&plan, host, Some(&map), path);
        let mut errors = errors.err().unwrap_or_default();
        errors.retain(|e| e.id == "model-target");
        errors
    };
    let guarded = APP.replace("    send ", "    if page.platform == \"web\":\n      send ");
    assert!(refused(APP, "web").is_empty());
    assert!(refused(APP, "android").is_empty());
    for host in ["ios", "macos", "linux", "windows"] {
        let errors = refused(APP, host);
        let lines: Vec<_> = errors.iter().map(|e| e.span.line).collect();
        assert_eq!(lines, [6, 8], "{host}: {errors:?}");
        assert!(errors[0].message.contains(host) && errors[0].message.contains("`platform`"));
        assert!(refused(&guarded, host).is_empty(), "{host}");
    }
}
