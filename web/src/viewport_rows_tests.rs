use super::*;
use exact_plan::{ResourcesId, ResourcesRow};

fn compiled() -> exact_plan::Plan {
    contract::compile("type Viewport = {\n  width: number,\n}\ncomponent App:\n  resource viewport = exactViewport() as shape Viewport\n  view:\n    text `${viewport.width}`\n").unwrap()
}

#[test]
fn seeded_transactional_sample_requires_commit_and_rollback_hooks() {
    let plan =
        contract::compile(include_str!("../tests/fixtures/viewport/gated.contract")).unwrap();
    let plan = Plan::new(&plan);
    let runtime = crate::mutation::full_transaction();
    for blur in [false, true] {
        plan.facts.route_blur.set(blur);
        let wire = |source| platform_wire(&plan, source);
        let wired = wire(runtime.clone()).unwrap();
        assert_eq!(wired.contains("putBack(saved);prepared=view();"), !blur);
        for anchor in [
            "const saved=snapshot();",
            "commitView();",
            "putBack(saved);forced.clear();",
        ] {
            for replacement in [String::new(), anchor.repeat(2)] {
                assert!(wire(runtime.replace(anchor, &replacement))
                    .unwrap_err()
                    .contains(anchor));
            }
        }
    }
}

#[test]
fn seeded_platform_counter_hooks_require_one_anchor() {
    let wire = |source: &str| platform_helpers(source, true, false, true, false);
    assert!(wire(PLATFORM_RUNTIME).is_ok());
    for anchor in [
        "/*platform.sample*/",
        "/*platform.capability*/",
        "/*platform.indices*/",
        "/*platform.index-invalid*/",
        "/*platform.turn-facts*/",
        "/*platform.gate-read*/",
        "/*platform.gate-dirty*/",
        "/*platform.replay*/",
        "/*platform.gate*/",
    ] {
        for replacement in [String::new(), anchor.repeat(2)] {
            assert!(
                wire(&PLATFORM_RUNTIME.replace(anchor, &replacement)).is_err(),
                "{anchor}"
            );
        }
    }
}

#[test]
fn viewport_refusals_name_the_condition_and_its_fix() {
    type RefusalCase = (fn(&mut ResourcesRow), &'static str, &'static str);

    let compiled = compiled();
    let cases: [RefusalCase; 7] = [
        (|r| r.args.len = 1, "arguments", "Call exactViewport()"),
        (|r| r.keep = true, "keep", "Remove keep"),
        (
            |r| r.reader = true,
            "store reader",
            "answered by exactViewport()",
        ),
        (
            |r| r.initial.len = 1,
            "initial value",
            "let the document answer",
        ),
        (
            |r| r.placeholder = Some(ResourcesId(0)),
            "placeholder",
            "Remove the else clause",
        ),
        (
            |r| r.placeholder_value.len = 1,
            "placeholder",
            "Remove the else clause",
        ),
        (|r| r.each.len = 1, "request family", "inside the component"),
    ];
    for development in [false, true] {
        let mut plan = Plan::new(&compiled);
        plan.facts.development = development;
        platform_row(&plan, &plan.resources[0]).unwrap();
        for (mutate, condition, fix) in cases {
            let mut row = plan.resources[0].clone();
            mutate(&mut row);
            let reason = platform_row(&plan, &row).unwrap_err();
            assert!(
                reason.contains(condition) && reason.contains(fix),
                "{reason}"
            );
        }
    }
}

#[test]
fn data_bake_cannot_turn_a_viewport_declaration_into_a_store_reader() {
    let mut plan = compiled();
    let before = plan.resources[0].clone();
    let mut baked = contract::bake(plan.clone(), ()).unwrap();
    assert_ne!(baked.resources[0].initial, before.initial);
    baked.resources[0].reader = true;
    assert!(platform_row(&Plan::new(&baked), &baked.resources[0]).is_err());
    preserve_viewport_rows(&mut plan, |plan| {
        *plan = baked;
        Ok::<_, ()>(())
    })
    .unwrap();
    assert_eq!(plan.resources[0], before);
    platform_row(&Plan::new(&plan), &plan.resources[0]).unwrap();
}

#[test]
fn viewport_reads_by_resource_separates_declarations_and_matches_merged() {
    let src = r#"type Size = { width: number }
type Scheme = { prefersColorScheme: string }
component App:
  resource size = exactViewport() as shape Size
  resource scheme = exactViewport() as shape Scheme
  derive wide = size.width >= 800
  view:
    column
      text (wide ? "wide" : "narrow")
      text scheme.prefersColorScheme
"#;
    let compiled = contract::compile(src).unwrap();
    let plan = Plan::new(&compiled);
    let merged = plan.viewport_reads();
    let by_res = plan.viewport_reads_by_resource();
    assert_eq!(by_res.len(), 2);
    let size_id = compiled
        .resources
        .iter()
        .position(|r| compiled.str(r.name) == "size")
        .map(|i| ResourcesId(i as u32))
        .unwrap();
    let scheme_id = compiled
        .resources
        .iter()
        .position(|r| compiled.str(r.name) == "scheme")
        .map(|i| ResourcesId(i as u32))
        .unwrap();
    let size_reads = &by_res[&size_id];
    let scheme_reads = &by_res[&scheme_id];
    let row = &compiled.resources[size_id.0 as usize];
    assert!(std::ptr::eq(
        declaration_reads(&plan, row).unwrap(),
        size_reads
    ));
    let width = size_reads.comparisons_for("width").unwrap();
    assert_eq!(width.len(), 1, "size.width >= 800 is its only comparison");
    assert!(size_reads.media().is_some() && !size_reads.reads("prefersColorScheme"));
    assert!(!scheme_reads.reads("width"));
    assert!(
        scheme_reads.media().is_none(),
        "scheme.prefersColorScheme read directly is Whole"
    );
    assert!(
        merged.media().is_none(),
        "merged reads must preserve Whole from scheme"
    );
}

#[test]
fn a_page_answers_its_name_and_refuses_a_field_by_what_it_answers() {
    let page = |field: &str, ty: &str, text: &str| {
        crate::expr_tests::build(&format!(
            "type Page = {{ platform: string, {field}: {ty} }}\ncomponent App:\n  resource page = exactPage() as shape Page\n  view:\n    text `${{page.platform}} ${{{text}}}`\n"
        ))
    };
    assert!(page("name", "string", "page.name")
        .unwrap()
        .contains("window.name"));
    let refused = page("persisted", "bool", "(page.persisted ? 1 : 0)").unwrap_err();
    assert!(refused.contains("exactPage().persisted"), "{refused}");
    assert!(refused.contains("It answers platform, "), "{refused}");
}
