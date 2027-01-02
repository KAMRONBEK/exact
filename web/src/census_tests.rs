use super::*;
use crate::census::Census;
use crate::tests::options;
use std::path::{Path, PathBuf};

#[cfg(debug_assertions)]
#[derive(Default)]
pub(crate) struct RouterWork {
    pub(crate) metadata: std::sync::atomic::AtomicUsize,
    pub(crate) table_checks: std::sync::atomic::AtomicUsize,
    pub(crate) launch_visits: std::sync::atomic::AtomicUsize,
    pub(crate) indexes: std::sync::atomic::AtomicUsize,
    pub(crate) guard_scans: std::sync::atomic::AtomicUsize,
}

#[cfg(debug_assertions)]
impl RouterWork {
    pub(crate) fn counts(&self) -> (usize, usize, usize) {
        use std::sync::atomic::Ordering::Relaxed;
        (
            self.metadata.load(Relaxed),
            self.table_checks.load(Relaxed),
            self.launch_visits.load(Relaxed),
        )
    }
}

pub(crate) fn record_visit(counter: &std::cell::Cell<usize>) {
    counter.set(counter.get() + 1);
}

#[derive(Default)]
pub(crate) struct PublicationWork {
    pub(crate) asset_indexes: std::cell::Cell<usize>,
    pub(crate) asset_writers: std::cell::Cell<usize>,
    pub(crate) location_checks: std::cell::Cell<usize>,
    pub(crate) rebuild_location_table: bool,
    pub(crate) location_validation_visits: std::cell::Cell<usize>,
    pub(crate) location_lookup_visits: std::cell::Cell<usize>,
    pub(crate) scan_name_guards: bool,
    pub(crate) scan_route_siblings: bool,
    pub(crate) share_by_shells: bool,
    pub(crate) restrict_kept_documents: bool,
    pub(crate) count_publication_handlers: bool,
    pub(crate) route_candidates: std::cell::Cell<usize>,
    pub(crate) native_route_invariants: std::cell::Cell<usize>,
    pub(crate) native_route_actions: std::cell::Cell<usize>,
    pub(crate) native_route_timer_checks: std::cell::Cell<usize>,
    pub(crate) inline_timer_tables: bool,
    pub(crate) name_guard_evaluations: std::cell::Cell<usize>,
    pub(crate) name_guard_selections: std::cell::Cell<usize>,
    pub(crate) rebuild_router: bool,
    pub(crate) rebuild_evaluation_router: bool,
    #[cfg(debug_assertions)]
    pub(crate) routing: Option<std::sync::Arc<RouterWork>>,
    pub(crate) copied_route_rows: std::cell::Cell<usize>,
    pub(crate) rebuild_view_index: bool,
    pub(crate) dialog_row_scans: std::cell::Cell<usize>,
    pub(crate) argument_plans: std::cell::Cell<usize>,
    pub(crate) action_body_visits: std::cell::Cell<usize>,
    pub(crate) initializer_visits: std::cell::Cell<usize>,
    pub(crate) owner_paths: std::cell::Cell<usize>,
    pub(crate) selection_tables: std::cell::Cell<usize>,
    pub(crate) live_image_proofs: std::cell::Cell<usize>,
    pub(crate) row_subject_proofs: std::cell::Cell<usize>,
    pub(crate) arithmetic_scans: std::cell::Cell<usize>,
    pub(crate) route_hash_rows: std::cell::Cell<usize>,
    pub(crate) codec_builds: std::cell::Cell<usize>,
    pub(crate) scope_key_builds: std::cell::Cell<usize>,
    pub(crate) handler_node_visits: std::cell::Cell<usize>,
    pub(crate) route_handler_visits: std::cell::Cell<usize>,
    pub(crate) route_binding_visits: std::cell::Cell<usize>,
    pub(crate) url_subject_visits: std::cell::Cell<usize>,
    pub(crate) viewport_analyses: std::cell::Cell<usize>,
    pub(crate) decoded_locks: std::cell::Cell<usize>,
    pub(crate) input_body_decodes: std::cell::Cell<usize>,
    pub(crate) input_verdicts: std::cell::Cell<usize>,
    /// The nodes, action bodies and records read for what the pages share.
    pub(crate) shared_visits: std::cell::Cell<usize>,
    /// Steps from an arm to the one around it.
    pub(crate) arm_visits: std::cell::Cell<usize>,
    pub(crate) reach_walks: std::cell::Cell<usize>,
    pub(crate) argument_tables: std::cell::Cell<usize>,
    pub(crate) arm_emissions: std::cell::Cell<usize>,
    pub(crate) row_label_scans: std::cell::Cell<usize>,
    pub(crate) timer_guard_reads: std::cell::RefCell<std::collections::BTreeMap<String, usize>>,
    pub(crate) data_plans: std::cell::Cell<usize>,
    pub(crate) press_sorts: std::cell::Cell<usize>,
    pub(crate) route_modules: std::cell::Cell<usize>,
    pub(crate) activation_bytes: std::cell::Cell<usize>,
    pub(crate) url_bytes: std::cell::Cell<usize>,
    pub(crate) url_writes: std::cell::Cell<usize>,
    pub(crate) max_single_write_bytes: std::cell::Cell<usize>,
    /// Seed: the data split excludes apps with resources or mutations again.
    pub(crate) exclude_data_regions: bool,
    /// Seed: a data split import map omits a module's integrity.
    pub(crate) omit_data_integrity: bool,
    /// Seed: a data split route module evaluates text.
    pub(crate) evaluate_in_data_module: bool,
    /// Seed: each data split route module carries the shared library again.
    pub(crate) duplicate_data_runtime: bool,
    /// Seed: the data split leaves every route's view in the shared library.
    pub(crate) keep_data_views: bool,
    /// Seed: the data split counts documents, not authored routes, as what it shares.
    pub(crate) count_data_documents: bool,
    /// Seed: disable ActivationCache to verify byte-identical cached vs uncached parity.
    pub(crate) disable_activation_cache: bool,
    pub(crate) available_threads: Option<usize>,
    /// Apply the worker and memory limits of a plan over `LARGE_PLAN` nodes.
    pub(crate) large_plan: bool,
    pub(crate) preparation: std::cell::RefCell<Vec<&'static str>>,
    pub(crate) projection_threads:
        std::cell::RefCell<std::collections::HashSet<std::thread::ThreadId>>,
    /// Seed: the data split admits a read whose request reads only local state.
    pub(crate) admit_local_reads: bool,
    /// Seed: a view's comparison of any value with a route's name selects that route.
    pub(crate) any_route_test: bool,
    /// Seed: the data split moves only the first arm a route selects.
    pub(crate) one_data_arm: bool,
    /// Seed: the `notfound` route the compiler wrote counts as an authored route.
    pub(crate) count_written_notfound: bool,
    /// Seed: a stack view's route test reads its entry only from the `each` it stands in.
    pub(crate) item_frame_zero: bool,
}

