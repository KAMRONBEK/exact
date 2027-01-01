//! What a route passes to its component is checked against the prop that takes
//! it, and a query default against its parameter's type (LLP 1212 D2).

use super::diagnostics::App as TempApp;
use crate::exact_runner::{DataError, DataSource, Kernel, Runner, Value};
use exact_plan::Opcode;
use std::path::Path;

const ID: &str = "route-param-type";

fn app(rows: &str, prop: &str, view: &str) -> String {
    format!(
        "type Note = {{\n  id: string,\n}}\n\nenum Sort = New | Old\n\nroutes nav:\n  home \"/\"\n  other \"/other/:id\"\n{rows}\n\ncomponent App:\n  view:\n    main:\n      outlet\n\ncomponent Item({prop}):\n  view:\n    column:\n      {view}\n"
    )
}

/// The id and message of every refusal, none when the source compiles.
fn refusals(source: &str) -> Vec<(String, String)> {
    match contract::compile_path_source_all(Path::new("app.contract"), source, false) {
        Ok(_) => Vec::new(),
        Err(all) => all.into_iter().map(|e| (e.id, e.message)).collect(),
    }
}

fn refused(source: &str) -> String {
    match refusals(source).as_slice() {
        [(id, message)] if id == ID => message.clone(),
        other => panic!("expected one {ID}, got {other:?}\n{source}"),
    }
}

/// The outlet decodes `uint` and `int` for a number or a number-carried ID and
/// `bool` for a bool, and passes the text of the URL to every other prop.
#[test]
fn each_parameter_type_fits_only_the_props_its_decoded_value_fits() {
    let kinds = ["", ": string", ": uint", ": int", ": bool", ": Sort"];
    // A prop type and the parameter types that fit it.
    let props: [(&str, &[&str]); 11] = [
        ("string", &kinds),
        ("Id<Note>", &kinds),
        ("number", &[": uint", ": int"]),
        ("bool", &[": bool"]),
        ("Id<Note, number>", &[": uint", ": int"]),
        ("Sort", &[]),
        ("enum<\"New\", \"Old\">", &[]),
        ("string?", &[]),
        ("number?", &[]),
        ("string[]", &[]),
        ("Note", &[]),
    ];
    for (ty, fits) in props {
        for kind in kinds {
            let rows = [
                format!("  item \"/item/:id{kind}\" Item"),
                format!("  item \"/item\" ?id{kind} Item"),
            ];
            for row in rows {
                let source = app(&row, &format!("id: {ty}"), "text(\"item\")");
                if fits.contains(&kind) {
                    assert_eq!(refusals(&source), [], "{source}");
                } else {
                    refused(&source);
                }
            }
        }
    }
}

/// The edits a refusal names leave nothing to refuse.
#[test]
fn a_mismatch_names_the_edit_that_compiles() {
    let path = |kind: &str| format!("  item \"/item/:id{kind}\" Item");
    let query = |kind: &str| format!("  item \"/item\" ?id{kind} Item");
    let show = "text(`${id}`)";
    let format = "text(formatId(id))";
    let open = "link(\"Open\", href=path(\"other\", id))";
    for (row, prop, fix, edits) in [
        (
            path(""),
            "id: number",
            "`Item` takes `id: number`, but `:id` on route `item` is a `string`: write `:id: uint`, or declare `id: string`",
            vec![(path(": uint"), "id: number", show), (path(""), "id: string", show)],
        ),
        (
            query(": uint"),
            "id: bool",
            "`id` on route `item` is a `uint`: write `id: bool`, or declare `id: number`",
            vec![(query(": bool"), "id: bool", show), (query(": uint"), "id: number", show)],
        ),
        (
            path(": uint"),
            "id: number?",
            "a route always passes a value; declare `id: number`",
            vec![(path(": uint"), "id: number", show)],
        ),
        (
            path(""),
            "id: number?",
            "a route always passes a value; write `:id: uint`, and declare `id: number`",
            vec![(path(": uint"), "id: number", show)],
        ),
        (
            path(": uint"),
            "id: string?",
            "a route always passes a value; declare `id: string`",
            vec![(path(": uint"), "id: string", show)],
        ),
        (
            path(": Sort"),
            "id: Sort",
            "a route passes an enum parameter as text; declare `id: string`",
            vec![(path(": Sort"), "id: string", show)],
        ),
        (
            path(""),
            "id: Id<Note, number>",
            "write `:id: uint`, or declare `id: Id<Note>`",
            vec![(path(": uint"), "id: Id<Note, number>", format), (path(""), "id: Id<Note>", open)],
        ),
        (
            path(": uint"),
            "id: Id<Note>?",
            "declare `id: Id<Note>`",
            vec![(path(": uint"), "id: Id<Note>", format)],
        ),
        (
            path(": bool"),
            "id: Id<Note, number>?",
            "write `:id: uint` and declare `id: Id<Note, number>`, or declare `id: Id<Note>`",
            vec![(path(": uint"), "id: Id<Note, number>", format), (path(": bool"), "id: Id<Note>", format)],
        ),
    ] {
        let message = refused(&app(&row, prop, "text(\"item\")"));
        assert!(message.ends_with(fix), "{message}");
        for (row, prop, view) in edits {
            assert_eq!(refusals(&app(&row, prop, view)), [], "{row} {prop}");
        }
    }
}

