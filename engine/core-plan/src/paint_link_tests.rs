use super::*;
use crate::{vocab::StyleId, BindingKey, DYNAMIC};

#[test]
fn linking_root_corners_leaves_unmounted_paint_cold() {
    use exact_plan::builder::PlanBuilder;

    for (length, relative) in [("1rem", true), ("8px", false)] {
        let mut builder = PlanBuilder::new(1, 1);
        builder.theme_token("radius", "", length, 1, &[]);
        let corner = BindingsRow {
            kind: BindingKind::Style,
            id: StyleId::BorderRadiusTopLeft as u16,
            expr: builder.constant(&Value::str("radius")),
            written: true,
        };
        for i in 0..512 {
            builder.node(0, None, None, i, &[corner], &[], None);
        }
        let plan = builder.finish().unwrap();
        let unit = DYNAMIC.styles.unwrap();
        let rows =
            prepare::<true, true, { crate::ROOT_FONT }>(&plan, unit.parse, None, None).unwrap();
        let mut core = CoreSession::new(1);
        let work = crate::state::work_tests::allocation_work(|| {
            if let Some(link) = rows.link_body {
                link(&rows, &plan, &mut core, &[]);
            }
        });
        eprintln!("{length} root paint link (allocations, bytes) {work:?}");
        assert!(
            work.0 < 64,
            "{length} root paint link allocated {} times",
            work.0
        );
        assert_eq!(rows.link_body.is_some(), relative);
        assert_eq!(rows.reads_body(&plan, 511), relative);
        assert!(rows.cache.borrow().pages.is_empty());
        assert_eq!(rows.ops.len.get(), 0);
        rows.warm(&plan, &[NodesId(511)]);
        assert_eq!(rows.reads_body(&plan, 511), relative);
    }
}

fn plan(source: &str) -> Plan {
    Plan::decode(&contract::compile(source).unwrap().encode()).unwrap()
}

#[test]
fn optional_colour_scheme_links_only_the_closed_pair() {
    let source = r#"component App:
  state ink: string? = none
  view:
    text "Open" color-scheme=(match ink { case some(value) => none, case none => "dark" })
"#;
    let p = plan(source);
    let emit = |p: &Plan| exact_core_link::emit_uikit(p, false, false, true, true);
    let links = emit(&p).unwrap();
    let binding = p
        .bindings
        .iter()
        .find(|b| b.is_style(StyleId::ColorScheme))
        .unwrap();
    let selected = bound_with::<OPTIONAL_SCHEME>();
    let binds = |unit: &PaintUnit| {
        unit.bind.unwrap()(&p, &binding, DYNAMIC.styles.unwrap().parse, None).is_some()
    };
    assert!(links.contains(&format!("paint::bound_with::<{OPTIONAL_SCHEME}>()")));
    assert!(binds(&selected));
    assert!(!binds(&BOUND));
    let reversed = plan(&source.replace(
        r#"some(value) => none, case none => "dark""#,
        r#"some(value) => "dark", case none => none"#,
    ));
    emit(&reversed).unwrap();
    for token in ["dark", "ink"] {
        let themed = plan(&format!("theme:\n  {token} = \"#112233\"\n\n{source}"));
        emit(&themed).unwrap();
    }
    let open = plan(&source.replace("=> none", "=> value"));
    assert!(emit(&open).unwrap_err().contains("color-scheme"));
}

#[test]
fn optional_colour_scheme_follows_ink_on_static_and_regional_nodes() {
    use crate::{boot_selected, StyleColumn, StyleUnit};
    use exact_core::layout_seam::Constraints;
    use Declaration::{Clear, Paint};
    let source = r##"theme:
  dark = "#112233"
  light = "#eeeeee"

component App:
  state ink: string? = some("brand")
  state visible = true
  action toggle:
    ink = match ink { case some(_) => none, case none => some("brand") }
  view:
    column:
      text "Static" testId="static" color-scheme=(match ink { case some(_) => none, case none => "dark" })
      if visible:
        text "Regional" testId="regional" color-scheme=(match ink { case none => "light", case some(_) => none })
"##;
    let p = plan(source);
    let mut links = DYNAMIC.in_column(StyleColumn::Ios);
    links.styles = Some(
        &const {
            StyleUnit {
                paint: Some(&bound_with::<OPTIONAL_SCHEME>()),
                parse: |_, _, v| match v {
                    Value::Option(None) => Some(Clear),
                    s if s.as_str() == Some("dark") => Some(Paint(PaintOp::color_scheme(2))),
                    s if s.as_str() == Some("light") => Some(Paint(PaintOp::color_scheme(1))),
                    _ => None,
                },
                ..crate::SCALAR_STYLES
            }
        },
    );
    let bounds = Constraints::new(320 * 64, 640 * 64);
    let mut session = boot_selected(&p, 1, bounds, "/", 0., links).unwrap();
    for turn in 0..=2 {
        if turn != 0 {
            session.action(exact_plan::ActionsId(0), &[]).unwrap();
        }
        for (name, dark) in [("static", true), ("regional", false)] {
            let id = session.target(name).unwrap();
            let site = session.node_site(id).unwrap();
            assert_eq!(p.node(site).arm.is_some(), name == "regional");
            let row = session.reader().get(id).unwrap();
            let paint = session.style_reader().paint(site.0, &row, [0.; 2]).unwrap();
            assert_eq!(
                paint.colour_scope().map(|s| s.dark),
                (turn == 1).then_some(Some(dark)),
                "{name} on turn {turn}"
            );
        }
    }
}

