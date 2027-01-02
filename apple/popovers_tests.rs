use super::popover_ids::id_pattern_with_budget;
use super::*;
use exact_plan::asm::Asm;
use exact_plan::builder::PlanBuilder;
use exact_plan::{BindingKind, Stdlib, TypeKind, Value};

fn binding_for(build: impl FnOnce(&mut PlanBuilder, &mut Asm)) -> (Plan, BindingsRow) {
    let mut builder = PlanBuilder::new(0, 0);
    let string = builder.primitive(TypeKind::String);
    let init = builder.constant(&Value::str("v"));
    let _slot = builder.slot("s", string, init);
    let mut asm = Asm::new();
    build(&mut builder, &mut asm);
    let expr = builder.code(asm);
    let binding = BindingsRow {
        kind: BindingKind::Prop,
        id: PropId::Id as u16,
        expr,
        written: true,
    };
    let plan = builder.finish().unwrap();
    (plan, binding)
}

#[test]
fn id_pattern_fails_closed_before_exceeding_literal_and_piece_budgets() {
    // Repeated local doubling ("x" -> 2^8 bytes) exceeds a small byte budget
    // and must fail closed to unconstrained None instead of copying unboundedly
    let (plan, binding) = binding_for(|b, asm| {
        let x = b.str("x");
        let other = b.str("other");
        asm.str(x).simple(Opcode::BindLocal);
        for i in 0..8u16 {
            asm.load_local(i)
                .load_local(i)
                .simple(Opcode::Concat)
                .simple(Opcode::BindLocal);
        }
        asm.str(other);
        for _ in 0..9 {
            asm.simple(Opcode::DropLocal);
        }
    });
    assert_eq!(id_pattern_with_budget(&plan, &binding, 64, 64), None);
    assert_eq!(
        id_pattern_with_budget(&plan, &binding, 2048, 64),
        Some(vec![IdPiece::Lit("other".into())])
    );

    // Alternating wildcard/literal doubling exceeds the piece budget and fails closed
    let (piece_plan, piece_binding) = binding_for(|b, asm| {
        let dash = b.str("-");
        asm.load_slot(exact_plan::SlotsId(0))
            .str(dash)
            .simple(Opcode::Concat)
            .simple(Opcode::BindLocal);
        for i in 0..5u16 {
            asm.load_local(i)
                .load_local(i)
                .simple(Opcode::Concat)
                .simple(Opcode::BindLocal);
        }
        asm.load_local(5);
        for _ in 0..6 {
            asm.simple(Opcode::DropLocal);
        }
    });
    assert_eq!(
        id_pattern_with_budget(&piece_plan, &piece_binding, 4096, 16),
        None
    );
    let unbounded = id_pattern_with_budget(&piece_plan, &piece_binding, 4096, 256).unwrap();
    assert!(pattern_may_match(&unbounded, &"-".repeat(32)));
    assert!(!pattern_may_match(&unbounded, "no-dashes"));
}

#[test]
fn pattern_may_match_handles_empty_interior_repeated_and_utf8_literals() {
    let (plan, binding) = binding_for(|b, asm| {
        let empty = b.str("");
        let a = b.str("café-");
        let mid = b.str("-mid-");
        let tail = b.str("-end");
        asm.str(empty)
            .str(a)
            .simple(Opcode::Concat)
            .load_slot(exact_plan::SlotsId(0))
            .call(Stdlib::ToString)
            .simple(Opcode::Concat)
            .str(mid)
            .simple(Opcode::Concat)
            .load_slot(exact_plan::SlotsId(0))
            .simple(Opcode::Concat)
            .str(tail)
            .simple(Opcode::Concat);
    });
    let pat = open_id_pattern(&plan, &binding);
    for matched in [
        "café--mid--end",
        "café-x-mid-y-end",
        "café--mid--mid--end",
        "café-日本語-mid-🚗-end",
    ] {
        assert!(
            pattern_may_match(&pat, matched),
            "expected match for {matched}"
        );
    }
    for disjoint in [
        "café-x-end",
        "cafe-x-mid-y-end",
        "café-x-mid-y-en",
        "café-mid-end",
    ] {
        assert!(
            !pattern_may_match(&pat, disjoint),
            "expected disjoint for {disjoint}"
        );
    }
}

