use super::*;

fn transaction_template(source: &str, local: bool) -> Checked<String> {
    reference_transaction(source, local, true)
}

pub(crate) fn plan_transaction(plan: &Plan) -> String {
    reference_transaction(
        include_str!("mutation.js"),
        false,
        !crate::resource::sources::read_only(plan),
    )
    .unwrap()
}

pub(crate) fn full_transaction() -> String {
    transaction_template(include_str!("mutation.js"), false).unwrap()
}

#[test]
fn a_refused_turn_puts_back_every_note_of_the_guards() {
    let plan = contract::compile(
        r#"type Session = { signedIn: bool }
source load() -> Session:
  url "https://session.example/now"
source end() -> Session:
  method "POST"
  url "https://session.example/out"
routes nav:
  tab home "/" render=client
  tab account "/account" render=client:
    when session.signedIn else redirect login
  login "/login" render=client
component App:
  resource session = load() as shape Session else empty()
  mutation ended as shape Session
  action out:
    send ended = end()
    nav = reset(nav, "/login")
  view:
    button "Sign out" press=out
"#,
    )
    .unwrap();
    let hooks = std::collections::BTreeMap::from(
        guarded_turn(&crate::plan::Plan::new(&plan), false, "").unwrap(),
    );
    for (hook, notes) in [("guard", 4), ("hold", 3)] {
        let restored = &hooks[format!("/*{hook}.restore*/").as_str()];
        let saved = hooks[format!("/*{hook}.save*/").as_str()].split_terminator(',');
        let saved: Vec<_> = saved.map(|note| note.split_once(':').unwrap()).collect();
        assert_eq!(saved.len(), notes);
        for (name, note) in saved {
            assert!(
                restored.contains(&format!("{note}=saved.{name};")),
                "{note}"
            );
        }
    }
}

#[test]
fn only_an_app_that_resets_clears_the_answers_of_its_guards() {
    const CLEARS: &str = "row.pending=true;row.failed=false;";
    for (out, clears) in [("reset", true), ("go", false)] {
        let source = r#"type Session = { signedIn: bool }
source load() -> Session:
  url "https://session.example/now"
routes nav:
  home "/" render=client
    account "/account" render=client:
      when session.signedIn else redirect login
    login "/login" render=client
component App:
  resource session = load() as shape Session else empty()
  action out:
    nav = OUT(nav, "/login")
  view:
    button "Sign out" press=out
"#;
        let plan = contract::compile(&source.replace("OUT", out)).unwrap();
        let hooks = std::collections::BTreeMap::from(
            guarded_turn(&crate::plan::Plan::new(&plan), false, "").unwrap(),
        );
        assert_eq!(hooks["/*guard.enforce*/"].contains(CLEARS), clears, "{out}");
    }
}

#[test]
fn host_text_reads_keep_the_route_frame_without_touching_the_cache() {
    let host = include_str!("host-dev.js")
        .split_once("function hostProperty")
        .unwrap()
        .0;
    let host = crate::control_emission::select(
        host,
        &[
            ("frame", true),
            ("shaped", true),
            ("panes", true),
            ("lazy", false),
        ],
    );
    crate::tests::run_js(&format!(
        r#"
let hostReading=false, hits=0;
function kept(){{hits++;return 'cached'}}
{host}
const row=(items,k)=>{{const [parent]=items;return [{{attrs:{{'data-testid':k}},text:parent}}]}};
const view=()=>[...kept('n0','title',[1,['outer']],row),...kept('n1','child',[1,['outer']],row,['inner'])];
const read=id=>hostTexts(hostFind(hostReadRows(),id))[0];
if(read('title')!=='outer')throw Error('missing enclosing row');
if(read('child')!=='inner')throw Error('explicit row');
if(hits||hostReading||kept()!=='cached'||hits!==1)throw Error('cache changed');
"#
    ));
}

#[test]
fn seeded_omitted_style_hooks_refuse_absent_and_duplicate_anchors() {
    let runtime = include_str!("host-dev.js");
    for anchor in [STYLE_LOOKUP, STYLE_READ] {
        for replacement in [String::new(), anchor.repeat(2)] {
            let seeded = runtime.replace(anchor, &replacement);
            assert_ne!(runtime, seeded);
            let refusal = omitted_style_runtime(&seeded).unwrap_err();
            assert!(refusal.contains(&format!("{anchor:?}")), "{refusal}");
        }
    }
}

