//! LLP 1019 D1–D3/§5: declared fonts lower to plan identity, and every
//! portable refusal happens before a host can substitute a font.

use crate::exact_runner::Kernel;
use crate::exact_runner::{DataError, DataSource, Runner};
use exact_plan::Value;

#[derive(Default)]
struct NoData;

impl DataSource for NoData {
    fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
        Err(DataError::UnknownSource(source.into()))
    }
}

#[test]
fn a_state_string_can_name_an_installed_family_at_runtime() {
    for source in [
        "state family = \"Arial\"",
        "resource family = selectedFont() as shape string",
    ] {
        let plan = contract::compile(&format!(
            "component App\n  {source}\n  view\n    text \"The quick brown fox\" font-family=family testId=\"sample\"\n"
        ))
        .unwrap();
        assert!(plan.nodes.iter().any(|node| node.bindings.iter().any(|id| {
            let binding = plan.binding(id);
            binding.kind == exact_plan::BindingKind::Style
                && binding.id == exact_kernel_style::StyleId::FontFamily as u16
        })));
    }
}

#[test]
fn a_family_helper_compiles_its_literal_stacks() {
    let source = r#"fn family(tag: string) -> string = tag == "ar" ? "system-ui, sans-serif" : "sans-serif"
component App:
  state lang = "en"
  view:
    text "Hello" font-family=family(lang)
"#;
    let plan = contract::compile(source).unwrap();
    assert!(crate::exact_runner::bridge::plan_stack(&plan, "system-ui, sans-serif").is_some());
    assert!(!plan.strings.iter().any(|s| s == "system-ui, sans-serif"));

    let mixed = contract::compile(&source.replace(": \"sans-serif\"", ": tag")).unwrap();
    assert!(mixed.strings.iter().any(|s| s == "system-ui, sans-serif"));
}

