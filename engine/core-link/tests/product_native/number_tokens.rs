use exact_core::layout_seam::{Constraints, SessionInputs};
use exact_core_plan::{theme_fixed_value, AdmissionHost, StyleColumn};
use exact_kernel_style::{
    style::theme::{admits, Kind},
    StyleId,
};
use exact_plan::{Plan, Value};

const NUMBER: u8 = 2;

fn compile(name: &str, source: &str, theme: &str) -> Plan {
    let name = format!("exact-number-{name}-{}", std::process::id());
    let dir = std::env::temp_dir().join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let design = format!("forma sample\n\ntheme\n{theme}");
    std::fs::write(dir.join("app.forma"), design).unwrap();
    let plan = contract::compile_path_source(&dir.join("app.contract"), source).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    plan
}

/// Give a compiled plan's only token a value the compiler refuses on its row.
fn retype(plan: &Plan, value: &str, kind: u8, slices: &[&str]) -> Plan {
    let mut plan = plan.clone();
    plan.theme.clear();
    let mut builder = exact_plan::builder::PlanBuilder::from_plan(plan);
    builder.theme_token("sample.token", "", value, kind, slices);
    builder.finish().unwrap()
}

#[test]
fn native_hosts_admit_a_number_token_only_where_the_row_takes_a_number() {
    use AdmissionHost::{AndroidCanvas, AppKit, Gtk, UIKit};
    let links = exact_core_link::dynamic(StyleColumn::Web);
    let source = |style: &str| {
        format!(
            r#"component App:
  state raised = true
  action toggle:
    raised = !raised
  view:
    view {style}
"#
        )
    };
    for host in [UIKit, AppKit, AndroidCanvas, Gtk] {
        let missing = |plan: &Plan| links.admit_on(host, plan, |_, _| {}).unwrap().missing;
        for (at, style) in [
            r#"opacity="sample.token""#,
            r#"flex-grow="sample.token""#,
            r#"opacity=(raised ? "sample.token" : 1)"#,
            r#"flex-grow=(raised ? "sample.token" : 1)"#,
        ]
        .into_iter()
        .enumerate()
        {
            let name = format!("admit-{at}");
            let plan = compile(&name, &source(style), "  sample.token = 0.6\n");
            let gaps = missing(&plan);
            assert!(gaps.is_empty(), "{style}: {gaps:?}");
            // A computed flex factor is read when it mounts, so admission takes any text.
            if !style.starts_with("flex-grow=(") {
                let length = missing(&retype(&plan, "12px", 1, &[]));
                assert!(!length.is_empty(), "{style}");
            }
            let varied = missing(&retype(&plan, "0.6", NUMBER, &["0.6", "0.9"]));
            assert_eq!(varied.get("theme.contextual"), Some(&1), "{style}");
        }
        // A bare number on a length row would be read as pixels.
        let padding = source(r#"padding-left="sample.token""#);
        let plan = compile("padding", &padding, "  sample.token = 12px\n");
        assert!(missing(&plan).is_empty());
        let gaps = missing(&retype(&plan, "16", NUMBER, &[]));
        assert_eq!(gaps.get("value.style.padding_left"), Some(&1), "{gaps:?}");
    }
}

#[test]
fn number_tokens_resolve_on_the_rows_the_kernel_gives_them() {
    let source = "component App:\n  view:\n    view opacity=\"sample.token\"\n";
    let plan = compile("rows", source, "  sample.token = 0.6\n");
    let mut rows = 0;
    for id in StyleId::ALL {
        let value = theme_fixed_value(&plan, id, "sample.token").unwrap();
        // Font weight reads the text too, and line height has a reader of its own.
        let number =
            admits(Kind::Number, id) && !matches!(id, StyleId::FontWeight | StyleId::LineHeight);
        let expected = if number {
            Value::Number(0.6)
        } else {
            Value::str("0.6")
        };
        assert_eq!(value, expected, "{id:?}");
        rows += usize::from(number);
    }
    assert_eq!(rows, 5);
}

#[test]
fn a_fixed_flex_factor_needs_no_generated_parser() {
    let source = "component App:\n  view:\n    view flex-grow=\"sample.token\"\n";
    let plan = compile("grow", source, "  sample.token = 3\n");
    let links = exact_core_link::emit(&plan).unwrap();
    assert!(!links.contains("sample.token"), "{links}");
}

#[test]
fn sessions_draw_number_tokens_as_their_literals() {
    let source = |dim: &str, share: &str| {
        format!(
            r#"component App:
  state raised = true
  action toggle:
    raised = !raised
  view:
    row width=300:
      view height=5 opacity={dim} flex-grow={share}
      view height=5 opacity=(raised ? {dim} : 1) flex-grow=(raised ? {share} : 1)
      if raised:
        view height=5 opacity={dim} flex-grow={share}
      for name in ["a", "b"] key=name:
        view height=5 opacity={dim} flex-grow={share}
"#
        )
    };
    let tokens = compile(
        "draw",
        &source("\"fade.dim\"", "\"share.wide\""),
        "  fade.dim = 0.6\n  share.wide = 3\n",
    );
    let literals = contract::compile(&source("0.6", "3")).unwrap();

    let read = |plan: &Plan, development: bool| {
        let links = if development {
            exact_core_link::development(plan, StyleColumn::Ios, false)
        } else {
            exact_core_link::dynamic(StyleColumn::Ios)
        };
        let column = exact_kernel_style::style::relative::column_index(StyleColumn::Ios);
        let inputs = SessionInputs::with_column(3, column).unwrap();
        let bounds = Constraints::new(300 * 64, 640 * 64);
        let mut session =
            exact_core_plan::boot_selected(plan, inputs, bounds, "/", 0., links).unwrap();
        [true, false].map(|raised| {
            let reader = session.reader();
            let nodes: Vec<_> = (1..if raised { 6 } else { 5 })
                .map(|at| {
                    let row = reader.node_at(at).unwrap();
                    let [_, _, width, height] = row.frame();
                    let site = session.core().declaration(row.id).unwrap_or(at);
                    let paint = session.style_reader().paint(site, &row, [width, height]);
                    (paint.and_then(|p| p.opacity), width)
                })
                .collect();
            session.action(exact_plan::ActionsId(0), &[]).unwrap();
            nodes
        })
    };
    let expected = read(&literals, false);
    assert_eq!(expected[0], vec![(Some(0.6), 60.); 5]);
    assert_eq!(expected[1][1].0, Some(1.));
    for development in [false, true] {
        assert_eq!(read(&tokens, development), expected, "{development}");
    }
}