#[test]
fn seeded_member_target_hooks_refuse_absent_and_duplicate_anchors() {
    let runtime = include_str!("host-dev.js");
    for changed in [
        runtime.replace(MEMBER_TARGET, ""),
        runtime.replace(MEMBER_TARGET, &MEMBER_TARGET.repeat(2)),
    ] {
        assert!(
            crate::active::events::replace_once(&changed, MEMBER_TARGET, "member-family")
                .unwrap_err()
                .contains(MEMBER_TARGET)
        );
    }
}

#[test]
fn large_inspector_tables_preserve_inline_text_and_source_locations() {
    let site = serde_json::json!({"file":"it's\\quoted</script>\u{2028}漢.contract","line": 19});
    let sites = vec![site; 4096];
    assert!(site_chunks(&sites).count() > 1);
    let inline = |rows: &[serde_json::Value]| Inspector::tables(rows, &BTreeMap::new(), 1);
    assert_eq!(
        inline(&[]).declarations,
        "let hostSites=[];const hostStyles={};"
    );
    let mut census = Census::default();
    census.inspector_documents = 1;
    census.inspector = Some(inline(&sites));
    let mut script = String::from("{console.log(JSON.stringify(hostSites))}");
    install_inspector(&mut census, &mut script, 1, true);
    assert!(census.inspector.is_none());
    assert!(script.starts_with("{let hostSites=JSON.parse("));
    assert!(!script.contains("</script>"));
    let output = crate::tests::run_js(&script);
    assert_eq!(
        serde_json::from_slice::<Vec<serde_json::Value>>(&output).unwrap(),
        sites
    );
}

#[test]
fn workers_share_the_published_inspector_table() {
    let mut site = crate::provenance::Site::default();
    site.patch().tokens = Some(vec![("color", "a".repeat(1024))]);
    let inspector = Inspector::new(&vec![site; 256], &Default::default(), 2, false, false);
    let worker = inspector.clone();
    let script = |i: &Inspector| match i.asset.as_deref().unwrap() {
        InspectorAsset::Script(js) => js.as_ptr(),
        InspectorAsset::Positions { .. } => panic!("expected the shared script"),
    };
    let shared = script(&inspector);
    assert_eq!(shared, script(&worker));
    drop(worker);
    let mut files = Default::default();
    inspector.publish(&mut files, Default::default());
    assert_eq!(shared, files.values().next().unwrap().as_ptr());
}

#[test]
fn seeded_mount_admission_requires_one_template_point() {
    let compiled = contract::compile("component App\n  view\n    text \"Mount\"\n").unwrap();
    let plan = crate::plan::Plan::new(&compiled);
    let anchor = "/*resource.mount*/";
    for template in [include_str!("mutation.js"), include_str!("resource.js")] {
        for replacement in [String::new(), anchor.repeat(2)] {
            let seed = template.replacen(anchor, &replacement, 1);
            assert!(crate::resource::request_mount(&seed, &plan)
                .unwrap_err()
                .contains(anchor));
        }
    }
}

#[test]
fn seeded_checkpoint_requires_each_save_and_restore_once() {
    let source = include_str!("../tests/fixtures/covered-owned-version.contract");
    let compiled = contract::compile(source).unwrap();
    let plan = crate::plan::Plan::new(&compiled);
    let kept = crate::routes::InstanceSlots::select(&plan, true, true).unwrap();
    let slots = crate::routes::InstanceSlots::default();
    for writes in [false, true] {
        let template = whole_template(include_str!("mutation.js"), writes);
        let wire = |source: &str| super::checkpoint(source, false, true, Some(&slots));
        let instances = "instances:[...routeLocals].map(([k,v])=>[k,{...v}])";
        let installed = wire(&template).unwrap();
        assert!(installed.contains(&format!(",{instances}}};")));
        assert!(installed.contains("routeLocals=new Map(saved.instances);}"));
        let retained = super::checkpoint(&template, false, false, Some(&kept)).unwrap();
        assert!(retained.contains(&format!("kept:keptBegin(),{instances}}};")));
        assert!(
            retained.contains("routeLocals=new Map(saved.instances);keptFinish(saved.kept,true);}")
        );
        let local = super::checkpoint(&template, true, false, Some(&kept)).unwrap();
        let local = crate::routes::select_template(&local, "delivery", false);
        assert!(local.contains(&format!("slots:read(),/*guard.save*//*hold.save*//*split-push.save*/kept:keptBegin(),{instances}}};")));
        let plain = super::checkpoint(&template, false, false, None).unwrap();
        assert!(!plain.contains("routeLocals"));
        for name in [
            "late-save",
            "late-restore",
            "instance-save",
            "instance-restore",
        ] {
            let anchor = format!("/*control.{name}*/");
            for replacement in [String::new(), anchor.repeat(2)] {
                let seed = template.replacen(&anchor, &replacement, 1);
                assert!(wire(&seed).unwrap_err().contains(&anchor));
            }
        }
    }
}

