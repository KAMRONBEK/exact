use super::*;
use crate::style::{theme_batch, ACCENT_SCANS, THEME_BUILDS};
use exact_core::layout_seam::Constraints;
use exact_kernel_style::style::theme;

fn plan(ink: &str) -> Plan {
    let source = r##"theme
  brand="#124578"
component App:
  state selected = false
  view:
    column background-color="brand" align-items="center":
      text "A" color=(selected ? "brand" : "#333333")
      text "B" background-color="#eee" color=(selected ? "#555555" : "brand")
"##;
    contract::compile(&source.replace("#124578", ink)).unwrap()
}

#[test]
fn writing_mode_opens_in_shared_apple_windows() {
    let p = contract::compile(
        r#"component App:
  view:
    text "今日" writing-mode="vertical-rl"
"#,
    )
    .unwrap();
    for images in [false, true] {
        let mac = apple_window(true, images);
        mac.admit_appkit(&p).unwrap();
        exact_core_plan::Admitted::<true, { u32::MAX }>::new(&p, mac).unwrap();
        assert!(mac.native.unwrap().vertical_text);
        let ios = apple_window(false, images);
        exact_core_plan::Admitted::<true, { u32::MAX }>::new(&p, ios).unwrap();
        assert!(ios.native.unwrap().vertical_text);
    }
}

#[test]
fn admission_builds_the_theme_once_and_releases_it_between_plans() {
    for (ink, packed) in [("#124578", 0x124578ff), ("#924701", 0x924701ff)] {
        let p = plan(ink);
        for links in [
            dynamic(StyleColumn::Ios),
            development(&p, StyleColumn::Ios, false),
        ] {
            THEME_BUILDS.set(0);
            let admitted = exact_core_plan::Admitted::<true, { u32::MAX }>::new(&p, links).unwrap();
            assert_eq!(THEME_BUILDS.get(), 1);
            assert!(!theme::bound());
            THEME_BUILDS.set(0);
            let session = admitted
                .boot(1, Constraints::new(320 * 64, 640 * 64), "/", 0.)
                .unwrap();
            let scene = session.reader();
            assert_eq!(scene.node_at(2).unwrap().layout.unwrap().color, packed);
            assert_eq!(THEME_BUILDS.get(), 1);
            assert!(!theme::bound());
        }
    }
    let plain =
        contract::compile("component App\n  view\n    text \"A\" color=\"#111111\"\n").unwrap();
    THEME_BUILDS.set(0);
    dynamic(StyleColumn::Ios).admit(&plain).unwrap();
    assert_eq!(THEME_BUILDS.get(), 0);
    let themed = plan("#124578");
    for check in [
        (|p| crate::emit_appkit(p, false, false, true, false).map(drop))
            as fn(&Plan) -> Result<(), String>,
        |p| crate::emit_uikit(p, false, false, true, false).map(drop),
        |p| crate::admit_appkit(p, false, true, false),
        |p| {
            assert!(!crate::plan_paints_accent(p));
            Ok(())
        },
    ] {
        THEME_BUILDS.set(0);
        check(&themed).unwrap();
        assert_eq!(THEME_BUILDS.get(), 1);
    }
}

#[test]
fn a_link_pass_looks_for_an_accent_scope_once() {
    for scope in ["", " accent-color=\"#ff0000\""] {
        let mut source = format!("component App:\n  view:\n    column{scope}:\n");
        for i in 0..16 {
            source += &format!("      text \"{i}\" color=\"AccentColor\"\n");
        }
        let p = contract::compile(&source).unwrap();
        ACCENT_SCANS.set(0);
        crate::emit_uikit(&p, false, false, true, false).unwrap();
        assert_eq!(ACCENT_SCANS.get(), 1, "{scope}");
    }
}

