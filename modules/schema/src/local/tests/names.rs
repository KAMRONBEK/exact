//! How the names of an interface reach the generated bindings.

use super::*;

#[test]
fn swift_escapes_operation_keywords_without_renaming_exports() {
    let source = "module:
  async import(label: string) -> string
  present precedencegroup() -> unit
  async importFile() -> string
";
    let (module, _) = parse::read(source, "local/meter").unwrap();
    let schema = &module.schema;
    let swift = codegen::generate_swift6(schema, "core", "ExactModules").unwrap();
    assert_eq!(schema.operations[0].name, "import");
    assert!(swift
        .content
        .contains("func `import`(context: CallContext, args: LocalMeter_ImportArgs)"));
    assert!(swift.content.contains("func `precedencegroup`("));
    assert!(swift.content.contains("func importFile("));
}

#[test]
fn swift_escapes_keyword_fields_but_reports_the_declared_names() {
    let source = "type Reading = { class: string, Protocol: string }
module:
  async read(default: string) -> string
  async measure(await: number, self: number, switch: number, _self: number) -> Reading
";
    let (mut module, _) = parse::read(source, "local/meter").unwrap();
    module.schema.operations[1].args[2].optional = true;
    let swift = codegen::generate_swift6(&module.schema, "core", "ExactModules").unwrap();
    for expected in [
        "public let `default`: String",
        "public init(`default`: String)",
        "self.`default` = `default`",
        "public let `class`: String",
        "self.`class` = `class`",
        "public let `Protocol`: String",
        "`self` _self_: Double",
        "self.`self` = _self_",
        "`switch`: Double? = nil, _self: Double",
        "!`await`.isFinite",
        "!self.`self`.isFinite",
        "if let v = `switch`",
        "invalidArgument(field: \"switch\"",
    ] {
        assert!(
            swift.content.contains(expected),
            "missing {expected} in {}",
            swift.content
        );
    }
}

fn cards_schema() -> ModuleSchema {
    meter_schema(
        "type Moved = { card: Id<Card>, deck: Id<Deck> }
module:
  async move(card: Id<Card>, destination: Id<Deck>) -> Moved
",
    )
}

#[test]
fn string_ids_reach_swift_arguments_and_result_fields() {
    let schema = cards_schema();
    let export = export::export_declaration_json(&schema).unwrap();
    let doc: Value = serde_json::from_str(&export).unwrap();
    assert_eq!(doc["operations"][0]["options"]["card"]["type"], "Id<Card>");
    assert_eq!(doc["shapes"]["Moved"]["deck"]["type"], "Id<Deck>");
    let swift = codegen::generate_swift6(&schema, "core", "ExactModules")
        .unwrap()
        .content;
    for entity in ["Card", "Deck"] {
        assert_eq!(
            swift.matches(&format!("struct ExactId_{entity}:")).count(),
            1
        );
    }
    assert!(swift.contains("card: ExactId_Card"));
    assert!(swift.contains("destination: ExactId_Deck"));
    assert!(swift.contains("deck: ExactId_Deck"));
}

#[test]
fn each_language_declares_the_string_ids_its_bindings_name() {
    let schema = meter_schema(
        "type Unused = { key: Id<Book> }\nmodule:\n  async read() -> option<Id<Card>[]>\n",
    );
    let swift = codegen::generate_swift6_package(&schema, &["core"], "ExactModules").unwrap();
    let kotlin = codegen::generate_kotlin_package(&schema, &["core"]).unwrap();
    for (files, declaration, ty) in [
        (&swift, "struct ExactId_Card:", "[ExactId_Card]?"),
        (&kotlin, "value class ExactId_Card(", "List<ExactId_Card>?"),
    ] {
        assert!(files[0].content.contains(declaration));
        assert!(!files[0].content.contains("ExactId_Book"));
        assert!(files[1].content.contains(ty));
    }
    let rust = codegen::generate_rust_provider(&schema, Target::Ios).unwrap();
    assert!(rust.contains("pub struct ExactId_Card(pub String);"));
    assert!(rust.contains("Option<Vec<ExactId_Card>>") && !rust.contains("ExactId_Book"));
    // TypeScript declares every record, so it needs the IDs of each.
    let ts = codegen::generate_typescript_dts(&schema).content;
    for entity in ["Book", "Card"] {
        assert!(ts.contains(&format!(
            "export type ExactId_{entity} = string & {{ readonly __exactId: \"{entity}\" }};"
        )));
    }
    assert!(ts.contains("Promise<Array<ExactId_Card> | null>"));
}

