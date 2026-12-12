//! Whole-request fresh-kernel oracle tests covering all mutation surfaces (LLP 1208.000 D5.2).

use std::cell::Cell;
use std::rc::Rc;

use super::cost_probe::{children, n, style, t, text, view};
use super::dense_prep_tests::{
    button_ops, prop, text_input_ops, ButtonSchedule, DigestMeasurer, FreshOracle, Step,
};
use crate::layout::LayoutTree;
use crate::{
    AxisOffer, ButtonMeasure, ContentRegion, Frame, Kernel, NodeType, Offer, Op, PropId, PropValue,
    RegionInputs, StyleId, StyleMask,
};

#[test]
fn oracle_button_own_descendant_ancestor_inherited_type_off_and_same_batch_created_ancestor() {
    let offer = Offer::definite(500.0, 400.0);
    let mut o = FreshOracle::new(None);
    let mut ops = vec![view(1), view(2)];
    ops.extend(button_ops(3, 4, "Save"));
    ops.push(children(2, vec![3]));
    ops.push(children(1, vec![2]));
    ops.push(Op::AttachRoot { id: 1 });
    o.apply(ops);
    o.assert_matches_fresh(1, offer, "initial");

    // Own button style + buttonStyle + descendant text edit + display:none on direct face child.
    o.apply(vec![
        prop(3, PropId::ButtonStyle, "borderedProminent"),
        style(3, &[(StyleId::PaddingLeft, n(18.0))]),
        prop(4, PropId::Text, "Save changes"),
    ]);
    o.assert_matches_fresh(1, offer, "own+descendant");
    o.apply(vec![style(4, &[(StyleId::Display, t("none"))])]);
    o.assert_matches_fresh(1, offer, "face child display:none");
    o.apply(vec![Op::ClearStyle {
        id: 4,
        mask: StyleMask::of(StyleId::Display),
        written: false,
    }]);
    o.assert_matches_fresh(1, offer, "face child display restored");

    // Ancestor SemanticTag + ToolbarPlacement + Popover + menu role.
    o.apply(vec![
        prop(2, PropId::SemanticTag, "header"),
        prop(2, PropId::ToolbarPlacement, "navigation"),
    ]);
    o.assert_matches_fresh(1, offer, "ancestor header+toolbar");

    o.apply(vec![
        Op::ClearProp {
            id: 2,
            prop: PropId::SemanticTag,
        },
        Op::ClearProp {
            id: 2,
            prop: PropId::ToolbarPlacement,
        },
        prop(2, PropId::Popover, "auto"),
        prop(2, PropId::AccessibilityRole, "menu"),
    ]);
    o.assert_matches_fresh(1, offer, "ancestor popover menu");

    // Inherited color + font-size written on ancestor propagate directly to button/text.
    o.apply(vec![style(
        2,
        &[
            (StyleId::TextColor, t("#dc2626")),
            (StyleId::FontSize, n(20.0)),
        ],
    )]);
    o.assert_matches_fresh(1, offer, "inherited color+font-size");

    // Same-batch created ancestor + SetChildren + post-SetChildren prop edit, then clear prop!
    o.apply(vec![
        view(20),
        children(20, vec![3]),
        children(2, vec![20]),
        prop(20, PropId::SemanticTag, "header"),
    ]);
    o.assert_matches_fresh(
        1,
        offer,
        "same-batch created ancestor post-SetChildren prop",
    );

    // Clearing that prop on the next batch must detect the AncestorFacts transition.
    o.apply(vec![Op::ClearProp {
        id: 20,
        prop: PropId::SemanticTag,
    }]);
    o.assert_matches_fresh(1, offer, "clear prop after same-batch created ancestor");

    // Changing button type off "button" must unregister and clear arena.button_bases.
    let btn_slot = o.kernel.arena().slot_of(3).unwrap();
    assert!(o.kernel.arena().button_bases.contains_key(&btn_slot));
    o.apply(vec![prop(3, PropId::Type, "checkbox")]);
    o.assert_matches_fresh(1, offer, "type off button clears button_bases");
    assert!(!o.kernel.arena().button_bases.contains_key(&btn_slot));

    // Round-trip "button" -> "checkbox" -> "button" before layout preserves percentage basis!
    o.apply(vec![
        prop(3, PropId::Type, "button"),
        style(3, &[(StyleId::PaddingLeft, t("10%"))]),
    ]);
    o.assert_matches_fresh(1, offer, "restored button with 10% padding");
    o.apply(vec![prop(3, PropId::Type, "checkbox")]);
    o.apply(vec![prop(3, PropId::Type, "button")]);
    o.assert_matches_fresh(1, offer, "button -> checkbox -> button before layout");
}