#[test]
fn a_deferred_publication_with_a_fetch_row_keeps_delivery_helpers() {
    let app = tempfile::tempdir().unwrap();
    let app_path = app.path().canonicalize().unwrap();
    let entry = app_path.join("app.contract");
    let source = include_str!("../tests/route-loading/app.contract").replace(
        "component App:\n",
        concat!(
            "type Answer = {\n  label: string,\n}\n",
            "source unused() -> Answer:\n  url \"https://effects.invalid/answer\"\n",
            "component App\n  resource unread = unused() when false as shape Answer else empty()\n"
        ),
    );
    std::fs::write(&entry, source).unwrap();
    std::fs::write(
        app_path.join("app.json"),
        include_str!("../tests/route-loading/app.json"),
    )
    .unwrap();
    let mut checked = contract::compile_path_mapped_with_omissions(&entry, false).unwrap();
    assert_eq!(checked.0.fetches.len(), 1);
    assert_eq!(checked.0.resources.len(), 1);
    assert!(checked.0.mutations.is_empty());
    // The source row is enough to require delivery selection, even with no consumer.
    checked.0.resources = Default::default();
    let mut plan = crate::plan::Plan::new(&checked.0);
    let incorrectly_local = local_request_rows(&plan).unwrap_err();
    assert!(
        incorrectly_local.contains("omits request delivery for unused"),
        "{incorrectly_local}"
    );
    plan.facts.development = true;
    plan.facts.covered_regions.set(true);
    check_fetch_only_turn(&plan);
    let site = crate::prepare_checked(
        &crate::tests::options(&app_path, &app_path.join("site")),
        &mut crate::census::Census::default(),
        Some(&checked),
    )
    .unwrap_or_else(|findings| panic!("{findings:?}"));
    let regions = site
        .regions
        .expect("the scalar routes defer their templates");
    let path = regions["continuation"]
        .as_str()
        .unwrap()
        .trim_start_matches('/');
    let script = std::str::from_utf8(&site.files[path]).unwrap();
    for helper in ["routeGates", "deliver", "release", "land"] {
        assert!(
            script.contains(&format!("function {helper}(")),
            "continuation omits {helper}"
        );
    }
    assert!(!script.contains("schedule("));
}

fn check_fetch_only_turn(plan: &crate::plan::Plan) {
    let session = crate::routes::session(plan, Default::default()).unwrap();
    let gates = &session[session.find("function routeGates(){").unwrap()..];
    let gates = &gates[..gates.find("navigation.addEventListener(").unwrap()];
    let turn = route_turn(plan, plan_transaction(plan), [false; 2], false).unwrap();
    let runtime =
        crate::resource::sources::wire(plan, turn, &Default::default(), false, true).unwrap();
    let runtime = &runtime[..runtime.find("addEventListener('pagehide'").unwrap()];
    let check = r#"
let nav,commits=0;
const resources=[],read=()=>[],restore=()=>{},view=()=>{},patch=()=>{},r={};
function routeCommit(){commits++}
if(turn(()=>{})!=='Accepted')throw turn.error;
if(commits!==1)throw Error('the first turn did not commit once');
"#;
    crate::tests::run_js(&format!("{runtime}{gates}{check}"));
}