#[test]
fn nested_parses_see_their_own_colours_and_restore_the_enclosing_table() {
    let (a, b) = (plan("#112233"), plan("#334455"));
    let read = |p: &Plan| {
        let _scope = theme_batch::bind(p);
        theme::declared("brand").unwrap()
    };
    let _outer = theme::declarations([("brand", "#778899", false)]);
    THEME_BUILDS.set(0);
    theme_batch::run(&a, &mut || {
        assert_eq!(&*read(&a), "#112233ff");
        assert_eq!(&*read(&b), "#334455ff");
        theme_batch::run(&b, &mut || assert_eq!(&*read(&b), "#334455ff"));
        assert_eq!(&*read(&a), "#112233ff");
        assert_eq!(&*theme::declared("brand").unwrap(), "#778899");
    });
    assert_eq!(THEME_BUILDS.get(), 3);
    assert_eq!(&*read(&a), "#112233ff");
    assert_eq!(THEME_BUILDS.get(), 4);
}

/// Compare every style metric and every scale name, including lengths inside calculations.
#[test]
fn development_reads_every_named_value_as_a_release_does() {
    use crate::{native::product_styles, AdmissionHost};
    use exact_kernel_style::generated::{MetricKind, METRICS};
    use exact_kernel_style::{style::scale, StyleId};
    use exact_plan::{builder::PlanBuilder, BindingKind, BindingsRow, Code, Value};

    let plan = PlanBuilder::new(0, 0).finish().unwrap();
    let names: Vec<_> = METRICS
        .iter()
        .filter(|metric| metric.kind == MetricKind::Style)
        .map(|metric| (format!("-exact-{}", metric.name), false))
        .chain(scale::names().map(|name| (name.to_owned(), true)))
        .chain(scale::names().map(|name| (format!("calc({name} + 1px)"), true)))
        .collect();
    for host in [AdmissionHost::UIKit, AdmissionHost::AppKit] {
        let mac = host == AdmissionHost::AppKit;
        let column = if mac {
            StyleColumn::Web
        } else {
            StyleColumn::Ios
        };
        let release = product_styles(false, true, host).styles.unwrap();
        let development = [
            ("archive", apple_development(mac, false)),
            ("archive with images", apple_development(mac, true)),
            ("shared host", apple_window(mac, false)),
            ("shared host with images", apple_window(mac, true)),
        ];
        let mut read = 0;
        for (name, written) in &names {
            for id in StyleId::ALL {
                let row = BindingsRow {
                    kind: BindingKind::Style,
                    id: id as u16,
                    expr: Code { offset: 0, len: 0 },
                    written: *written,
                };
                let value = Value::str(name);
                // `metric` reads a fixed value first, `parse` alone a chosen one.
                let of = |styles: &StyleUnit| {
                    let metric = styles.metric.unwrap();
                    let fixed = metric(&plan, &row, &value, column);
                    (fixed, (styles.parse)(&plan, &row, &value))
                };
                let (fixed, chosen) = of(release);
                if *name == "calc(space.xl + 1px)" && id == StyleId::Width {
                    assert_eq!(chosen, fixed);
                    let Some(Declaration::Set(width)) = chosen else {
                        panic!("missing calculated width");
                    };
                    assert_eq!(
                        width.length(0).unwrap(),
                        Some(if mac { 33 } else { 36 } * 64)
                    );
                }
                read += usize::from(fixed.is_some());
                // For authored scale names the general reader can also report an
                // invalid declaration, such as a length used as a flex direction.
                let chosen = chosen.or_else(|| fixed.clone()).or_else(|| {
                    if !row.written {
                        return None;
                    }
                    let text = style::in_column(&plan, &row, &value, column)?;
                    style::parse_with_roles(&plan, &row, &text, style::Roles::Accent { macos: mac })
                });
                for (kind, links) in &development {
                    let shown = of(links.styles.unwrap());
                    assert_eq!(shown.0, fixed, "mac={mac} {kind} fixed {name} {id:?}");
                    assert_eq!(shown.1, chosen, "mac={mac} {kind} chosen {name} {id:?}");
                }
            }
        }
        assert!(read > names.len(), "mac={mac} read {read} values");
    }
}