#[test]
fn oracle_control_child_full_subtree_suppression() {
    let offer = Offer::definite(500.0, 400.0);
    let mut o = FreshOracle::new(None);
    // Start with:
    // - View>Text badge (10>11)
    // - native TextInput (12)
    // - real paragraph Text (13, NO own Text prop!) with inline Text (15) + 16x16 inline Image (14)
    // - standalone Text (16) that will move beneath a Text child of Control 20
    // - measured native button C (17>18) with percentage padding that will move beneath Control 20
    let mut ops = vec![view(1), style(1, &[(StyleId::Width, n(400.0))]), view(10)];
    ops.extend(text(11, "99"));
    ops.push(children(10, vec![11]));
    ops.extend(text_input_ops(12, "hello"));
    ops.push(Op::CreateView {
        id: 13,
        node_type: NodeType::Text,
    });
    ops.extend(text(15, "inline "));
    ops.push(Op::CreateView {
        id: 14,
        node_type: NodeType::Image,
    });
    ops.push(style(
        14,
        &[(StyleId::Width, n(16.0)), (StyleId::Height, n(16.0))],
    ));
    ops.push(children(13, vec![15, 14]));
    ops.extend(text(16, "standalone text"));
    ops.extend(button_ops(17, 18, "NestedBtn"));
    ops.push(style(17, &[(StyleId::PaddingLeft, t("10%"))]));
    ops.extend(button_ops(20, 21, "Inbox"));
    ops.push(children(1, vec![10, 12, 13, 16, 17, 20]));
    ops.push(Op::AttachRoot { id: 1 });
    o.apply(ops);
    o.assert_matches_fresh(1, offer, "before moving into Control");
    assert!(o
        .kernel
        .arena()
        .field_content_rect(o.kernel.arena().slot_of(12).unwrap())
        .is_some());
    assert!(o.kernel.node(11).unwrap().frame.width > 0.0);
    assert_eq!(
        o.kernel.node(14).unwrap().frame.width,
        16.0,
        "paragraph 13 must exercise real inline image placement before move"
    );
    assert!(o
        .kernel
        .arena()
        .button_bases
        .contains_key(&o.kernel.arena().slot_of(17).unwrap()));

    // Move badge (10>11), TextInput (12), real inline-image paragraph (13>15,14), and button C (17)
    // inside Control 20, and move standalone Text (16) beneath Text child 21 of Control 20!
    o.apply(vec![
        children(21, vec![16]),
        children(20, vec![21, 10, 12, 13, 17]),
        children(1, vec![20]),
    ]);
    o.assert_matches_fresh(1, offer, "moved into Control");
    assert!(o
        .kernel
        .arena()
        .field_content_rect(o.kernel.arena().slot_of(12).unwrap())
        .is_none());
    assert_eq!(o.kernel.node(11).unwrap().frame, Frame::default());
    assert_eq!(o.kernel.node(14).unwrap().frame, Frame::default());
    assert_eq!(
        o.kernel
            .arena()
            .content(o.kernel.arena().slot_of(14).unwrap()),
        (0.0, 0.0)
    );
    assert_eq!(
        o.kernel
            .arena()
            .content(o.kernel.arena().slot_of(16).unwrap()),
        (0.0, 0.0)
    );
    assert!(!o
        .kernel
        .arena()
        .button_bases
        .contains_key(&o.kernel.arena().slot_of(17).unwrap()));

    // Also test setting paragraph 13's own Text prop while under Control + sparse sibling edit.
    o.apply(vec![
        prop(13, PropId::Text, "override"),
        view(30),
        style(30, &[(StyleId::Height, n(20.0))]),
        children(1, vec![20, 30]),
    ]);
    o.assert_matches_fresh(1, offer, "sparse pass + text prop under Control");

    // Move button C (17) back OUT of Control 20 into the same 400px block: must republish basis!
    o.apply(vec![
        children(20, vec![21, 10, 12, 13]),
        children(1, vec![20, 17, 30]),
    ]);
    o.assert_matches_fresh(1, offer, "button C moved back out of Control");
    assert!(o
        .kernel
        .arena()
        .button_bases
        .contains_key(&o.kernel.arena().slot_of(17).unwrap()));
}