/// Build a framed plan where component `A` has an alertdialog fill `F` and conditionally
/// invokes `B(false)` inside its body. When `share_body` is true, `B` and `A` share body
/// arm `K` and prop `p_a` so `A(true)` executes `A`'s outlet twice for the same fill `F`;
/// when false, `B` has its own empty body arm and prop as the admitted control.
fn shared_body_slot_plan(share_body: bool) -> (Plan, NodesId) {
    use exact_plan::{
        ActionsRange, ArgsRange, ComponentSlotsRow, ComponentUsesRow, DerivesRange, EventKind,
        SlotsRange,
    };
    let mut b = PlanBuilder::new(exact_schema::SCHEMA_DIGEST, 1);
    let bool_ty = b.primitive(TypeKind::Bool);
    let str_ty = b.primitive(TypeKind::String);
    let init_tab = b.constant(&Value::str("status"));
    let tab = b.slot("tab", str_ty, init_tab);
    let mut dismiss_asm = Asm::new();
    let done = b.str("done");
    dismiss_asm.str(done).store_slot(tab);
    let dismiss_code = b.code(dismiss_asm);
    let dismiss = b.action("dismiss", &[], &[tab], dismiss_code);

    let bool_code = |b: &mut PlanBuilder, v: bool| {
        let mut a = Asm::new();
        a.bool(v);
        b.code(a)
    };
    let str_prop = |b: &mut PlanBuilder, id: PropId, text: &str| {
        let s = b.str(text);
        let mut a = Asm::new();
        a.str(s);
        BindingsRow {
            kind: BindingKind::Prop,
            id: id as u16,
            expr: b.code(a),
            written: true,
        }
    };
    let mut unit_asm = Asm::new();
    unit_asm.simple(Opcode::Unit);
    let no_code = b.code(unit_asm);
    let true_code = bool_code(&mut b, true);
    let false_code = bool_code(&mut b, false);

    let main = b.node(NodeType::View as u8, None, None, 0, &[], &[], None);
    let mut row_asm = Asm::new();
    let row_prefix = b.str("row-");
    row_asm
        .str(row_prefix)
        .load_slot(tab)
        .simple(Opcode::Concat);
    let row_id = BindingsRow {
        kind: BindingKind::Prop,
        id: PropId::Id as u16,
        expr: b.code(row_asm),
        written: true,
    };
    b.node(
        NodeType::View as u8,
        Some(main),
        None,
        0,
        &[row_id],
        &[],
        None,
    );

    let (_, k_arms) = b.region(RegionKind::When, None, None, 0, true_code, no_code, 2);
    let k_arm = k_arms[0];
    let p_a = b.derive("recurse", bool_ty, false_code);
    b.set_derive_unsettled(p_a, Some(k_arm));
    let def_b = if share_body {
        b.component_def(
            "B",
            k_arm,
            DerivesRange {
                start: p_a.0,
                len: 1,
            },
        )
    } else {
        let (_, kb_arms) = b.region(RegionKind::When, None, None, 0, true_code, no_code, 2);
        let kb_arm = kb_arms[0];
        let p_b = b.derive("recurse_b", bool_ty, false_code);
        b.set_derive_unsettled(p_b, Some(kb_arm));
        b.component_def(
            "B",
            kb_arm,
            DerivesRange {
                start: p_b.0,
                len: 1,
            },
        )
    };
    let def_a = b.component_def(
        "A",
        k_arm,
        DerivesRange {
            start: p_a.0,
            len: 1,
        },
    );
    b.component_def_frame(
        def_a,
        SlotsRange { start: 0, len: 0 },
        ActionsRange { start: 0, len: 0 },
    );

    let k_col = b.node(NodeType::View as u8, None, Some(k_arm), 0, &[], &[], None);
    b.component_slot(ComponentSlotsRow {
        def: def_a,
        parent: Some(k_col),
        arm: Some(k_arm),
        order: 0,
    });
    let mut load_pa = Asm::new();
    load_pa.load_derive(p_a);
    let pa_code = b.code(load_pa);
    let (_, when_arms) = b.region(
        RegionKind::When,
        Some(k_col),
        Some(k_arm),
        1,
        pa_code,
        no_code,
        2,
    );
    b.component_use(
        ComponentUsesRow {
            def: def_b,
            parent: None,
            arm: Some(when_arms[0]),
            order: 0,
            args: ArgsRange { start: 0, len: 0 },
        },
        &[false_code],
    );

    let (_, f_arms) = b.region(RegionKind::When, None, None, 0, true_code, no_code, 2);
    let f_arm = f_arms[0];
    let warn_bindings = [
        str_prop(&mut b, PropId::Id, "warn"),
        str_prop(&mut b, PropId::Popover, "auto"),
        str_prop(&mut b, PropId::AccessibilityRole, "alertdialog"),
    ];
    let warn = b.node(
        NodeType::View as u8,
        None,
        Some(f_arm),
        0,
        &warn_bindings,
        &[],
        None,
    );
    let hide_bindings = [
        str_prop(&mut b, PropId::Type, "button"),
        str_prop(&mut b, PropId::Popovertarget, "warn"),
        str_prop(&mut b, PropId::Popovertargetaction, "hide"),
    ];
    let hide = b.node(
        NodeType::Control as u8,
        Some(warn),
        Some(f_arm),
        0,
        &hide_bindings,
        &[(EventKind::Press, dismiss, &[])],
        None,
    );

    b.component_use(
        ComponentUsesRow {
            def: def_b,
            parent: Some(main),
            arm: None,
            order: 1,
            args: ArgsRange { start: 0, len: 0 },
        },
        &[false_code],
    );
    let use_a = b.component_use(
        ComponentUsesRow {
            def: def_a,
            parent: Some(main),
            arm: None,
            order: 2,
            args: ArgsRange { start: 0, len: 0 },
        },
        &[true_code],
    );
    b.component_use_frame(use_a, &[], Some(f_arm));

    let plan = b.finish().expect("valid framed plan");
    let decoded = Plan::decode(&plan.encode()).expect("decoded framed plan");
    (decoded, hide)
}