/// The reads of a mistyped value are refused too, at the route's line or in the
/// component. They follow from the one mistake, so only it is reported.
#[test]
fn a_mismatch_replaces_the_refusals_it_causes() {
    let rows = [
        "  item \"/item/:id\" Item",
        "  item \"/item\" ?id: string Item",
    ];
    for (prop, view) in [
        ("id: number", "text(`${id + 1}`)"),
        ("id: number", "text(\"item\", padding=id)"),
        ("id: bool", "text(id ? \"yes\" : \"no\")"),
        ("id: bool", "text(\"item\", aria-hidden=id)"),
        ("id: string?", "text(id ?? \"none\")"),
        ("id: enum<\"New\", \"Old\">", "text(id)"),
    ] {
        for row in rows {
            refused(&app(row, prop, view));
        }
    }
}

#[test]
fn a_nested_route_repeats_the_type_of_its_parents_parameter() {
    let source = |edit: &str| {
        app(
            &format!("  item \"/item/:id: uint\" Item\n    edit \"/item/:id{edit}/edit\" Item"),
            "id: number",
            "text(`${id}`)",
        )
    };
    assert_eq!(refusals(&source(": uint")), []);
    let message = refused(&source(""));
    assert!(message.contains("`:id` on route `edit`"), "{message}");
}

#[test]
fn every_mistyped_parameter_of_a_path_is_named() {
    let source = app(
        "  item \"/item/:id/:open\" ?page: string = \"1\" Item",
        "id: number, open: bool, page: number",
        "text(\"item\")",
    );
    let all = refusals(&source);
    assert_eq!(all.len(), 2, "{all:?}");
    assert!(all.iter().all(|(id, _)| id == ID), "{all:?}");
    assert!(all[0].1.contains("write `:id: uint`"), "{all:?}");
    assert!(all[0].1.contains("write `:open: bool`"), "{all:?}");
    assert!(all[1].1.contains("write `page: uint`"), "{all:?}");
}

#[test]
fn a_query_reports_both_an_incompatible_prop_and_an_invalid_default() {
    for (default, prop, view) in [
        ("zz", "page: bool", "text(page ? \"yes\" : \"no\")"),
        ("", "page: number?", "text(\"item\")"),
    ] {
        let row = format!("  item \"/item\" ?page: uint = {default:?} Item");
        let message = refused(&app(&row, prop, view));
        assert!(message.contains("declare `page: number`"), "{message}");
        assert!(
            message.contains(&format!("cannot default to {default:?}")),
            "{message}"
        );
    }
}