#[test]
fn oracle_host_reports_symbols_choosers_margins_swipe_alert_and_insets() {
    let offer = Offer::definite(420.0, 600.0);
    let mut o = FreshOracle::new(None);
    let mut ops = vec![
        view(1),
        // 10: button with symbol image + text
        Op::CreateView {
            id: 10,
            node_type: NodeType::Control,
        },
        prop(10, PropId::Type, "button"),
        Op::CreateView {
            id: 11,
            node_type: NodeType::Image,
        },
        prop(11, PropId::ImageSource, "symbol:sf/star"),
        Op::CreateView {
            id: 12,
            node_type: NodeType::Text,
        },
        prop(12, PropId::Text, "Star"),
        children(10, vec![11, 12]),
        // 20: dialog/popover chooser containing button 21
        view(20),
        prop(20, PropId::Popover, "auto"),
    ];
    ops.extend(button_ops(21, 22, "Choose"));
    ops.push(children(20, vec![21]));
    // 30: list_rows container with swipe row 31 holding button 33 and trailing action 35
    ops.extend([
        view(30),
        prop(30, PropId::ListRows, true),
        view(31),
        prop(31, PropId::SwipeContent, "main"),
        view(32),
        prop(32, PropId::Id, "main"),
    ]);
    ops.extend(button_ops(33, 34, "RowBtn"));
    ops.extend(button_ops(35, 36, "Delete"));
    ops.push(children(32, vec![33]));
    ops.push(children(31, vec![32, 35]));
    ops.push(children(30, vec![31]));
    // 40: alertdialog with buttons 41 and 43
    ops.extend([
        view(40),
        prop(40, PropId::SemanticTag, "dialog"),
        prop(40, PropId::AccessibilityRole, "alertdialog"),
    ]);
    ops.extend(button_ops(41, 42, "Cancel"));
    ops.extend(button_ops(43, 44, "OK"));
    ops.push(children(40, vec![41, 43]));
    // 50: local-inset owner holding button 51 (reads safe-area inset) and 53 (unrelated)
    ops.push(view(50));
    ops.push(prop(50, PropId::NavigationKey, "sheet"));
    ops.extend(button_ops(51, 52, "InsetBtn"));
    ops.push(style(
        51,
        &[(StyleId::PaddingLeft, t("var(--exact-safe-area-inset-left)"))],
    ));
    ops.extend(button_ops(53, 54, "PlainBtn"));
    ops.push(children(50, vec![51, 53]));

    ops.push(children(1, vec![10, 20, 30, 40, 50]));
    ops.push(Op::AttachRoot { id: 1 });
    o.apply(ops);
    o.assert_matches_fresh(1, offer, "initial host reports tree");

    // 1. Symbol measurement + raster intrinsic size report.
    o.do_step(Step::SymbolSize(Some((18.0, 18.0))));
    o.apply(vec![style(11, &[(StyleId::FontSize, n(22.0))])]);
    o.assert_matches_fresh(1, offer, "measure_symbols");

    o.do_step(Step::Intrinsic(11, Some((24.0, 20.0))));
    o.assert_matches_fresh(1, offer, "set_intrinsic_size");

    // 2. replace_bar_symbols on image child inside button.
    o.do_step(Step::BarSymbols(vec![(11, 20.0)]));
    o.assert_matches_fresh(1, offer, "replace_bar_symbols");

    // 3. Popover chooser state via measure_dialog.
    o.do_step(Step::Dialog(20, true));
    o.assert_matches_fresh(1, offer, "popover chooser on");
    o.do_step(Step::Dialog(20, false));
    o.assert_matches_fresh(1, offer, "popover chooser off");

    // 4. set_list_margins + swipe child reorder.
    o.do_step(Step::ListMargins(30, Some([16.0, 16.0])));
    o.assert_matches_fresh(1, offer, "set_list_margins");
    o.apply(vec![children(31, vec![35, 32])]);
    o.assert_matches_fresh(1, offer, "swipe child reorder");

    // 5. Alert sibling AlertPart == "actions" added, toggled, and cleared.
    o.apply(vec![
        view(45),
        children(40, vec![41, 43, 45]),
        prop(45, PropId::AlertPart, "actions"),
    ]);
    o.assert_matches_fresh(1, offer, "alert sibling AlertPart added");
    o.apply(vec![Op::ClearProp {
        id: 45,
        prop: PropId::AlertPart,
    }]);
    o.assert_matches_fresh(1, offer, "alert sibling AlertPart cleared");

    // 6. set_session_band updates button 51 without breaking unrelated button 53.
    o.do_step(Step::SessionBand([8.0, 12.0, 8.0, 28.0]));
    o.assert_matches_fresh(1, offer, "set_session_band");

    // 7. Global context mutations: root font size, bold text, language, measure_revision.
    o.do_step(Step::RootFontSize(20.0));
    o.assert_matches_fresh(1, offer, "root_font_size");
    o.do_step(Step::BoldText(true));
    o.assert_matches_fresh(1, offer, "bold_text");
    o.do_step(Step::Language("de".into()));
    o.assert_matches_fresh(1, offer, "language");
    o.do_step(Step::BumpRevision);
    o.assert_matches_fresh(1, offer, "measure_revision");
}

