//! LLP 1104 D1/D2: fields default native; authored backgrounds, borders
//! and corners devolve them once, while explicit `auto` refuses those rows.

use crate::exact_runner::Kernel;
use crate::exact_runner::{DataError, DataSource, Event, Runner, Value};
use exact_kernel_style::{Appearance, NodeType, PropId, StyleId};
use exact_plan::{BindingKind, Plan};

struct NoData;
impl DataSource for NoData {
    fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
        Err(DataError::UnknownSource(source.into()))
    }
}

fn app(styles: &str, body: &str) -> String {
    let body = body
        .lines()
        .map(|l| {
            // Each field is named (LLP 1172.024 V11); what these tests read is its look.
            let field = ["input", "textarea", "select"]
                .contains(&l.split_whitespace().next().unwrap_or(""));
            let named = if field && !l.contains("aria-label") {
                " aria-label=\"Field\""
            } else {
                ""
            };
            format!("      {l}{named}\n")
        })
        .collect::<String>();
    format!("{styles}component App\n  state on = true\n  action flip\n    on = !on\n  view\n    column\n{body}")
}

fn compile(styles: &str, body: &str) -> Plan {
    contract::compile(&app(styles, body)).unwrap_or_else(|e| panic!("{body}: {e}"))
}

fn boot(styles: &str, body: &str) -> Runner<NoData> {
    Runner::boot(
        compile(styles, body),
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap()
}

fn id(r: &Runner<NoData>, test_id: &str) -> u32 {
    let k = r.kernel();
    k.node_by_key(k.find_by_test_id(test_id)[0]).unwrap().id
}

/// Rows on the last node, the field in these plan assertions.
fn rows(plan: &Plan, kind: BindingKind) -> Vec<u16> {
    plan.nodes
        .iter()
        .next_back()
        .unwrap()
        .bindings
        .iter()
        .map(|id| plan.binding(id))
        .filter(|b| b.kind == kind)
        .map(|b| b.id)
        .collect()
}

#[test]
fn default_native_fields_have_no_sheet_or_appearance_row() {
    for tag in [
        "input",
        "input type=\"text\"",
        "input type=\"email\"",
        "input type=\"password\"",
        "input type=\"search\"",
        "input type=\"tel\"",
        "input type=\"url\"",
        "input type=\"number\"",
        "input type=\"EMAIL\"",
        "input type=(on ? \"password\" : \"text\")",
        "textarea",
        "textarea markup=\"none\"",
    ] {
        let plan = compile("", tag);
        let styles = rows(&plan, BindingKind::Style);
        let expected = if tag.starts_with("textarea") {
            vec![StyleId::WhiteSpace as u16, StyleId::OverflowWrap as u16]
        } else {
            vec![]
        };
        assert_eq!(styles, expected, "{tag}: no compiled field sheet");
        assert!(
            !rows(&plan, BindingKind::Prop).contains(&253),
            "no fieldStyle mark"
        );
        let r = boot("", &format!("{tag} testId=\"field\""));
        let field = r.kernel().node(id(&r, "field")).unwrap();
        assert_eq!(field.node_type, NodeType::TextInput);
        assert_eq!(field.style.appearance, Appearance::Auto, "{tag}");
    }
    assert!(
        PropId::from_name("fieldStyle").is_none(),
        "prop 253 is retired"
    );
}

fn disabling() -> Vec<(String, String)> {
    let mut out = vec![
        ("background-color".into(), "\"transparent\"".into()),
        ("background-image".into(), "\"none\"".into()),
    ];
    for side in ["top", "right", "bottom", "left"] {
        for (part, value) in [
            ("width", "0"),
            ("style", "\"none\""),
            ("color", "\"transparent\""),
        ] {
            out.push((format!("border-{side}-{part}"), value.into()));
        }
    }
    for corner in ["top-left", "top-right", "bottom-right", "bottom-left"] {
        out.push((format!("border-{corner}-radius"), "0".into()));
    }
    out
}

#[test]
fn every_disabling_longhand_devolves_the_default_and_is_refused_under_auto() {
    for (name, value) in disabling() {
        for tag in ["input", "textarea"] {
            let body = format!("{tag} {name}={value} testId=\"field\"");
            let r = boot("", &body);
            assert_eq!(
                r.kernel().node(id(&r, "field")).unwrap().style.appearance,
                Appearance::None,
                "{body}"
            );
            let e =
                contract::compile(&app("", &format!("{body} appearance=\"auto\""))).unwrap_err();
            assert_eq!(e.id, "lower-appearance", "{body}: {}", e.message);
            assert!(e.message.contains(&format!("`{name}`")), "{}", e.message);
            assert!(e
                .message
                .contains("a native field draws its own background, border and corners"));
            assert!(e.message.contains("appearance=\"none\""));
            compile("", &format!("{body} appearance=\"none\""));
        }
    }
}

#[test]
fn shorthands_are_checked_as_expanded_longhands() {
    for (name, value, count) in [
        ("border", "\"0\"", 12),
        ("border-top", "\"0\"", 3),
        ("border-right", "\"0\"", 3),
        ("border-bottom", "\"0\"", 3),
        ("border-left", "\"0\"", 3),
        ("border-width", "0", 4),
        ("border-style", "\"none\"", 4),
        ("border-color", "\"transparent\"", 4),
        ("border-radius", "0", 4),
        ("border-width", "\"0px 1px 2px 3px\"", 4),
        ("border-radius", "\"0px 1px 2px 3px\"", 4),
    ] {
        let body = format!("input {name}={value} testId=\"field\"");
        let r = boot("", &body);
        assert_eq!(
            r.kernel().node(id(&r, "field")).unwrap().style.appearance,
            Appearance::None,
            "{body}"
        );
        let source = app("", &format!("{body} appearance=\"auto\""));
        let errors =
            contract::compile_path_source_all(std::path::Path::new("app.contract"), &source, false)
                .err()
                .expect("explicit auto must refuse the shorthand");
        assert_eq!(errors.len(), count, "{body}: {errors:?}");
        assert!(errors.iter().all(|e| e.id == "lower-appearance"));
        for e in errors {
            assert!(
                e.message.contains("background-color") || e.message.contains("border-"),
                "{}",
                e.message
            );
        }
    }
}

#[test]
fn classes_resolve_before_appearance_and_own_attributes_win() {
    let r = boot("style Native\n  appearance=\"auto\"\nstyle Bare\n  appearance=\"none\"\n", "input class=Native testId=\"native\" aria-label=\"Native\"\ninput class=Native appearance=\"none\" background-color=\"red\" testId=\"bare\" aria-label=\"Bare\"\ninput class=Bare appearance=\"auto\" testId=\"own\" aria-label=\"Own\"");
    for (name, expected) in [
        ("native", Appearance::Auto),
        ("bare", Appearance::None),
        ("own", Appearance::Auto),
    ] {
        assert_eq!(
            r.kernel().node(id(&r, name)).unwrap().style.appearance,
            expected
        );
    }
    let e = contract::compile(&app(
        "style Fill\n  background-color=\"red\"\n",
        "input class=Fill appearance=\"auto\"",
    ))
    .unwrap_err();
    assert_eq!(e.id, "lower-appearance");
    assert!(e.message.contains("background-color"));
}

#[test]
fn rows_on_any_arm_make_the_field_bare_even_when_cleared() {
    for (styles, row) in [
        (
            "style Fill\n  background-color=\"red\"\nstyle Plain\n  font-weight=600\n",
            "class=(on ? Fill : Plain)",
        ),
        ("", "background-color=(on ? \"red\" : none)"),
        ("", "background-image=(on ? \"none\" : none)"),
        ("", "border-top-width=(on ? 1 : none)"),
        (
            "style Fill\n  border=\"2px solid red\"\nstyle Plain\n  font-weight=600\n",
            "class=(on ? Fill : Plain)",
        ),
        ("", "border=(on ? \"2px solid red\" : none)"),
    ] {
        let mut r = boot(
            styles,
            &format!(
                "input {row} testId=\"field\"\nbutton press=flip testId=\"flip\"\n  text \"Flip\""
            ),
        );
        let field = id(&r, "field");
        assert_eq!(
            r.kernel().node(field).unwrap().style.appearance,
            Appearance::None
        );
        r.dispatch(id(&r, "flip"), Event::Press).unwrap();
        assert_eq!(
            r.kernel().node(field).unwrap().style.appearance,
            Appearance::None
        );
        assert!(r
            .kernel()
            .node(field)
            .unwrap()
            .style
            .background_color
            .is_none_or(|c| c.resolve(false).a() == 0));
        let e = contract::compile(&app(styles, &format!("input {row} appearance=\"auto\"")))
            .unwrap_err();
        assert_eq!(e.id, "lower-appearance");
    }
}

#[test]
fn a_conditional_class_clears_to_the_kernel_without_sheet_fallbacks() {
    let mut r = boot("style Roomy\n  padding=12\n  border-top-width=2\nstyle Plain\n  font-weight=600\n", "input class=(on ? Roomy : Plain) testId=\"field\" aria-label=\"Field\"\nbutton press=flip testId=\"flip\"\n  text \"Flip\"");
    assert_eq!(
        r.kernel().node(id(&r, "field")).unwrap().style.padding_top,
        exact_kernel_style::Dimension::Points(12.0)
    );
    r.dispatch(id(&r, "flip"), Event::Press).unwrap();
    let field = r.kernel().node(id(&r, "field")).unwrap();
    assert_eq!(
        field.style.padding_top,
        exact_kernel_style::Dimension::Points(0.0)
    );
    assert_eq!(field.style.border_widths(), [0.0; 4]);
}

#[test]
fn admitted_non_disabling_rows_keep_the_field_native() {
    for row in [
        "background-clip=\"padding-box\"",
        "background-attachment=\"fixed\"",
        "padding=12",
        "color=\"red\"",
        "opacity=0.8",
        "box-shadow=\"0px 1px 2px black\"",
        "corner-shape=\"bevel\"",
    ] {
        for appearance in ["", " appearance=\"auto\""] {
            let r = boot("", &format!("input {row}{appearance} testId=\"field\""));
            assert_eq!(
                r.kernel().node(id(&r, "field")).unwrap().style.appearance,
                Appearance::Auto,
                "{row}"
            );
        }
    }
}

#[test]
fn excluded_text_inputs_and_markdown_editor_always_get_none() {
    for tag in [
        "input type=\"hidden\"",
        "input type=\"color\"",
        "input type=\"month\"",
        "input type=\"week\"",
        "input type=\"unknown\"",
        "textarea markup=\"markdown\"",
        "textarea markup=(on ? \"markdown\" : \"none\")",
    ] {
        for appearance in ["", " appearance=\"auto\""] {
            let body = format!("{tag}{appearance} testId=\"field\"");
            let plan = compile("", &body);
            assert!(
                rows(&plan, BindingKind::Style).contains(&(StyleId::Appearance as u16)),
                "{tag}"
            );
            let r = boot("", &body);
            let field = r.kernel().node(id(&r, "field")).unwrap();
            assert_eq!(field.node_type, NodeType::TextInput);
            assert_eq!(field.style.appearance, Appearance::None, "{body}");
        }
    }
    let r = boot("", "input type=\"checkbox\" testId=\"control\"");
    let control = r.kernel().node(id(&r, "control")).unwrap();
    assert_eq!(control.node_type, NodeType::Control);
    assert_eq!(control.style.appearance, Appearance::Auto);
}

#[test]
fn non_native_fields_keep_authored_appearance_only_when_it_is_always_none() {
    let cases = [
        ("default", "", false),
        ("literal", "appearance=\"none\"", true),
        ("computed", "appearance=(on ? \"none\" : \"none\")", true),
        (
            "nested",
            "appearance=(on ? (on ? \"none\" : \"none\") : \"none\")",
            true,
        ),
        (
            "matched",
            "appearance=(match (on ? some(1) : none) { case some(n) => \"none\", case none => \"none\" })",
            true,
        ),
        ("classed", "class=Bare", true),
        ("class-choice", "class=(on ? Bare : AlsoBare)", true),
        ("mixed", "appearance=(on ? \"none\" : \"auto\")", false),
        (
            "mixed-match",
            "appearance=(match (on ? some(1) : none) { case some(n) => \"none\", case none => \"auto\" })",
            false,
        ),
        ("cleared", "appearance=(on ? \"none\" : none)", false),
        ("partial-class", "class=(on ? Bare : Plain)", false),
    ];
    for tag in ["textarea markup=\"markdown\"", "input type=\"hidden\""] {
        let body = cases
            .iter()
            .map(|(name, attrs, _)| format!("{tag} {attrs} testId=\"{name}\"\n"))
            .collect::<String>();
        let plan = compile(
            "style Bare\n  appearance=\"none\"\nstyle AlsoBare\n  appearance=\"none\"\nstyle Plain\n  opacity=1\n",
            &body,
        );
        let mut r = Runner::boot(
            Plan::decode(&plan.encode()).unwrap(),
            NoData,
            Kernel::with_monospace(),
            Default::default(),
            "/",
        )
        .unwrap();
        for _ in 0..2 {
            for (name, _, written) in cases {
                let field = r.kernel().node(id(&r, name)).unwrap();
                assert_eq!(field.node_type, NodeType::TextInput, "{tag}: {name}");
                assert_eq!(field.style.appearance, Appearance::None, "{tag}: {name}");
                assert!(field.style.mask.has(StyleId::Appearance), "{tag}: {name}");
                assert_eq!(
                    field.style.written.has(StyleId::Appearance),
                    written,
                    "{tag}: {name} ownership"
                );
                assert_eq!(field.says(StyleId::Appearance), written, "{tag}: {name}");
            }
            r.act("flip", vec![]).unwrap();
        }
    }
}

#[test]
fn fields_and_buttons_share_the_literal_appearance_error() {
    for tag in ["input", "textarea", "button"] {
        for (styles, row) in [
            ("", "appearance=(on ? \"none\" : \"none\")"),
            ("", "appearance=(on ? \"none\" : \"auto\")"),
            (
                "style A\n  appearance=\"auto\"\nstyle B\n  opacity=1\n",
                "class=(on ? A : B)",
            ),
            (
                "style A\n  appearance=\"auto\"\nstyle B\n  appearance=\"none\"\n",
                "class=(on ? A : B)",
            ),
        ] {
            let e = contract::compile(&app(styles, &format!("{tag} {row}"))).unwrap_err();
            assert_eq!(e.id, "lower-appearance", "{}", e.message);
            assert!(e.message.contains("write `if` with two"));
        }
        let body = if tag == "button" {
            format!("{tag} class=(on ? A : B)\n  text \"Go\"")
        } else {
            format!("{tag} class=(on ? A : B)")
        };
        compile(
            "style A\n  appearance=\"auto\"\nstyle B\n  appearance=\"auto\"\n",
            &body,
        );
    }
}

#[test]
fn buttons_default_to_the_platform_control() {
    let r = boot("", "button testId=\"button\"\n  text \"Go\"");
    let button = r.kernel().node(id(&r, "button")).unwrap();
    assert_eq!(button.node_type, NodeType::Control);
    assert_eq!(button.style.appearance, Appearance::Auto);
}

#[test]
fn an_empty_alt_is_still_an_authored_button_face_attribute() {
    let face = r#"button aria-label="Save" testId="save"
  image "symbol:star" alt="""#;
    let r = boot("", face);
    let button = r.kernel().node(id(&r, "save")).unwrap();
    assert_eq!(button.style.appearance, Appearance::None);
    let explicit = face.replace("button", r#"button appearance="auto""#);
    let error = contract::compile(&app("", &explicit)).unwrap_err();
    assert_eq!(error.id, "lower-button-style-attr");
}

#[test]
fn disabled_fields_have_no_compiled_dimming() {
    let mut r = boot("style Faint\n  opacity=0.8\n", "input disabled=true testId=\"off\" aria-label=\"Off\"\ntextarea disabled=on testId=\"bound\" aria-label=\"Bound\"\ninput disabled=on opacity=0.7 testId=\"own\" aria-label=\"Own\"\ninput disabled=on class=Faint testId=\"classed\" aria-label=\"Classed\"\nbutton press=flip testId=\"flip\"\n  text \"Flip\"");
    for _ in 0..2 {
        for (name, expected) in [("off", 1.0), ("bound", 1.0), ("own", 0.7), ("classed", 0.8)] {
            assert_eq!(
                r.kernel().node(id(&r, name)).unwrap().style.opacity,
                expected
            );
        }
        r.dispatch(id(&r, "flip"), Event::Press).unwrap();
    }
}

#[test]
fn background_remains_a_refused_spelling_of_background_color() {
    let e = contract::compile(&app("", "input background=\"transparent\"")).unwrap_err();
    assert_eq!(e.id, "lower-unknown-attr");
    assert!(e.message.contains("background-color"));
}

/// LLP 1104 D6: `outline="none"` (or
/// `outline-style`) takes the focus ring off any element that takes the
/// focus, as CSS's does: a field, a button, a link, a native control, a
/// `tabindex` box. The row is set from the element's own attribute or a
/// class, and an unset arm clears it; an element without it has no row, the
/// platform's ring.
#[test]
fn outline_none_takes_any_elements_ring_off() {
    let mut r = boot(
        "style Quiet\n  outline=\"none\"\n",
        "input outline=\"none\" testId=\"input\" aria-label=\"Input\"\ntextarea outline-style=\"none\" appearance=\"none\" testId=\"textarea\" aria-label=\"Textarea\"\ntextarea markup=\"markdown\" outline=\"none\" testId=\"markdown\" aria-label=\"Markdown\"\ninput class=Quiet background-color=\"red\" testId=\"class\" aria-label=\"Class\"\ninput outline=(on ? \"none\" : none) testId=\"arm\" aria-label=\"Arm\"\ninput testId=\"plain\" aria-label=\"Plain\"\nbutton press=flip outline=\"none\" testId=\"button\"\n  text \"Go\"\nbutton \"Native\" appearance=\"auto\" press=flip outline=\"none\" testId=\"native\"\ninput type=\"checkbox\" outline=\"none\" testId=\"checkbox\" aria-label=\"Checkbox\"\nlink href=\"/a\" outline=\"none\" testId=\"link\"\n  text \"A\"\ncolumn tabindex=0 class=Quiet testId=\"box\"\nbutton press=flip testId=\"flip\"\n  text \"Flip\"",
    );
    let has = |r: &Runner<NoData>, name: &str| {
        let node = r.kernel().node(id(r, name)).unwrap();
        node.style.mask.has(StyleId::OutlineStyle)
    };
    for name in [
        "input", "textarea", "markdown", "class", "arm", "button", "native", "checkbox", "link",
        "box",
    ] {
        assert!(has(&r, name), "{name} takes the ring off");
    }
    for name in ["plain", "flip"] {
        assert!(!has(&r, name), "{name} keeps the platform's ring");
    }
    r.dispatch(id(&r, "flip"), Event::Press).unwrap();
    assert!(!has(&r, "arm"), "an unset arm gives the ring back");
    for (name, value) in [("outline-style", "double"), ("outline-width", "-2px")] {
        let e = contract::compile(&app("", &format!("input {name}=\"{value}\""))).unwrap_err();
        assert_eq!(e.id, "lower-attr-value", "{name}: {}", e.message);
    }
}

/// LLP 1116.007 D4: `appearance="textfield"`, CSS's way to drop a number
/// input's spin buttons, is the platform's field (still native to the
/// kernel, so its chrome and look are the field's) without the stepper; it
/// refuses a drawn background as `auto` does, and is a text field's word
/// only.
#[test]
fn textfield_is_the_platforms_field_without_a_number_fields_stepper() {
    for tag in [
        "input type=\"number\"",
        "input",
        "input type=\"email\"",
        "textarea",
    ] {
        let r = boot(
            "",
            &format!("{tag} appearance=\"textfield\" testId=\"field\""),
        );
        let field = r.kernel().node(id(&r, "field")).unwrap();
        assert_eq!(field.node_type, NodeType::TextInput, "{tag}");
        assert_eq!(field.style.appearance, Appearance::Textfield, "{tag}");
    }
    let e = contract::compile(&app(
        "",
        "input type=\"number\" appearance=\"textfield\" background-color=\"red\"",
    ))
    .unwrap_err();
    assert_eq!(e.id, "lower-appearance", "{}", e.message);
    assert!(e.message.contains("`background-color`"), "{}", e.message);
    let e = contract::compile(&app("", "input appearance=(on ? \"textfield\" : \"auto\")"))
        .unwrap_err();
    assert_eq!(e.id, "lower-appearance", "{}", e.message);
    for body in [
        "input type=\"checkbox\" appearance=\"textfield\"",
        "input type=\"range\" appearance=\"textfield\"",
        "column appearance=\"textfield\"",
        "button press=flip appearance=\"textfield\"\n  text \"Go\"",
    ] {
        let e = contract::compile(&app("", body)).unwrap_err();
        assert_eq!(e.id, "lower-appearance", "{body}: {}", e.message);
    }
}

/// LLP 1104 D3: CSS's `::placeholder { color }`, a part
/// block in a `style` or on the field itself, where its value may be
/// computed. The field's own wins over its class's, an unset arm gives the
/// platform's colour back, and a field without it has no row.
/// The names an author might guess point at the block.
#[test]
fn a_placeholder_part_colours_a_text_field_and_nothing_else() {
    use exact_kernel_style::{Color, ColorValue};
    let mut r = boot(
        "style Themed\n  padding=4\n  ::placeholder\n    color=\"#6b7280\"\n",
        "input placeholder=\"Search\" class=Themed testId=\"class\" aria-label=\"Class\"\ninput placeholder=\"Name\" class=Themed testId=\"own\" aria-label=\"Own\"\n  ::placeholder\n    color=\"red\"\ntextarea placeholder=\"Notes\" testId=\"arm\" aria-label=\"Arm\"\n  ::placeholder\n    color=(on ? \"#00800080\" : none)\ninput placeholder=\"Plain\" testId=\"plain\" aria-label=\"Plain\"\nbutton press=flip testId=\"flip\"\n  text \"Flip\"",
    );
    let colour = |r: &Runner<NoData>, name: &str| {
        let node = r.kernel().node(id(r, name)).unwrap();
        assert!(
            !node.style.mask.has(StyleId::TextColor),
            "{name}: the field's own colour is untouched"
        );
        node.style
            .mask
            .has(StyleId::PlaceholderColor)
            .then_some(node.style.rare.placeholder_color)
    };
    let fixed = |r, g, b, a| Some(ColorValue::Fixed(Color::rgba(r, g, b, a)));
    assert_eq!(colour(&r, "class"), fixed(0x6b, 0x72, 0x80, 0xff));
    assert_eq!(
        colour(&r, "own"),
        fixed(0xff, 0, 0, 0xff),
        "the field's own part wins"
    );
    assert_eq!(
        colour(&r, "arm"),
        fixed(0, 0x80, 0, 0x80),
        "its own alpha, kept"
    );
    assert_eq!(colour(&r, "plain"), None, "no part: the platform's colour");
    r.dispatch(id(&r, "flip"), Event::Press).unwrap();
    assert_eq!(
        colour(&r, "arm"),
        None,
        "an unset arm gives the platform's colour back"
    );
    compile("", "input\n  ::selection\n    color=\"red\"");
    for (styles, body, refusal, says) in [
        (
            "",
            "input type=\"checkbox\"\n  ::placeholder\n    font-size=16",
            "lower-attr-tag",
            "styles a text field",
        ),
        (
            "",
            "input placeholder-color=\"red\"",
            "lower-unknown-attr",
            "::placeholder",
        ),
        (
            "",
            "input -exact-placeholder-color=\"red\"",
            "lower-unknown-attr",
            "::placeholder",
        ),
        (
            "",
            "input\n  ::placeholder\n    font-style=\"italic\"",
            "lower-unknown-attr",
            "macOS, Linux, Windows or Android",
        ),
        (
            "style S\n  ::placeholder\n    opacity=0.5\n",
            "input class=S",
            "lower-unknown-attr",
            "style the field itself",
        ),
        (
            "",
            "text \"Hi\"\n  ::placeholder\n    color=\"red\"",
            "lower-attr-tag",
            "text field",
        ),
        (
            "",
            "input type=\"checkbox\"\n  ::placeholder\n    color=\"red\"",
            "lower-attr-tag",
            "text field",
        ),
        (
            "",
            "input type=\"color\"\n  ::placeholder\n    color=\"red\"",
            "lower-attr-tag",
            "`input type=\"color\"` has none. Remove the block",
        ),
        (
            "style S\n  ::placeholder\n    color=\"red\"\n",
            "input type=\"color\" class=S",
            "lower-attr-tag",
            "`input type=\"color\"` has none. Remove the block",
        ),
        (
            "",
            "input\n  ::before\n    color=\"red\"",
            "syntax-part",
            "no generated box",
        ),
        (
            "",
            "input\n  ::unknown\n    color=\"red\"",
            "syntax-part",
            "::placeholder",
        ),
        (
            "style S\n  ::after\n    color=\"red\"\n",
            "input class=S",
            "syntax-part",
            "no generated box",
        ),
        (
            "",
            "input\n  ::placeholder\n    color=\"red\"\n  ::placeholder\n    color=\"blue\"",
            "syntax-duplicate-attr",
            "::placeholder",
        ),
    ] {
        let e = contract::compile(&app(styles, body)).unwrap_err();
        assert_eq!(e.id, refusal, "{body}: {}", e.message);
        assert!(e.message.contains(says), "{body}: {}", e.message);
    }
}

#[test]
fn placeholder_alternatives_need_a_fixed_input_on_supported_hosts() {
    let dir = crate::folder::Folder::new();
    let path = dir.join("app.contract");
    let field = r#"input aria-label="Catalog" placeholder=["Search by title", "Search"]"#;
    let refusal = |body: &str, host| {
        std::fs::write(&path, app("", body)).unwrap();
        let errors = contract::compile_path_ported_for_target(&path, host).err()?;
        Some(format!("{errors:?}"))
    };
    for host in ["ios", "macos", "web", "android", "linux", "windows"] {
        assert_eq!(refusal(field, host), None);
        for invalid in ["[]", "[1]", r#"[""]"#] {
            let broken = format!(r#"input aria-label="Catalog" placeholder={invalid}"#);
            assert!(refusal(&broken, host).is_some(), "{host}: {invalid}");
        }
        for tag in [
            "textarea",
            r#"input field-sizing="content""#,
            r#"input type="checkbox""#,
        ] {
            let said = refusal(&field.replacen("input", tag, 1), host).expect(tag);
            assert!(said.contains("fixed single-line input"), "{host}: {said}");
        }
    }
    contract::compile_terminal(&app("", field)).unwrap();
    // UIKit makes the field of an alert, so nothing of ours lays out its hint.
    let prompt = |field: &str| {
        format!(
            "dialog id=\"ask\" role=\"alertdialog\"\n  text \"Find a book\"\n  {field}\n  button press=flip commandfor=\"ask\" command=\"close\"\n    text \"Find\"\n  button commandfor=\"ask\" command=\"close\"\n    text \"Cancel\""
        )
    };
    let plain = r#"input aria-label="Catalog" placeholder="Search""#;
    assert_eq!(refusal(&prompt(plain), "ios"), None);
    for field in [field.to_owned(), format!("if on\n    {field}")] {
        let said = refusal(&prompt(&field), "ios").expect("a prompt took alternatives");
        assert!(said.contains("input in the page"), "{said}");
    }
}

#[test]
fn android_accepts_fixed_hint_sizes_for_text_editors() {
    let dir = crate::folder::Folder::new();
    let path = dir.join("app.contract");
    let check = |tag: &str, size: &str| {
        let field = format!("{tag} aria-label=\"Search\" placeholder=\"Hint\"\n  ::placeholder\n    font-size={size}");
        std::fs::write(
            &path,
            app("", &field).replace("component App", "component App\n  state draft = \"\""),
        )
        .unwrap();
        contract::compile_path_ported_for_target(&path, "android")
    };
    for size in ["1", "16", r#""127px""#] {
        assert!(check("input", size).is_ok(), "{size}");
    }
    assert!(check("textarea", "16").is_ok());
    assert!(check(r#"textarea field-sizing="fixed""#, "28").is_ok());
    for tag in ["textarea", r#"input -exact-text-axis="vertical""#] {
        for size in ["12", "28"] {
            assert!(check(&format!(r#"{tag} field-sizing="content" bind=draft"#), size).is_ok());
        }
    }
    for (tag, size) in [
        ("input", "0"),
        ("input", "128"),
        ("input", "12.5"),
        (
            r#"textarea field-sizing="content" bind=draft"#,
            "(on ? 12 : 16)",
        ),
        ("input", r#""1rem""#),
    ] {
        let errors = check(tag, size).err().unwrap();
        assert!(
            errors
                .iter()
                .any(|e| e.message.contains("`::placeholder font-size`")
                    && e.message.contains("Android")),
            "{errors:?}"
        );
    }
}

#[test]
fn apple_fields_accept_fixed_hint_sizes() {
    let dir = crate::folder::Folder::new();
    let path = dir.join("app.contract");
    for host in ["ios", "macos"] {
        let check = |tag, size| {
            let field = format!("{tag} aria-label=\"Search\" placeholder=\"Hint\"\n  ::placeholder\n    font-size={size}");
            std::fs::write(&path, app("", &field)).unwrap();
            contract::compile_path_ported_for_target(&path, host)
        };
        for tag in ["input", "textarea"] {
            for size in ["1", "16", r#""127px""#] {
                check(tag, size).unwrap();
            }
            for size in ["0", "128", "12.5", r#""1rem""#, "(on ? 12 : 16)"] {
                let errors = check(tag, size).err().unwrap();
                assert!(
                    errors
                        .iter()
                        .any(|e| e.message.contains("`::placeholder font-size`")
                            && e.message.contains("1 to 127")),
                    "{errors:?}"
                );
            }
        }
        let bar = app("", "header\n  input type=\"search\" aria-label=\"Find\" placeholder=\"Hint\"\n    ::placeholder\n      font-size=16");
        std::fs::write(&path, bar).unwrap();
        let errors = contract::compile_path_ported_for_target(&path, host)
            .err()
            .unwrap();
        assert!(
            errors
                .iter()
                .any(|e| e.message.contains("system search bar")),
            "{errors:?}"
        );
        for tag in [
            r#"textarea field-sizing="content""#,
            r#"input -exact-text-axis="vertical" field-sizing="content""#,
        ] {
            let errors = check(tag, "16").err().unwrap();
            assert!(
                errors
                    .iter()
                    .any(|e| e.message.contains("`::placeholder font-size`")
                        && e.message.contains("Remove")),
                "{errors:?}"
            );
        }
    }
}

#[test]
fn linux_and_windows_fields_accept_fixed_hint_sizes() {
    let dir = crate::folder::Folder::new();
    let path = dir.join("app.contract");
    let check = |host, tag, size| {
        let field = format!("{tag} aria-label=\"Search\" placeholder=\"Hint\"\n  ::placeholder\n    font-size={size}");
        std::fs::write(&path, app("", &field)).unwrap();
        contract::compile_path_ported_for_target(&path, host)
    };
    for host in ["linux", "windows"] {
        for tag in ["input", "textarea", "input type=\"password\""] {
            for size in ["1", "16", r#""127px""#] {
                check(host, tag, size).unwrap();
            }
            for size in ["0", "128", "12.5", r#""1rem""#, "(on ? 12 : 16)"] {
                let errors = check(host, tag, size).err().unwrap();
                let named = |e: &contract::CompileError| {
                    e.id == "lower-attr-value"
                        && e.message.contains("Linux, Windows")
                        && e.message.contains("1 to 127")
                };
                assert!(errors.iter().any(named), "{host} {tag} {size}: {errors:?}");
            }
        }
    }
}

#[test]
fn placeholder_size_requires_a_supported_target() {
    let src = app("", "input\n  ::placeholder\n    font-size=16");
    for result in [contract::compile(&src), contract::compile_terminal(&src)] {
        let e = result.unwrap_err();
        assert_eq!(e.id, "lower-attr-tag", "{e:?}");
        assert!(e.message.contains("requires the web"), "{e:?}");
        assert!(e.message.contains("Remove it"), "{e:?}");
    }
}

fn web_errors(path: &std::path::Path, source: String) -> Vec<contract::CompileError> {
    std::fs::write(path, source).unwrap();
    contract::compile_web_source(path, None, false)
        .0
        .err()
        .unwrap_or_default()
}

#[test]
fn placeholder_size_checks_each_choice_and_resolves_length_tokens() {
    let dir = crate::folder::Folder::new();
    let path = dir.join("app.contract");
    std::fs::write(
        dir.join("app.forma"),
        "forma t\n\naxes\n  mode = normal | dense\n\ntheme\n  hint = 14px\n  space.md = 40px\n  varied = 14px\n    when mode=dense: 16px\n  n = 14\n",
    )
    .unwrap();
    let errors = |value: &str| {
        web_errors(
            &path,
            app(
                "",
                &format!("input\n  ::placeholder\n    font-size={value}"),
            ),
        )
    };
    for value in [
        r#""hint""#,
        r#""var(--hint)""#,
        r#""space.md""#,
        "(on ? 14 : 16)",
        r#"(on ? "hint" : "1rem")"#,
        r#"(on ? "hint" : 16)"#,
        r#"(on ? 14 : "1rem")"#,
    ] {
        let found = errors(value);
        assert!(found.is_empty(), "{value}: {found:?}");
    }
    let mut failures = Vec::new();
    for value in [
        r#""16""#,
        "99999999",
        r#""99999999px""#,
        r#""bad""#,
        "none",
        "(on ? 12 : none)",
        r#""var(--missing)""#,
        r#""varied""#,
        r#""n""#,
        r#"(on ? "hint" : "bad")"#,
        "on",
    ] {
        let errors = errors(value);
        if !errors
            .iter()
            .any(|e| e.id == "lower-attr-value" && e.message.contains("`::placeholder font-size`"))
        {
            failures.push((value, errors));
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}

#[test]
fn hint_styles_check_conditions_and_allow_an_absent_class() {
    let dir = crate::folder::Folder::new();
    let path = dir.join("app.contract");
    std::fs::write(dir.join("app.forma"), "forma t\n\ntheme\n  hint = 14px\n").unwrap();
    let style = |value: &str| format!("style Hint\n  ::placeholder\n    font-size={value}\n");
    for body in ["input class=Hint", "input class=(on ? Hint : none)"] {
        let errors = web_errors(&path, app(&style(r#""hint""#), body));
        assert!(errors.is_empty(), "{body}: {errors:?}");
    }
    let errors = web_errors(
        &path,
        app(
            &style("14"),
            "input class=Hint\n  ::placeholder\n    font-size=(on ? 12 : none)",
        ),
    );
    assert!(
        errors.iter().any(|e| e.id == "lower-attr-value"),
        "{errors:?}"
    );
    let errors = web_errors(&path, app(&style(r#""space.md""#), "input"));
    assert!(
        errors
            .iter()
            .any(|e| e.id == "lower-attr-value" && e.message.contains("platforms")),
        "{errors:?}"
    );
    let errors = web_errors(&path, app(&style("(123 ? 14 : 16)"), "input"));
    assert!(
        errors.iter().any(|e| e.id == "contract-style-literal"),
        "{errors:?}"
    );
}

#[test]
fn an_unused_hint_style_still_checks_its_target_and_size() {
    let style = |value: &str| format!("style Hint\n  ::placeholder\n    font-size={value}\n");
    let dir = crate::folder::Folder::new();
    let errors = web_errors(&dir.join("app.contract"), app(&style(r#""bad""#), "input"));
    assert!(
        errors.iter().any(|e| e.id == "lower-attr-value"),
        "{errors:?}"
    );
    let error = contract::compile(&app(&style("16"), "input")).unwrap_err();
    assert!(error.message.contains("requires the web"), "{error:?}");
}

#[test]
fn a_colour_picker_has_no_hint_to_resize() {
    let dir = crate::folder::Folder::new();
    let body = "input type=\"color\"\n  ::placeholder\n    font-size=16";
    let errors = web_errors(&dir.join("app.contract"), app("", body));
    assert!(
        errors
            .iter()
            .any(|e| e.id == "lower-attr-tag" && e.message.contains("text field")),
        "{errors:?}"
    );
}

#[test]
fn localized_placeholder_alternatives() {
    let dir = crate::folder::Folder::new();
    dir.write("strings/en.json", r#"{"long":"Find books","short":"Find"}"#);
    dir.write(
        "strings/de.json",
        r#"{"long":"Nach\r\nTitel\noder\rAutor suchen","short":"Suchen"}"#,
    );
    dir.write("strings/fr.json", r#"{"long":"Par\ntitre","short":""}"#);
    dir.write("strings/it.json", r#"{"long":"","short":""}"#);
    let source = r#"fn replaceAll(value: string) -> string = value
component App:
  action french:
    setLocale("fr")
  action italian:
    setLocale("it")
  action german:
    setLocale("de")
  action english:
    setLocale("en")
  view:
    column:
      Search(name="Catalog", longHint=t("long"), shortHint=t("short"))
      input aria-label="Books" placeholder=[t("long"), t("short")] testId="direct"
      button "French" press=french testId="fr"
      button "Italian" press=italian testId="it"
      button "Deutsch" press=german testId="de"
      button "English" press=english testId="en"
component Search(name: string, longHint: string, shortHint: string):
  view:
    input type="search" aria-label=name placeholder=[longHint, shortHint] testId="query"
"#;
    let path = dir.write("app.contract", source);
    for host in ["ios", "macos", "android", "linux", "windows"] {
        let contract::PortCompiled::Ordinary(plan, _) =
            contract::compile_path_ported_for_target(&path, host).unwrap()
        else {
            panic!()
        };
        let mut r = Runner::boot(
            plan,
            NoData,
            Kernel::with_monospace(),
            Default::default(),
            "/",
        )
        .unwrap();
        let fallback = matches!(host, "linux" | "windows");
        let field = id(&r, "query");
        for (language, fitted, last) in [
            ("en", "Find books\nFind", "Find"),
            ("de", "Nach Titel oder Autor suchen\nSuchen", "Suchen"),
            ("fr", "Par titre\n", "Par titre"),
            ("it", "\n", ""),
            ("en", "Find books\nFind", "Find"),
        ] {
            let expected = if fallback { last } else { fitted };
            r.dispatch(id(&r, language), Event::Press).unwrap();
            assert_eq!(field, id(&r, "query"));
            for node in [field, id(&r, "direct")] {
                let props = r.kernel().node(node).unwrap().props;
                assert_eq!(props.str(PropId::Placeholder), Some(expected));
            }
        }
    }
}