impl PublicationWork {
    pub(crate) fn record_timer_guard(&self, entry: &str) {
        *self
            .timer_guard_reads
            .borrow_mut()
            .entry(entry.into())
            .or_default() += 1;
    }

    pub(crate) fn record_url_write(&self, source: &str) {
        let bytes = source.len();
        self.url_bytes.set(self.url_bytes.get() + bytes);
        self.url_writes.set(self.url_writes.get() + 1);
        self.max_single_write_bytes
            .set(self.max_single_write_bytes.get().max(bytes));
    }
}

fn files(path: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(path).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files(&path, out);
        } else if path.extension().is_some_and(|s| s == "contract") {
            out.push(path);
        }
    }
}

#[path = "../tests/support/collections.rs"]
pub(crate) mod collections;

#[test]
#[ignore = "hourly: every admitted plan accounts for every item"]
fn every_admitted_plan_accounts_for_every_item() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut paths = Vec::new();
    for dir in ["contract/corpus", "apps", "web/tests/fixtures"] {
        files(&root.join(dir), &mut paths);
    }
    paths.sort();
    let mut admitted = 0;
    let mut refused = BTreeMap::<String, usize>::new();
    let mut kinds = BTreeMap::<String, usize>::new();
    let mut missing = Vec::new();
    for path in &paths {
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path().join("app");
        crate::tests::copy_fixture(path.parent().unwrap(), &app);
        std::fs::copy(path, app.join("app.contract")).unwrap();
        if !app.join("app.json").exists() {
            std::fs::write(
                app.join("app.json"),
                r#"{"name":"Census","app":{"id":"dev.exact.census","name":"Census"}}"#,
            )
            .unwrap();
        }
        let mut census = Census::default();
        let source = path.strip_prefix(root).unwrap();
        let name = source.display();
        let named = collections::unpublished(source);
        match prepare_recorded(&options(&app, &temp.path().join("out")), &mut census) {
            Ok(_) => {
                if named.is_some() {
                    missing.push(format!("{name}: named unpublished, published"));
                }
                admitted += 1;
                println!("admitted: {name}");
                for classes in census.emitted.values() {
                    for class in classes.iter() {
                        *kinds.entry(class.to_string()).or_default() += 1;
                    }
                }
            }
            Err(ds) => {
                match (named, ds.iter().any(collections::port)) {
                    (Some(why), true) => println!("not published: {name}, {why}"),
                    (Some(_), false) => missing.push(format!("{name}: refused, not by the port")),
                    (None, true) => missing.push(format!("{name}: name it in UNPUBLISHED")),
                    (None, false) => {}
                }
                for d in ds {
                    if d.message.contains("Unaccounted") {
                        missing.push(format!("{name}: {}", d.message));
                    }
                    *refused.entry(d.id.to_string()).or_default() += 1;
                }
            }
        }
    }
    println!(
        "Census: {} plans; {admitted} admitted; refused {refused:?}; accounted {kinds:?}",
        paths.len()
    );
    assert!(admitted > 0);
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}
#[test]
fn seeded_emitter_omissions_fail_the_same_census() {
    for (app, key) in [
        ("apps/web-fixture/counter", "handler 0"),
        ("apps/web-fixture/products", "property 2:href"),
        ("apps/web-fixture/feed", "resource 0"),
        ("apps/web-fixture/feed", "binding 5:16"),
    ] {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let temp = tempfile::tempdir().unwrap();
        let options = options(&root.join(app), &temp.path().join("out"));
        assert!(prepare_recorded(&options, &mut Census::default()).is_ok());
        let mut census = Census::default();
        census.omit = Some(key.into());
        let refusal = prepare_recorded(&options, &mut census)
            .err()
            .expect("seed must be refused")
            .remove(0);
        assert!(refusal.message.contains("Unaccounted"), "{refusal:?}");
        assert!(refusal.message.contains(key), "{refusal:?}");
        let at = refusal.range.as_ref().expect("a line in the app");
        match key {
            "property 2:href" => assert_eq!(at.line, 28),
            "resource 0" => assert_eq!(at.line, 11),
            _ => assert!(at.line > 0),
        }
        let fix = &refusal.fixes[0].title;
        assert!(fix.contains("report") || fix.contains("=="), "{refusal:?}");
        println!("seed refused: {}", refusal.message);
    }
}