#[test]
fn oracle_html_table_buttons_reparent_hide_wake_and_destroy() {
    let offer = Offer::definite(600.0, 400.0);
    let mut o = FreshOracle::new(None);
    let mut ops = vec![
        view(1),
        view(2),
        prop(2, PropId::SemanticTag, "table"),
        view(3),
        prop(3, PropId::SemanticTag, "tbody"),
        view(10),
        prop(10, PropId::SemanticTag, "tr"),
        view(11),
        prop(11, PropId::SemanticTag, "td"),
    ];
    ops.extend(button_ops(12, 13, "Alpha"));
    ops.push(children(11, vec![12]));
    ops.push(children(10, vec![11]));
    ops.extend([
        view(20),
        prop(20, PropId::SemanticTag, "tr"),
        view(21),
        prop(21, PropId::SemanticTag, "td"),
    ]);
    ops.extend(button_ops(22, 23, "Beta"));
    ops.push(children(21, vec![22]));
    ops.push(children(20, vec![21]));
    ops.push(children(3, vec![10, 20]));
    ops.push(children(2, vec![3]));
    ops.push(children(1, vec![2]));
    ops.push(Op::AttachRoot { id: 1 });
    o.apply(ops);
    o.assert_matches_fresh(1, offer, "table initial");

    // Hide <tr> 10 (display: none), edit button 12 while hidden (parks on <tr> 10), then wake!
    o.apply(vec![style(10, &[(StyleId::Display, t("none"))])]);
    o.assert_matches_fresh(1, offer, "table hide tr");
    o.apply(vec![prop(13, PropId::Text, "Alpha-Updated-While-Hidden")]);
    o.assert_matches_fresh(1, offer, "table edit while tr hidden");
    o.apply(vec![Op::ClearStyle {
        id: 10,
        mask: StyleMask::of(StyleId::Display),
        written: false,
    }]);
    o.assert_matches_fresh(1, offer, "table wake tr via write_style");

    // Reparent button 12 out of cell 11 into cell 21, and append a new row 30.
    let mut reparent = vec![
        view(30),
        prop(30, PropId::SemanticTag, "tr"),
        view(31),
        prop(31, PropId::SemanticTag, "td"),
    ];
    reparent.extend(button_ops(32, 33, "Gamma"));
    reparent.extend([
        children(31, vec![32]),
        children(30, vec![31]),
        children(11, vec![]),
        children(21, vec![22, 12]),
        children(3, vec![10, 20, 30]),
    ]);
    o.apply(reparent);
    o.assert_matches_fresh(1, offer, "table reparent cell + append row");

    // Detach row 20 to orphan (moving buttons 22 and 12 out of table) and destroy row 30.
    o.apply(vec![children(3, vec![10]), Op::DestroyView { id: 30 }]);
    o.assert_matches_fresh(1, offer, "table detach to orphan + destroy row");

    // Edit button 12 while orphaned, then reattach row 20 into tbody 3: must wake and match fresh.
    o.apply(vec![prop(13, PropId::Text, "Alpha-While-Orphaned")]);
    o.assert_matches_fresh(1, offer, "table edit while orphaned");
    o.apply(vec![children(3, vec![10, 20])]);
    o.assert_matches_fresh(1, offer, "table reattach orphaned row");
}