#[test]
fn a_query_default_is_a_value_of_its_parameters_type() {
    let source = |query: &str, prop: &str| {
        app(
            &format!("  item \"/item\" ?{query} Item"),
            prop,
            "text(`${q}`)",
        )
    };
    for (query, prop) in [
        ("q: uint = 3", "q: number"),
        ("q: int = -3", "q: number"),
        ("q: bool = true", "q: bool"),
        ("q: Sort = Old", "q: string"),
        ("q: string = 5", "q: string"),
        // An empty default is the text of an absent value.
        ("q: string = \"\"", "q: string"),
        ("q: uint = \"\"", "q: string"),
        ("q: Sort = \"\"", "q: string"),
    ] {
        assert_eq!(refusals(&source(query, prop)), [], "{query}");
    }
    for (query, prop, said) in [
        ("q: uint = \"zz\"", "q: number", "default to \"zz\""),
        ("q: uint = \"zz\"", "q: string", "default to \"zz\""),
        ("q: uint = -3", "q: number", "default to \"-3\""),
        ("q: uint = 1.5", "q: number", "default to \"1.5\""),
        ("q: uint = \"\"", "q: number", "default to \"\""),
        ("q: bool = maybe", "q: bool", "expected `true` or `false`"),
        ("q: bool = \"\"", "q: bool", "expected `true` or `false`"),
        ("q: Sort = Nope", "q: string", "expected one of: New, Old"),
    ] {
        let message = refused(&source(query, prop));
        assert!(message.contains("`q` on route `item`"), "{message}");
        assert!(message.contains(said), "{message}");
    }
    // A route without a component declares the default for its URLs alone.
    for default in ["zz", ""] {
        let row = format!("  item \"/item\" ?q: uint = {default:?}");
        refused(&app(&row, "q: string", "text(q)"));
    }
    let text = app("  item \"/item\" ?q: string = \"\"", "q: string", "text(q)");
    assert_eq!(refusals(&text), []);
}

#[test]
fn an_empty_typed_default_needs_a_prop_that_reads_the_query_as_text() {
    let source = |path: &str, prop: &str| {
        let row = format!("  item \"/item{path}\" ?id: bool = \"\" Item");
        app(&row, prop, "text(\"item\")")
    };
    for prop in ["id: string", "id: Id<Note>"] {
        assert_eq!(refusals(&source("", prop)), []);
        refused(&source("/:id: uint", prop));
    }
    refused(&source("", "url: string"));
    refused(&source("/:id: uint", "id: number"));
}

#[test]
fn a_visit_preserves_leading_zeroes_in_a_path_id_and_a_default_id() {
    use crate::exact_runner::from_plan_viewport;
    use exact_engine_api::{Answered, Engine, Question, DEFAULT_VIEWPORT};

    let source = app(
        "  item \"/item/:id\" ?related: string = \"007\" Item",
        "id: Id<Note>, related: Id<Note>",
        "text(`${formatId(id)}/${formatId(related)}`, testId=\"ids\")",
    );
    let plan = contract::compile(&source).unwrap();
    let mut engine = from_plan_viewport(plan, 1, DEFAULT_VIEWPORT).unwrap();
    engine.open("/item/001").unwrap();
    let find = Question::Find {
        test_id: "ids".into(),
    };
    let Answered::Node(Some(node)) = engine.sync(find).unwrap() else {
        panic!("missing routed IDs");
    };
    assert_eq!(
        engine.sync(Question::Text { node }).unwrap(),
        Answered::Texts(vec!["001/007".into()])
    );
}

#[test]
fn a_routed_id_can_be_compared_and_formatted() {
    for (row, prop) in [
        ("  item \"/item/:id\" Item", "id"),
        ("  item \"/item\" ?id: string = \"007\" Item", "id"),
        ("  item \"/item\" Item", "url"),
        ("  item \"/item\" Item", "visitId"),
    ] {
        let view = format!("text({prop} == parseId<Note>(\"007\") ? \"found\" : formatId({prop}))");
        let source = app(row, &format!("{prop}: Id<Note>"), &view);
        assert_eq!(refusals(&source), [], "{source}");
    }
}

#[test]
fn displaying_a_routed_id_requires_format_id() {
    let row = "  item \"/item/:id: uint\" Item";
    for prop in ["id: Id<Note>", "id: Id<Note, number>"] {
        for view in ["text(id)", "text(\"item\", testId=id)"] {
            let errors = refusals(&app(row, prop, view));
            assert!(
                matches!(errors.as_slice(), [(id, message)]
                if id == "lower-attr-type" && message.contains("formatId")),
                "{errors:?}"
            );
        }
        assert_eq!(refusals(&app(row, prop, "text(formatId(id))")), []);
    }
}