#[test]
fn shared_component_body_outlet_refuses_duplicate_alert_and_unique_body_admits() {
    let (shared, shared_hide) = shared_body_slot_plan(true);
    let shared_admit = inspect(&shared, |_, _| false);
    assert!(
        shared_admit.refused.contains(&shared_hide),
        "shared body arm that can run an outlet twice must refuse hide target: {:?}",
        shared_admit.refused
    );

    let (unique, unique_hide) = shared_body_slot_plan(false);
    let unique_admit = inspect(&unique, |_, _| false);
    assert!(
        unique_admit.refused.is_empty() && !unique_admit.invalid_command,
        "unique body arm with single outlet must admit hide target {unique_hide:?}: {:?}",
        unique_admit.refused
    );
}

/// UIKit resolves a popover, its control and its source in one body, so a component that this
/// needs in place is copied although its action or its content could share.
#[test]
fn a_shareable_component_with_a_part_of_a_popover_is_admitted_like_its_copies() {
    let page = |calls: &str, open: &str, components: &str| {
        format!(
            r#"component App:
  state gone = ""
  action open:
    {open}
  action drop(id: string):
    gone = id
  view:
    column:
{calls}
      button "Open" press=open appearance="none"
      column id="menu-one" popover="manual":
        text "First"
      column id="menu-two" popover="manual":
        text "Second"
{components}"#
        )
    };
    let item = |body: &str, part: &str| {
        format!("component Item(name: string):\n{body}\n      button \"More\" {part} appearance=\"none\"\n")
    };
    let copies = "  action copy:\n    copyText(name)\n  view:\n    column:\n      button \"Copy\" press=copy appearance=\"none\"";
    let status = "  view:\n    column:\n      text name role=\"status\"";
    let list = "component Item:\n  slot:\n  view:\n    list height=90:\n      children\n";
    let calls = "      Item(name=\"one\")\n      Item(name=\"two\")";
    let wrapped = calls.replace("Item", "Outer");
    let outer = "component Outer(name: string):\n  view:\n    row:\n      Item(name=name)\n";
    let fill = |rows: &str| format!("      Item():\n{rows}\n      Item():\n{rows}");
    let deletes =
        "        for i in [\"a\", \"b\"] key=i:\n          row delete=drop(i):\n            text i";
    let section = "        section:\n          text \"Last\"";
    let more = "\n        button \"More\" popovertarget=\"menu-one\" appearance=\"none\"";
    let more_in = more.replace("\n        ", "\n          ");
    let target = "popovertarget=`menu-${name}`";
    let source = "id=`field-${name}`";
    let both = "showPopover(\"menu-one\")\n    showPopover(\"menu-two\")";
    let beside = "showPopover(\"menu-one\", source=\"field-one\")\n    showPopover(\"menu-two\")";
    for source in [
        page(calls, "blur()", &item(copies, target)),
        page(calls, both, &item(copies, "popovertarget=\"menu-one\"")),
        page(
            &wrapped,
            "blur()",
            &(outer.to_owned() + &item(copies, target)),
        ),
        page(calls, beside, &item(copies, source)),
        page(calls, "blur()", &item(status, target)),
        page(calls, beside, &item(status, source)),
        page(&fill(&format!("{deletes}{more}")), both, list),
        page(&fill(&format!("{section}{more_in}")), both, list),
    ] {
        for plan in [
            contract::compile(&source),
            contract::compile_inline(&source),
        ] {
            let found = inspect(&plan.unwrap(), |_, _| false);
            assert!(
                !found.invalid_command && found.refused.is_empty(),
                "{source}"
            );
        }
    }
}