#[test]
fn oracle_offer_specific_declined_supported_eviction_provisional_and_height_targets() {
    let offer = Offer::definite(400.0, 300.0);

    // 1. Offer-specific declined/supported + percentage padding/radius + ComputeSize width parity.
    {
        let schedule: Rc<ButtonSchedule> = Rc::new(|req, _call| {
            let pad_l = match req.style.button.ordinary.padding_left {
                crate::Dimension::Points(p) => p,
                _ => 0.0,
            };
            match req.width {
                AxisOffer::MaxContent if pad_l < 15.0 => None,
                AxisOffer::Definite(w) => Some(ButtonMeasure {
                    width: (w * 0.5 + pad_l).max(30.0),
                    height: 28.0 + pad_l * 0.25,
                    provisional: false,
                }),
                _ => Some(ButtonMeasure {
                    width: 60.0 + pad_l,
                    height: 30.0 + pad_l * 0.25,
                    provisional: false,
                }),
            }
        });
        let mut o = FreshOracle::new(Some(schedule));
        let mut ops = vec![
            view(1),
            style(
                1,
                &[(StyleId::Display, t("flex")), (StyleId::Width, n(400.0))],
            ),
            view(2),
            style(2, &[(StyleId::Width, n(100.0))]),
        ];
        ops.extend(button_ops(3, 4, "Pct"));
        ops.push(style(
            3,
            &[
                (StyleId::PaddingLeft, t("10%")),
                (StyleId::BorderRadiusTopLeft, t("25%")),
            ],
        ));
        ops.push(children(2, vec![3]));
        ops.push(children(1, vec![2]));
        ops.push(Op::AttachRoot { id: 1 });
        o.apply(ops);
        o.assert_matches_fresh(1, offer, "pct initial (pad_l=10pt declined at MaxContent)");

        // Widen container 2 from 100 -> 200: pad_l becomes 20pt (>= 15pt), flipping declined -> supported.
        o.apply(vec![style(2, &[(StyleId::Width, n(200.0))])]);
        o.assert_matches_fresh(1, offer, "pct geometry-only flip declined -> supported");

        // Shrink back to 100 and change percentage to 20% (pad_l = 20pt).
        o.apply(vec![
            style(2, &[(StyleId::Width, n(100.0))]),
            style(3, &[(StyleId::PaddingLeft, t("20%"))]),
        ]);
        o.assert_matches_fresh(1, offer, "pct width + padding transition");

        // ComputeSize probe containing-width parity inside flex row.
        o.apply(vec![
            style(
                2,
                &[(StyleId::Display, t("flex")), (StyleId::Width, n(300.0))],
            ),
            style(3, &[(StyleId::FlexGrow, n(1.0))]),
            Op::ClearStyle {
                id: 3,
                mask: StyleMask::of(StyleId::Width),
                written: false,
            },
        ]);
        o.assert_matches_fresh(1, offer, "ComputeSize containing-width parity");
    }

    // 2. Eviction past LEAF_OFFERS (16): decline 18 distinct widths, then switch label -> supported.
    {
        let schedule: Rc<ButtonSchedule> = Rc::new(|req, _call| {
            if req.face.title.as_deref() == Some("Ready") {
                Some(ButtonMeasure {
                    width: 88.0,
                    height: 34.0,
                    provisional: false,
                })
            } else {
                None
            }
        });
        let mut o = FreshOracle::new(Some(schedule));
        let mut ops = vec![view(1)];
        ops.extend(button_ops(2, 3, "Pending"));
        ops.push(style(2, &[(StyleId::PaddingLeft, t("10%"))]));
        ops.push(children(1, vec![2]));
        ops.push(Op::AttachRoot { id: 1 });
        o.apply(ops);
        for step in 0..18u32 {
            let w = 100.0 + (step as f32) * 15.0;
            o.layout(1, Offer::definite(w, 200.0));
        }
        o.apply(vec![prop(3, PropId::Text, "Ready")]);
        o.assert_matches_fresh(1, Offer::definite(370.0, 200.0), "post-eviction flip");
    }

    // 3. Provisional -> permanently declined -> final schedule (no infinite retries on decline!).
    {
        let phase = Rc::new(Cell::new(0u8));
        let p = Rc::clone(&phase);
        let schedule: Rc<ButtonSchedule> = Rc::new(move |_req, _call| match p.get() {
            0 => Some(ButtonMeasure {
                width: 50.0,
                height: 28.0,
                provisional: true,
            }),
            1 => None,
            _ => Some(ButtonMeasure {
                width: 92.0,
                height: 36.0,
                provisional: false,
            }),
        });
        let m = DigestMeasurer::with_schedule(Rc::clone(&schedule));
        let calls = Rc::clone(&m.calls);
        let mut k = Kernel::new(Box::new(m));
        let mut ops = vec![view(1)];
        ops.extend(button_ops(2, 3, "Load"));
        ops.push(children(1, vec![2]));
        ops.push(Op::AttachRoot { id: 1 });
        k.apply(0, 1, &ops).unwrap();

        k.compute_layout(1, offer).unwrap();
        assert_eq!(k.node(2).unwrap().frame.width, 50.0);
        assert!(k.tree().provisional_chrome);

        // Phase 1: retry resolves to terminal decline; must revert to fallback and retire provisional!
        phase.set(1);
        k.compute_layout(1, offer).unwrap();
        assert_ne!(k.node(2).unwrap().frame.width, 50.0);
        assert!(!k.tree().provisional_chrome);

        // Subsequent unchanged layout must perform 0 button probes and 0 host calls, matching fresh!
        calls.set(0);
        k.compute_layout(1, offer).unwrap();
        assert_eq!(k.tree().probes.button_slots, 0);
        assert_eq!(k.tree().probes.button_probes, 0);
        assert_eq!(calls.get(), 0, "terminal decline must not retry forever");
        assert!(!k.tree().provisional_chrome);
        let mut fresh = Kernel::on_demand(Box::new(DigestMeasurer::with_schedule(schedule)));
        fresh.apply(0, 1, &ops).unwrap();
        fresh.compute_layout(1, offer).unwrap();
        super::dense_prep_tests::assert_kernels_bit_exact(&k, &fresh, 1, "provisional -> declined");

        // Phase 2: label changes and host now answers final non-provisional size.
        phase.set(2);
        k.apply(0, 2, &[prop(3, PropId::Text, "Loaded")]).unwrap();
        k.compute_layout(1, offer).unwrap();
        assert_eq!(k.node(2).unwrap().frame.width, 92.0);
        assert!(!k.tree().provisional_chrome);
    }

    // 4. measure_height_targets followed by ordinary width publication.
    {
        let mut o = FreshOracle::new(None);
        let mut ops = vec![
            view(1),
            view(2),
            style(
                2,
                &[
                    (StyleId::BoxSizing, t("border-box")),
                    (StyleId::Width, n(240.0)),
                ],
            ),
        ];
        ops.extend(button_ops(3, 4, "Target"));
        ops.push(children(2, vec![3]));
        ops.push(children(1, vec![2]));
        ops.push(Op::AttachRoot { id: 1 });
        o.apply(ops);
        let key2 = o.kernel.node(2).unwrap().key;
        let measured = o.kernel.measure_height_targets(1, offer, &[key2]).unwrap();
        assert_eq!(measured.len(), 1);
        o.assert_matches_fresh(1, offer, "after measure_height_targets");
    }
}

