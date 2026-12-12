use super::*;

fn attach_native_module(plan: &mut exact_plan::Plan, source_name: &str) {
    let index = plan
        .sources
        .iter()
        .position(|row| plan.str(row.name) == source_name)
        .expect("source row must exist");
    let push_str = |plan: &mut exact_plan::Plan, text: &str| {
        let id = exact_plan::StrId(plan.strings.len() as u32);
        plan.strings.push(text);
        id
    };
    let extension = push_str(plan, "pkg.ext");
    let package = push_str(plan, "@fixture/pkg");
    let declared = push_str(plan, source_name);
    let empty = push_str(plan, "");
    let substitute = push_str(plan, "{}");
    plan.modules.push(exact_plan::ModulesRow {
        source: exact_plan::SourcesId(index as u32),
        extension,
        package,
        declared,
        send: false,
        live: false,
        request: empty,
        sync: empty,
        substitute,
    });
}

#[test]
fn replaceable_sources_exclude_reserved_and_native_module_sources() {
    let mut plan = contract::compile(
        r#"shape Page
  platform: string
shape Hero
  available: bool
source remote() as shape string
  url "https://example.test/items"
component App
  resource page = exactPage() as shape Page
  resource hero = exactGeometry("hero") as shape Hero
  resource greeting = greeting() as shape string
  resource nativeCall = nativeRead() as shape string
  resource remoteData = remote() as shape string
  view
    column id="hero"
      text page.platform
      text greeting
      text nativeCall
      text remoteData
"#,
    )
    .unwrap();
    attach_native_module(&mut plan, "nativeRead");
    let graph = artifact_graph(&plan, &json!({}), &[], false, "aarch64-apple-ios").unwrap();
    assert_eq!(
        graph["replaceableSources"],
        json!(["greeting", "remote"]),
        "only app-supplied and declared-fetch sources are replaceable by a paired module"
    );
}

#[test]
fn multi_reader_reserved_sources_merge_all_reader_fields() {
    let plan = contract::compile(
        r#"shape PageA
  platform: string
shape PageB
  frozen: bool
shape SegA
  x: number
shape SegB
  width: number
shape VpA
  width: number
  segments: SegA[]
shape VpB
  height: number
  segments: SegB[]
component App
  resource a = exactPage() as shape PageA
  resource b = exactPage() as shape PageB
  resource vpA = exactViewport() as shape VpA
  resource vpB = exactViewport() as shape VpB
  view
    column
      text a.platform
      text (b.frozen ? "yes" : "no")
      text `${vpA.width}`
      text `${vpB.height}`
"#,
    )
    .unwrap();
    let graph = artifact_graph(&plan, &json!({}), &[], false, "aarch64-apple-ios").unwrap();
    assert_eq!(
        graph["sources"]["exactPage"]["result"]["fields"],
        json!([
            {"name": "platform", "type": "String"},
            {"name": "frozen", "type": "Bool"},
        ])
    );
    assert_eq!(
        graph["artifacts"][0]["requires"]["sources"]["exactPage"]["result"]["fields"],
        graph["sources"]["exactPage"]["result"]["fields"]
    );
    assert_eq!(
        graph["sources"]["exactViewport"]["result"]["fields"],
        json!([
            {"name": "width", "type": "Number"},
            {"name": "segments", "type": {"kind": "List", "item": {"kind": "Record", "fields": [
                {"name": "x", "type": "Number"},
                {"name": "width", "type": "Number"},
            ]}}},
            {"name": "height", "type": "Number"},
        ])
    );
}

#[test]
fn multi_reader_reserved_source_preserves_conflicting_field_types() {
    let plan = contract::compile(
        r#"shape PageOk
  platform: string
shape PageBad
  platform: number
component App
  resource a = exactPage() as shape PageOk
  resource b = exactPage() as shape PageBad
  view
    column
      text a.platform
      text `${b.platform}`
"#,
    )
    .unwrap();
    let graph = artifact_graph(&plan, &json!({}), &[], false, "aarch64-apple-ios").unwrap();
    assert_eq!(
        graph["sources"]["exactPage"]["result"]["fields"],
        json!([
            {"name": "platform", "type": "String"},
            {"name": "platform", "type": "Number"},
        ])
    );
}

#[test]
fn list_reserved_geometry_resource_keeps_element_record_shape() {
    let plan = contract::compile(
        r#"shape Hero
  available: bool
  generation: number
component App
  state ids = ["a", "b"]
  resource boxes = exactGeometry(id) for id in ids as shape Hero
  view
    column
      for b in boxes key=b.generation
        text (b.available ? "y" : "n")
"#,
    )
    .unwrap();
    let graph = artifact_graph(&plan, &json!({}), &[], false, "aarch64-apple-ios").unwrap();
    assert_eq!(
        graph["sources"]["exactGeometry"]["result"],
        json!({
            "kind": "Record",
            "fields": [
                {"name": "available", "type": "Bool"},
                {"name": "generation", "type": "Number"},
            ]
        })
    );
}

#[test]
fn rust_module_graph_retains_binary_sources_and_drops_replaceable_ones() {
    let mut plan = contract::compile(
        r#"shape Page
  frozen: bool
component App
  resource page = exactPage() as shape Page
  resource greeting = greeting() as shape string
  resource nativeCall = nativeRead() as shape string
  view
    column
      text (page.frozen ? "yes" : "no")
      text greeting
      text nativeCall
"#,
    )
    .unwrap();
    attach_native_module(&mut plan, "nativeRead");
    let inputs = json!({
        "rustMode": "wasm",
        "grantCeiling": "",
        "rustGrants": "",
    });
    let cards = vec![json!({"name": "rust/app.module.json", "sha256": "0", "bytes": 2})];
    let graph = artifact_graph(&plan, &inputs, &cards, false, "aarch64-apple-ios").unwrap();
    let req_sources = graph["artifacts"][0]["requires"]["sources"]
        .as_object()
        .expect("binary sources must remain on app.plan");
    assert!(req_sources.contains_key("exactPage"));
    assert!(req_sources.contains_key("nativeRead"));
    assert!(!req_sources.contains_key("greeting"));
}

#[test]
fn js_reserved_sources_match_rust_authority() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/source-compat.mjs");
    let text = std::fs::read_to_string(&path).expect("scripts/source-compat.mjs must exist");
    let start = text
        .find("export const RESERVED_SOURCES")
        .expect("RESERVED_SOURCES declaration");
    let open = text[start..].find('[').unwrap() + start + 1;
    let close = text[open..].find(']').unwrap() + open;
    let mut js_names: Vec<String> = text[open..close]
        .split('\'')
        .skip(1)
        .step_by(2)
        .map(str::to_owned)
        .collect();
    js_names.sort();

    let mut rust_names: Vec<String> = exact_plan::RUNNER_OWNED_SOURCES
        .iter()
        .map(|s| (*s).to_owned())
        .chain(
            exact_runner::native_geometry::SOURCES
                .iter()
                .map(|(s, _)| (*s).to_owned()),
        )
        .collect();
    rust_names.sort();
    assert_eq!(
        js_names, rust_names,
        "scripts/source-compat.mjs RESERVED_SOURCES drifted from Rust reserved sources"
    );
}
