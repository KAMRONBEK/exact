//! Navigation resolves actual compiler namespaces and original identifier ranges.

use crate::folder::Folder;
use serde_json::Value;
use std::{path::PathBuf, process::Command};

mod refusals;

struct Fixture(Folder);
impl Fixture {
    fn new() -> Self {
        let path = Folder::new();
        Self(path)
    }
    fn write(&self, name: &str, source: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, source).unwrap();
        path
    }
    fn query(&self, source: &str) -> Value {
        serde_json::from_str(
            &contract::symbols_json(&self.write("app.contract", source), None).unwrap(),
        )
        .unwrap()
    }
    /// [`Fixture::query`] as `symbols --editor` answers it.
    fn editor_query(&self, source: &str) -> Value {
        serde_json::from_str(
            &contract::editor_symbols_json(&self.write("app.contract", source), None).unwrap(),
        )
        .unwrap()
    }
}

fn defs(graph: &Value) -> &[Value] {
    graph["definitions"].as_array().unwrap()
}
fn refs(graph: &Value) -> &[Value] {
    graph["references"].as_array().unwrap()
}
fn definition<'a>(graph: &'a Value, kind: &str, name: &str, owner: Option<&str>) -> &'a Value {
    defs(graph)
        .iter()
        .find(|d| d["kind"] == kind && d["name"] == name && d["owner"].as_str() == owner)
        .unwrap_or_else(|| panic!("missing {kind} {name}: {graph}"))
}
fn target<'a>(graph: &'a Value, reference: &Value) -> &'a Value {
    &defs(graph)[reference["to"].as_u64().unwrap() as usize]
}
fn spelling(symbol: &Value) -> String {
    let source = std::fs::read_to_string(symbol["file"].as_str().unwrap()).unwrap();
    let line = source
        .lines()
        .nth(symbol["line"].as_u64().unwrap() as usize - 1)
        .unwrap();
    line[symbol["col"].as_u64().unwrap() as usize - 1
        ..symbol["end_col"].as_u64().unwrap() as usize - 1]
        .into()
}
fn at_line<'a>(graph: &'a Value, name: &str, line: usize) -> Vec<&'a Value> {
    refs(graph)
        .iter()
        .filter(|r| r["name"] == name && r["line"] == line as u64)
        .collect()
}
fn line(source: &str, text: &str) -> usize {
    source.lines().position(|l| l.contains(text)).unwrap() + 1
}

#[test]
fn bounded_lists_keep_the_element_shape_symbol() {
    let source = "type Item = {\n  label: string,\n}\ntype Props = {\n  rows: Item[2],\n}\ncomponent App:\n  view:\n    text \"Example\"\n";
    let f = Fixture::new();
    let graph = f.query(source);
    let reads = at_line(&graph, "Item", line(source, "rows: Item"));
    assert_eq!(reads.len(), 1, "{graph}");
    assert_eq!(
        target(&graph, reads[0]),
        definition(&graph, "shape", "Item", None)
    );
    assert_eq!(spelling(reads[0]), "Item");
}

/// A bounded list's item is its element shape wherever a binder reads it:
/// a resource's `for`, a view's `for` and a `map` callback, as over an
/// unbounded list.
#[test]
fn a_bounded_lists_binders_read_the_element_shapes_fields() {
    let source = "type Row = {\n  id: string,\n}\ncomponent App:\n  state rows: Row[8] = []\n  resource details = detail(row.id) for row in rows key=row.id as shape string\n  view:\n    column:\n      for each in rows key=each.id:\n        text each.id\n      text rows.map((mapped) => mapped.id).join(\",\")\n";
    let f = Fixture::new();
    let graph = f.query(source);
    let id = definition(&graph, "field", "id", Some("Row"));
    for (at, reads) in [
        ("resource details", 2),
        ("for each", 1),
        ("text each.id", 1),
        ("rows.map", 1),
    ] {
        let found = at_line(&graph, "id", line(source, at));
        assert_eq!(found.len(), reads, "{at}: {graph}");
        for r in found {
            assert_eq!(r["kind"], "field", "{at}: {r}");
            assert_eq!(target(&graph, r), id, "{at}: {r}");
            assert_eq!(spelling(r), "id");
        }
    }
}

#[test]
fn resource_context_references_resolve_at_their_original_source_ranges() {
    let source = r#"component App
  state car = "train"
  state minute = 0
  derive sample = minute + 1
  resource status = status(car) with max(sample, minute) as shape string
  action tick
    minute = minute + 1
  action choose(value: string)
    car = value
  view
    text status
"#;
    let f = Fixture::new();
    let graph = f.query(source);
    for (name, kind) in [("car", "state"), ("sample", "derive"), ("minute", "state")] {
        let refs = at_line(&graph, name, line(source, "resource status"));
        assert_eq!(refs.len(), 1, "{name}: {graph}");
        assert_eq!(target(&graph, refs[0])["kind"], kind);
        assert_eq!(spelling(refs[0]), name);
    }
}

const SOURCE: &str = r##"type Item = {
  id: string,
  label: string,
}
type Other = {
  label: string,
}
fn label(value: Item) -> string = value.label
fn otherLabel(value: Other) -> string = value.label
component App:
  state textValue = "root"
  state choice = some("chosen")
  resource items = loadItems() as shape Item[]
  mutation saved as shape Item
  action edit(textValue: string):
    textValue = textValue
  action save(item: Item):
    send saved = saveItem(item)
    refresh items
    focus("entry")
  action tick:
    textValue = "tick"
  task ticker mount:
    every(1000, tick)
  provide:
    accent = "#fff"
  view:
    column navigationBack="entry":
      input id="entry" testId="entry-test" value=textValue change=edit
      for item in items key=item.id:
        Row(item=item, onPick=save)
      match choice:
        some(textValue):
          text textValue
        none:
          text textValue
      text `é ${match choice { case some(textValue) => textValue, case none => textValue }}`
component Row:
  props:
    item: Item
    onPick: action
  inject:
    accent: string
  slot:
    tone = accent
  view:
    button press=onPick(item) background-color=accent:
      text label(item)
      children
"##;