#[test]
fn seeded_resource_delivery_keeps_replies_without_a_mutation_queue() {
    let emit = |writes| whole_template(include_str!("mutation.js"), writes);
    let resources = emit(false);
    let mutations = emit(true);
    let direct = request_template(include_str!("mutation.js"), |choice| {
        matches!(
            choice,
            "trace" | "forced" | "resources" | "queues" | "mixed" | "reads" | "writes"
        )
    });
    assert!(direct.contains("function send("));
    assert!(direct.contains("function land(){return verdict='Accepted';}"));
    assert!(!direct.contains("turn(m.then)"));
    for runtime in [&resources, &mutations, &direct] {
        for shared in [
            "function release(",
            "function deliver(",
            "row.value=answer.value",
        ] {
            assert!(runtime.contains(shared), "{shared}");
        }
    }
    for queued in [
        "function schedule(",
        "wake=null",
        "sample=",
        "function send(",
        "function basis(",
        "function sync(",
        "sync();gates();",
        "function scan(",
        "sequence=saved.sequence",
        "mutations:mutations.map",
        "function conclude(",
        "mutation.waiting",
        "mutation.due=sample()",
        "turn(m.then)",
    ] {
        assert!(!resources.contains(queued), "{queued}");
        assert!(mutations.contains(queued), "{queued}");
    }
}

#[test]
fn the_transaction_selects_owners_failure_handlers_and_newest_sends() {
    let emit = |chosen: &[&str]| {
        let source = request_template(include_str!("mutation.js"), |choice| {
            choice == "writes" || chosen.contains(&choice)
        });
        super::super::kept::plain(&crate::routes::select_template(&source, "delivery", true))
    };
    let newest = emit(&[]);
    let queued = emit(&["queues", "scheduled"]);
    let handled = emit(&["queues", "scheduled", "handlers"]);
    let prepared = emit(&["queues", "scheduled", "handlers", "preparation"]);
    let owned = emit(&["queues", "scheduled", "owners"]);
    for (text, expected) in [
        (
            "mutation.active=[head];",
            [true, false, false, false, false],
        ),
        ("m.waiting", [false, true, true, true, true]),
        ("recordReply(", [false, false, true, true, false]),
        ("stopLanding()", [false, false, true, true, false]),
        ("function prepareSend(", [false, false, false, true, false]),
        ("startSend(m,head)", [false, false, false, true, false]),
        ("observed(m,e)", [false, false, false, false, true]),
        ("mutationPending(m)", [false, false, false, false, true]),
        ("resources", [false, true, true, true, true]),
    ] {
        let found = [&newest, &queued, &handled, &prepared, &owned].map(|s| s.contains(text));
        assert_eq!(found, expected, "{text}");
    }
    // Every choice of the template is resolved.
    for runtime in [&newest, &queued, &handled, &prepared, &owned] {
        assert!(!runtime.contains("{*/"), "{runtime}");
    }
    let continuation = emit(&["scheduled"]);
    assert!(continuation.contains("turn(m.then)"));
    assert!(!continuation.contains("m.waiting"));
    for runtime in [&continuation, &queued, &handled, &prepared, &owned] {
        let (_, land) = runtime.split_once("function land(){").unwrap();
        let (body, _) = land.split_once("return verdict=result;").unwrap();
        assert!(!body.contains('\n'), "uncompacted scheduler: {body}");
    }
}

#[test]
fn seeded_local_control_selection_requires_the_declared_delivery_alternatives() {
    let source = whole_template(include_str!("mutation.js"), true);
    let local = transaction_template(&source, true).unwrap();
    let full = transaction_template(&source, false).unwrap();
    for hook in [
        "function deliver(",
        "resources:resources.map",
        "resources.splice(0,resources.length,...saved.resources)",
        "mutations:mutations.map",
        "Object.assign(m,saved.mutations[i])",
    ] {
        assert!(!local.contains(hook), "{hook}");
        assert!(full.contains(hook), "{hook}");
    }
    for hook in ["slots:read()", "restore(saved.slots)"] {
        assert!(local.contains(hook), "{hook}");
        assert!(full.contains(hook), "{hook}");
    }
    for marker in DELIVERY_MARKERS {
        for replacement in [String::new(), marker.repeat(2)] {
            let seed = source.replacen(marker, &replacement, 1);
            assert!(transaction_template(&seed, true)
                .unwrap_err()
                .contains("delivery alternatives"));
        }
    }
}