#[test]
fn resource_reads_follow_transitive_resource_and_derive_inputs() {
    let plan = contract::compile("component App\n  state count = 0\n  derive input = count + 1\n  resource first = load(input) as shape string\n  resource second = load(first.length) as shape string\n  action increment\n    count = count + 1\n  view\n    button press=increment\n      text \"Add\"\n").unwrap();
    let plan = crate::plan::Plan::new(&plan);
    let second = plan
        .resources
        .iter()
        .find(|r| plan.str(r.name) == "second")
        .unwrap();
    let code = crate::active::resource_inputs(&plan, second)
        .next()
        .unwrap();
    assert!(crate::active::depends(&plan, code));
    // Without the transitive walk, this expression contains no direct slot load.
    assert!(!plan.code(code).is_empty());
}

#[test]
#[ignore = "hourly: resource multiple handlers require live projection"]
fn resource_multiple_handlers_require_live_projection() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut plan =
        contract::compile_path(&root.join("apps/web-fixture/feed/app.contract")).unwrap();
    let first = plan.nodes.iter().position(|n| n.handlers.len == 1).unwrap();
    let second = plan
        .nodes
        .iter()
        .enumerate()
        .find(|(i, n)| *i != first && n.handlers.len == 1)
        .unwrap()
        .0;
    plan.nodes.to_mut()[first].handlers.len = 2;
    plan.nodes.to_mut()[second].handlers.len = 0;
    let mut census = Census::default();
    census.plan(&crate::plan::Plan::new(&plan));
    for live in [false, true] {
        let mut recorded = Census::default();
        let d = crate::projection::project(
            &crate::projection::boot(plan.clone(), "/").unwrap(),
            &contract::compile_path_mapped(&root.join("apps/web-fixture/feed/app.contract"))
                .unwrap()
                .1,
            &root.join("apps/web-fixture/feed"),
            &[],
            &mut recorded,
            live,
            false,
        );
        if live {
            assert!(!d
                .expect("multiple handlers use the live event table")
                .html
                .is_empty());
        } else {
            d.unwrap();
            assert!(recorded
                .refusals
                .values()
                .any(|d| d.message.contains("one handler per node")));
        }
    }
}