#[test]
fn optional_colour_scheme_follows_a_derive() {
    let source = r#"component App:
  state ink: string? = none
  derive scheme = match ink { case some(_) => "light", case none => "dark" }
  view:
    column:
      text "Derived" color-scheme=scheme
      text "Inline" color-scheme=(match ink { case some(_) => none, case none => "dark" })
"#;
    let mut p = contract::compile(source).unwrap();
    // Only a style binding can mix a literal with a clear in Contract.
    // Share that expression through a derive in the encoded plan.
    let mut schemes = p
        .bindings
        .iter()
        .filter(|b| b.is_style(StyleId::ColorScheme));
    let derived = schemes.next().unwrap();
    assert_eq!(
        crate::direct(&p.code_at(derived.expr), exact_plan::Opcode::LoadDerive),
        Some(0)
    );
    p.derives[0].body = schemes.next().unwrap().expr;
    let p = Plan::decode(&p.encode()).unwrap();
    exact_core_link::emit_uikit(&p, false, false, true, true).unwrap();
}

#[test]
fn literal_paint_uses_the_linked_oklch_token_name() {
    let p = plan(
        r#"theme:
  divider="light-dark(oklch(1 0 0), oklch(0 0 0))"
component App:
  view:
    view background-color="divider"
"#,
    );
    const PAIR: [u32; 2] = [0xffffffff, 0x000000ff];
    let parse: StyleLink = |_, b, v| {
        (b.is_style(StyleId::BackgroundColor) && v.as_str() == Some("divider"))
            .then(|| Declaration::Paint(PaintOp::background(PAIR)))
    };
    let rows = prepare::<true, true, 0>(&p, parse, None, None).unwrap();
    rows.ensure(&p, 0);
    assert!(matches!(rows.ops.get(0), Some(Op::Scalar(op)) if op.value == PAIR));
}

#[test]
fn literal_paint_prefers_the_replacement_hex_over_the_linked_name() {
    let p = plan(
        r##"theme:
  ink="#ff0000"
component App:
  view:
    view background-color="ink"
"##,
    );
    let parse: StyleLink = |_, _, v| {
        let colour = match v.as_str()? {
            "#ff0000ff" => 0xff0000ff,
            "ink" => 0x112233ff,
            _ => return None,
        };
        Some(Declaration::Paint(PaintOp::background([colour; 2])))
    };
    let rows = prepare::<true, true, 0>(&p, parse, None, None).unwrap();
    rows.ensure(&p, 0);
    assert!(matches!(rows.ops.get(0), Some(Op::Scalar(op)) if op.value == [0xff0000ff; 2]));
}

#[test]
fn replacement_placeholder_must_have_a_link_for_its_new_colour() {
    let mut p = plan(
        r##"theme:
  ink="#112233"
component App:
  view:
    input aria-label="Name":
      ::placeholder:
        color="ink"
"##,
    );
    const LINKS: crate::Links = crate::Links {
        styles: Some(&crate::StyleUnit {
            parse: |_, _, v| match v.as_str()? {
                "ink" | "#112233ff" => Some(Declaration::PlaceholderColour([0x112233ff; 2])),
                _ => None,
            },
            ..*DYNAMIC.styles.unwrap()
        }),
        ..DYNAMIC
    };
    let admitted = |p: &Plan| LINKS.admit_appkit(p).unwrap().missing;
    assert!(admitted(&p).is_empty());
    p.theme[0].value = exact_plan::StrId(p.strings.len() as u32);
    p.strings.push("#ff0000");
    assert_eq!(admitted(&p).get("value.style.placeholder_color"), Some(&1));
}
