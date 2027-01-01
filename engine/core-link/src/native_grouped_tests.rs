//! What a product links for the counts, badges and footers of grouped lists.
use super::*;

#[test]
fn grouped_link_live_time_is_not_a_count() {
    let source = r#"component Inbox:
  view:
    list listStyle="inset-grouped":
      section:
        link href="/inbox":
          text "Inbox"
          time datetime=120000 format="relative"
"#;
    let plan = contract::compile(source).unwrap();
    for host in [AdmissionHost::UIKit, AdmissionHost::AppKit] {
        let policies = exact_core_plan::presentation::resolve_for(&plan, None, host);
        assert!(
            policies
                .iter()
                .all(|(_, row)| row.grouped_edges & (1 << 11) == 0),
            "{policies:?}"
        );
    }
}

#[test]
fn grouped_link_count_marks_only_the_accessory_on_apple_hosts() {
    let source = r#"use Count from "exact:content"
component Inbox:
  state unread = 128
  view:
    list listStyle="inset-grouped":
      section:
        link href="/inbox":
          text "Inbox" font-variant-numeric="tabular-nums"
          Count(value=unread)
"#;
    let plan = contract::compile_path_source(std::path::Path::new("app.contract"), source).unwrap();
    for host in [AdmissionHost::UIKit, AdmissionHost::AppKit] {
        let policies = exact_core_plan::presentation::resolve_for(&plan, None, host);
        let counts = policies
            .iter()
            .filter(|(_, row)| row.grouped_edges == 1 << 11);
        assert_eq!(counts.count(), 1, "{policies:?}");
        let target = NativeTarget {
            host,
            scene_admission: Some(true),
        };
        emit_for(&plan, false, true, false, Some(target), true, false).unwrap();
    }
}

#[test]
fn grouped_link_badges_resolve_default_and_supplied_fills() {
    use exact_kernel_style::style::roles;
    use AdmissionHost::{AndroidCanvas, AndroidHybrid, AppKit, UIKit};

    let source = r#"use Badge from "exact:content"

component Inbox:
  view:
    list listStyle="inset-grouped":
      section:
        link href="/inbox":
          text "Inbox" flex=1 min-width=0
          Badge(label="128", tint=none)
          image "symbol:forward-chevron"
        link href="/sent":
          text "Sent" flex=1 min-width=0
          Badge(label="0", tint=some("-exact-system-green"))
          image "symbol:forward-chevron"
"#;
    let plan = contract::compile_path_source(std::path::Path::new("app.contract"), source).unwrap();
    let mut missing = Vec::new();
    for (label, host) in [
        ("iOS", UIKit),
        ("macOS", AppKit),
        ("Android", AndroidCanvas),
        ("hybrid", AndroidHybrid),
    ] {
        let apple = matches!(host, UIKit | AppKit);
        let target = NativeTarget {
            host,
            scene_admission: apple.then_some(true),
        };
        let (links, _) = emit_for(&plan, false, true, false, Some(target), apple, false).unwrap();
        // Orange occurs only in the test for a light fill.
        assert!(!links.contains("-exact-system-orange"));
        for name in ["-exact-tertiary-fill", "-exact-system-green"] {
            let id = roles::role(name).unwrap();
            let op = if host == UIKit {
                let role = roles::role_of(id).unwrap();
                format!("background({:?})", [role.light, role.dark])
            } else {
                format!(
                    "role(exact_core_plan::paint::PaintField::Background, {})",
                    id + 1
                )
            };
            let arm =
                format!("Some({name:?}) => Some(Paint(exact_core_plan::paint::PaintOp::{op}))");
            if !links.contains(&arm) {
                missing.push((label, name));
            }
        }
    }
    assert!(missing.is_empty(), "{missing:?}");
}

#[test]
fn grouped_footer_records_its_named_font_reader() {
    let plan = contract::compile(
        r#"component App:
  view:
    list listStyle="inset-grouped":
      section:
        row:
          text "Amount"
        footer:
          text "Card"
"#,
    )
    .unwrap();
    let mut named = false;
    each_uikit_style(&plan, &mut |id, key, _| {
        if key == "named font" {
            let value = exact_core_plan::literal_value(&plan, &plan.binding(id)).unwrap();
            named |= value.as_str() == Some("-exact-grouped-footer-font");
        }
    })
    .unwrap();
    assert!(named);
}

#[test]
fn appkit_update_literal_includes_grouped_ink() {
    use exact_plan::{builder::PlanBuilder, BindingKind, Code};
    let plan = PlanBuilder::new(0, 0).finish().unwrap();
    let row = BindingsRow {
        kind: BindingKind::Style,
        id: StyleId::TextColor as u16,
        expr: Code { offset: 0, len: 0 },
        written: false,
    };
    let value = exact_plan::Value::str("-exact-grouped-symbol-tint");
    let ink = crate::style::appkit_metric(&plan, &row, &value, StyleColumn::Web).unwrap();
    assert!(exact_core_plan::update_lengths::parse(&plan, &row, &value).is_none());
    assert!(update_literal(AdmissionHost::AppKit)(&plan, &row, &value) == Some(ink));
}