#[test]
fn conditional_class_keeps_mac_grouped_row_padding() {
    let plan = contract::compile(
        r#"style Tall
  height=68
component App
  state tall = false
  view
    list listStyle="inset-grouped"
      section
        row class=(tall ? Tall : none) testId="row"
          text "Title"
"#,
    )
    .unwrap();
    for links in [apple_window(true, false), apple_development(true, false)] {
        let session = exact_core_plan::Admitted::<true, { u32::MAX }>::new(&plan, links)
            .unwrap()
            .boot(1, Constraints::new(320 * 64, 640 * 64), "/", 0.)
            .unwrap();
        let row = session.target("row").unwrap();
        let padding = session.core().computed_style(row).unwrap().padding;
        for side in [0, 2] {
            assert_eq!(padding[side].length(0).unwrap(), Some(10 * 64));
        }
    }
}

#[test]
fn fixed_and_chosen_lengths_use_the_session_scale() {
    use crate::{native::product_styles, AdmissionHost, ANDROID_STYLES};
    use exact_core_plan::BindingKey;
    use exact_kernel_style::style::{
        cells,
        scale::{self, ScaleValue},
    };

    let hosts = [
        (
            "iOS release",
            product_styles(false, true, AdmissionHost::UIKit),
        ),
        ("iOS development", apple_development(false, false)),
        ("iOS shared host", apple_window(false, false)),
        (
            "macOS release",
            product_styles(false, true, AdmissionHost::AppKit),
        ),
        ("macOS development", apple_development(true, false)),
        ("macOS shared host", apple_window(true, false)),
        ("Android", ANDROID_STYLES),
        ("Linux", dynamic_window(StyleColumn::Neutral, true)),
        ("Windows", dynamic(StyleColumn::Neutral)),
        ("terminal", crate::terminal()),
    ];
    for name in scale::names() {
        for (word, extra) in [(name.to_string(), 0.), (format!("calc({name} + 1px)"), 1.)] {
            let attrs = |v: &str| format!("gap={v} padding={v} width={v} border-radius={v}");
            let fixed = attrs(&format!(r#""{word}""#));
            let chosen = attrs(&format!(r#"(wide ? "{word}" : "4px")"#));
            let source = format!(
                "component App\n  state wide = true\n  view\n    column {fixed}\n      column {chosen}\n"
            );
            let plan = contract::compile(&source).unwrap();
            for (host, links) in hosts {
                let styles = links.styles.unwrap();
                let column = links.style_column.unwrap_or(StyleColumn::Web);
                let base = match scale::of(name, column).unwrap() {
                    ScaleValue::Px(px) => px,
                    ScaleValue::Cells(n) => n * f64::from(cells::COLUMN),
                    ScaleValue::Full => scale::RADIUS_FULL,
                };
                let mut counts = [0; 2];
                for b in plan.bindings.iter().filter(|b| b.written) {
                    let Some(id) = b.style_id() else { continue };
                    let expected = (styles.parse)(&plan, &b, &Value::Number(base + extra))
                        .unwrap_or_else(|| panic!("{host} {id:?} {word} {base}"));
                    let actual = if let Some(value) = crate::literal_value(&plan, &b) {
                        counts[0] += 1;
                        styles.metric.unwrap()(&plan, &b, &value, column)
                    } else {
                        counts[1] += 1;
                        crate::native::product_forms(&plan, &b, links).and_then(|forms| {
                            forms
                                .into_iter()
                                .find(|(v, _)| v.as_str() == Some(&word))
                                .map(|(_, d)| d)
                        })
                    };
                    assert_eq!(actual, Some(expected), "{host} {id:?} {word}");
                }
                assert_eq!(counts, [11, 11]);
            }
        }
    }
}

#[test]
fn terminal_viewport_refuses_screen_orientation() {
    for (field, ty) in [
        ("orientationType", "string"),
        ("orientationAngle", "number"),
        ("width", "number"),
    ] {
        let source = format!(
            "type Screen = {{ {field}: {ty} }}\ncomponent App:\n  resource screen = exactViewport() as shape Screen\n  view:\n    text `${{screen.{field}}}`\n"
        );
        let plan = contract::compile(&source).unwrap();
        let missing = crate::terminal().admit(&plan).unwrap().missing;
        assert_eq!(
            missing.get("resources.viewport-orientation"),
            (field != "width").then_some(&1),
            "{field}: {missing:?}"
        );
    }
}