#[test]
fn exact_ranges_cover_declarations_sources_locals_fields_and_ids() {
    let f = Fixture::new();
    let graph = f.query(SOURCE);
    for symbol in defs(&graph).iter().chain(refs(&graph)) {
        let actual = spelling(symbol);
        let name = symbol["name"].as_str().unwrap();
        assert!(
            actual == name || actual == format!("\"{name}\""),
            "{actual:?}: {symbol}"
        );
    }
    for (kind, name) in [
        ("component", "App"),
        ("state", "textValue"),
        ("resource", "items"),
        ("mutation", "saved"),
        ("source", "loadItems"),
        ("source", "saveItem"),
        ("task", "ticker"),
        ("provide", "accent"),
        ("inject", "accent"),
        ("slot", "tone"),
        ("id", "entry"),
        ("testId", "entry-test"),
    ] {
        definition(&graph, kind, name, None);
    }
    assert_eq!(
        refs(&graph)
            .iter()
            .filter(|r| r["kind"] == "id" && r["name"] == "entry")
            .count(),
        2
    );
    let action = at_line(&graph, "tick", line(SOURCE, "every(1000"));
    assert_eq!(action.len(), 1);
    assert_eq!(target(&graph, action[0])["kind"], "action");
    // An action's effects are inferred and shown on its definition
    // (LLP 1035.005.000 D1); nothing else carries `writes`.
    for (name, writes) in [
        ("edit", vec!["textValue"]),
        ("save", vec!["saved"]),
        ("tick", vec!["textValue"]),
    ] {
        let action = definition(&graph, "action", name, None);
        assert_eq!(action["writes"], serde_json::json!(writes));
    }
    assert!(refs(&graph).iter().all(|r| r.get("writes").is_none()));
    assert!(defs(&graph)
        .iter()
        .all(|d| (d["kind"] == "action") == d.get("writes").is_some()));
}

#[test]
fn forget_names_the_state_even_when_a_parameter_shadows_it() {
    let source = r#"component App:
  state units = "C" persist
  action reset(units: string):
    forget units
"#;
    let f = Fixture::new();
    let graph = f.editor_query(source);
    let found = at_line(&graph, "units", line(source, "forget units"));
    assert_eq!(found.len(), 1);
    assert_eq!(target(&graph, found[0])["kind"], "state");
    assert_eq!(spelling(found[0]), "units");
}

#[test]
fn parameters_and_branch_bindings_shadow_reads_but_never_assignment_targets() {
    let f = Fixture::new();
    let graph = f.query(SOURCE);
    let both = at_line(&graph, "textValue", line(SOURCE, "textValue = textValue"));
    assert_eq!(both.len(), 2);
    assert_eq!(target(&graph, both[0])["kind"], "state");
    assert_eq!(target(&graph, both[1])["kind"], "parameter");
    let local_line = line(SOURCE, "          text textValue");
    let some = at_line(&graph, "textValue", local_line);
    let none = at_line(&graph, "textValue", local_line + 2);
    assert_eq!(target(&graph, some[0])["kind"], "local");
    assert_eq!(target(&graph, none[0])["kind"], "state");
    let template = at_line(&graph, "textValue", line(SOURCE, "text `é"));
    assert_eq!(template.len(), 2);
    assert_eq!(target(&graph, template[0])["kind"], "local");
    assert_eq!(target(&graph, template[1])["kind"], "state");
}

#[test]
fn field_references_use_the_inferred_shape_and_component_arguments_name_props() {
    let f = Fixture::new();
    let graph = f.query(SOURCE);
    for (function, shape) in [("fn label", "Item"), ("fn otherLabel", "Other")] {
        let reference = at_line(&graph, "label", line(SOURCE, function));
        let field = reference.iter().find(|r| r["kind"] == "field").unwrap();
        assert_eq!(target(&graph, field)["owner"], shape);
    }
    let item_refs = at_line(&graph, "item", line(SOURCE, "Row(item=item"));
    assert_eq!(item_refs.len(), 2);
    assert_eq!(target(&graph, item_refs[0])["kind"], "prop");
    assert_eq!(target(&graph, item_refs[0])["component"], "Row");
    assert_eq!(target(&graph, item_refs[1])["kind"], "local");
    let field = at_line(&graph, "id", line(SOURCE, "for item"));
    assert_eq!(target(&graph, field[0])["owner"], "Item");
}

#[test]
fn imported_definitions_are_canonical_and_imports_point_at_names() {
    let f = Fixture::new();
    let row = f
        .write(
            "lib/row.contract",
            "component Row\n  props\n    label: string\n  view\n    text label\n",
        )
        .canonicalize()
        .unwrap();
    let graph = f.query(
        "use Row from \"./lib/row.contract\"\ncomponent App\n  view\n    Row(label=\"hello\")\n",
    );
    let d = definition(&graph, "component", "Row", None);
    assert_eq!(d["file"], row.to_string_lossy().as_ref());
    assert_eq!(
        (d["col"].as_u64(), d["end_col"].as_u64()),
        (Some(11), Some(14))
    );
    let references: Vec<_> = refs(&graph)
        .iter()
        .filter(|r| r["kind"] == "component" && r["name"] == "Row")
        .collect();
    assert_eq!(references.len(), 2);
    assert_eq!(references[0]["col"], 5);
    for r in references {
        assert_eq!(target(&graph, r), d);
    }
}

#[test]
fn shape_and_function_only_modules_are_queryable_without_a_fake_app() {
    let f = Fixture::new();
    let graph=f.query("type Item = {\n  name: string,\n}\nfn title(item: Item) -> string = item.name\nstyle Card:\n  padding=8\n");
    definition(&graph, "shape", "Item", None);
    definition(&graph, "style", "Card", None);
    assert!(refs(&graph)
        .iter()
        .any(|r| r["kind"] == "field" && r["name"] == "name"));
    assert!(defs(&graph).iter().all(|d| d["kind"] != "component"));
}

#[test]
fn duplicate_ids_report_all_authored_targets() {
    let f = Fixture::new();
    let graph=f.query("component App\n  action focusEntry\n    focus(\"entry\")\n  action dismiss\n    blur(\"entry\")\n  view\n    column\n      input id=\"entry\"\n      input id=\"entry\"\n");
    let refs: Vec<_> = refs(&graph).iter().filter(|r| r["kind"] == "id").collect();
    assert_eq!(refs.len(), 4, "focus and blur each name both targets");
    assert_ne!(refs[0]["to"], refs[1]["to"]);
    assert_ne!(refs[2]["to"], refs[3]["to"]);
}

