use super::*;
#[test]
fn seeded_unread_filter_and_resource_remapping_are_required() {
    let source = r#"type Window = { width: number }
source load() -> string:
  url "https://viewport.example/value"
component App:
  resource viewport = exactViewport() as shape Window
  resource answer = load() as shape string
  resource feed = read(cursor)
    pages cursor: string
    next page => some(page)
    limit 3
    as shape string
  mutation save as shape string refreshes answer
  view:
    text answer
"#;
    for seed in ["", "keep", "index", "page"] {
        let mut plan = contract::compile(source).unwrap();
        if seed != "keep" {
            omit_unread_viewport(&mut plan);
        }
        if seed == "index" {
            plan.mutation_refreshes[0].resource.0 += 1;
        }
        if seed == "page" {
            plan.resource_pages[0].resource.0 += 1;
        }
        let accepted = plan.resources.len() == 2
            && plan.resource_pages[0].resource.0 == 1
            && plan.mutation_refreshes[0].resource.0 == 0
            && plan.redecode().is_ok();
        assert_eq!(
            accepted,
            seed.is_empty(),
            "unread resource or stale reference: {seed}"
        );
    }
}
#[test]
fn a_guard_keeps_its_source_when_an_unread_viewport_leaves() {
    let source = r#"type Window = { width: number }
type Session = { signedIn: bool }
source load() -> Session:
  url "https://viewport.example/value"
routes nav:
  home "/"
    when session.signedIn else redirect login
  login "/login"
component App:
  resource viewport = exactViewport() as shape Window
  resource session = load() as shape Session else empty()
  view:
    text top(nav).name
"#;
    let mut plan = contract::compile(source).unwrap();
    assert_eq!(plan.route_guard_resources(&plan.route_guards[0]), [1]);
    omit_unread_viewport(&mut plan);
    assert_eq!(plan.resources.len(), 1);
    assert_eq!(plan.route_guard_resources(&plan.route_guards[0]), [0]);
}
#[test]
fn only_a_guard_over_a_request_remembers_the_calls_of_a_sign_out() {
    let publish = |declaration: &str, guard: &str| {
        let source = format!(
            r#"type Page = {{ navigationType: string }}
type Session = {{ signedIn: bool }}
source load() -> Session:
  url "https://session.example/now"
source end() -> Session:
  method "POST"
  url "https://session.example/out"
routes nav:
  home "/" render=client
    when {guard} else redirect login
  login "/login" render=client
component App:
  resource {declaration}
  mutation ended as shape Session
  action out:
    send ended = end()
    nav = reset(nav, "/login")
  view:
    button "Sign out" press=out
"#
        );
        let plan = contract::compile(&source).unwrap();
        let plan = crate::plan::Plan::new(&plan);
        (
            guard_sources(&plan).len(),
            crate::routes::fence_calls(&plan),
            // An answer that the view refuses can still end the sign-out.
            retry_turn(&plan),
        )
    };
    let page = "page = exactPage() as shape Page";
    let session = "session = load() as shape Session else empty()";
    assert_eq!(
        publish(page, "page.navigationType == \"reload\""),
        (0, false, false)
    );
    assert_eq!(publish(session, "session.signedIn"), (1, true, true));
}

#[test]
fn seeded_scalar_gate_rows_require_both_insertion_points() {
    let compiled =
        contract::compile(include_str!("../tests/fixtures/viewport/data.contract")).unwrap();
    let plan = Plan::new(&compiled);
    let source = crate::mutation::full_transaction();
    assert!(scalar_gate_rows(&plan, &source).is_ok());
    for hook in ["/*gates.transition*/", "/*gates.request*/"] {
        for broken in [String::new(), hook.repeat(2)] {
            assert!(scalar_gate_rows(&plan, &source.replace(hook, &broken)).is_err());
        }
    }
}
#[test]
fn seeded_viewport_runtime_hooks_refuse_missing_or_duplicate_anchors() {
    let compiled =
        contract::compile(include_str!("../tests/fixtures/viewport/data.contract")).unwrap();
    let plan = Plan::new(&compiled);
    let runtime = crate::mutation::full_transaction();
    assert!(platform_wire(&plan, runtime.clone()).is_ok());
    for anchor in [
        "if(hidden)return 'OwnerGone';if(entry.status!==",
        "resources:resources.map(r=>({...r}))",
    ] {
        for replacement in [String::new(), format!("{anchor}{anchor}")] {
            assert!(
                platform_wire(&plan, runtime.replace(anchor, &replacement)).is_err(),
                "{anchor}"
            );
        }
    }
}
#[test]
fn viewport_paint_guard_is_a_standalone_script() {
    let compiled =
        contract::compile(include_str!("../tests/fixtures/viewport/data.contract")).unwrap();
    let plan = Plan::new(&compiled);
    let guarded = paint_guard(true, plan.viewport_reads(), false).unwrap();
    assert!(guarded.starts_with("<script>"));
    assert!(guarded.ends_with("</script>"));
    let seed = paint_guard(false, plan.viewport_reads(), false).unwrap_err();
    assert!(seed.contains("publish a standalone document"));
}
#[test]
fn viewport_mixed_reads_retain_comparisons_and_exclude_unread_fields() {
    for (width, printed) in [("640", "640"), ("1e300", "1e+300")] {
        let compiled = contract::compile(&format!(
            r#"type Window = {{ width: number, height: number }}
component App:
  resource viewport = exactViewport() as shape Window
  view:
    column:
      text (viewport.width >= {width} ? "Wide" : "Narrow")
      text `${{viewport.height}}`
"#
        ))
        .unwrap();
        let plan = Plan::new(&compiled);
        let row = platform_row(&plan, &plan.resources[0]).unwrap();
        assert!(
            row.contains(&format!("key:v=>JSON.stringify([v[0]>={printed},v[1]])")),
            "{row}"
        );
    }
}