#[test]
fn seeded_record_two_emit_one_fails_the_handler_census() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let plan = contract::compile_path(&root.join("apps/web-fixture/feed/app.contract")).unwrap();
    let plan = crate::plan::Plan::new(&plan);
    let mut census = Census::default();
    census.plan(&plan);
    for id in 0..plan.handlers.len() {
        census.record(format!("handler {id}"), "script");
    }
    assert!(census.handler_count(&plan, plan.handlers.len()).is_ok());
    let refusal = census.handler_count(&plan, 1).unwrap_err();
    assert!(
        refusal.contains("1 emitted, 2 recorded, 2 planned"),
        "{refusal}"
    );
    println!("seed refused: {refusal}");
}

#[test]
fn a_handler_that_no_page_shows_is_neither_planned_nor_missed() {
    // A component body gives `Card` a button, and `Card` draws no content on the web.
    let card = r#"type Page = { platform: string }
component App:
  view:
    column:
      Section(title="a")
      Section(title="b")
component Section:
  props:
    title: string
  state open = false
  action toggle:
    open = !open
  view:
    column:
      text title
      Card(title="first"):
        Card(title="second"):
          button "Never" press=toggle
component Card:
  props:
    title: string
  slot
  state count = 0
  resource page = exactPage() as shape Page
  action add:
    count = count + 1
  view:
    column:
      text title
      button "Add" press=add
      if page.platform == "ios":
        children
"#;
    let arm = |arm: &str| {
        format!(
            r#"component App:
  state count = 0
  state pick: string? = none
  action add:
    count = count + 1
  view:
    column:
      text `${{count}}`
{arm}"#
        )
    };
    let sources = [
        card.to_owned(),
        arm("      if false:\n        button \"Never\" press=add\n"),
        arm("      match pick:\n        some(p):\n          button p press=add\n        none:\n          text \"None\"\n"),
        arm("      match some(\"a\"):\n        some(p):\n          text p\n        none:\n          button \"Never\" press=add\n"),
    ];
    for source in &sources {
        for development in [false, true] {
            let (_temp, mut request) = crate::regressions_tests::fixture(source);
            request.development = development;
            let result = build(&request);
            assert_eq!(result.exit_code, 0, "{source}\n{:?}", result.findings);
        }
    }
}

#[test]
fn passing_an_action_without_calling_it_keeps_the_page_static() {
    let cards = r#"component App:
  state n = 0
  action add:
    n = n + 1
  view:
    column:
      text n.toString()
      Card(label="One", pick=add)
      Card(label="Two", pick=add)
component Card(label: string, pick: action):
  view:
    column padding=12:
      text label font-size=18
"#;
    let forwarded = cards.replace(
        "    column padding=12:",
        r#"    Label(label=label, pick=pick)
component Label(label: string, pick: action):
  view:
    column padding=12:"#,
    );
    let slots = cards
        .replace("pick=add)", "pick=add):\n        text n.toString()")
        .replace("pick: action):", "pick: action):\n  slot")
        + "      children\n";
    let condition = cards
        .replace("  action add:", "  derive initial = n == 0\n  action add:")
        .replace(
            "text n.toString()",
            "if initial:\n        text n.toString()",
        );
    let command = cards
        .replace("    n = n + 1", "    n = n + 1\n    showModal(\"prompt\")")
        .replace(
            "      text n.toString()",
            "      dialog id=\"prompt\" aria-label=\"Prompt\":\n        text \"Hello\"\n      text n.toString()",
        );
    for source in [cards, &forwarded, &slots, &condition, &command] {
        let (_temp, request) = crate::regressions_tests::fixture(source);
        let html = crate::tests::publish(&request.app, &request.out);
        for text in [">0<", ">One<", ">Two<"] {
            assert!(html.contains(text), "{html}");
        }
        if source == slots {
            assert_eq!(html.matches(">0<").count(), 3);
        }
        assert!(!html.contains("<script"), "{source}");
    }
}