#[test]
fn invalid_ids_and_swift_name_collisions_have_a_fix() {
    let numeric = "module:\n  async read() -> Id<Card, number>\n";
    let error = parse::read(numeric, "local/meter").err().unwrap();
    assert!(error.contains("Use `Id<Card>`"), "{error}");
    let mut schema = meter_schema(
        "type ExactId_Card = { card: Id<Card> }\nmodule:\n  async read() -> ExactId_Card\n",
    );
    let errors = schema.validate().unwrap_err();
    assert!(errors.iter().any(|e| e.message.contains("Swift")
        && e.message.contains("Id<Card>")
        && e.message.contains("ExactId_Card")));
    schema.shapes[0].fields[0].ty = TypeRef::Id {
        entity: "bad-name".into(),
    };
    let errors = schema.validate().unwrap_err();
    assert!(errors
        .iter()
        .any(|e| e.code == "module.schema.invalid-id" && !e.fix.is_empty()));
}

#[cfg(target_os = "macos")]
#[test]
fn swift_rejects_swapped_ids_and_round_trips_record_fields_as_strings() {
    use std::process::Command;

    let swift = codegen::generate_swift6(&cards_schema(), "core", "Foundation")
        .unwrap()
        .content;
    let source = swift
        + r#"
public protocol ExactModuleSlice {}
public struct CallContext {}
public struct Hashable {}
public struct RawRepresentable {}
extension Moved: Codable {}
let card = ExactId_Card(rawValue: "01")
let deck = ExactId_Deck(rawValue: "d1")
let args = LocalMeter_MoveArgs(card: card, destination: deck)
let moved = Moved(card: args.card, deck: args.destination)
let data = try JSONEncoder().encode(moved)
let wire = try JSONDecoder().decode([String: String].self, from: data)
precondition(wire == ["card": "01", "deck": "d1"])
let decoded = try JSONDecoder().decode(Moved.self, from: data)
precondition(decoded == moved)
"#;
    let app = App::new();
    let path = app.0.join("main.swift");
    fs::write(&path, &source).unwrap();
    let run = Command::new("swift").arg(&path).output().unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    fs::write(
        &path,
        source.replace(
            "card: card, destination: deck",
            "card: deck, destination: card",
        ),
    )
    .unwrap();
    let bad = Command::new("swiftc")
        .arg("-typecheck")
        .arg(path)
        .output()
        .unwrap();
    let reason = String::from_utf8_lossy(&bad.stderr);
    assert!(
        !bad.status.success() && reason.contains("ExactId_Card") && reason.contains("ExactId_Deck"),
        "{reason}"
    );
}

#[test]
fn bindings_preserve_wire_names_and_refuse_ambiguous_fields() {
    let app = App::new();
    let file = "modules/barcode/module.contract";
    for (decl, key) in [
        ("async read(_: number) -> string", "_"),
        ("async read(__: string) -> string", "__"),
        (
            "async read(ModuleCallError: string, n: number) -> string",
            "ModuleCallError",
        ),
        ("async read(foo-bar: string) -> string", "foo-bar"),
        ("async read($type: string) -> string", "$type"),
        ("async read(validate: string) -> string", "validate"),
        (
            "async read(ModuleCallError: number) -> string",
            "ModuleCallError",
        ),
        ("view bar-code:\n    prop CodingKeys: string", "CodingKeys"),
        (
            "view bar-code:\n    command set(CodingKeys: string) once",
            "CodingKeys",
        ),
    ] {
        app.file(file, &format!("module:\n  {decl}\n"));
        let error = declaration(&app.0, "local/barcode").unwrap_err();
        assert!(
            error.contains("module.contract") && error.contains(key) && error.contains("fix:"),
            "{error}"
        );
    }
    for (decl, left, right) in [
        (
            "async read(fooBar: string, foo_bar: string) -> string",
            "fooBar",
            "foo_bar",
        ),
        (
            "stream scans(fooBar: string, foo_bar: string): string lossless(2)",
            "fooBar",
            "foo_bar",
        ),
        (
            "async read(self: string, __self: string) -> string",
            "self",
            "__self",
        ),
        (
            "view bar-code:\n    prop fooBar: string\n    prop foo_bar: string",
            "fooBar",
            "foo_bar",
        ),
        (
            "view bar-code:\n    command set(self: number, __self: number) once",
            "self",
            "__self",
        ),
    ] {
        app.file(file, &format!("module:\n  {decl}\n"));
        let error = declaration(&app.0, "local/barcode").unwrap_err();
        for key in [left, right] {
            assert!(
                error.contains(&format!("`{key}`")) && error.contains("Rust"),
                "{error}"
            );
        }
    }
    app.file(
        file,
        "type default = { in: number }\nmodule:\n  async read(default: number) -> default\n",
    );
    let schema = interface(&app.0, "local/barcode").unwrap();
    let swift = codegen::generate_swift6(&schema, "core", "ExactModules")
        .unwrap()
        .content;
    assert!(swift.contains("struct `default`:") && swift.contains("throws -> `default`"));
    let kt = codegen::generate_kotlin(&schema, "core").unwrap().content;
    assert!(kt.contains("val `in`: Double"));
    let ts = codegen::generate_typescript_dts(&schema).content;
    assert!(ts.contains("read($default: number): Promise<$default>"));
}

