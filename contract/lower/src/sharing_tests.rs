use super::*;

fn lower_metered(source: &str, meter: SharingMeter) -> (exact_plan::Plan, SharingMeter) {
    let file = contract_syntax::parse(source).unwrap();
    let checked =
        contract_types::check_all_expanded(&file, false, crate::tags::style, None).unwrap();
    contract_analyze::check(&checked).unwrap();
    lower_checked(&checked, meter)
}

fn lower_checked(
    checked: &contract_types::Checked<'_>,
    mut meter: SharingMeter,
) -> (exact_plan::Plan, SharingMeter) {
    let mut cx = crate::cx::LowerCx::default();
    let (plan, _) = crate::lower_with_sites(
        checked.file,
        &checked.types,
        &checked.expanded,
        &[],
        (None, Vec::new()),
        crate::sites::CaptureSites::None,
        crate::Profile::Web,
        None,
        None,
        None,
        &mut cx,
        None,
        Some(&mut meter),
    )
    .unwrap();
    (plan, meter)
}

fn composed_app(uses: usize) -> String {
    let mut source = String::from("component App\n  state base = 1\n  view\n    column\n");
    for i in 0..uses {
        source.push_str(&format!("      Row(n=base + {i})\n"));
    }
    source.push_str(
        "\ncomponent Row\n  props\n    n: number\n  derive doubled = n * 2\n  view\n    row\n      text `${doubled}`\n      text `${doubled + 1}`\n",
    );
    source
}

#[test]
fn shared_expression_probes_scale_linearly_and_refuse_global_scan() {
    for uses in [8, 32, 128] {
        let source = composed_app(uses);
        let (clean_plan, clean) = lower_metered(&source, SharingMeter::default());
        assert!(clean.reads > 0 && clean.max_bucket >= 1);
        let bound = clean.reads * (clean.max_depth + 1) * clean.max_bucket;
        assert!(
            clean.visits <= bound,
            "uses={uses}: visits {} exceeded bound {} (reads={}, depth={}, max_bucket={})",
            clean.visits,
            bound,
            clean.reads,
            clean.max_depth,
            clean.max_bucket,
        );
        assert!(
            clean.probes <= clean.reads * (clean.max_depth + 1),
            "uses={uses}: probes {} exceeded reads*(depth+1)={}",
            clean.probes,
            clean.reads * (clean.max_depth + 1),
        );
        let (seeded_plan, seeded) = lower_metered(
            &source,
            SharingMeter {
                global_bucket_seed: true,
                ..Default::default()
            },
        );
        assert_eq!(clean_plan.encode(), seeded_plan.encode());
        let seeded_bound = seeded.reads * (seeded.max_depth + 1) * seeded.max_bucket;
        assert!(
            seeded.visits > seeded_bound,
            "uses={uses}: global_bucket_seed must fail the linear bound (visits={}, bound={})",
            seeded.visits,
            seeded_bound,
        );
    }
}

#[test]
fn shared_expression_keeps_siblings_isolated_and_respects_callback_shadowing() {
    // Two sibling instances of the same component with distinct prop arguments
    // must never share across sibling buckets; the wrong-sibling seed alters
    // the compiled plan bytes.
    let siblings = composed_app(4);
    let (clean_plan, _) = lower_metered(&siblings, SharingMeter::default());
    let (wrong_plan, _) = lower_metered(
        &siblings,
        SharingMeter {
            wrong_sibling_seed: true,
            ..Default::default()
        },
    );
    assert_ne!(
        clean_plan.encode(),
        wrong_plan.encode(),
        "wrong_sibling_seed must produce a distinct plan from clean ancestor-scoped sharing",
    );

    // Callback shadowing: an arrow parameter with the same name as a captured
    // prop/state inside a shared thunk expression must not reuse the outer thunk.
    let shadowed = "\
component App
  state xs: number[] = [1, 2, 3]
  state x = 10
  view
    column
      Badge(v=x + 1, items=xs)

component Badge
  props
    v: number
    items: number[]
  view
    column
      text `${v}`
      text `${v + 1}`
      text `${items.map(x => x + 1).length}`
";
    let (shadow_plan, _) = lower_metered(shadowed, SharingMeter::default());
    // The `x + 1` inside `items.map(x => x + 1)` must not compile to `LoadDerive`
    // for `v`'s shared thunk; it must read the arrow's local parameter instead.
    let uses_local_in_map = shadow_plan.bindings.iter().any(|b| {
        let bytes = shadow_plan.code(b.expr);
        bytes.contains(&(exact_plan::Opcode::LoadLocal as u8))
    });
    assert!(
        uses_local_in_map,
        "callback parameter `x` must shadow outer `x` and remain a local load"
    );
}

#[test]
fn path_choice_visits_each_arm_once_even_when_only_a_suffix_matches() {
    let source = r#"routes nav:
  home "/"
    red "/red/:id"
    blue "/blue/:id"
component App:
  state flag = false
  state item = "a"
  state other = "b"
  action visit:
    nav = push(nav, flag ? path("red", other) : path("blue", item))
  view:
    button "Visit" press=visit
"#;
    for n in [8, 32, 128] {
        for split in [1, n / 2, n - 1] {
            // Build the chain in the AST. The parser admits 64 nested expressions.
            let file = contract_syntax::parse(source).unwrap();
            let mut checked =
                contract_types::check_all_expanded(&file, false, crate::tags::style, None).unwrap();
            let contract_syntax::Stmt::Assign {
                expr: Expr::Call(_, args, _),
                ..
            } = &mut checked.expanded.root.actions[0].body[0]
            else {
                unreachable!()
            };
            let Expr::Ternary(test, red, blue, span) = args.pop().unwrap() else {
                unreachable!()
            };
            let mut choice = blue.clone().into_inner();
            for i in (0..n - 1).rev() {
                let path = if i < split { &red } else { &blue };
                choice = Expr::Ternary(
                    test.clone(),
                    path.clone(),
                    contract_syntax::Part::new(choice),
                    span,
                );
            }
            args.push(choice);
            let (plan, meter) = lower_checked(&checked, SharingMeter::default());
            assert_eq!(meter.path_arms, n, "{n} paths, split at {split}");
            assert_eq!(crate::routes::encoders(&plan), split + 1);
        }
    }
}