#[test]
fn a_handler_reaches_only_the_action_prop_it_calls_through_a_wrapper() {
    let raw = contract::compile(
        r#"component App:
  state n = 0
  state m = 0
  action add:
    n = n + 1
  action other:
    m = m + 1
  view:
    column:
      text `${n} ${m}`
      Card(pick=add, skip=other)
      Card(pick=add, skip=other)
component Card(pick: action, skip: action):
  view:
    Choice(accept=pick, cancel=skip)
component Choice(accept: action, cancel: action):
  action choose:
    accept()
  view:
    button "Pick" press=choose
"#,
    )
    .unwrap();
    let plan = crate::plan::Plan::new(&raw);
    assert!(!plan.component_use_actions.is_empty());
    let written = crate::active::writable(&plan);
    let names: Vec<_> = written
        .iter()
        .map(|&id| plan.str(plan.slots[id as usize].name))
        .collect();
    assert_eq!(names, ["n"]);
}

/// Each page of this app has a document of its own, which starts from the first values.
#[test]
fn a_page_shows_a_state_that_only_another_page_writes() {
    let app = |view: &str| {
        format!(
            r#"routes nav:
  home "/" render=build
  other "/other" render=build
component App:
  state count = 3
  action add:
    count = count + 1
  view:
    column:
{view}"#
        )
    };
    let home = "      if top(nav).name == \"home\":\n        text `Count ${count}`\n";
    let sources = [
        app(&format!(
            "{home}      if top(nav).name == \"other\":\n        button \"Add\" press=add\n"
        )),
        // No route reaches the last branch, which has the only writer.
        app(&format!(
            "{home}      elif top(nav).name == \"other\":\n        text \"Other\"\n      else:\n        button \"Never\" press=add\n"
        )),
    ];
    for source in &sources {
        for development in [false, true] {
            let (_temp, mut request) = crate::regressions_tests::fixture(source);
            request.development = development;
            let result = build(&request);
            assert_eq!(result.exit_code, 0, "{source}\n{:?}", result.findings);
            let home = std::fs::read_to_string(request.out.join("index.html")).unwrap();
            assert!(home.contains("Count 3"), "{home}");
        }
    }
}

/// A page without a script holds the first value, and a script without turns only what its page
/// writes. A script with turns has to hold every binding that the app can change.
#[test]
fn a_page_whose_script_runs_turns_must_hold_each_binding() {
    let app = |own: &str| {
        format!(
            r#"routes nav:
  home "/" render=build
  other "/other" render=build
component App:
  state count = 3
  state open = false
  action add:
    count = count + 1
  action flip:
    open = !open
  view:
    column:
      if top(nav).name == "home":
        text `Count ${{count}}`
{own}      if top(nav).name == "other":
        button "Add" press=add
"#
        )
    };
    let flips = "        button (open ? \"Close\" : \"Open\") press=flip\n";
    let turns = "        if open:\n          text \"Shown\"\n        button \"Flip\" press=flip\n";
    for (own, development, refused) in [
        ("", false, false),
        (flips, false, false),
        (turns, false, true),
        ("", true, true),
    ] {
        let (_temp, mut request) = crate::regressions_tests::fixture(&app(own));
        request.development = development;
        let (raw, map) = contract::compile_path_mapped(&request.app.join("app.contract")).unwrap();
        let plan = crate::plan::Plan::new(&raw);
        let (node_id, count) = (plan.nodes.iter().enumerate())
            .flat_map(|(idx, node)| {
                let node_id = exact_plan::NodesId(idx as u32);
                node.bindings.iter().map(move |id| (node_id, id))
            })
            .find(|(_, id)| crate::active::depends(&plan, plan.binding(*id).expr))
            .unwrap();
        let key = crate::census::binding_key(node_id, count);
        let documents = [("/", "index.html"), ("/other", "other/index.html")]
            .map(|(url, file)| (url.to_owned(), file.to_owned()));
        let mut census = Census::default();
        prepare_recorded(&request, &mut census).unwrap();
        census.emitted.remove(key.as_str());
        let lost = census.finish(&plan, true, &documents, &map, &request.app);
        assert_eq!(lost.is_err(), refused, "{own} {development} {lost:?}");
        if !refused {
            let mut census = Census::default();
            census.omit = Some(key);
            assert!(prepare_recorded(&request, &mut census).is_err());
        }
    }
}