#[test]
fn popover_ids_folded_from_local_constants_survive_repeated_calls() {
    let page = r#"component App:
  view:
    column:
      text "Beside" id="field"
      Item(label="First")
      Item(label="Second")
      column id="menu-one" popover="manual":
        text "Menu"
component Item(label: string):
  derive prefix = "menu"
  derive panel = "menu-one"
  derive anchor = "field"
  action open:
    showPopover(panel)
  view:
    button label press=open appearance="none"
"#;
    for command in [
        "showPopover(panel)",
        "showPopover(`${prefix}-one`)",
        r#"showPopover("menu-one", source=anchor)"#,
        "showPopover(\"menu-one\")\n    hidePopover(panel)",
    ] {
        let source = page.replace("showPopover(panel)", command);
        for plan in [
            contract::compile_inline(&source),
            contract::compile(&source),
        ] {
            let found = inspect(&plan.unwrap(), |_, _| false);
            assert!(
                !found.invalid_command && found.refused.is_empty(),
                "{command}"
            );
        }
    }
}

#[test]
fn panel_controls_and_sources_resolve_at_each_call() {
    let page = r#"component App:
  view:
    column:
      Wrap(value="one")
      Wrap(value="two")
      column id="menu-one" popover="manual":
        text "First"
      column id="menu-two" popover="manual":
        text "Second"
component Wrap(value: string):
  view:
    row:
      Item(name=value)
component Item(name: string):
  derive panel = `menu-${name}`
  action go:
    focus(name)
  view:
    column:
      button "Go" press=go appearance="none"
      button "Open" id=`source-${name}` popovertarget=`menu-${name}` appearance="none"
"#;
    let command = page
        .replace(
            "focus(name)",
            "showPopover(panel, source=`source-${name}`)\n    hidePopover(panel)",
        )
        .replace("popovertarget=`menu-${name}`", "press=go");
    let slot = page
        .split_once("component Wrap")
        .unwrap()
        .0
        .replace(
            "Wrap(value=\"one\")",
            "Box():\n        button \"One\" popovertarget=\"menu-one\" appearance=\"none\"",
        )
        .replace(
            "Wrap(value=\"two\")",
            "Box():\n        button \"Two\" popovertarget=\"menu-two\" appearance=\"none\"",
        )
        + "component Box:\n  slot\n  view:\n    scroll height=90:\n      children\n";
    for source in [
        page.to_owned(),
        page.replace("popovertarget=", "command=\"show-popover\" commandfor="),
        slot,
        command.clone(),
    ] {
        for shared in [false, true] {
            let plan = if shared {
                contract::compile(&source)
            } else {
                contract::compile_inline(&source)
            }
            .unwrap();
            let found = inspect(&plan, |_, _| false);
            assert!(
                found.message().is_none(),
                "shared={shared}, refused={:?}, invalid={}\n{source}",
                found.refused,
                found.invalid_command
            );
            if shared {
                assert!(!plan.component_uses.is_empty());
            }
        }
    }
    let missing = r#"component App:
  view:
    column:
      button "Open" popovertarget="menu-one" appearance="none"
      Panel(name="one")
      Panel(name="two")
      Panel(name="three")
component Panel(name: string):
  view:
    column id=`menu-${name}` popover="manual":
      text name
"#;
    let shared = contract::compile(missing).unwrap();
    assert_eq!(shared.component_uses.len(), 3);
    assert!(!has_panel(&shared));
    for plan in [shared, contract::compile_inline(missing).unwrap()] {
        assert!(inspect(&plan, |_, _| false).message().is_some());
    }
    for invalid in [
        command.replace("source=`source-", "source=`missing-"),
        command.replace("id=`source-${name}`", "id=\"source-one\""),
        command.replace("value=\"two\"", "value=\"one\""),
    ] {
        let plan = contract::compile(&invalid).unwrap();
        assert!(
            inspect(&plan, |_, _| false).message().is_some(),
            "{invalid}"
        );
    }
}

#[test]
fn fixed_menus_share_the_scans_for_ids_and_openers() {
    let mut source = String::from(
        "component App:\n  state on = false\n  action turn:\n    on = !on\n  view:\n    main:\n",
    );
    let menus = 32;
    for i in 0..menus {
        source += &format!(
            r#"      column:
        button "Open" popovertarget="menu{i}"
        column id="menu{i}" popover="auto" role="menu":
          button "Turn" press=turn popovertarget="menu{i}" popovertargetaction="hide"
"#
        );
    }
    let plan = contract::compile(&source).unwrap();
    let mut cache = Default::default();
    let mounts = Mounts::new(&plan, &mut cache);
    let visits = std::cell::Cell::new(0usize);
    let accepted = collect_menu_nodes(
        &mounts,
        |_, _| false,
        &mut MenuFacts::default(),
        || visits.set(visits.get() + 1),
    );
    assert_eq!(accepted.len(), menus * 3);
    // One pass for context menus and one per index, then one bucket per lookup.
    assert!(
        visits.get() <= 3 * plan.nodes.len() + 2 * menus,
        "{} visits for {} nodes",
        visits.get(),
        plan.nodes.len()
    );
}