#[test]
fn a_stream_and_an_operation_of_one_name_keep_their_arguments_apart() {
    let mut schema = meter_schema(
        "type Reading = { value: number }
module:
  async read(label: string) -> Reading
  stream turns(step: number): Reading latest-value
  stream beats(last: number): number lossless(2)
",
    );
    // Linux and Windows add the operation that opens each stream.
    let opening: Vec<_> = schema.streams.iter().map(crate::StreamDecl::call).collect();
    schema.operations.extend(opening);
    schema.validate().unwrap();
    let swift = crate::codegen::generate_swift6(&schema, "core", "ExactModules").unwrap();
    for name in ["Turns", "Beats"] {
        for kind in ["Args", "StreamInput"] {
            let declared = format!("struct LocalMeter_{name}{kind}:");
            assert_eq!(swift.content.matches(&declared).count(), 1, "{declared}");
        }
    }
}

#[test]
fn result_names_only_conflict_with_types_the_bindings_use() {
    for name in [
        "Option",
        "Vec",
        "List",
        "ExactNativeInstance",
        "Some",
        "Ok",
        "Err",
        "Array",
        "Uint8Array",
        "ExactHandle",
        "Task",
        "AsyncStream",
        "CaseIterable",
        "CodingKeys",
        "UI",
        "VIEWS",
        "WriteText",
        "Editor",
        "Presentations",
        "Presenter",
        "Double",
    ] {
        let schema = meter_schema(&format!(
            "type {name} = {{ label: string }}\nmodule:\n  async read() -> {name}\n"
        ));
        let export = export::export_declaration_json(&schema).unwrap();
        let doc: Value = serde_json::from_str(&export).unwrap();
        assert_eq!(doc["operations"][0]["answers"], name);
        assert_eq!(doc["shapes"][name]["label"]["type"], "string");
    }
}

#[test]
fn working_identifiers_keep_their_exported_names() {
    for (words, declaration, key) in [
        (
            "receiver get TypeError tailrec fileprivate bool",
            "module:\n  async read($: string) -> string",
            "/operations/0/options/$",
        ),
        (
            "then JSONEncoder JSONDecoder target",
            "module:\n  async read($: number) -> string",
            "/operations/0/options/$",
        ),
        (
            "Copy later Error Json",
            "type Reading = { $: string }\nmodule:\n  async read(x: string) -> Reading",
            "/shapes/Reading/$",
        ),
        (
            "unavailable deinit Bool default_ __owned sliceName",
            "module:\n  view test-box:\n    command focus($: string) once",
            "/views/test-box/commands/0/args/0/name",
        ),
        (
            "extern noncopyable noDerivative fields derivative",
            "module:\n  view test-box:\n    command $(label: string) once",
            "/views/test-box/commands/0/name",
        ),
        (
            "nonsending setparam static tag number names",
            "module:\n  view test-box:\n    event $(payload: string)",
            "/views/test-box/events/0/name",
        ),
        (
            "objc reverse require Operations v companion",
            "module:\n  async $() -> string",
            "/operations/0/name",
        ),
        (
            "declare addressWithOwner func Editor LocalMeterCoreSlice dynamicType",
            "module:\n  view test-box:\n    prop $: number",
            "/views/test-box/props/0/name",
        ),
        (
            "RawValue Class Key Hashable NaN",
            "type $ = { label: string }\nmodule:\n  async read(x: string) -> $",
            "/operations/0/answers",
        ),
        (
            "dependsOn XCTest Option debugger this namespace",
            "module:\n  view test-box:\n    command $() once",
            "/views/test-box/commands/0/name",
        ),
    ] {
        for name in words.split_whitespace() {
            let schema = meter_schema(&declaration.replace('$', name));
            let export = export::export_declaration_json(&schema).unwrap();
            let doc: Value = serde_json::from_str(&export).unwrap();
            let value = doc.pointer(&key.replace('$', name)).expect(name);
            if key.ends_with('$') {
                assert!(value.is_object(), "{name}");
            } else {
                assert_eq!(value, name);
            }
        }
    }
}