#[test]
fn seeded_missing_handlers_are_named_by_place_and_event() {
    let rows: String = (0..13)
        .map(|i| format!("      button \"Row {i}\" press=add\n"))
        .collect();
    let source = format!(
        r#"component App:
  state count = 0
  action add:
    count = count + 1
  action typed(value: string):
    count = count + 1
  view:
    column:
      input value="" input=typed aria-label="Name"
{rows}      if count == 0:
        button "Last" press=add
"#
    );
    let (_temp, request) = crate::regressions_tests::fixture(&source);
    let entry = request.app.join("app.contract");
    let (compiled, map) = contract::compile_path_mapped(&entry).unwrap();
    let mut plan = crate::plan::Plan::new(&compiled);
    plan.places = Some((&map, &request.app));
    let refusal = |plan: &crate::plan::Plan, recorded: &[u32]| {
        let mut census = Census::default();
        for id in recorded {
            census.record(format!("handler {id}"), "script");
        }
        census.handler_count(plan, recorded.len()).unwrap_err()
    };
    let all: Vec<u32> = (0..15).collect();
    assert_eq!(
        refusal(&plan, &all[1..]),
        "Handler census: 14 emitted, 14 recorded, 15 planned. \
         Planned and not emitted: app/app.contract:9 `input` on `input`"
    );
    let many = refusal(&plan, &all[..3]);
    assert!(
        many.contains("app/app.contract:12 `press` on `button`, "),
        "{many}"
    );
    assert!(many.ends_with(" and 2 more"), "{many}");
    // This route takes the other arm of the condition around the last button.
    plan.facts.route_arms = Some([(0, 1)].into()).into();
    assert_eq!(
        refusal(&plan, &all),
        "Handler census: 15 emitted, 15 recorded, 14 planned. \
         Emitted and not planned: app/app.contract:24 `press` on `button`"
    );
    println!("seed refused: {many}");
}

#[test]
fn seeded_early_expression_return_loses_a_refusal() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let temp = tempfile::tempdir().unwrap();
    let mut request = options(
        &root.join("apps/web-fixture/refusals"),
        &temp.path().join("site"),
    );
    request.development = true;
    let full = prepare_recorded(&request, &mut Census::default())
        .err()
        .unwrap();
    assert_eq!(full.len(), 4, "{full:?}");
    let mut seeded = Census::default();
    seeded.first_expression_refusal = true;
    let short = prepare_recorded(&request, &mut seeded).err().unwrap();
    assert_eq!(
        short.len(),
        3,
        "early-return seed must lose exactly the later statement: {short:?}"
    );
    assert!(!request.out.exists());
    println!(
        "early-return seed refused: expected 4 refusals, received {}",
        short.len()
    );
}

mod collection_acceptance {
    use crate as exact_static_web;
    include!("../tests/collection.rs");
}

#[test]
#[ignore = "hourly: publication reports the selected site closure"]
fn publication_reports_the_selected_site_closure() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let app = root.join("apps/web-fixture/counter");
    let temp = tempfile::tempdir().unwrap();
    let result = build(&options(&app, &temp.path().join("site")));
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let plan = contract::compile_path(&app.join("app.contract")).unwrap();
    let complete = |closure: &serde_json::Value| {
        plan.nodes.iter().enumerate().all(|(idx, n)| {
            let node = exact_plan::NodesId(idx as u32);
            n.bindings
                .iter()
                .all(|b| closure.get(crate::census::binding_key(node, b)).is_some())
                && n.handlers
                    .iter()
                    .all(|h| closure.get(format!("handler {}", h.0)).is_some())
        })
    };
    assert!(complete(&result.result["closure"]), "{}", result.result);
    let mut seeded = result.result["closure"].clone();
    let first_binding = seeded
        .as_object()
        .unwrap()
        .keys()
        .find(|k| k.starts_with("binding "))
        .unwrap()
        .clone();
    seeded.as_object_mut().unwrap().remove(&first_binding);
    assert!(
        !complete(&seeded),
        "an omitted closure entry must fail the same coverage check"
    );
}

