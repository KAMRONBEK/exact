use exact_plan::{asm::Asm, builder::PlanBuilder, Opcode, Plan, Stdlib, TypeKind, Value};

#[test]
fn development_links_do_not_embed_app_operands_or_change_other_selections() {
    let app = |n: u32| {
        contract::compile(&format!(
            "component App:\n  state n = 0\n  action increment:\n    n = n + {n}\n  view:\n    button n.toString() press=increment\n"
        ))
        .unwrap()
    };
    let first = app(1);
    let second = app(7);
    assert_ne!(
        exact_core_link::emit(&first).unwrap(),
        exact_core_link::emit(&second).unwrap()
    );
    for emit in [
        exact_core_link::emit_appkit_development,
        exact_core_link::emit_uikit_development,
    ] {
        let dev = emit(&first, false, false, false, false).unwrap();
        assert_eq!(dev, emit(&second, false, false, false, false).unwrap());
        assert!(dev.contains("lower: exact_core_eval::lower"));
        assert!(dev.contains("opcodes: exact_core_eval::supports"));
    }
    let android = |p: &Plan| exact_core_link::emit_module_development(p, false, false).unwrap();
    assert_eq!(android(&first), android(&second));
    let plain = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    assert_ne!(android(&first), android(&plain));
    assert!(!android(&plain).contains("lower: exact_core_eval::lower"));
}

#[test]
fn an_edited_style_value_leaves_apple_development_links_as_they_were() {
    use exact_core_link::{
        emit_appkit, emit_appkit_development, emit_uikit, emit_uikit_development,
    };
    let app = |[length, opacity, colour, height, tracks]: [&str; 5]| {
        contract::compile(&format!(
            r#"component App:
  state short = false
  action flip:
    short = !short
  view:
    column background-color="{colour}" padding={length}:
      button "Book" width=(short ? {length} : 54) opacity=(short ? {opacity} : 1) color=(short ? "{colour}" : "white") press=flip
      box height="{height}" box-shadow="0 {length}px 4px {colour}"
      box display="grid" grid-template-columns="{tracks}":
        text "One"
"#
        ))
        .unwrap()
    };
    let first = app(["14", "0.5", "#102030", "calc(100% - 8px)", "1fr 40px"]);
    let second = app(["17", "0.6", "#405060", "calc(100% - 9px)", "1fr 48px"]);
    type Emit = fn(&Plan, bool, bool, bool, bool) -> Result<String, String>;
    let hosts: [(Emit, Emit); 2] = [
        (emit_uikit, emit_uikit_development),
        (emit_appkit, emit_appkit_development),
    ];
    for (release, development) in hosts {
        for (images, tier2) in [(false, false), (true, false), (false, true)] {
            let same = |emit: Emit| {
                let links = |plan| emit(plan, images, tier2, true, false).unwrap();
                links(&first) == links(&second)
            };
            assert!(!same(release));
            assert!(same(development));
        }
    }
}

fn plan_with_literal_bodies(total_bodies: usize) -> Plan {
    let base = contract::compile("component App:\n  view:\n    text \"hi\"\n").unwrap();
    let mut existing = std::collections::BTreeSet::new();
    base.each_code(&mut |row| {
        if row.len > 0 {
            existing.insert(base.code(row).to_vec());
        }
    });
    let extra = total_bodies.checked_sub(existing.len()).unwrap();
    let mut builder = PlanBuilder::from_plan(base);
    let num = builder.primitive(TypeKind::Number);
    for i in 0..extra {
        let body = builder.constant(&Value::Number(i as f64));
        builder.derive(&format!("d{i}"), num, body);
    }
    builder.finish().unwrap()
}

fn plan_with_large_wire_bytes(body_count: usize, additions_per_body: usize) -> Plan {
    let base = contract::compile("component App:\n  view:\n    text \"hi\"\n").unwrap();
    let mut builder = PlanBuilder::from_plan(base);
    let num = builder.primitive(TypeKind::Number);
    for i in 0..body_count {
        let mut asm = Asm::new();
        asm.number(i as f64);
        for _ in 0..additions_per_body {
            asm.number(1.0).simple(Opcode::Add);
        }
        let body = builder.code(asm);
        builder.derive(&format!("w{i}"), num, body);
    }
    builder.finish().unwrap()
}