/// An ID gets the value and the default that its carrier gets.
#[test]
fn an_id_prop_is_decoded_as_its_carrier() {
    let plan = |query: &str, ty: &str| {
        let source = app(
            &format!("  item \"/item\" ?id: {query} Item"),
            &format!("id: {ty}"),
            "link(\"Open\", href=path(\"other\", id))",
        );
        contract::compile(&source).unwrap().encode()
    };
    let text = "string = \"first\"";
    assert_eq!(plan(text, "Id<Note>"), plan(text, "string"));
    for number in ["uint = 3", "int = -3", "uint"] {
        assert_eq!(plan(number, "Id<Note, number>"), plan(number, "number"));
        assert_ne!(plan(number, "Id<Note, number>"), plan(number, "string"));
    }
}

/// The URL, the visit's id and its entry reach the props of those names, and no
/// parameter declares their types.
#[test]
fn a_prop_named_for_the_visit_takes_what_the_visit_passes() {
    let row = "  item \"/item\" Item";
    for prop in [
        "url: string",
        "visitId: string",
        "visitId: Id<Note>",
        "entry: Entry",
    ] {
        assert_eq!(refusals(&app(row, prop, "text(\"item\")")), [], "{prop}");
    }
    for (prop, view, fix) in [
        (
            "url: number",
            "text(\"item\", padding=url)",
            "declare `url: string`",
        ),
        (
            "visitId: number",
            "text(\"item\", padding=visitId)",
            "declare `visitId: string`",
        ),
        (
            "visitId: bool",
            "text(\"item\")",
            "declare `visitId: string`",
        ),
        ("entry: string", "text(\"item\")", "declare `entry: Entry`"),
    ] {
        let message = refused(&app(row, prop, view));
        assert!(message.contains("route `item` passes"), "{message}");
        assert!(message.ends_with(fix), "{message}");
    }
    // A parameter of that name is what reaches the prop.
    let declared = "  item \"/item\" ?url: uint Item";
    assert_eq!(
        refusals(&app(declared, "url: number", "text(\"item\")")),
        []
    );
}

#[test]
fn route_fragments_respect_reserved_urls_at_each_mount() {
    let dir = super::diagnostics::App::new();
    dir.write(
        "app.json",
        r#"{"app":{"id":"dev.exact.edits","name":"Edits"}}"#,
    );
    let source = r#"routes nav:
  fragment Steps():
    sentence "sentence/:part" Home
  home "/" Home
  special "/archive/:id/edit/sentence/one" Home
  cards "/cards/:id/edit" Editor:
    Steps()
  archive "/archive/:id/edit" Editor:
    Steps()
component App:
  view:
    main:
      outlet
component Home:
  view:
    text "Home"
component Editor:
  view:
    link "Sentence" href=path("./sentence", "two")
"#;
    let path = dir.write("app.contract", source);
    let publish = || contract::compile_path_mapped_with_omissions(&path, false);
    assert!(contract::check_path(&path).ok);
    publish().unwrap();
    let native = || contract::compile_path_ported_for_target(&path, "ios");
    assert!(native().is_ok());
    dir.write("app.contract", &source.replace("\"two\"", "\"one\""));
    let report = contract::check_path(&path);
    let error = &report.diagnostics[0].error;
    assert_eq!(error.id, "route-unknown");
    assert!(error.message.contains("reserved for special"), "{error}");
    assert_eq!(publish().err().unwrap()[0], *error);
    assert_eq!(native().err().unwrap()[0], *error);
}

#[test]
fn a_named_path_is_compared_with_the_decoded_literal() {
    let dir = super::diagnostics::App::new();
    let source = r#"routes nav:
  home "/" Home
  draft "/notes/a%20b" Home
  note "/notes/:id" Home
component App:
  view:
    main:
      outlet
component Home:
  view:
    link "Note" href=path("note", "a b")
"#;
    let path = dir.write("app.contract", source);
    let error = &contract::check_path(&path).diagnostics[0].error;
    assert_eq!(error.id, "route-unknown", "{error}");
    assert!(
        error.message.contains("/notes/a%20b is reserved for draft"),
        "{error}"
    );
    dir.write("app.contract", &source.replace("a b", "a%20b"));
    assert!(contract::check_path(&path).ok);
}