#[test]
fn oracle_multi_root_rebuild_subtrees_region_drop_and_raw_leaves() {
    // 1. Multi-root kernels at distinct offers: 0 refreshes on alternation; scoped viewport resize.
    {
        let m = DigestMeasurer::new();
        let calls = Rc::clone(&m.calls);
        let mut k = Kernel::new(Box::new(m));
        let mut ops = vec![view(1), view(10)];
        ops.extend(button_ops(2, 3, "Root1Btn"));
        ops.extend(button_ops(11, 12, "Root2Btn"));
        ops.push(children(1, vec![2]));
        ops.push(children(10, vec![11]));
        ops.push(Op::AttachRoot { id: 1 });
        ops.push(Op::AttachRoot { id: 10 });
        k.apply(0, 1, &ops).unwrap();

        k.compute_layout(1, Offer::definite(320.0, 480.0)).unwrap();
        k.compute_layout(10, Offer::definite(640.0, 480.0)).unwrap();

        calls.set(0);
        for _ in 0..3 {
            k.compute_layout(1, Offer::definite(320.0, 480.0)).unwrap();
            assert_eq!(k.tree().probes.button_slots, 0);
            k.compute_layout(10, Offer::definite(640.0, 480.0)).unwrap();
            assert_eq!(k.tree().probes.button_slots, 0);
        }
        assert_eq!(calls.get(), 0, "alternating multi-root thrashed buttons");

        let mut env = k.env();
        env.viewport_width = 500.0;
        k.set_env(env).unwrap();
        k.compute_layout(1, Offer::definite(500.0, 480.0)).unwrap();
        assert_eq!(
            k.tree().probes.button_slots,
            1,
            "viewport resize on root1 must check only root1's buttons"
        );
    }

    // 2. LayoutTree::rebuild and LayoutTree::of_subtrees.
    {
        let mut k = Kernel::new(Box::new(DigestMeasurer::new()));
        let mut ops = vec![view(1)];
        ops.extend(button_ops(2, 3, "Subtree"));
        ops.push(children(1, vec![2]));
        ops.push(Op::AttachRoot { id: 1 });
        k.apply(0, 1, &ops).unwrap();
        k.compute_layout(1, Offer::definite(300.0, 200.0)).unwrap();
        let before = k.node(2).unwrap().frame;

        let mut re = k.rehydrate(Box::new(DigestMeasurer::new()));
        re.compute_layout(1, Offer::definite(300.0, 200.0)).unwrap();
        assert!(before.bits_eq(re.node(2).unwrap().frame));

        let root_slot = k.arena().slot_of(1).unwrap();
        let (mut sub_tree, handles) = LayoutTree::of_subtrees(k.arena(), &[root_slot]);
        let mut m = DigestMeasurer::new();
        sub_tree
            .compute_mapped(
                handles[&root_slot],
                Offer::definite(300.0, 200.0),
                k.arena(),
                &mut m,
                &|s| handles.get(&s).copied(),
            )
            .unwrap();
        let btn_slot = k.arena().slot_of(2).unwrap();
        let sub_layout = sub_tree.layout(handles[&btn_slot]);
        assert_eq!(sub_layout.size.width.to_bits(), before.width.to_bits());
        assert_eq!(sub_layout.size.height.to_bits(), before.height.to_bits());
    }

    // 3. Content-region owner-destruction drop without rebuild repopulates button_bases.
    {
        let mut o = FreshOracle::new(None);
        let mut ops = vec![
            view(1),
            style(1, &[(StyleId::Height, n(300.0))]),
            view(2),
            style(
                2,
                &[
                    (StyleId::PositionType, t("relative")),
                    (StyleId::Width, t("100%")),
                    (StyleId::Height, n(180.0)),
                    (StyleId::OverflowX, t("hidden")),
                    (StyleId::OverflowY, t("hidden")),
                ],
            ),
            view(3),
            view(4),
            style(4, &[(StyleId::PositionType, t("absolute"))]),
        ];
        ops.extend(button_ops(5, 6, "Survivor"));
        ops.push(children(2, vec![3, 4]));
        ops.push(children(1, vec![2, 5]));
        ops.push(Op::AttachRoot { id: 1 });
        o.apply(ops);
        o.layout(1, Offer::definite(400.0, 300.0));

        let key = |k: &Kernel, id| k.arena().key(k.arena().slot_of(id).unwrap());
        let binding = ContentRegion {
            owner: key(&o.kernel, 2),
            content: key(&o.kernel, 3),
            pending: key(&o.kernel, 4),
        };
        o.kernel.set_content_region(Some(binding)).unwrap();
        let _ = o
            .kernel
            .compute_region_layout(
                1,
                Offer::definite(400.0, 300.0),
                RegionInputs {
                    catalog: 1,
                    consumer_revision: 1,
                },
            )
            .unwrap();

        o.apply(vec![children(1, vec![5]), Op::DestroyView { id: 2 }]);
        o.assert_matches_fresh(1, Offer::definite(400.0, 300.0), "post-region-owner-drop");
    }

    // 4. Standalone raw LayoutTree::new_leaf transitions (appearance: none -> auto, h2 -> h1,
    // and raw native button label/style edits via an on-demand arena-owning kernel).
    {
        let mut k = Kernel::on_demand(Box::new(DigestMeasurer::new()));
        let mut ops = vec![
            view(1),
            Op::CreateView {
                id: 2,
                node_type: NodeType::TextInput,
            },
            style(2, &[(StyleId::Appearance, t("none"))]),
            prop(2, PropId::Value, "raw"),
            Op::CreateView {
                id: 3,
                node_type: NodeType::Text,
            },
            prop(3, PropId::AccessibilityRole, "heading"),
            prop(3, PropId::AccessibilityHeadingLevel, PropValue::Int(2)),
            prop(3, PropId::Text, "Raw Title"),
        ];
        ops.extend(button_ops(4, 5, "RawBtnBefore"));
        ops.push(children(1, vec![2, 3, 4]));
        ops.push(Op::AttachRoot { id: 1 });
        k.apply(0, 1, &ops).unwrap();

        let mut tree = LayoutTree::new();
        let s1 = k.arena().slot_of(1).unwrap();
        let s2 = k.arena().slot_of(2).unwrap();
        let s3 = k.arena().slot_of(3).unwrap();
        let s4 = k.arena().slot_of(4).unwrap();
        let n1 = tree.new_leaf(
            k.arena()
                .style(s1)
                .to_taffy(NodeType::View, k.arena().env()),
            s1,
            false,
        );
        let n2 = tree.new_leaf(
            k.arena()
                .style(s2)
                .to_taffy(NodeType::TextInput, k.arena().env()),
            s2,
            true,
        );
        let n3 = tree.new_leaf(
            k.arena()
                .style(s3)
                .to_taffy(NodeType::Text, k.arena().env()),
            s3,
            true,
        );
        let n4 = tree.new_leaf(
            k.arena()
                .style(s4)
                .to_taffy(NodeType::Control, k.arena().env()),
            s4,
            true,
        );
        tree.set_children(n1, &[n2, n3, n4]);
        let handles: crate::id::IdMap<u32, taffy::NodeId> =
            [(s1, n1), (s2, n2), (s3, n3), (s4, n4)]
                .into_iter()
                .collect();
        let mut m = DigestMeasurer::new();

        tree.compute_mapped(n1, Offer::definite(320.0, 200.0), k.arena(), &mut m, &|s| {
            handles.get(&s).copied()
        })
        .unwrap();
        let h_none = tree.layout(n2).size.height;
        let btn_w_before = tree.layout(n4).size.width;

        k.apply(
            0,
            2,
            &[
                Op::ClearStyle {
                    id: 2,
                    mask: StyleMask::of(StyleId::Appearance),
                    written: false,
                },
                prop(3, PropId::AccessibilityHeadingLevel, PropValue::Int(1)),
                prop(5, PropId::Text, "RawBtnAfter"),
                style(4, &[(StyleId::PaddingLeft, n(18.0))]),
            ],
        )
        .unwrap();
        tree.set_style(
            n2,
            k.arena()
                .style(s2)
                .to_taffy(NodeType::TextInput, k.arena().env()),
        );
        tree.mark_dirty(n4);
        tree.compute_mapped(n1, Offer::definite(320.0, 200.0), k.arena(), &mut m, &|s| {
            handles.get(&s).copied()
        })
        .unwrap();
        let h_auto = tree.layout(n2).size.height;
        assert!(
            h_auto > h_none,
            "raw_leaves must discover appearance:none -> auto after layout 1: {h_auto} <= {h_none}"
        );
        assert!(k.arena().heading_slots.contains(&s3));

        // Compare raw button layout against fresh on-demand kernel layout.
        k.compute_layout(1, Offer::definite(320.0, 200.0)).unwrap();
        let fresh_btn = k.node(4).unwrap().frame;
        assert_ne!(
            tree.layout(n4).size.width.to_bits(),
            btn_w_before.to_bits(),
            "raw native button must refresh after arena label/style edit"
        );
        assert_eq!(
            tree.layout(n4).size.width.to_bits(),
            fresh_btn.width.to_bits()
        );
        assert_eq!(
            tree.layout(n4).size.height.to_bits(),
            fresh_btn.height.to_bits()
        );
    }
}