#[test]
fn font_families_resolve_literal_element_and_style_uses_with_exact_ranges() {
    let f = Fixture::new();
    let graph = f.query(
        r#"font "Élan \"Display\"" = "assets/display.otf"
font "Body Face"
  400 = "assets/body.otf"
style Heading
  font-family="Élan \"Display\""
component App
  view
    column
      text "Élan \"Display\"" class=Heading
      text "heading" font-family="Élan \"Display\""
      text "body" font-family="Body Face"
      text "generic" font-family="system-ui"
"#,
    );
    let display = definition(&graph, "font", "Élan \"Display\"", None);
    let body = definition(&graph, "font", "Body Face", None);
    assert_eq!(spelling(display), r#""Élan \"Display\"""#);
    assert_eq!(spelling(body), "\"Body Face\"");
    let font_refs: Vec<_> = refs(&graph)
        .iter()
        .filter(|r| r["kind"] == "font")
        .collect();
    assert_eq!(font_refs.len(), 3);
    assert_eq!(
        font_refs
            .iter()
            .map(|r| r["line"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        [5, 10, 11]
    );
    for reference in font_refs {
        let declaration = target(&graph, reference);
        assert_eq!(spelling(reference), spelling(declaration));
        assert!(declaration == display || declaration == body);
    }
    // Navigation reads source only; missing font bytes are a build-time refusal.
    assert_eq!(std::fs::read_dir(&f.0).unwrap().count(), 1);
}

#[test]
fn compiler_generated_names_have_no_symbols() {
    let f = Fixture::new();
    for source in [
        "component App:\n  state id = 1\n  view:\n    column:\n      Card() key=id\ncomponent Card:\n  view:\n    text \"a\"\n",
        "component App:\n  view:\n    text(\"a\", opacity=1):\n      @media (min-width: 500px):\n        opacity=0.5\n",
        "style A:\n  opacity=0.2\n  when env.reducedMotion:\n    opacity=0.6\ncomponent App:\n  view:\n    text(\"a\", class=A)\n",
    ] {
        for graph in [f.query(source), f.editor_query(source)] {
            definition(&graph, "component", "App", None);
            for symbol in defs(&graph).iter().chain(refs(&graph)) {
                assert_eq!(spelling(symbol), symbol["name"], "{symbol}");
            }
        }
    }
}

#[test]
fn reusing_an_authored_viewport_keeps_only_the_written_width_read() {
    let f = Fixture::new();
    let source = "type Window = {\n  width: number,\n}\ncomponent App:\n  resource viewport = exactViewport() as shape Window\n  view:\n    text(`${viewport.width}`, opacity=1):\n      @media (max-width: 500px):\n        opacity=0.5\n";
    for graph in [f.query(source), f.editor_query(source)] {
        let call = definition(&graph, "source", "exactViewport", None);
        assert_eq!(spelling(call), "exactViewport");
        let width = refs(&graph).iter().filter(|r| r["name"] == "width");
        assert_eq!(width.map(spelling).collect::<Vec<_>>(), ["width"]);
    }
}

#[test]
fn imported_fonts_keep_their_declaration_and_use_locations() {
    let f = Fixture::new();
    let font = f
        .write(
            "font.contract",
            "font \"Brand\" = \"assets/brand.otf\"\nstyle Body\n  font-family=\"Brand\"\n",
        )
        .canonicalize()
        .unwrap();
    let style = f
        .write(
            "heading.contract",
            "use Body from \"./font.contract\"\nstyle Heading\n  font-family=\"Brand\"\n",
        )
        .canonicalize()
        .unwrap();
    let graph = f.query("use Heading from \"./heading.contract\"\nuse Body from \"./font.contract\"\ncomponent App\n  view\n    text \"Brand\" font-family=\"Brand\"\n");
    let declaration = definition(&graph, "font", "Brand", None);
    assert_eq!(declaration["file"], font.to_string_lossy().as_ref());
    assert_eq!(
        (declaration["col"].as_u64(), declaration["end_col"].as_u64()),
        (Some(6), Some(13))
    );
    let font_refs: Vec<_> = refs(&graph)
        .iter()
        .filter(|r| r["kind"] == "font")
        .collect();
    assert_eq!(font_refs.len(), 3); // two styles, one element, no font import form
    for reference in &font_refs {
        assert_eq!(target(&graph, reference), declaration);
        assert_eq!(spelling(reference), "\"Brand\"");
    }
    assert_eq!(
        font_refs
            .iter()
            .filter(|r| r["file"] == style.to_string_lossy().as_ref())
            .count(),
        1
    );
    let only_font = f.write(
        "only-font.contract",
        "font \"Brand\" = \"assets/brand.otf\"\n",
    );
    let module: Value =
        serde_json::from_str(&contract::symbols_json(&only_font, None).unwrap()).unwrap();
    assert_eq!(defs(&module).len(), 1);
    assert!(refs(&module).is_empty());
    assert_eq!(spelling(&defs(&module)[0]), "\"Brand\"");
}

#[test]
fn navigation_uses_build_import_refusals_including_cached_name_checks_and_cycles() {
    let f = Fixture::new();
    f.write("row.contract", "component Row\n  view\n    text \"row\"\n");
    for source in [
        "use Row from \"./row.contract\"\nuse Missing from \"./row.contract\"\ncomponent App\n  view\n    Row()\n",
        "use Row from \"../row.contract\"\ncomponent App\n  view\n    Row()\n",
        "use App from \"./app.contract\"\ncomponent App\n  view\n    text \"app\"\n",
    ] {
        let root=f.write("app.contract",source);
        let build=contract::compile_path(&root).unwrap_err();
        let query=contract::symbols_json(&root, None).unwrap_err();
        assert_eq!(build,query.errors[0]);
        assert_eq!(query.errors, contract::symbols_json(&root, Some("absent")).unwrap_err().errors);
    }
}

#[test]
fn exact_name_queries_preserve_ambiguous_definitions_and_reference_targets() {
    let f = Fixture::new();
    let root = f.write("app.contract", SOURCE);
    let full: Value = serde_json::from_str(&contract::symbols_json(&root, None).unwrap()).unwrap();
    for name in [
        "textValue",
        "label",
        "item",
        "App",
        "entry",
        "absent",
        "TextValue",
        "",
    ] {
        let named: Value =
            serde_json::from_str(&contract::symbols_json(&root, Some(name)).unwrap()).unwrap();
        let expected: Vec<_> = defs(&full).iter().filter(|d| d["name"] == name).collect();
        assert_eq!(defs(&named).iter().collect::<Vec<_>>(), expected);
        let expected: Vec<_> = refs(&full).iter().filter(|r| r["name"] == name).collect();
        assert_eq!(refs(&named).len(), expected.len());
        for (actual, original) in refs(&named).iter().zip(expected) {
            assert_eq!(target(&named, actual), target(&full, original));
            for key in ["kind", "name", "file", "line", "col", "end_col"] {
                assert_eq!(actual[key], original[key]);
            }
        }
    }
    // A matching declaration does not hide an unrelated type error.
    let bad = f.write(
        "bad.contract",
        "component App\n  derive broken = missing\n  view\n    text \"ok\"\n",
    );
    assert_eq!(
        contract::symbols_json(&bad, None).unwrap_err().errors,
        contract::symbols_json(&bad, Some("App"))
            .unwrap_err()
            .errors
    );
}

#[test]
fn cli_named_queries_accept_literal_names_and_keep_json_read_only() {
    let f = Fixture::new();
    let source = "font \"Élan Display\" = \"assets/font.otf\"\ncomponent App\n  view\n    text \"font\" font-family=\"Élan Display\"\n    input id=\"--entry\"\n";
    let root = f.write("app.contract", source);
    for (name, definitions, references) in
        [("Élan Display", 1, 1), ("--entry", 1, 0), ("missing", 0, 0)]
    {
        let output = Command::new(env!("CARGO_BIN_EXE_contract"))
            .args(["symbols", root.to_str().unwrap(), "--name", name])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(output.stderr.is_empty());
        let graph: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(defs(&graph).len(), definitions);
        assert_eq!(refs(&graph).len(), references);
        for reference in refs(&graph) {
            assert_eq!(reference["to"], 0);
        }
    }
    assert_eq!(std::fs::read_to_string(&root).unwrap(), source);
    assert_eq!(std::fs::read_dir(&f.0).unwrap().count(), 1);
    for args in [
        vec!["symbols", root.to_str().unwrap(), "--name"],
        vec!["symbols", root.to_str().unwrap(), "--wrong", "App"],
        vec!["symbols", root.to_str().unwrap(), "--name", "App", "extra"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_contract"))
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains("--name"));
    }
    for flag in ["--help", "-h"] {
        let output = Command::new(env!("CARGO_BIN_EXE_contract"))
            .args(["symbols", flag])
            .output()
            .unwrap();
        assert!(output.status.success());
        assert!(output.stderr.is_empty());
        assert!(String::from_utf8_lossy(&output.stdout).contains("--name <exact-name>"));
    }
}

#[test]
fn cli_is_read_only_json_and_refuses_extra_arguments() {
    let f = Fixture::new();
    let root = f.write("app.contract", SOURCE);
    let out = Command::new(env!("CARGO_BIN_EXE_contract"))
        .arg("symbols")
        .arg(&root)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let graph: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(defs(&graph).len() > 20);
    assert_eq!(std::fs::read_to_string(&root).unwrap(), SOURCE);
    assert_eq!(std::fs::read_dir(&f.0).unwrap().count(), 1);
    for args in [
        vec!["symbols"],
        vec!["symbols", "--unknown"],
        vec!["symbols", root.to_str().unwrap(), "extra"],
    ] {
        assert_eq!(
            Command::new(env!("CARGO_BIN_EXE_contract"))
                .args(args)
                .output()
                .unwrap()
                .status
                .code(),
            Some(2)
        );
    }
}

#[test]
fn built_in_type_names_do_not_resolve_to_unrelated_authored_shapes() {
    let f = Fixture::new();
    for ty in ["string", "number", "bool", "unit"] {
        let field = if ty == "string" { "number" } else { "string" };
        let source = format!(
            "type {ty} = {{\n  field: {field},\n}}\nfn identity(value: {ty}) -> {ty} = value\n"
        );
        let graph = f.query(&source);
        definition(&graph, "shape", ty, None);
        assert!(refs(&graph).iter().all(|r| r["kind"] != "shape"), "{graph}");
    }
}

#[test]
fn route_paths_and_router_slot_offsets_follow_the_type_checker() {
    let f = Fixture::new();
    let graph = f.query("routes nav:\n  home \"/\"\n  item \"/item/:id\"\ntype Item = {\n  label: string,\n}\ncomponent App:\n  state selected = \"one\"\n  resource item = load() as shape Item\n  derive url = path(\"item\", selected)\n  view:\n    text `${nav.tab} ${item.label} ${url}`\n");
    let route = refs(&graph)
        .iter()
        .find(|r| r["kind"] == "route" && r["name"] == "item")
        .unwrap();
    assert_eq!(target(&graph, route)["line"], 3);
    assert!(refs(&graph)
        .iter()
        .any(|r| r["kind"] == "state" && r["name"] == "nav"));
    let field = refs(&graph)
        .iter()
        .find(|r| r["kind"] == "field" && r["name"] == "label")
        .unwrap();
    assert_eq!(target(&graph, field)["owner"], "Item");
    let graph = f.query("fn path(value: string) -> string = value\ncomponent App:\n  view:\n    text path(\"ordinary string\")\n");
    assert!(refs(&graph)
        .iter()
        .any(|r| r["kind"] == "fn" && r["name"] == "path"));
    assert!(refs(&graph).iter().all(|r| r["kind"] != "route"));
}

#[test]
fn each_definition_has_its_type_as_typescript_and_the_shapes_its_types_name() {
    let f = Fixture::new();
    let graph = f.editor_query(
        r#"routes nav:
  home "/"
type Tag = {
  name: string,
}
type Item = {
  id: string,
  tags: string[],
  parent: Tag?,
}
fn label(value: Item) -> string = value.id
component App:
  state count = 0
  derive doubled = count * 2
  derive ids = items.map((i) => i.id)
  resource items = loadItems() as shape Item[]
  mutation saved as shape Item
  action save(item: Item, note: string):
    let next = count + 1
    count = next
    send saved = saveItem(item, note)
  view:
    column:
      for item, at in items key=item.id:
        Row(item=item, pick=save)
component Row:
  props:
    item: Item
    pick: action
  view:
    button press=pick(item, "") testId="row":
      text label(item)
"#,
    );
    let ty = |kind: &str, name: &str, owner: Option<&str>| {
        definition(&graph, kind, name, owner)["type"]
            .as_str()
            .map(str::to_owned)
    };
    let local = |name: &str, line: u64| {
        let d = defs(&graph)
            .iter()
            .find(|d| d["kind"] == "local" && d["name"] == name && d["line"] == line)
            .unwrap_or_else(|| panic!("missing local {name}: {graph}"));
        d["type"].as_str().map(str::to_owned)
    };
    let item = "{ id: string; tags: string[]; parent: Tag | null }";
    for (got, expected) in [
        (ty("shape", "Item", None), Some(item)),
        (ty("field", "tags", Some("Item")), Some("string[]")),
        (ty("field", "parent", Some("Item")), Some("Tag | null")),
        (ty("fn", "label", None), Some("(value: Item) => string")),
        (ty("parameter", "value", Some("label")), Some("Item")),
        (ty("state", "count", None), Some("number")),
        (ty("state", "nav", None), Some("Router")),
        (ty("derive", "doubled", None), Some("number")),
        (ty("derive", "ids", None), Some("string[]")),
        (ty("resource", "items", None), Some("Item[]")),
        (ty("mutation", "saved", None), Some("Item | null")),
        (
            ty("action", "save", None),
            Some("(item: Item, note: string) => void"),
        ),
        (ty("parameter", "note", Some("save")), Some("string")),
        // A bare `action` prop is called with two arguments here: its arity is not declared.
        (ty("prop", "pick", None), None),
        (local("next", 19), Some("number")),
        (local("i", 15), Some("Item")),
        (local("item", 24), Some("Item")),
        (local("at", 24), Some("number")),
        // A route, a component and a source have no type in the checker.
        (ty("route", "home", None), None),
        (ty("component", "App", None), None),
        (ty("source", "loadItems", None), None),
    ] {
        assert_eq!(got.as_deref(), expected, "{graph}");
    }
    let shape = |name: &str| {
        let shapes = graph["shapes"].as_array().unwrap();
        let found: Vec<_> = shapes.iter().filter(|s| s["name"] == name).collect();
        assert_eq!(found.len(), 1, "{name}: {graph}");
        // A program that loaded is one scope: no shape names a file.
        assert!(found[0].get("file").is_none(), "{graph}");
        found[0]["type"].as_str().unwrap().to_owned()
    };
    assert_eq!(shape("Item"), item);
    assert_eq!(shape("Tag"), "{ name: string }");
    // The router's shapes, which no file declares, are named by the router state's type.
    assert_eq!(
        shape("Router"),
        "{ tab: string; tabs: Tab[]; next: number }"
    );
    for name in ["Tab", "Entry", "Params"] {
        shape(name);
    }
}

/// When loading stops, each file is read on its own, and two of them may
/// declare different shapes of one name: each keeps its own.
#[test]
fn files_read_on_their_own_keep_their_own_shapes_of_one_name() {
    let f = Fixture::new();
    let other = f.write(
        "other.contract",
        "type Item = {\n  title: string,\n}\nfn name(value: Item) -> string = value.title\n",
    );
    let app = f.write(
        "app.contract",
        r#"use Gone from "./gone.contract"
use name from "./other.contract"
type Item = {
  id: number,
}
fn key(value: Item) -> number = value.id
component App:
  view:
    text "x"
"#,
    );
    let partial = contract::editor_symbols_json(&app, None).unwrap_err();
    let graph: Value = serde_json::from_str(&partial.json).unwrap();
    let of = |file: &std::path::Path| {
        let file = file.canonicalize().unwrap();
        let found: Vec<_> = (graph["shapes"].as_array().unwrap().iter())
            .filter(|s| {
                s["name"] == "Item"
                    && s["file"]
                        .as_str()
                        .is_some_and(|at| std::path::Path::new(at).canonicalize().unwrap() == file)
            })
            .map(|s| s["type"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(found.len(), 1, "{graph}");
        found[0].clone()
    };
    assert_eq!(of(&app), "{ id: number }");
    assert_eq!(of(&other), "{ title: string }");
}

#[test]
fn a_shape_typescript_cannot_name_is_written_by_an_alias_no_shape_has() {
    let f = Fixture::new();
    let graph = f.editor_query(
        r#"type A-B = {
  x: number,
}
type A_B = {
  y: string,
}
type class = {
  z: number,
}
fn first(value: A-B) -> number = value.x
fn second(value: A_B, other: class) -> string = value.y
component App:
  state one = A-B(x=1)
  view:
    text "x"
"#,
    );
    let ty = |kind: &str, name: &str| definition(&graph, kind, name, None)["type"].clone();
    // `A_B` is a shape's own name, so `A-B` is not written as it.
    assert_eq!(ty("fn", "first"), "(value: A_B_) => number");
    assert_eq!(ty("fn", "second"), "(value: A_B, other: class_) => string");
    assert_eq!(
        graph["shapes"],
        serde_json::json!([
            { "name": "A-B", "as": "A_B_", "type": "{ x: number }" },
            { "name": "A_B", "type": "{ y: string }" },
            { "name": "class", "as": "class_", "type": "{ z: number }" },
        ])
    );
}

#[test]
fn a_declaration_the_check_leaves_out_has_no_type_of_its_namesake() {
    let f = Fixture::new();
    let path = f.write(
        "app.contract",
        r#"type Item = {
  id: string,
}
type Item = {
  id: number,
}
fn key(value: Item) -> string = value.id
fn key(value: Item) -> number = 1
component App:
  view:
    text "x"
"#,
    );
    let graph: Value =
        serde_json::from_str(&contract::editor_symbols_json(&path, None).unwrap_err().json)
            .unwrap();
    let types = |kind: &str, name: &str| -> Vec<(u64, Option<String>)> {
        let mut found: Vec<_> = (defs(&graph).iter())
            .filter(|d| d["kind"] == kind && d["name"] == name)
            .map(|d| {
                let line = d["line"].as_u64().unwrap();
                (
                    line,
                    d.get("type").and_then(Value::as_str).map(str::to_owned),
                )
            })
            .collect();
        found.sort();
        found
    };
    assert_eq!(
        types("shape", "Item"),
        [(1, Some("{ id: string }".into())), (4, None)]
    );
    assert_eq!(
        types("field", "id"),
        [(2, Some("string".into())), (5, None)]
    );
    assert_eq!(
        types("fn", "key"),
        [(7, Some("(value: Item) => string".into())), (8, None)]
    );
}

#[test]
fn a_refused_check_keeps_the_declared_types_of_shapes_and_fields_only() {
    let f = Fixture::new();
    let path = f.write(
        "app.contract",
        "type Item = {\n  id: string,\n}\ncomponent App:\n  state count = 0\n  view:\n    text count.foo\n",
    );
    let graph: Value =
        serde_json::from_str(&contract::editor_symbols_json(&path, None).unwrap_err().json)
            .unwrap();
    assert_eq!(
        definition(&graph, "shape", "Item", None)["type"],
        "{ id: string }"
    );
    assert_eq!(
        definition(&graph, "field", "id", Some("Item"))["type"],
        "string"
    );
    assert!(definition(&graph, "state", "count", None)
        .get("type")
        .is_none());
}

#[test]
fn a_let_is_a_local_for_its_block_and_a_record_names_its_shape_and_fields() {
    // LLP 1035.005.000 D2 and D3.
    let fixture = Fixture::new();
    let graph = fixture.query(
        "type F = {\n  title: string,\n  done: bool,\n}\ncomponent App:\n  state f = F(title=\"a\", done=false)\n  action go:\n    let next = f with { done: true }\n    f = next\n  view:\n    text f.title\n",
    );
    let local = definition(&graph, "local", "next", Some("go"));
    assert_eq!(
        (local["line"].as_u64(), local["col"].as_u64()),
        (Some(8), Some(9))
    );
    let reads = at_line(&graph, "next", 9);
    assert_eq!(reads.len(), 1);
    assert_eq!(target(&graph, reads[0]), local);
    let shape = definition(&graph, "shape", "F", None);
    let uses = at_line(&graph, "F", 6);
    assert_eq!(uses.len(), 1, "line 6");
    assert_eq!(target(&graph, uses[0]), shape);
    assert_eq!(spelling(uses[0]), "F");
    let done = definition(&graph, "field", "done", Some("F"));
    for line in [6, 8] {
        let uses = at_line(&graph, "done", line);
        assert_eq!(uses.len(), 1, "line {line}");
        assert_eq!(target(&graph, uses[0]), done);
        assert_eq!(spelling(uses[0]), "done");
    }
}

#[test]
fn a_call_refers_to_its_callee_and_the_caller_writes_what_it_writes() {
    // LLP 1089 D5: `symbols --name enter` answers what Enter touches.
    let source = r#"component App
  state seen = 0
  state log = ""
  action Picked(v: number)
    seen = v
  action enter(next: number)
    log = "enter"
    Picked(next)
  provide
    onPick = Picked(3)
  view
    column
      button press=enter(1) testId="enter"
        text "enter"
      Row(go=Picked)

component Row
  props
    go: action
  state taps = 0
  action tap
    go(2)
    taps = taps + 1
  view
    button press=tap testId="tap"
      text "tap"
"#;
    let f = Fixture::new();
    let graph = f.query(source);
    let enter = definition(&graph, "action", "enter", None);
    assert_eq!(enter["writes"], serde_json::json!(["seen", "log"]));
    for expr in ["Picked(next)", "onPick = Picked(3)"] {
        let call = at_line(&graph, "Picked", line(source, expr));
        assert_eq!(call.len(), 1, "{expr}");
        assert_eq!(target(&graph, call[0])["kind"], "action");
    }
    let prop = at_line(&graph, "go", line(source, "    go(2)"));
    assert_eq!(prop.len(), 1);
    assert_eq!(target(&graph, prop[0])["kind"], "prop");
    // A prop call writes the owner's slots, none of this component's.
    let tap = definition(&graph, "action", "tap", None);
    assert_eq!(tap["writes"], serde_json::json!(["taps"]));
}

#[test]
fn an_ambiguous_call_in_an_imported_component_is_refused_alike_with_its_declaration() {
    // LLP 1089 D1: build and navigation report the same refusal, its
    // related location in the imported file where the prop is declared.
    let f = Fixture::new();
    let viewer = f.write(
        "viewer.contract",
        "component Viewer\n  props\n    close: action\n  action swiped\n    close()\n  view\n    button press=swiped testId=\"swipe\"\n      text \"x\"\n",
    );
    let root = f.write(
        "app.contract",
        "use Viewer from \"./viewer.contract\"\ncomponent App\n  state open = true\n  action dismiss\n    open = false\n  view\n    Viewer(close=dismiss)\n",
    );
    let build = contract::compile_path(&root).unwrap_err();
    let query = contract::symbols_json(&root, None).unwrap_err();
    assert_eq!(build, query.errors[0]);
    assert_eq!(build.id, "syntax-call-ambiguous", "{build}");
    let viewer = viewer.canonicalize().unwrap();
    assert_eq!(build.file.as_deref(), Some(viewer.as_path()));
    assert_eq!(build.span.line, 5);
    let related = build.related.first().expect("the declaration");
    assert_eq!(
        (related.file.as_deref(), related.span.line),
        (Some(viewer.as_path()), 3)
    );
}

/// `contract symbols` run as an editor runs it: its exit code, its stdout as
/// JSON, and its stderr.
fn cli(root: &std::path::Path) -> (Option<i32>, Value, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_contract"))
        .arg("symbols")
        .arg(root)
        .output()
        .unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();
    let graph = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("stdout is not JSON ({e}); stderr: {stderr}"));
    (out.status.code(), graph, stderr)
}

/// A refused program's output: exit 1, the build's first refusal first in
/// `errors` and on stderr, and none of what was refused named.
fn refused(root: &std::path::Path, hidden: &[&str]) -> Value {
    let (code, graph, stderr) = cli(root);
    assert_eq!(code, Some(1), "{graph}");
    let build = contract::compile_path(root).unwrap_err();
    let first: Value = serde_json::from_str(&build.to_json()).unwrap();
    assert_eq!(graph["errors"][0], first, "{graph}");
    assert!(stderr.contains(&build.to_string()), "{stderr}");
    for name in hidden {
        assert!(
            defs(&graph)
                .iter()
                .chain(refs(&graph))
                .all(|s| s["name"] != *name),
            "{name}: {graph}"
        );
    }
    // A program some of which was refused writes no inferred effects.
    assert!(defs(&graph).iter().all(|d| d.get("writes").is_none()));
    graph
}

/// The kinds of the definitions each reference to `name` on `line` has an
/// edge to.
fn edges<'a>(graph: &'a Value, name: &str, line: usize) -> Vec<&'a str> {
    at_line(graph, name, line)
        .iter()
        .map(|r| target(graph, r)["kind"].as_str().unwrap())
        .collect()
}