/// The router drops an undeclared name that begins with `_`, so no route can declare one
/// (LLP 1172.007 E10). A page set and a parameter elsewhere change nothing.
#[test]
fn a_query_parameter_cannot_take_a_name_of_the_router() {
    let source = |query: &str, read: &str, rest: &str| {
        format!("routes nav:\n  home \"/\"{query}\n{rest}component App:\n  view:\n    text `${{searchParam(top(nav), \"{read}\")}}`\n")
    };
    for rest in ["", "  item \"/items/:id\"\n"] {
        assert_eq!(refusals(&source(" ?gl", "gl", rest)), []);
        for (name, query, read) in [("_gl", " ?_gl", "gl"), ("_context", "", "_context")] {
            let refused = refusals(&source(query, read, rest));
            assert_eq!(refused.len(), 1, "{refused:?}");
            assert_eq!(refused[0].0, "route-pattern");
            assert!(refused[0].1.contains(&format!("cannot be named `{name}`")));
        }
    }
}

/// A path is a URL once it is built, so its value must not name a page that another route lists.
#[test]
fn a_named_path_cannot_open_a_listed_page_of_another_route() {
    let app = TempApp::new();
    app.write(
        "app.json",
        r#"{"app":{"id":"dev.exact.shop","name":"Shop"}}"#,
    );
    let count = |kind: &str, value: &str| {
        let path = app.write(
            "app.contract",
            &format!(
                r#"routes nav:
  home "/"
  guide "/items/:slug" render=build pages=["intro", "a b"]
  item "/items/:id{kind}"
component App:
  state id = "zed"
  state number = 5
  action open:
    nav = push(nav, path("item", {value}))
  view:
    button top(nav).name press=open
"#
            ),
        );
        let report = contract::check_path(&path);
        let error = report.diagnostics.into_iter().next().map(|d| d.error);
        match contract::compile_path_mapped_with_omissions(&path, false) {
            Ok((plan, _)) => {
                assert_eq!(error, None, "{value}");
                let ops = (plan.actions.iter())
                    .flat_map(|a| crate::exact_runner::vm::instructions(plan.code(a.body)));
                Ok(ops
                    .filter(|op| op.as_ref().unwrap().op == Opcode::JumpIfFalse)
                    .count())
            }
            Err(errors) => {
                assert_eq!(error.as_ref(), Some(&errors[0]), "{value}");
                Err(errors[0].message.clone())
            }
        }
    };
    let tests = |value: &str| count("", value);
    assert_eq!(tests(r#""other""#), Ok(0));
    assert_eq!(tests("id"), Ok(2), "one test for each listed page");
    assert_eq!(count(": uint", "number"), Ok(0), "no number names a page");
    for (value, url) in [("intro", "/items/intro"), ("a b", "/items/a%20b")] {
        let why = tests(&format!("{value:?}")).unwrap_err();
        assert!(
            why.contains(&format!("{url} is reserved for guide")),
            "{why}"
        );
    }
}

struct NoData;

impl DataSource for NoData {
    fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
        Err(DataError::UnknownSource(source.into()))
    }
}

fn boot(plan: exact_plan::Plan) -> Runner<NoData> {
    let kernel = Kernel::with_monospace();
    Runner::boot(plan, NoData, kernel, Default::default(), "/").unwrap()
}

/// `path()` accepts declared unit enum values, checks string literals against the
/// enum's variants at compile time, and keeps runtime validation for dynamic strings.
#[test]
fn path_checks_enum_literals_and_keeps_dynamic_checks_at_navigation() {
    use exact_kernel_style::PropId;

    let program = |extra_action: &str| {
        format!(
            r#"enum Locale = Ja | Fr
enum Other = De

routes nav:
  home "/" Home
  help "/:lang: Locale/help" ?alt: Locale = Ja Help
  notfound NotFound

component App:
  state loc: Locale = Locale.Ja
  state other: Other = Other.De
  action goVariant:
    nav = push(nav, path("help", Locale.Ja, alt=Locale.Fr))
  action goState:
    nav = push(nav, path("help", loc, alt="Ja"))
  action goDynamic(s: string):
    nav = push(nav, path("help", s))
  action goDynamicQuery(s: string):
    nav = push(nav, path("help", Locale.Ja, alt=s))
  {extra_action}
  view:
    column:
      outlet

component Home:
  view:
    text "Home" testId="screen"

component Help(lang: string, alt: string):
  view:
    text `${{lang}}:${{alt}}` testId="screen"

component NotFound:
  view:
    text "404" testId="screen"
"#
        )
    };

    let unknown = ("route-param-value", "`Locale` (Ja, Fr), given \"De\"");
    let mistyped = ("type-argument", "given `Other`");
    for (call, (refusal, expects)) in [
        (r#"path("help", "De")"#, unknown),
        (r#"path("help", Locale.Ja, alt="De")"#, unknown),
        (r#"path("help", `De`)"#, unknown),
        (r#"path("help", Other.De)"#, mistyped),
        (r#"path("help", other)"#, mistyped),
        (r#"path("help", Locale.Ja, alt=Other.De)"#, mistyped),
    ] {
        let src = program(&format!("action bad:\n    nav = push(nav, {call})"));
        let all = refusals(&src);
        assert!(
            matches!(all.as_slice(), [(id, msg)] if id == refusal && msg.contains(expects)),
            "{call}: expected {refusal} containing {expects}, got {all:?}"
        );
    }

    let mut r = boot(contract::compile(&program("")).unwrap());
    let screen_text = |r: &Runner<NoData>| {
        let k = r.kernel();
        let keys = k.find_by_test_id("screen");
        let key = *keys.last().expect("screen node");
        k.node_by_key(key)
            .unwrap()
            .props
            .str(PropId::Text)
            .unwrap()
            .to_string()
    };
    assert_eq!(screen_text(&r), "Home");

    r.act("goVariant", vec![]).unwrap();
    assert_eq!(screen_text(&r), "Ja:Fr");

    r.act("goState", vec![]).unwrap();
    assert_eq!(screen_text(&r), "Ja:Ja");

    r.act("goDynamic", vec![Value::str("Fr")]).unwrap();
    assert_eq!(screen_text(&r), "Fr:Ja");

    let err = r.act("goDynamic", vec![Value::str("De")]).unwrap_err();
    assert!(
        err.contains("RouterRefused"),
        "expected runtime enum refusal for path param, got: {err}"
    );
    assert_eq!(screen_text(&r), "Fr:Ja");

    r.act("goDynamicQuery", vec![Value::str("Fr")]).unwrap();
    assert_eq!(screen_text(&r), "Ja:Fr");

    let err = r.act("goDynamicQuery", vec![Value::str("De")]).unwrap_err();
    assert!(
        err.contains("RouterRefused"),
        "expected runtime enum refusal for query param, got: {err}"
    );
    assert_eq!(screen_text(&r), "Ja:Fr");
}

/// A constant or a state of an enum obeys an earlier route that owns its address.
#[test]
fn an_enum_value_cannot_open_a_reserved_address() {
    let compile = |value: &str| {
        contract::compile(&format!(
            r#"enum Locale = Ja | Fr
routes nav:
  home "/" Screen
  japanese "/Ja/help" Screen
  help "/:lang: Locale/help" Screen
component App:
  state loc: Locale = Locale.Ja
  action open:
    nav = push(nav, path("help", {value}))
  action french:
    loc = Locale.Fr
  view:
    column:
      outlet
component Screen:
  view:
    text "Screen"
"#
        ))
    };
    let why = format!("{:?}", compile("Locale.Ja").unwrap_err());
    assert!(why.contains("/Ja/help is reserved for japanese"), "{why}");
    let tests = |value: &str| {
        let plan = compile(value).unwrap();
        plan.actions
            .iter()
            .flat_map(|a| crate::exact_runner::vm::instructions(plan.code(a.body)))
            .filter(|op| op.as_ref().unwrap().op == Opcode::JumpIfFalse)
            .count()
    };
    assert_eq!(tests("Locale.Fr"), 0);
    assert_eq!(tests("loc"), 1);
    let mut r = boot(compile("loc").unwrap());
    let refused = r.act("open", vec![]).unwrap_err();
    assert!(refused.contains("PathParameter"), "{refused}");
    r.act("french", vec![]).unwrap();
    r.act("open", vec![]).unwrap();
}

/// Text written in `path()` is judged in the component that writes it. A prop is not constant
/// there, so its default or argument can be a value that the component handles without `path()`.
#[test]
fn enum_route_text_is_judged_where_it_is_written() {
    let program = |root: &str, link: &str| {
        format!(
            r#"enum Locale = Ja | Fr
routes nav:
  home "/" Screen
  help "/:lang: Locale/help" ?alt: Locale = Ja Screen
component App:
  view:
    column:
      {root}
      outlet
component Go(lang: string = "any"):
  view:
    link(href={link}):
      text "Help"
component To(href: string):
  view:
    link(href=href):
      text "Help"
component Screen:
  view:
    text "Screen"
"#
        )
    };
    let guarded = r#"lang == "any" ? path("home") : path("help", lang)"#;
    let query =
        r#"lang == "any" ? path("help", Locale.Ja) : path("help", Locale.Ja, alt=`${lang}`)"#;
    for link in [guarded, query] {
        for root in ["Go()", r#"Go(lang="any")"#, r#"Go(lang="Fr")"#] {
            let compiled = contract::compile(&program(root, link));
            assert!(compiled.is_ok(), "{root}, {link}: {:?}", compiled.err());
        }
    }
    for (root, link) in [
        ("Go()", r#"path("help", "De")"#),
        (r#"To(href=path("help", "De"))"#, guarded),
        (
            "link(href=path(\"help\", \"De\")):\n        text \"Help\"",
            guarded,
        ),
    ] {
        let all = refusals(&program(root, link));
        assert!(
            matches!(all.as_slice(), [(id, _)] if id == "route-param-value"),
            "{root}, {link}: {all:?}"
        );
    }
}

#[test]
fn root_imports_one_ordered_route_table() {
    let app = TempApp::new();
    let view = "component App:\n  view:\n    text top(nav).name\n";
    let routes = r#"routes nav:
  tab home "/":
    guide "/guide/:slug" render=build pages=["intro", "faq"]
  tab help "/help"
"#;
    let entry = format!("use nav from \"./routes.contract\"\n{view}");
    let path = app.write("app.contract", &entry);
    let table = app.write("routes.contract", routes).canonicalize().unwrap();
    let mut session = contract::CompileSession::new();
    let (result, inputs) = session.observe_source_paths(|cx| cx.compile_path(&path));
    let imported = result.unwrap();
    assert!(inputs.contains(&table));
    let inline = contract::compile(&format!("{routes}{view}")).unwrap();
    let rows = |plan: &exact_plan::Plan| {
        plan.routes
            .iter()
            .map(|row| {
                (
                    plan.str(row.name).to_owned(),
                    plan.str(row.pattern).to_owned(),
                    row.parent,
                    row.tab,
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(rows(&imported), rows(&inline));

    app.write("routes.contract", &routes.replace("/help", "/about"));
    let edited = session.compile_path(&path).unwrap();
    assert_eq!(edited.str(edited.routes[2].pattern), "/about");
    app.write("routes.contract", &routes.replace("/help", "/"));
    let error = session.compile_path(&path).err().unwrap();
    assert_eq!(error.file.as_deref(), Some(table.as_path()));
    assert_eq!(error.span.line, 4);
    assert_eq!(error.id, "route-shadowed");
    assert_eq!(error.related.len(), 1, "{error}");
    assert_eq!(error.related[0].span.line, 2);
    assert_eq!(error.related[0].file.as_deref(), Some(table.as_path()));

    app.write("routes.contract", routes);
    for extra in [routes, "use nav from \"./routes.contract\"\n"] {
        app.write(
            "app.contract",
            &entry.replace(view, &format!("{extra}{view}")),
        );
        assert_eq!(
            session.compile_path(&path).err().unwrap().id,
            "analyze-routes-not-root"
        );
    }
}
