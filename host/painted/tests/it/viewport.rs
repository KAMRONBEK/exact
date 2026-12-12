use exact_runner::{DataError, Value};

// @ref LLP 1039 §5 — native layout and the resource share one viewport.
#[test]
fn viewport_resize_reanswers_before_native_layout() {
    struct FactsOnly;
    impl exact_runner::DataSource for FactsOnly {
        fn query(&mut self, name: &str, _: &[Value]) -> Result<Value, DataError> {
            panic!("host fact reached {name}")
        }
    }
    let plan = contract::bake(
        contract::compile(include_str!(
            "../../../../contract/corpus/viewport.contract"
        ))
        .unwrap(),
        FactsOnly,
    )
    .unwrap();
    let (mut host, _) = exact_painted::Host::boot(
        &plan.encode(),
        FactsOnly,
        Box::new(exact_kernel::MonospaceMeasurer::default()),
        1280.0,
        900.0,
    )
    .unwrap();
    assert_eq!(host.runner().kernel().epoch(), 1);
    assert!(!host.runner().kernel().find_by_test_id("wide").is_empty());
    host.resize(390.0, 844.0);
    assert_eq!(host.runner().kernel().epoch(), 2);
    assert!(!host.runner().kernel().find_by_test_id("narrow").is_empty());
    assert_eq!(
        host.runner().viewport(),
        exact_runner::Viewport::sized(390.0, 844.0)
    );
    host.resize(390.0, 844.0);
    assert_eq!(host.runner().kernel().epoch(), 2);
    host.resize(f32::NAN, 0.0);
    assert_eq!(host.runner().viewport().width, 390.0);
    host.resize(1280.0, 900.0);
    assert_eq!(host.runner().kernel().epoch(), 3);
}

#[test]
fn resolved_language_switches_native_paragraph_direction() {
    struct NoData;
    impl exact_runner::DataSource for NoData {
        fn query(&mut self, name: &str, _: &[Value]) -> Result<Value, DataError> {
            panic!("unexpected source {name}")
        }
    }
    let mut plan = contract::compile("component App\n  state language = \"en\"\n  view\n    column width=300\n      text \"123\" testId=\"text\"\n").unwrap();
    plan.locale = Some(exact_plan::SlotsId(0));
    // No format data: the formatters print en-US (LLP 1054.000.003 D6).
    let format = exact_plan::StrId(plan.strings.len() as u32);
    plan.strings.push("");
    for rtl in [false, true] {
        let name = exact_plan::StrId(plan.strings.len() as u32);
        plan.strings.push(if rtl { "ar" } else { "en" });
        plan.locales.push(exact_plan::LocalesRow {
            name,
            rtl,
            format,
            texts: Default::default(),
        });
    }
    let plan = contract::bake(plan, NoData).unwrap();
    let (mut host, _) = exact_painted::Host::boot(
        &plan.encode(),
        NoData,
        Box::new(exact_kernel::MonospaceMeasurer::default()),
        400.0,
        300.0,
    )
    .unwrap();
    for (locale, lang, direction) in [
        ("ar-EG", "ar", exact_kernel::Direction::Rtl),
        ("de", "en", exact_kernel::Direction::Ltr),
    ] {
        assert!(host
            .set_place(&exact_runner::time::Place {
                locale: locale.into(),
                ..Default::default()
            })
            .is_none());
        assert_eq!(host.runner().resolved_locale(), lang);
        let kernel = host.runner().kernel();
        let node = kernel
            .node_by_key(kernel.find_by_test_id("text")[0])
            .unwrap();
        assert_eq!(
            node.computed_style(exact_kernel::StyleMask::INHERITED)
                .direction,
            direction
        );
    }
}