#[test]
fn editor_adds_types_shapes_and_elements_and_changes_nothing_else() {
    let f = Fixture::new();
    let root = f.write("app.contract", SOURCE);
    let out = Command::new(env!("CARGO_BIN_EXE_contract"))
        .args(["symbols", "--editor", root.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let mut editor: Value = serde_json::from_slice(&out.stdout).unwrap();
    let keys: Vec<_> = editor.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["definitions", "elements", "references", "shapes"]);
    assert!(defs(&editor).iter().any(|d| d.get("type").is_some()));
    // Without its additions, the editor's graph is the plain one.
    let editor = editor.as_object_mut().unwrap();
    editor.remove("elements");
    editor.remove("shapes");
    for d in editor["definitions"].as_array_mut().unwrap() {
        d.as_object_mut().unwrap().remove("type");
    }
    let (_, plain, _) = cli(&root);
    assert_eq!(Value::Object(editor.clone()), plain);
}

#[test]
fn a_file_of_routes_alone_is_read_without_a_component() {
    let f = Fixture::new();
    let root = f.write("app.contract", "routes nav\n  home \"/\"\n");
    let graph = refused(&root, &[]);
    definition(&graph, "route", "home", None);
    f.write(
        "nav.contract",
        "routes nav:\n  home \"/\"\ntype Item = {\n  label: string,\n}\n",
    );
    let root = f.write(
        "app.contract",
        "use Item from \"./nav.contract\"\ncomponent App\n  state count = 0\n  view\n    text `${count}`\n",
    );
    let graph = refused(&root, &[]);
    definition(&graph, "route", "home", None);
    definition(&graph, "shape", "Item", None);
    assert_eq!(edges(&graph, "count", 5), ["state"]);
}

#[test]
fn a_refused_route_table_leaves_shapes_and_functions_their_edges() {
    let f = Fixture::new();
    let table = "routes nav\n  home \"/posts\"\n";
    let declarations =
        "type Item = {\n  label: string,\n}\nfn add(a: number, b: number) -> number = a + b\n";
    let app = "component App\n  derive item = Item(label=\"a\")\n  derive sum = add(1, 2)\n  view\n    text `${sum}`\n";
    for source in [
        format!("{table}{declarations}{app}"),
        format!("{declarations}{table}{app}"),
    ] {
        let root = f.write("app.contract", &source);
        let graph = refused(&root, &[]);
        let at = |text| line(&source, text);
        assert_eq!(
            edges(&graph, "Item", at("derive item")),
            ["shape"],
            "{source}"
        );
        assert_eq!(
            edges(&graph, "label", at("derive item")),
            ["field"],
            "{source}"
        );
        assert_eq!(edges(&graph, "add", at("derive sum")), ["fn"], "{source}");
    }
}

#[test]
fn a_name_declared_twice_has_no_edge_whatever_reads_it() {
    let f = Fixture::new();
    let source = "component App\n  state count = 0\n  derive count = 1\n  action reset\n    count = 0\n  view\n    button press=reset\n      text \"x\"\n";
    let graph = refused(&f.write("app.contract", source), &[]);
    assert!(at_line(&graph, "count", 5).is_empty(), "{graph}");
    assert_eq!(edges(&graph, "reset", 7), ["action"]);
    let source = "type Pair = {\n  a: number,\n}\nfn Pair(a: number) -> number = a\ncomponent App:\n  derive p = Pair(a=1)\n  view:\n    text \"x\"\n";
    let graph = refused(&f.write("app.contract", source), &[]);
    assert!(at_line(&graph, "Pair", 5).is_empty(), "{graph}");
    assert!(at_line(&graph, "a", 5).is_empty(), "{graph}");
}

#[test]
fn a_refused_name_is_hidden_in_its_own_file_and_component() {
    let f = Fixture::new();
    let good = f.write("good.contract", "fn label(n: number) -> string = `${n}`\n");
    f.write(
        "row.contract",
        "fn label(n: number) -> string = = 1\ncomponent Row\n  state count = 0\n  action count\n    count = = 1\n  view\n    text `${count}`\n",
    );
    f.write(
        "card.contract",
        "use Row from \"./row.contract\"\ncomponent Card\n  view\n    Row()\n",
    );
    let source = "use label from \"./good.contract\"\nuse Card from \"./card.contract\"\ncomponent App\n  state count = 0\n  view\n    text label(count)\n    Card()\n    Row()\n\ncomponent Row\n  state count = 0\n  view\n    text `${count}`\n";
    let root = f.write("app.contract", source);
    let graph = refused(&root, &[]);
    // Another file's `label` keeps its edge.
    let call = at_line(&graph, "label", 6);
    assert_eq!(call.len(), 1, "{graph}");
    let good = good.canonicalize().unwrap();
    assert_eq!(
        target(&graph, call[0])["file"],
        good.to_string_lossy().as_ref()
    );
    // The root's own `Row` keeps its edge; row.contract's, renamed, has none.
    assert_eq!(edges(&graph, "count", 13), ["state"]);
    let row = f.0.join("row.contract").canonicalize().unwrap();
    let in_row = refs(&graph)
        .iter()
        .filter(|r| r["name"] == "count" && r["file"] == row.to_string_lossy().as_ref());
    assert_eq!(in_row.count(), 0, "{graph}");
}

#[test]
fn elements_report_their_tag_attribute_names_string_values_and_open_line_ends() {
    let f = Fixture::new();
    let source = "component App:\n  state liked = false\n  action like:\n    liked = !liked\n  view:\n    main:\n      button press=like aria-label=(liked ? \"Unlike\" : \"Like\") testId=\"like\":\n        text (liked ? \"on\" : \"off\")\n      h2 \"Title\"\n      button \"Save\" press=like\n      box padding=8\n        -exact-mode=\"dense\" // why\n";
    let graph = f.editor_query(source);
    let elements = graph["elements"].as_array().unwrap();
    let tags: Vec<_> = elements
        .iter()
        .map(|e| (spelling(e), e["tag"].as_str().unwrap()))
        .collect();
    // A heading is a `text` written as its level; a button's one argument is
    // its `text` child, at the button's tag, and no element of its own.
    assert_eq!(
        tags,
        [
            ("main", "main"),
            ("button", "button"),
            ("text", "text"),
            ("h2", "text"),
            ("button", "button"),
            ("box", "box")
        ]
        .map(|(s, t)| (s.to_owned(), t))
    );
    assert!(elements.iter().all(|e| e["component"] == "App"));
    let button = &elements[1];
    let attrs = button["attrs"].as_array().unwrap();
    assert_eq!(
        attrs
            .iter()
            .map(|a| spelling(&json_at(button, a)))
            .collect::<Vec<_>>(),
        ["press", "aria-label", "testId"]
    );
    assert_eq!(
        attrs
            .iter()
            .map(|a| a["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["press", "aria-label", "testId"]
    );
    assert!(attrs[..2].iter().all(|a| a.get("string").is_none()));
    let id = &attrs[2]["string"];
    assert_eq!(id["value"], "like");
    assert_eq!(spelling(&json_at(button, id)), "\"like\"");
    assert!(
        elements[3]["attrs"].as_array().unwrap().is_empty(),
        "{graph}"
    );
    let box_ = &elements[5];
    assert_eq!(box_["attrs"][1]["name"], "-exact-mode");
    assert_eq!(spelling(&json_at(box_, &box_["attrs"][1])), "-exact-mode");
    // A name query has no elements.
    let named: Value = serde_json::from_str(
        &contract::editor_symbols_json(&f.0.join("app.contract"), Some("like")).unwrap(),
    )
    .unwrap();
    assert!(named.get("elements").is_none());
}

/// A place inside `element`, with the element's file.
fn json_at(element: &Value, place: &Value) -> Value {
    let mut at = place.clone();
    at["file"] = element["file"].clone();
    at
}

#[test]
fn resource_gate_each_mutation_refreshes_and_sequence_references_resolve() {
    let source = r#"component App
  state flag = true
  state ids = ["a"]
  resource gated = loadGated() when flag as shape string
  resource perItem = loadOne(it) for it in ids key=it as shape string[]
  mutation save as shape string refreshes gated
  action finished
    flag = false
  sequence beat when flag
    play([], bpm=120, ended=finished)
  view
    text gated
"#;
    let f = Fixture::new();
    let graph = f.query(source);

    let gate_refs = at_line(&graph, "flag", line(source, "resource gated"));
    assert_eq!(gate_refs.len(), 1, "{graph}");
    assert_eq!(target(&graph, gate_refs[0])["kind"], "state");

    let each_line = line(source, "resource perItem");
    let ids_refs = at_line(&graph, "ids", each_line);
    assert_eq!(ids_refs.len(), 1, "{graph}");
    assert_eq!(target(&graph, ids_refs[0])["kind"], "state");
    let it_refs = at_line(&graph, "it", each_line);
    assert_eq!(it_refs.len(), 2, "{graph}");
    assert!(it_refs.iter().all(|r| target(&graph, r)["kind"] == "local"));

    let refresh_refs = at_line(&graph, "gated", line(source, "mutation save"));
    assert_eq!(refresh_refs.len(), 1, "{graph}");
    assert_eq!(target(&graph, refresh_refs[0])["kind"], "resource");

    let seq_flag = at_line(&graph, "flag", line(source, "sequence beat"));
    assert_eq!(seq_flag.len(), 1, "{graph}");
    assert_eq!(target(&graph, seq_flag[0])["kind"], "state");
    let seq_ended = at_line(&graph, "finished", line(source, "play([]"));
    assert_eq!(seq_ended.len(), 1, "{graph}");
    assert_eq!(target(&graph, seq_ended[0])["kind"], "action");
}

#[test]
fn a_pan_with_a_condition_refers_to_its_action() {
    let fixture = Fixture::new();
    let source = "fn move(by: number) -> number = by\ncomponent App\n  state off = false\n  state n = move(1)\n  action move(by: number, dx: number, dy: number)\n    n = by * dx\n  view\n    column pan=(off ? none : move(n))\n      text `${n}`\n";
    let graph = fixture.query(source);
    let pan = line(source, "column pan");
    let [action] = at_line(&graph, "move", pan)[..] else {
        panic!("one reference to `move`: {graph}")
    };
    assert_eq!(target(&graph, action)["kind"], "action");
    assert_eq!(at_line(&graph, "off", pan).len(), 1);
    assert_eq!(at_line(&graph, "n", pan).len(), 1);
}

#[test]
fn a_kept_mutation_keeps_its_authored_symbols() {
    let src = "source close() -> string?:\n  url \"https://shop.example/{operation}\"\n  method \"POST\"\ncomponent App:\n  state accountId = \"account\"\n  mutation bought as shape string keep 5m for accountId closes close within 30d\n  derive reference = operation(bought)?.id ?? \"\"\n  view:\n    text reference\n";
    let api = src.replace("source close() -> string?:\n  url \"https://shop.example/{operation}\"\n  method \"POST\"", "api shop:\n  url \"https://shop.example\"\n  source close() -> string?:\n    post \"/{operation}\"").replace("closes close", "closes shop.close");
    for src in [src, api.as_str()] {
        let fixture = Fixture::new();
        for graph in [fixture.query(src), fixture.editor_query(src)] {
            assert!(
                !defs(&graph)
                    .iter()
                    .any(|d| d["name"].as_str().unwrap().starts_with("@operation:")),
                "{graph}"
            );
            let used = at_line(&graph, "bought", line(src, "derive reference"));
            assert_eq!(used.len(), 1, "{graph}");
            assert_eq!(
                target(&graph, used[0]),
                definition(&graph, "mutation", "bought", None)
            );
            assert_eq!(spelling(used[0]), "bought");
            for name in ["accountId", "close"] {
                let used = at_line(&graph, name, line(src, "mutation bought"));
                assert_eq!(used.len(), 1, "{name}: {graph}");
                assert_eq!(spelling(used[0]), name);
            }
        }
        let file = contract_syntax::parse(src).unwrap();
        let query = contract::why_json(&file, "App");
        assert_eq!(
            query["matches"][0]["states"],
            serde_json::json!(["accountId"])
        );
    }
}

#[test]
fn a_status_read_refers_to_the_input() {
    let src = "source load() -> string:\n  url \"https://notes.example/a\"\ncomponent App:\n  resource note = load() as shape string\n  view:\n    Status(value=note)\ncomponent Status(value: string):\n  view:\n    text (pending(value) ? \"a\" : \"b\")\n";
    let f = Fixture::new();
    for graph in [f.query(src), f.editor_query(src)] {
        let used = at_line(&graph, "value", line(src, "pending(value)"));
        assert_eq!(used.len(), 1, "{graph}");
        assert_eq!(spelling(used[0]), "value");
        assert_eq!(
            target(&graph, used[0]),
            definition(&graph, "prop", "value", None)
        );
    }
}

/// A second source adds only the reference to itself: the resource stays one definition, and
/// what reads, refreshes or tests it refers to that one.
#[test]
fn a_second_source_leaves_one_resource() {
    let sources = "source first() -> string:\n  url \"https://notes.example/first\"\nsource second() -> string:\n  url \"https://notes.example/second\"\n";
    let owner = "  resource x = first() as shape string else second()\n  action again:\n    refresh x\n  view:\n    text (failed(x) ? \"\" : x)\n";
    let screen = "routes nav:\n  home \"/\" Home\ncomponent App:\n  view:\n    main:\n      outlet\ncomponent Home:\n";
    let f = Fixture::new();
    for (place, refused) in [
        ("component App:\n", ""),
        (screen, ""),
        // A file that does not load is read on its own.
        (
            "component App:\n",
            "use Missing from \"./missing.contract\"\n",
        ),
    ] {
        let with = format!("{refused}{sources}{place}{owner}");
        let without = with.replace(" else second()", "");
        let read = |source: &str| {
            let path = f.write("app.contract", source);
            let why = contract::why_path_json(&path, "x", None);
            let json = match contract::editor_symbols_json(&path, None) {
                Ok(json) => json,
                Err(partial) if !refused.is_empty() => partial.json,
                Err(partial) => panic!("{:?}", partial.errors),
            };
            let mut graph: Value = serde_json::from_str(&json).unwrap();
            let all = graph["references"].as_array_mut().unwrap();
            all.retain(|r| r["name"] != "second");
            (graph, why)
        };
        assert_eq!(read(&with), read(&without), "{with}");
        let graph = read(&with).0;
        let x = definition(&graph, "resource", "x", None);
        for (at, count) in [("refresh x", 1), ("text (failed", 2)] {
            let found = at_line(&graph, "x", line(&with, at));
            assert_eq!(found.len(), count, "{at}: {graph}");
            assert!(found.iter().all(|r| target(&graph, r) == x));
        }
    }
}

#[test]
fn refreshes_links_to_the_input_that_supplies_the_resource() {
    let injected = include_str!("child_state_lifetime/parent-editor.contract");
    let forwarded = injected.replace(
        "  mutation saved",
        "  view:\n    Save(entries=entries)\ncomponent Save(entries: string[]):\n  mutation saved",
    );
    let f = Fixture::new();
    for (source, kind, component) in [(injected, "inject", "Editor"), (&forwarded, "prop", "Save")]
    {
        let graph = f.query(source);
        let reads = at_line(&graph, "entries", line(source, "refreshes entries"));
        assert_eq!(reads.len(), 1, "{graph}");
        let input = target(&graph, reads[0]);
        assert_eq!(input["kind"], kind);
        assert_eq!(input["component"], component);
        assert_eq!(spelling(reads[0]), "entries");
    }
}