/// Large releases select handlers at build time and lower admitted bodies on boot.
#[test]
fn large_plans_cap_static_body_tables_and_still_validate_at_build() {
    let over_count = plan_with_literal_bodies(4_100);
    assert_capped(&exact_core_link::emit(&over_count).unwrap());

    // The byte limit applies on both sides of the 256-pattern cutoff.
    for (count, additions) in [(200, 150), (300, 100)] {
        let plan = plan_with_large_wire_bytes(count, additions);
        let mut unique = std::collections::BTreeSet::new();
        plan.each_code(&mut |row| {
            if row.len > 0 {
                unique.insert(plan.code(row));
            }
        });
        assert_eq!(unique.len() <= 256, count <= 256);
        assert!(unique.len() <= 4_096);
        assert!(unique.iter().map(|b| b.len()).sum::<usize>() > 262_144);
        let links = exact_core_link::emit(&plan).unwrap();
        assert_capped(&links);
        let paged =
            Plan::decode_admitted::<{ exact_plan::table_id::ALL_MASK }>(&plan.encode()).unwrap();
        assert!(paged.is_code_paged());
        assert_eq!(exact_core_link::emit(&paged).unwrap(), links);
        assert!(!paged.is_code_materialized());
    }

    // Fail closed when a capped plan carries an unsupported stdlib call.
    let unsupported = Stdlib::ALL
        .into_iter()
        .find(|&f| !exact_core_eval::calls::supports(f))
        .expect("an unsupported stdlib entry");
    let mut builder = PlanBuilder::from_plan(over_count.clone());
    let num = builder.primitive(TypeKind::Number);
    let mut call_asm = Asm::new();
    for _ in 0..unsupported.arity() {
        call_asm.number(0.0);
    }
    call_asm.call(unsupported);
    let call_code = builder.code(call_asm);
    builder.derive("bad_call", num, call_code);
    let bad_call = builder.finish().unwrap();
    let err = exact_core_link::emit(&bad_call).unwrap_err();
    assert!(err.contains(unsupported.name()), "{err}");

    // Fail closed when a capped plan carries an invalid opcode byte.
    let mut bad_opcode = over_count;
    let last_offset = bad_opcode.derives.last().unwrap().body.offset as usize;
    bad_opcode.code.to_mut()[last_offset] = u8::MAX;
    assert!(exact_core_link::emit(&bad_opcode).is_err());
}

fn assert_capped(links: &str) {
    assert!(links.contains("exact_core::vm::bodies::contains::<false>"));
    assert!(!links.contains("exact_core_eval::lower("));
    assert_eq!(links.matches("exact_core_eval::op::number").count(), 1);
    assert!(!links.contains("exact_core_eval::calls::"));
    assert!(links.contains("opcodes: |_| true,"));
    assert!(!links.contains("exact_core_eval::Step {"));
    assert!(!links.contains("lower: exact_core_eval::lower"));
}

#[test]
fn medium_and_small_plans_keep_static_body_tables() {
    let medium = plan_with_literal_bodies(300);
    let medium_links = exact_core_link::emit(&medium).unwrap();
    assert!(medium_links.contains("static BODIES:"));
    assert!(medium_links.contains("exact_core_eval::Step {"));
    assert!(medium_links.contains("opcodes: |_| true,"));
    assert!(!medium_links.contains("exact_core_eval::lower"));

    let at_cap = plan_with_literal_bodies(4_096);
    let at_cap_links = exact_core_link::emit(&at_cap).unwrap();
    assert!(at_cap_links.contains("exact_core_eval::Step {"));
    assert!(!at_cap_links.contains("exact_core_eval::lower"));

    let calls = contract::compile(include_str!("../fixtures/products/calls.contract")).unwrap();
    let calls_links = exact_core_link::emit(&calls).unwrap();
    assert_eq!(calls_links, include_str!("../fixtures/products/calls.expr"));
    assert!(!calls_links.contains("exact_core_eval::lower"));

    let hello_path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/hello/app.contract");
    let hello = contract::compile_path(&hello_path).unwrap();
    let hello_links = exact_core_link::emit(&hello).unwrap();
    assert!(!hello_links.contains("exact_core_eval::lower"));
    assert!(!hello_links.contains("static BODIES:"));
}

#[test]
fn only_a_named_zone_lookup_links_time_zone_rules() {
    let source = r#"component App:
  state at = 1772944200000
  view:
    text formatDate(at, utcOffsetAt(at, "America/New_York") ?? 0, "iso")
"#;
    let lookup = r#"utcOffsetAt(at, "America/New_York") ?? 0"#;
    let plan = contract::compile(source).unwrap();
    let fixed = contract::compile(&source.replace(lookup, "-300")).unwrap();
    assert!(fixed.time_zones.is_empty());
    assert_eq!(plan.time_zones.len(), 1);
    assert!(plan.bytes(plan.time_zones[0].rules).starts_with(b"TZif"));
    let dynamic = source
        .replace("\"America/New_York\"", "time.timeZone")
        .replace("  view:", "  resource time = exactTime()\n  view:");
    let encoded = contract::compile(&dynamic).unwrap().encode();
    let decoded = Plan::decode(&encoded).unwrap();
    let rules = |name: &str| {
        decoded
            .time_zones
            .iter()
            .find(|row| decoded.str(row.name) == name)
            .unwrap()
            .rules
    };
    assert_eq!(rules("america/new_york"), rules("us/eastern"));
    assert_ne!(rules("america/new_york"), rules("utc"));
    for (p, needed) in [(&plan, true), (&fixed, false)] {
        for links in [
            exact_core_link::emit_android(p),
            exact_core_link::emit(p),
            exact_core_link::emit_appkit(p, false, false, true, false),
            exact_core_link::emit_uikit(p, false, false, true, false),
        ] {
            assert_eq!(links.unwrap().contains("calls::utc_offset_at"), needed);
        }
    }
    for bad in [
        "utcOffsetAt(at)",
        "utcOffsetAt(at, 0)",
        r#"utcOffsetAt("0", "UTC")"#,
    ] {
        assert!(contract::compile(&source.replace(lookup, &format!("{bad} ?? 0"))).is_err());
    }
}