#[test]
fn seeded_reply_recovery_requires_one_template_point() {
    let source = include_str!("mutation.js");
    let anchor = "/*reply.recovery*/";
    for reply_source in [false, true] {
        for reply_cause in [false, true] {
            let runtime = super::reply_recovery(source, reply_source, reply_cause).unwrap();
            assert_eq!(runtime.contains(",verdict=result):"), reply_source);
            assert_eq!(
                runtime.contains("reply.refused?.(turn.error)"),
                reply_source && reply_cause
            );
        }
        for replacement in [String::new(), anchor.repeat(2)] {
            let seed = source.replacen(anchor, &replacement, 1);
            assert!(super::reply_recovery(&seed, reply_source, false)
                .unwrap_err()
                .contains(anchor));
        }
    }
}

#[test]
fn seeded_host_reply_requires_one_template_point() {
    let source = include_str!("host-dev-end.js");
    let anchor = "/*reply.host*/";
    for reply_source in [false, true] {
        let runtime = super::host_reply(source, reply_source).unwrap();
        assert_eq!(runtime.contains("reply_commit_refused"), reply_source);
        for replacement in [String::new(), anchor.repeat(2)] {
            let seed = source.replacen(anchor, &replacement, 1);
            assert!(super::host_reply(&seed, reply_source)
                .unwrap_err()
                .contains(anchor));
        }
    }
}

#[test]
fn seeded_routed_turn_disallows_absent_and_duplicate_template_points() {
    let plan = contract::compile("component App\n  view\n    text \"Gate\"\n").unwrap();
    let runtime = transaction_template(include_str!("mutation.js"), false).unwrap();
    let mut plan = crate::plan::Plan::new(&plan);
    plan.facts.route_options.slide = true;
    for blur in [false, true] {
        plan.facts.route_blur.set(blur);
        assert!(route_turn(&plan, runtime.clone(), [false; 2], false).is_ok());
        for anchor in [
            "const saved=snapshot();",
            "gates();",
            "commitView();",
            "function commitView(){patch(r,prepared);}",
            "return {slots:read(),",
            "restore(saved.slots);",
        ] {
            for replacement in [String::new(), anchor.repeat(2)] {
                assert!(route_turn(
                    &plan,
                    runtime.replace(anchor, &replacement),
                    [false; 2],
                    false
                )
                .unwrap_err()
                .contains(anchor));
            }
        }
    }
}

#[test]
fn persisted_slots_need_one_commit_point() {
    let runtime = include_str!("mutation.js");
    let marker = "/*persist.commit*/";
    for replacement in [String::new(), marker.repeat(2)] {
        let changed = runtime.replace(marker, &replacement);
        let refusal = crate::web_persist::wire_commit(true, &changed).unwrap_err();
        assert!(refusal.contains(marker), "{refusal}");
    }
}

#[test]
fn seeded_window_turn_requires_the_draft_and_acceptance_points() {
    let compiled = contract::compile(
        "component App\n  state axis = \"density\"\n  action flip\n    setMode(axis, \"roomy\")\n  view\n    button \"Flip\" press=flip\n",
    )
    .unwrap();
    let plan = crate::plan::Plan::new(&compiled);
    let runtime = full_transaction();
    let wire = |template| crate::window_mode::turn(&plan, template, false, &Default::default());
    let installed = wire(runtime.clone()).unwrap();
    assert!(installed.contains("commitView();/*cache.accept*/publishMode(mode);"));
    for anchor in [
        "/*mode.begin*/",
        "/*mode.body*/",
        "/*mode.accept*/",
        "/*mode.restore*/",
        "/*mode.refuse*/",
        "/*mode.publish*/",
    ] {
        assert_eq!(runtime.matches(anchor).count(), 1);
        for replacement in [String::new(), anchor.repeat(2)] {
            let seed = runtime.replacen(anchor, &replacement, 1);
            let reason = wire(seed).unwrap_err();
            assert!(reason.contains(anchor), "{reason}");
        }
    }
}