#[test]
fn nested_family_calls_keep_text_and_arguments_as_strings() {
    let source = r#"fn family(tag: string) -> string = tag == "ar" ? "system-ui, serif" : "monospace"
fn choose(lang: option<string>) -> string = match lang { case some(tag) => family(tag), case none => "sans-serif" }
component App:
  state lang: option<string> = some("ar")
  view:
    text choose(lang) font-family=choose(lang) testId="sample"
"#;
    let plan = contract::compile(source).unwrap();
    let stack = crate::exact_runner::bridge::plan_stack(&plan, "system-ui, serif").unwrap();
    let runner = Runner::boot(
        plan,
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    let kernel = runner.kernel();
    let node = kernel
        .node_by_key(kernel.find_by_test_id("sample")[0])
        .unwrap();
    assert_eq!(
        node.props.str(exact_kernel_style::PropId::Text),
        Some("system-ui, serif")
    );
    assert_eq!(node.style.font_family, stack);
}

#[test]
fn an_enum_names_a_family_as_a_string_does() {
    let bound = |ty: &str, init: &str| {
        let plan = contract::compile(&format!(
            "component App\n  state family: {ty} = {init}\n  action pick(name: {ty})\n    family = name\n  view\n    text \"x\" font-family=family\n"
        ))
        .unwrap_or_else(|e| panic!("{ty}: {e}"));
        let family = plan
            .bindings
            .iter()
            .find(|b| {
                b.kind == exact_plan::BindingKind::Style
                    && b.id == exact_kernel_style::StyleId::FontFamily as u16
            })
            .unwrap();
        plan.code(family.expr).to_vec()
    };
    let members = "enum<\"Arial\", \"Menlo\">";
    assert_eq!(bound(members, "\"Arial\""), bound("string", "\"Arial\""));
    assert_eq!(
        bound(&format!("option<{members}>"), "none"),
        bound("option<string>", "none")
    );
}

#[test]
fn an_enum_family_that_names_a_bundled_font_is_refused() {
    let app = family_app();
    let compile = |value: &str| {
        let path = app.write(
            "app.contract",
            &format!(
                r#"font "Fixture Sans" = "assets/fixture.ttf"
fn face(on: bool) -> string = on ? "Fixture Sans" : "serif"
fn label(on: bool) -> string = face(on)
component App
  state family: enum<"Arial", "Fixture Sans"> = "Arial"
  state choice: option<enum<"Arial", "fixture sans, serif">> = none
  state useFamily = true
  view
    text "x" font-family={value}
"#
            ),
        );
        contract::compile_path(&path)
    };
    compile(r#"(useFamily ? "Fixture Sans" : "serif")"#).unwrap();
    for helper in ["face", "label"] {
        let bold = compile(&format!("{helper}(useFamily) font-weight=700")).unwrap_err();
        assert_eq!(bold.id, "lower-font-face");
    }
    compile(r#"(match choice { case some(name) => "Arial", case none => "serif" })"#).unwrap();
    for value in [
        "family",
        "choice",
        r#"(useFamily ? family : "serif")"#,
        r#"(match choice { case some(name) => name, case none => "serif" })"#,
    ] {
        let Err(error) = compile(value) else {
            panic!("accepted a bundled font in {value}");
        };
        assert_eq!(error.id, "lower-font-runtime-bundled", "{value}: {error}");
    }
}

#[test]
fn unsupported_css_generics_are_diagnosed_and_quoted_names_stay_local() {
    for name in ["cursive", "fantasy", "math", "emoji", "fangsong"] {
        let error = contract::compile(&format!(
            "component App\n  view\n    text \"x\" font-family=\"{name}, sans-serif\"\n"
        ))
        .unwrap_err()
        .to_string();
        assert!(
            error.contains("CSS generic family") && error.contains("no native mapping"),
            "{error}"
        );
        contract::compile(&format!(
            "component App\n  view\n    text \"x\" font-family=\"'{name}', sans-serif\"\n"
        ))
        .unwrap();
    }
}

#[test]
fn literal_family_quotes_preserve_the_name_and_fallback() {
    for (family, name) in [
        (r#""O'Brien", serif"#, "O'Brien"),
        (r#""'Missing'", serif"#, "'Missing'"),
        (r#"'Say "hi" again', serif"#, r#"Say "hi" again"#),
    ] {
        let literal = serde_json::to_string(family).unwrap();
        let plan = contract::compile(&format!(
            "component App\n  view\n    text \"x\" testId=\"text\" font-family={literal}\n"
        ))
        .unwrap();
        let stack = crate::exact_runner::bridge::plan_stack(&plan, family).unwrap();
        let members: Vec<_> = plan
            .stack(exact_plan::StacksId(stack.into()))
            .members
            .iter()
            .map(|id| {
                let member = plan.stack_member(id);
                (
                    member.kind,
                    member.family.map(|f| plan.str(plan.familie(f).name)),
                )
            })
            .collect();
        assert_eq!(
            members,
            [
                (exact_plan::StackMemberKind::Family, Some(name)),
                (exact_plan::StackMemberKind::Serif, None),
            ],
            "{family}"
        );
        let r = Runner::boot(
            plan,
            NoData,
            Kernel::with_monospace(),
            Default::default(),
            "/",
        )
        .unwrap();
        let k = r.kernel();
        let node = k.node_by_key(k.find_by_test_id("text")[0]).unwrap();
        assert_eq!(node.style.font_family, stack, "{family}");
    }

    for family in [
        r#"'"Missing"', monospace"#,
        r#"'"Missing', monospace"#,
        r#"'Missing"', monospace"#,
        r#"'Say "hi"', serif"#,
    ] {
        let literal = serde_json::to_string(family).unwrap();
        let error = contract::compile(&format!(
            "component App\n  view\n    text \"x\" font-family={literal}\n"
        ))
        .unwrap_err();
        assert_eq!(error.id, "lower-font-family-list", "{error}");
        assert!(error.message.contains("quote"), "{error}");
    }
}

#[test]
fn css_quoted_commas_do_not_alias_lists_and_family_matching_ignores_case() {
    let plan = contract::compile("component App\n  view\n    column\n      text \"a\" font-family=\"'Comma, Family'\"\n      text \"b\" font-family=\"Comma, Family\"\n      text \"c\" font-family=\"Inter\"\n      text \"d\" font-family=\"inter\"\n").unwrap();
    assert_eq!(
        plan.families
            .iter()
            .filter(|f| plan.str(f.name) == "Inter")
            .count(),
        1
    );
    assert!(plan.stacks.iter().any(|s| s.members.len == 2
        && s.members
            .iter()
            .all(|id| plan.stack_member(id).kind == exact_plan::StackMemberKind::Family)));
    assert!(plan
        .families
        .iter()
        .any(|f| plan.str(f.name) == "Comma, Family"));
}

#[test]
fn font_variant_ligatures_reaches_text_and_fields_and_refuses_a_pair() {
    let source = "component App\n  state off = true\n  view\n    column\n      text \"a://b\" testId=\"text\" font-variant-ligatures=(off ? \"none\" : \"normal\")\n      input testId=\"field\" value=\"a://b\" font-variant-ligatures=\"no-contextual\" aria-label=\"Field\"\n";
    let plan = contract::compile(source).unwrap();
    let r = Runner::boot(
        plan,
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    let k = r.kernel();
    let style = |id: &str| {
        k.node_by_key(k.find_by_test_id(id)[0])
            .unwrap()
            .style
            .font_variant_ligatures
    };
    assert_eq!(
        style("text"),
        exact_kernel_style::FontVariantLigatures::bits("none").unwrap()
    );
    assert_eq!(
        style("field"),
        exact_kernel_style::FontVariantLigatures::NoContextual.keyword_bits()
    );
    let error = contract::compile(
        "component App\n  view\n    text \"1\" font-variant-ligatures=\"contextual no-contextual\"\n",
    )
    .unwrap_err();
    assert_eq!(error.id, "lower-attr-value");
    assert!(
        error.message.contains("at most one of each pair"),
        "{error}"
    );
}

#[test]
fn a_component_argument_and_a_child_derive_compile_family_stacks() {
    for (argument, parameter, derive) in [
        ("face=family(lang)", "face", ""),
        ("lang=lang", "lang", "  derive face = family(lang)"),
    ] {
        let source = format!(
            r#"fn family(tag: string) -> string = tag == "ar" ? "system-ui, serif" : "monospace"
component App:
  state lang = "ar"
  view:
    Card({argument})
component Card({parameter}: string):
{derive}
  view:
    text "Hello" font-family=face
"#
        );
        let plan = contract::compile(&source).unwrap();
        assert!(
            !plan.strings.iter().any(|s| s == "system-ui, serif"),
            "{argument}"
        );
    }
}

fn family_app() -> crate::diagnostics::App {
    let app = crate::diagnostics::App::new();
    std::fs::create_dir_all(app.0.join("assets")).unwrap();
    std::fs::copy(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../layout/corpus/data/flow-square.ttf"),
        app.0.join("assets/fixture.ttf"),
    )
    .unwrap();
    app
}

#[test]
fn an_open_family_points_to_the_bundled_arm_even_in_a_nested_call() {
    let app = family_app();
    let source = r#"font "Book" = "assets/fixture.ttf"
fn face(name: string) -> string = name == "ar" ? "serif, book" : name
fn choose(name: string) -> string = face(name)
component App:
  state name = "Arial"
  view:
    text "Hello" font-family=choose(name)
"#;
    let error = contract::compile_path(&app.write("app.contract", source)).unwrap_err();
    assert_eq!(error.id, "lower-font-runtime-bundled");
    assert_eq!(error.span.line, 2);
    let line = source.lines().nth(1).unwrap();
    let start = error.span.col as usize - 1;
    assert_eq!(
        &line[start..error.span.end_col as usize - 1],
        r#""serif, book""#
    );
    assert!(error.message.contains("book"), "{error}");
    contract::compile_path(&app.write("app.contract", &source.replace("serif, book", "serif")))
        .unwrap();
}

#[test]
fn a_match_arm_passes_its_payload_to_a_family_helper() {
    let app = family_app();
    let source = r#"font "Book" = "assets/fixture.ttf"
enum Lang = Other | Named(tag: string)
fn face(tag: string) -> string = tag == "ar" ? "Book, serif" : "monospace"
fn family(lang: Lang) -> string = match lang { case Named(tag) => face(tag), case Other => "system-ui" }
component App:
  state lang = Lang.Named("ar")
  view:
    text family(lang) font-family=family(lang) testId="sample"
"#;
    let plan = contract::compile_path(&app.write("app.contract", source)).unwrap();
    let stack = crate::exact_runner::bridge::plan_stack(&plan, "Book, serif").unwrap();
    let runner = Runner::boot(
        plan,
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    let kernel = runner.kernel();
    let node = kernel
        .node_by_key(kernel.find_by_test_id("sample")[0])
        .unwrap();
    assert_eq!(
        node.props.str(exact_kernel_style::PropId::Text),
        Some("Book, serif")
    );
    assert_eq!(node.style.font_family, stack);
    let bold = source
        .replace("testId=", "font-weight=700 testId=")
        .replace("Named(\"ar\")", "Other");
    let error = contract::compile_path(&app.write("app.contract", &bold)).unwrap_err();
    assert_eq!(error.id, "lower-font-face");
}