/// A route a bar covers at its bottom scrolls its last child clear of the
/// bar: its extent's end padding is the engine's, the cover included (LLP
/// 1075.003 §3.5), though the CSS padding published leaves the cover out.
/// End padding follows in-flow content alone (CSS Overflow 3 §2.2), so an
/// absolutely positioned child ends the extent at its own edge. Under a
/// scaled child the painter sums the extent itself, the padding included.
#[test]
fn a_covered_scrollers_extent_keeps_the_cover() {
    use exact_kernel::{HostCover, Kernel, NodeType, Offer, Op, StyleId, StyleProps, StyleValue};
    let style = |rows: &[(StyleId, StyleValue)]| {
        let mut s = StyleProps::default();
        for (id, value) in rows {
            s.set_dynamic(*id, value).unwrap();
        }
        Box::new(s)
    };
    let extent = |position: &str, top: f64, height: f64, scale: f64| {
        let mut kernel = Kernel::with_monospace();
        let ops = vec![
            Op::CreateView {
                id: 1,
                node_type: NodeType::View,
            },
            Op::SetStyle {
                id: 1,
                patch: style(&[
                    (StyleId::Width, StyleValue::Number(400.0)),
                    (StyleId::Height, StyleValue::Number(300.0)),
                    (StyleId::OverflowY, StyleValue::Text("auto".into())),
                    (StyleId::BoxSizing, StyleValue::Text("border-box".into())),
                ]),
            },
            Op::CreateView {
                id: 2,
                node_type: NodeType::View,
            },
            Op::SetStyle {
                id: 2,
                patch: style(&[
                    (StyleId::PositionType, StyleValue::Text(position.into())),
                    (StyleId::Top, StyleValue::Number(top)),
                    (StyleId::Width, StyleValue::Number(100.0)),
                    (StyleId::Height, StyleValue::Number(height)),
                    (StyleId::Scale, StyleValue::Number(scale)),
                ]),
            },
            Op::SetChildren {
                id: 1,
                children: vec![2],
            },
            Op::AttachRoot { id: 1 },
        ];
        kernel.apply(0, 1, &ops).unwrap();
        kernel
            .set_host_cover(1, Some(HostCover::Edges([0.0, 0.0, 80.0, 0.0])))
            .unwrap();
        kernel
            .compute_layout(1, Offer::definite(400.0, 300.0))
            .unwrap();
        let node = kernel.node(1).unwrap();
        assert_eq!(kernel.resolved_padding(node.key).unwrap().3, 0.0);
        exact_painted::paint::content_size(&node, &kernel).1
    };
    // On desktop painted hosts an out-of-flow scaled child contributes its
    // post-transform edge (400 + 75 = 475, matching Chromium) without the 80px cover.
    let abs_scaled = if cfg!(target_os = "android") {
        500.0
    } else {
        475.0
    };
    for (scale, abs_expected) in [(1.0, 500.0), (0.5, abs_scaled)] {
        let in_flow = extent("relative", 0.0, 500.0, scale);
        assert_eq!(in_flow, 580.0, "in flow, scale {scale}");
        let absolute = extent("absolute", 400.0, 100.0, scale);
        assert_eq!(absolute, abs_expected, "absolute, scale {scale}");
    }
}

#[test]
fn route_bottom_toolbar_uses_ordinary_row_layout() {
    let frames = |placement, size| {
        let source = format!("component App\n  view\n    main navigationKey=\"home\"\n      column navigationKey=\"home\" width=300 height=400\n        scroll {size} testId=\"body\"\n          box height=800\n        row role=\"toolbar\" {placement} height=48 testId=\"tools\"\n          spacer\n          button \"Add\"\n");
        let plan = contract::compile(&source).unwrap();
        let (host, error) = exact_painted::Host::boot(
            &plan.encode(),
            (),
            Box::new(exact_kernel::MonospaceMeasurer::default()),
            300.,
            400.,
        )
        .unwrap();
        assert!(error.is_none(), "{error:?}");
        ["body", "tools"].map(|name| {
            host.kernel()
                .node_by_key(host.kernel().find_by_test_id(name)[0])
                .unwrap()
                .frame
        })
    };
    for (size, height) in [("flex=1 min-height=0", 352.), ("height=90", 90.)] {
        let placed = frames("toolbarPlacement=\"bottom\"", size);
        assert_eq!(placed, frames("", size));
        assert_eq!(
            (placed[0].height, placed[1].y, placed[1].height),
            (height, height, 48.)
        );
    }
}