mod admission {
    use crate::regressions_tests::{fixture, refused};

    #[test]
    fn mutation_assignments_only_conflict_with_sends_to_the_same_slot() {
        let source = r#"source save(id: string) -> string:
  url "https://requests.example/save/{id}"
  method "POST"
component App:
  state id = "draft"
  mutation first as shape string
  mutation second as shape string
  action submit:
    first = none
    send second = save(id)
  view:
    button "Submit" press=submit
"#;
        let conflict = source.replace("first = none", "second = none");
        for development in [false, true] {
            let (_app, mut request) = fixture(source);
            request.development = development;
            let result = crate::build(&request);
            assert_eq!(result.exit_code, 0, "{:?}", result.findings);

            let (_app, mut request) = fixture(&conflict);
            request.development = development;
            refused(
                &request,
                "cannot send and assign the same mutation (`second`)",
            );
        }
    }

    #[test]
    fn a_mutation_can_be_sent_in_one_branch_and_assigned_in_another() {
        let source = r#"source save(id: string) -> string:
  url "https://requests.example/save/{id}"
  method "POST"
component App:
  state more = true
  mutation saved as shape string
  action next:
    if more:
      send saved = save("a")
    else:
      clear()
  action clear:
    saved = none
  view:
    button "Next" press=next
"#;
        for development in [false, true] {
            let (_app, mut request) = fixture(source);
            request.development = development;
            let result = crate::build(&request);
            assert_eq!(result.exit_code, 0, "{:?}", result.findings);
            for (from, to) in [
                ("      clear()\n", "      clear()\n    clear()\n"),
                ("    if more:", "    clear()\n    if more:"),
            ] {
                let (_app, mut request) = fixture(&source.replace(from, to));
                request.development = development;
                refused(
                    &request,
                    "cannot send and assign the same mutation (`saved`) in one run",
                );
            }
        }
    }
}

#[test]
fn the_inspector_only_lists_touch_callout_when_bound() {
    for attr in ["", " -webkit-touch-callout=\"none\""] {
        let compiled = contract::compile(&format!(
            "component App:\n  view:\n    text \"Hold\"{attr}\n"
        ))
        .unwrap();
        let mut schema = String::new();
        push_host_style_schema(&Plan::new(&compiled), &mut schema);
        assert_eq!(schema.contains("\"touch_callout\":"), !attr.is_empty());
    }
}

#[test]
fn buffered_writes_settle_once_and_roll_back_together() {
    let compiled =
        contract::compile(include_str!("../../apps/web-fixture/requests/app.contract")).unwrap();
    let helper = crate::tx_opt::apply_write(&Plan::new(&compiled), false);
    let runtime = transaction_template(include_str!("mutation.js"), true)
        .unwrap()
        .replace("/*mode.body*/", "body();");
    let check = r#"
const writes=[-1,-1];
let slots=[0,0], installs=0;
const read=()=>slots.slice(), restore=a=>{slots=a;installs++};
const r={},view=()=>read(),patch=(_,a)=>{if(a[0]<0)throw Error('refused')};
if(turn(()=>{write(0,1);slots[1]=2;write(0,3)})!=='Accepted')throw turn.error;
if(String(slots)!=='3,2'||installs!==1)throw Error('expected one install, got '+installs);
if(turn(()=>{write(0,-1);write(1,4)})!=='CommitRefused'||String(slots)!=='3,2')throw Error('rollback');
if(turn(()=>{})!=='Accepted'||installs!==3)throw Error('empty turn');
"#;
    crate::tests::run_js(&format!("{runtime}{helper}{check}"));
}

#[test]
fn inspector_positions_cover_state_outside_the_first_document() {
    let source = r#"routes nav:
  home "/" render=build
  orders "/orders" render=build
component App:
  state count = 0
  view:
    column:
      if top(nav).name == "orders":
        text count.toString()
"#;
    let compiled = contract::compile(source).unwrap();
    let plan = Plan::new(&compiled);
    let mut census = Census::default();
    census.dev_site = Some(Default::default());
    census.inspector_documents = 2;
    stages::host_session(&plan, &mut census, &mut String::new(), &[], (true, false)).unwrap();
    assert!(census.inspector.unwrap().positions().is_some());
}