#[test]
fn static_required_binding_names_authored_style_and_hints_resource_move() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    std::fs::create_dir_all(&app).unwrap();
    std::fs::write(
        app.join("app.json"),
        r#"{"name":"BindLabel","app":{"id":"dev.exact.bindlabel","name":"BindLabel"}}"#,
    )
    .unwrap();
    std::fs::write(
        app.join("app.contract"),
        r#"source loadColor() -> string:
  url "https://example.com/color"

component App:
  resource c = loadColor() as shape string else empty()
  view:
    column background-color=c:
      text "Hi"
"#,
    )
    .unwrap();
    let res = crate::build(&options(&app, &temp.path().join("out")));
    assert_eq!(res.exit_code, 1, "{:?}", res.findings);
    let d = res
        .findings
        .iter()
        .find(|d| d.id == "web.static-required")
        .expect("web.static-required finding");
    let actual = d.actual.as_deref().unwrap_or("");
    let source = std::fs::read_to_string(app.join("app.contract")).unwrap();
    let range = d.range.as_ref().unwrap();
    assert_eq!(&source[range.start..range.end], "background-color");
    assert!(
        actual.starts_with("style `background-color` (binding:"),
        "expected authored style label in actual, got: {actual:?}"
    );
    assert!(
        d.fixes.iter().any(|f| f
            .title
            .contains("Move style values out of `app.ts`/resources")),
        "expected resource-to-derive fix hint, got: {:?}",
        d.fixes
    );
}

#[test]
fn a_refused_task_of_a_component_is_named_with_its_place() {
    let read = r#"sharedFiles(top(nav), "a").pending == 0 ? "a" : "b""#;
    for (gate, value, actual) in [
        (r#"copy == """#, read, "task `seed` (def_timer:0)"),
        (
            r#"sharedFiles(top(nav), "a").pending == 0"#,
            "copy",
            "task `seed` (def_timer:0:gate)",
        ),
    ] {
        let source = format!(
            r#"source load(id: string) -> string:
  url "https://example.com/{{id}}"

routes nav:
  home "/" Home

component App:
  view:
    main:
      outlet

component Home:
  resource item = load("a") as shape string else empty()
  state copy = ""
  action fill:
    copy = {value}
  task seed when {gate}:
    after(1, fill)
  view:
    column:
      text copy
"#
        );
        let (_temp, request) = crate::regressions_tests::fixture(&source);
        let findings = crate::build(&request).findings;
        let [refused] = &findings[..] else {
            panic!("{findings:?}");
        };
        assert_eq!(refused.actual.as_deref(), Some(actual));
        let line = source[refused.range.as_ref().unwrap().start..]
            .lines()
            .next();
        assert!(
            ["action fill:", "after(1, fill)"].contains(&line.unwrap()),
            "{line:?}"
        );
    }
}

#[test]
fn nodes_sharing_a_binding_range_settle_apart() {
    let (_temp, request) = crate::regressions_tests::fixture(
        r#"component App:
  state n = 0
  action bump:
    n = n + 1
  view:
    column:
      button "Bump" press=bump
      if n >= 0:
        text `Same ${n}`
      if n < 0:
        text `Same ${n}`
"#,
    );
    let (mut compiled, map) =
        contract::compile_path_mapped(&request.app.join("app.contract")).unwrap();
    let texts: Vec<_> = (compiled.nodes.iter().enumerate())
        .filter(|(_, node)| node.arm.is_some() && node.bindings.len > 0)
        .map(|(site, _)| site)
        .collect();
    let [shown, hidden] = texts[..] else {
        panic!("two bound texts: {texts:?}");
    };
    // The builder writes a range for each node, and a decoded plan may share one.
    let nodes = compiled.nodes.to_mut();
    nodes[hidden].bindings = nodes[shown].bindings;
    let plan = crate::plan::Plan::new(&compiled);
    // The hidden text settles at build time, and the script accounts for every other node.
    for omit in [None, Some(shown), Some(hidden)] {
        let mut census = Census::default();
        census.plan(&plan);
        for (site, node) in plan.nodes.iter().enumerate() {
            let id = exact_plan::NodesId(site as u32);
            if omit == Some(site) {
                continue;
            }
            if site == hidden {
                census.unshown(&plan, id, &node);
                continue;
            }
            for key in crate::census::sites(id, &node) {
                census.record(key, "script");
            }
        }
        let result = census.finish(&plan, true, &[], &map, &request.app);
        match omit {
            None => result.unwrap(),
            Some(site) => {
                let key = format!(
                    "binding {site}:{}",
                    plan.node(exact_plan::NodesId(site as u32)).bindings.start
                );
                let message = result.unwrap_err().message;
                assert!(
                    message.starts_with(&format!("Unaccounted plan items: {key}")),
                    "{message}"
                );
            }
        }
    }
}