#[test]
fn oracle_same_batch_ancestry_reversal_parked_refresh_and_hidden_control_basis() {
    let offer = Offer::definite(400.0, 300.0);

    // 1. Same-batch ancestry reversal beneath a Control must not cycle or hang `apply`.
    {
        let mut o = FreshOracle::new(None);
        let mut ops = vec![view(1), view(20)];
        ops.extend(button_ops(10, 11, "OuterA"));
        ops.extend(button_ops(30, 31, "InnerC"));
        ops.push(children(20, vec![30]));
        ops.push(children(10, vec![11, 20]));
        ops.push(children(1, vec![10]));
        ops.push(Op::AttachRoot { id: 1 });
        o.apply(ops);
        o.assert_matches_fresh(1, offer, "ancestry reversal initial");

        // Reverse A -> B -> C to B -> (C, A) in a single batch!
        o.apply(vec![
            children(10, vec![11]),
            children(20, vec![30, 10]),
            children(1, vec![20]),
        ]);
        o.assert_matches_fresh(1, offer, "same-batch ancestry reversal under Control");

        // Follow-up ancestor edit on B must still reach both C and A via Index::members.
        o.apply(vec![
            prop(20, PropId::SemanticTag, "header"),
            prop(20, PropId::ToolbarPlacement, "navigation"),
        ]);
        o.assert_matches_fresh(1, offer, "post-reversal ancestor edit on B reaches C and A");
    }

    // 2. Reparenting a parked button after a measure_revision change must preserve `Refresh`.
    {
        let rev = Rc::new(Cell::new(0u64));
        let rev_for_sched = Rc::clone(&rev);
        let schedule: Rc<ButtonSchedule> = Rc::new(move |_req, _call| {
            let bonus = (rev_for_sched.get() as f32) * 25.0;
            Some(ButtonMeasure {
                width: 60.0 + bonus,
                height: 30.0,
                provisional: false,
            })
        });
        let m = DigestMeasurer::with_schedule(Rc::clone(&schedule));
        let m_rev = Rc::clone(&m.revision);
        let mut k = Kernel::new(Box::new(m));
        let mut ops = vec![view(1), view(2), view(3)];
        ops.extend(button_ops(4, 5, "ParkedBtn"));
        ops.push(children(2, vec![4]));
        ops.push(children(1, vec![2, 3]));
        ops.push(Op::AttachRoot { id: 1 });
        k.apply(0, 1, &ops).unwrap();
        k.compute_layout(1, offer).unwrap();
        assert_eq!(k.node(4).unwrap().frame.width, 60.0);

        // Hide container 2, bump host revision (parks button 4 with Refresh!).
        k.apply(0, 2, &[style(2, &[(StyleId::Display, t("none"))])])
            .unwrap();
        k.compute_layout(1, offer).unwrap();
        rev.set(1);
        m_rev.set(1);
        k.compute_layout(1, offer).unwrap();

        // Reparent parked button 4 directly into visible container 3: Refresh must survive!
        k.apply(0, 3, &[children(2, vec![]), children(3, vec![4])])
            .unwrap();
        k.compute_layout(1, offer).unwrap();
        assert_eq!(
            k.node(4).unwrap().frame.width,
            85.0,
            "reparenting parked button dropped Refresh from revision bump"
        );
    }

    // 3. Moving a measured button C under a hidden Control B, then showing Control B, must drop
    //    `button_bases[C]` and republish when C later returns to the 400px block.
    {
        let mut o = FreshOracle::new(None);
        let mut ops = vec![view(1), style(1, &[(StyleId::Width, n(400.0))])];
        ops.extend(button_ops(2, 3, "MeasuredC"));
        ops.push(style(2, &[(StyleId::PaddingLeft, t("10%"))]));
        ops.extend(button_ops(10, 11, "HiddenB"));
        ops.push(style(10, &[(StyleId::Display, t("none"))]));
        ops.push(children(1, vec![2, 10]));
        ops.push(Op::AttachRoot { id: 1 });
        o.apply(ops);
        o.assert_matches_fresh(1, offer, "hidden Control initial");
        assert!(o
            .kernel
            .arena()
            .button_bases
            .contains_key(&o.kernel.arena().slot_of(2).unwrap()));

        // Move measured button C (2) under hidden Control B (10) and lay out.
        o.apply(vec![children(10, vec![11, 2]), children(1, vec![10])]);
        o.assert_matches_fresh(1, offer, "moved C under hidden Control B");
        assert!(!o
            .kernel
            .arena()
            .button_bases
            .contains_key(&o.kernel.arena().slot_of(2).unwrap()));

        // Show Control B without moving C: C must still have no stale basis.
        o.apply(vec![Op::ClearStyle {
            id: 10,
            mask: StyleMask::of(StyleId::Display),
            written: false,
        }]);
        o.assert_matches_fresh(1, offer, "showed Control B containing C");
        assert!(!o
            .kernel
            .arena()
            .button_bases
            .contains_key(&o.kernel.arena().slot_of(2).unwrap()));

        // Move C back out to the 400px block: must republish basis!
        o.apply(vec![children(10, vec![11]), children(1, vec![10, 2])]);
        o.assert_matches_fresh(1, offer, "moved C back out of previously hidden Control B");
        assert!(o
            .kernel
            .arena()
            .button_bases
            .contains_key(&o.kernel.arena().slot_of(2).unwrap()));
    }
}