#[test]
fn typescript_accepts_symbol_as_a_parameter() {
    let schema = meter_schema("module:\n  async read(symbol: string) -> string\n");
    let ts = codegen::generate_typescript_dts(&schema).content;
    assert!(
        ts.contains("export function read(symbol: string): Promise<string>;"),
        "{ts}"
    );
}

#[test]
fn linux_preserves_property_diagnostics_for_unescaped_fields() {
    let schema = meter_schema("module:\n  view test-box:\n    prop Editor: number\n");
    let linux = codegen::generate_linux(&schema).unwrap();
    assert!(
        linux.contains(
            r#"props.get("Editor").ok_or("missing editor")?.parse().map_err(|_| "invalid editor")"#
        ),
        "{linux}"
    );
}

#[test]
fn emitted_type_references_reserve_their_host_names() {
    for (host, name, member) in [
        ("Rust", "Vec", "async send(data: bytes) -> string"),
        ("Rust", "Vec", "async send(data: string[]) -> string"),
        (
            "Rust",
            "Option",
            "async send(value: option<string>) -> string",
        ),
        ("Kotlin", "List", "async send(data: string[]) -> string"),
        (
            "TypeScript",
            "Array",
            "async send(data: string[]) -> string",
        ),
        (
            "TypeScript",
            "Uint8Array",
            "async send(data: bytes) -> string",
        ),
        ("Swift", "Double", "async send(value: number) -> string"),
        ("Swift", "Double", "view test-box:\n    prop amount: number"),
        ("Swift", "Double", "stream values: number lossless(2)"),
        (
            "Swift",
            "Double",
            "stream values(n: number): string latest-value",
        ),
        (
            "Swift",
            "CancellationError",
            "stream values: string latest-value",
        ),
        ("Swift", "AsyncStream", "stream values: string lossless(2)"),
        (
            "Swift",
            "ExactNativeInstance",
            "view test-box:\n    prop name: string",
        ),
        ("Rust", "Editor", "present show() -> string"),
        ("Rust", "Presenter", "present show() -> string"),
        ("Rust", "Presentations", "present show() -> string"),
    ] {
        let schema = meter_schema(&format!(
            "type {name} = {{ label: string }}\nmodule:\n  async read() -> {name}\n  {member}\n"
        ));
        let errors = schema.validate().expect_err(member);
        assert!(
            errors.iter().any(|e| e.path == format!("shapes.{name}")
                && e.message.contains(host)
                && e.message.contains(name)
                && !e.fix.is_empty()),
            "{member}: {errors:?}"
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn swift_reconfigures_a_row_once_when_a_nested_run_changes_spelling() {
    use std::process::Command;

    let schema = meter_schema(
        "type Run = { text: string?, links: Id<Card>[]? }
type Line = { id: number, runs: Run[] }
module:
  async read() -> Line
",
    );
    let source = codegen::generate_swift6(&schema, "core", "Foundation")
        .unwrap()
        .content
        + r#"
public protocol ExactModuleSlice {}
public struct CallContext {}
"#;
    let app = App::new();
    let path = app.0.join("main.swift");
    fs::write(&path, &source).unwrap();
    let unused = Command::new("swiftc")
        .args([
            "-parse-as-library",
            "-Osize",
            "-whole-module-optimization",
            "-emit-assembly",
            "-o",
            "-",
        ])
        .arg(&path)
        .output()
        .unwrap();
    assert!(
        unused.status.success(),
        "{}",
        String::from_utf8_lossy(&unused.stderr)
    );
    assert!(!String::from_utf8_lossy(&unused.stdout).contains("hasSameContent"));

    let source = source
        + r#"
func line(_ text: String?) -> Line {
    Line(id: 7, runs: [Run(text: nil, links: nil), Run(text: text, links: nil)])
}
func linked(_ id: String) -> Run {
    Run(text: nil, links: [ExactId_Card(rawValue: id)])
}
let first = linked("\u{00E9}")
let second = linked("e\u{0301}")
precondition(first == second)
print(first.hasSameContent(as: second))
var displayed = line("\u{00E9}x")
let next = line("e\u{0301}x")
precondition(displayed == next)
print(displayed.runs[1].text!.utf16.count, next.runs[1].text!.utf16.count)
precondition(!next.hasSameContent(as: line(nil)))
precondition(!next.hasSameContent(as: Line(id: 7, runs: [])))
precondition(!next.hasSameContent(as: Line(id: 8, runs: next.runs)))
var updates: [Double] = []
for row in [next, next] {
    if !displayed.hasSameContent(as: row) {
        updates.append(row.id)
        displayed = row
    }
}
print(updates)
"#;
    fs::write(&path, source).unwrap();
    let run = Command::new("swift").arg(path).output().unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8(run.stdout).unwrap(),
        "false\n2 3\n[7.0]\n"
    );
}
