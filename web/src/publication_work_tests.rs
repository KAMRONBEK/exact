use crate::{census::Census, plan::Plan};

#[test]
fn url_analysis_checks_reads_after_proving_each_row_type_once() {
    let raw = contract::compile(
        r#"routes nav:
  home "/"
component App:
  state flag = false
  view:
    column:
      for a in [top(nav).url] key=a:
        for b in [flag ? a : a] key=b:
          for c in [flag ? b : b] key=c:
            text c
            text b
"#,
    )
    .unwrap();
    for (snapshot, expected) in [(false, Some("url")), (true, None)] {
        let plan = Plan::new(&raw);
        let input = crate::url_inputs::first_read(&plan, snapshot);
        assert_eq!(input.map(|(name, _)| name), expected);
        let visits = &plan.facts.publication_work.url_subject_visits;
        assert_eq!(visits.get(), 3);
        if !snapshot {
            visits.set(0);
            assert!(crate::url_inputs::in_view(&plan));
            assert_eq!(visits.get(), 3);
        }
    }
}

#[test]
fn a_routes_projection_shares_the_facts_that_read_the_plan_alone() {
    let compiled = contract::compile("component App\n  view\n    text \"Shared\"\n").unwrap();
    let plan = Plan::new(&compiled);
    let route = Plan::for_projection(&plan, &compiled);
    let (shared, own) = (&plan.facts, &route.facts);
    assert!(std::rc::Rc::ptr_eq(&shared.effects, &own.effects));
    assert!(std::rc::Rc::ptr_eq(&shared.indexed, &own.indexed));
    assert!(std::rc::Rc::ptr_eq(
        &shared.id_declarations,
        &own.id_declarations
    ));
    assert!(std::rc::Rc::ptr_eq(&shared.url_input, &own.url_input));
    assert!(std::ptr::eq(plan.viewport_reads(), route.viewport_reads()));
}

#[test]
fn a_site_classifies_its_viewport_reads_and_its_input_once() {
    let source = r#"type Size = { width: number }
routes nav:
  home "/"
  mail "/mail"
  news "/news"
component App:
  resource wide = exactViewport() as shape Size
  resource narrow = exactViewport() as shape Size
  state name = ""
  action edit(value: string):
    name = value
  view:
    column:
      text (wide.width >= 800 ? "Wide" : "Not wide")
      text (narrow.width >= 400 ? "Not narrow" : "Narrow")
      input value=name input=edit aria-label="Name"
      text top(nav).name
"#;
    let (_temp, request) = crate::regressions_tests::fixture(source);
    let mut census = Census::default();
    let site = crate::prepare_recorded(&request, &mut census).unwrap();
    assert!(site.files.contains_key("news/index.html"));
    let work = &census.publication_work;
    assert_eq!(work.viewport_analyses.get(), 1);
    assert_eq!(work.input_verdicts.get(), 1);
}

#[test]

fn a_page_opens_with_what_its_view_takes_from_the_address() {
    for (state, view, opens) in [
        ("first = top(nav).url", "text first", true),
        ("first = \"\"", "text searchParam(top(nav), \"q\")", true),
        ("first = \"\"", "text top(nav).name", false),
        // The label is the field with the index that `url` has in a visit.
        (
            "first = \"\"",
            "for row in [1, 2].map(n => Row(id=n, sort=n, label=`${n}`)) key=row.id:\n        text row.label",
            false,
        ),
        (
            "first = \"\"",
            "if top(nav).name == \"thing\":\n        text top(nav).params.id",
            true,
        ),
    ] {
        let source = format!(
            "type Row = {{\n  id: number,\n  sort: number,\n  label: string,\n}}\nroutes nav:\n  home \"/\"\n  thing \"/things/:id\"\n\ncomponent App:\n  state {state}\n  view:\n    column:\n      {view}\n"
        );
        let raw = contract::compile(&source).unwrap();
        assert_eq!(crate::url_inputs::opens(&Plan::new(&raw)), opens, "{view}");
    }
}

#[test]
fn routed_arm_is_emitted_once_per_document_regardless_of_local_slot_count() {
    for count in [2, 16] {
        let mut source = String::from(
            r#"routes nav:
  home "/":
    detail "/studio/:id"
component App:
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=top(nav).id.toString() navigate=follow:
      if top(nav).name == "home":
"#,
        );
        for i in 0..count {
            source.push_str(&format!("        Counter{i}()\n"));
        }
        for i in 0..count {
            source.push_str(&format!(
                r#"component Counter{i}:
  state count = 0
  action add:
    count = count + 1
  view:
    button count.toString() press=add
"#
            ));
        }
        let (_temp, request) = crate::regressions_tests::fixture(&source);
        let mut census = Census::default();
        let site = crate::prepare_recorded(&request, &mut census).unwrap();
        for path in ["index.html", "routes/1.html"] {
            let html = std::str::from_utf8(&site.files[path]).unwrap();
            assert_eq!(html.matches("routeWrite(").count(), count + 1, "{path}");
        }
        assert_eq!(
            census.publication_work.arm_emissions.get(),
            4,
            "two arms in two documents with {count} local slots"
        );
    }
}

#[test]
fn a_video_on_a_route_carries_its_controlled_properties() {
    let source = r#"routes nav:
  home "/"
  film "/film"

component App:
  state playing = false
  action play:
    playing = !playing
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=`${top(nav).id}` navigate=follow:
      if top(nav).name == "home":
        link "Film" href="/film"
      if top(nav).name == "film":
        video src="/film.mp4" paused=!playing playbackRate=(playing ? 2 : 1) currentTime=(playing ? 3 : 0) volume=(playing ? 0.5 : 1)
        button "Play" press=play
"#;
    let (_temp, mut request) = crate::regressions_tests::fixture(source);
    for development in [false, true] {
        request.development = development;
        let site = crate::prepare(&request).unwrap();
        for path in ["index.html", "film/index.html"] {
            let page = std::str::from_utf8(&site.files[path]).unwrap();
            let (media, _) = page
                .split_once(",media:{")
                .and_then(|(_, row)| row.split_once('}'))
                .unwrap_or_else(|| {
                    panic!("missing media row in {path}, development={development}")
                });
            for prop in ["src", "paused", "playbackRate", "currentTime", "volume"] {
                assert!(
                    media.contains(&format!("{prop}:")),
                    "{path} lost {prop} in {media}"
                );
            }
            assert!(page.contains("mediaSync(node,row.media)"), "{path}");
        }
    }
}

#[test]
fn release_buttons_scan_for_handlers_and_route_input_once_per_plan() {
    for count in [4, 32] {
        let mut source = String::from(
            r#"routes nav:
  tab home "/"
  tab other "/other"
component App:
  action pick(tab: string):
    nav = select(nav, tab)
  view:
    main navigationKey=top(nav).id.toString():
"#,
        );
        for i in 0..count {
            source.push_str(&format!(
                r#"      button "Pick {i}" press=pick("other")
"#
            ));
        }
        source.push_str("      text top(nav).url\n");
        let (_temp, mut request) = crate::regressions_tests::fixture(&source);
        request.development = false;
        let mut census = Census::default();
        let entry = request.app.join("app.contract").canonicalize().unwrap();
        let compiled = crate::compile_publication(&entry, &mut census).unwrap();
        let site = crate::prepare_checked(&request, &mut census, Some(&compiled)).unwrap();
        let html = std::str::from_utf8(&site.files["index.html"]).unwrap();
        assert_eq!(
            html.matches("press:e=>{e.stopPropagation();turn(").count(),
            count
        );
        let work = &census.publication_work;
        assert_eq!(
            (
                work.handler_node_visits.get(),
                work.route_handler_visits.get(),
                work.route_binding_visits.get(),
            ),
            // The page is projected again to keep early presses, which visits its nodes again.
            (2 * (2 * count + 2), count, compiled.0.bindings.len()),
            "{count} buttons"
        );
    }
}

#[test]
fn lowering_a_page_visits_each_action_body_once_for_membership() {
    for count in [4, 32] {
        let mut source = String::from("component App:\n  state count = 0\n");
        for i in 0..count {
            source.push_str(&format!("  action add{i}:\n    count = count + {i}\n"));
        }
        source.push_str("  view:\n    column:\n");
        for i in 0..count {
            source.push_str(&format!("      button count.toString() press=add{i}\n"));
        }
        let compiled = contract::compile(&source).unwrap();
        let plan = Plan::new(&compiled);
        assert_eq!(plan.actions.len(), count);
        for action in &plan.actions {
            crate::expr::expr(&plan, action.body).unwrap();
        }
        for binding in plan.bindings.iter() {
            crate::expr::expr(&plan, binding.expr).unwrap();
        }
        assert_eq!(plan.facts.publication_work.action_body_visits.get(), count);
    }
}

#[test]
fn initializer_admission_visits_one_declaration_per_slot() {
    for count in [4, 32] {
        let mut source = String::from("component App:\n");
        for i in 0..count {
            source.push_str(&format!("  state v{i} = {i}\n"));
        }
        source.push_str("  view:\n    text v0.toString()\n");
        let compiled = contract::compile(&source).unwrap();
        let plan = Plan::new(&compiled);
        let mut census = Census::default();
        for id in 0..count {
            assert_eq!(
                crate::resource::sources::initial(&plan, id, &mut census),
                id.to_string()
            );
        }
        assert_eq!(
            plan.facts.publication_work.initializer_visits.get(),
            count as usize
        );
    }
}

#[test]
fn repeated_components_stop_at_the_first_path_without_a_visit() {
    for depth in [2, 6] {
        let mut source = String::from(
            r#"routes nav:
  home "/":
    detail "/studio/:id"
component App:
  view:
    main navigationKey=top(nav).id.toString():
      if top(nav).name == "home":
        Level0()
        Level0()
"#,
        );
        for i in 0..depth - 1 {
            let child = i + 1;
            source.push_str(&format!("component Level{i}:\n  view:\n    column:\n      Level{child}()\n      Level{child}()\n"));
        }
        source.push_str(&format!(
            r#"component Level{}:
  state count = 0
  state label = "Label"
  action add:
    count = count + 1
  view:
    column:
      text label
      button count.toString() press=add
"#,
            depth - 1
        ));
        let compiled = contract::compile(&source).unwrap();
        let plan = Plan::new(&compiled);
        assert_eq!(plan.component_defs.len(), depth);
        let slots = crate::routes::InstanceSlots::select(&plan, true, true).unwrap();
        assert!(slots.ordinary && !slots.keeps());
        assert_eq!(plan.facts.publication_work.owner_paths.get(), 1);
    }
}

#[test]
fn development_routes_share_the_codec_scope_and_selection_table() {
    for count in [4, 16] {
        let mut source = String::from("routes nav:\n  home \"/\" render=build\n");
        for i in 1..count {
            source.push_str(&format!("  page{i} \"/r{i}\" render=build\n"));
        }
        source.push_str("component App:\n  view:\n    text top(nav).url\n");
        let (_temp, request) = crate::regressions_tests::fixture(&source);
        let mut census = Census::default();
        let site = crate::prepare_recorded(&request, &mut census).unwrap();
        for i in 1..count {
            let html = std::str::from_utf8(&site.files[&format!("r{i}/index.html")]).unwrap();
            assert!(html.contains(&format!(">/r{i}<")));
        }
        let work = &census.publication_work;
        assert_eq!(work.selection_tables.get(), 1);
        // The app has an id, so no page needs a name made from the routes.
        assert_eq!(work.route_hash_rows.get(), 0);
        assert_eq!(
            (work.codec_builds.get(), work.scope_key_builds.get()),
            (1, 1)
        );
    }
}

#[test]
fn route_documents_share_dialog_row_proofs() {
    let source = r#"routes nav:
  tab home "/"
  tab other "/other"
  tab last "/last"
component App:
  state count = 0
  derive next = count + 1
  action reveal(target: string, value: number):
    count = value + value
    showModal(target)
  view:
    main navigationKey=top(nav).id.toString():
      text top(nav).url
      for i in range(2) key=i:
        column:
          button "First" press=reveal("first", next + i)
          button "Second" press=reveal("second", next + i)
          dialog id="first" aria-label="First":
            text "First"
          dialog id="second" aria-label="Second":
            text "Second"
"#;
    let (_temp, request) = crate::regressions_tests::fixture(source);
    let publish = |rebuild| {
        let mut census = Census::default();
        std::rc::Rc::get_mut(&mut census.publication_work)
            .unwrap()
            .rebuild_view_index = rebuild;
        let site = crate::prepare_recorded(&request, &mut census).unwrap();
        let work = &census.publication_work;
        let scans = work.dialog_row_scans.get();
        let plans = work.argument_plans.get();
        (site.files, scans, plans)
    };
    let (files, scans, plans) = publish(false);
    let paths = ["index.html", "other/index.html", "last/index.html"];
    for path in paths {
        let html = std::str::from_utf8(&files[path]).unwrap();
        for id in ["first", "second"] {
            assert_eq!(html.matches(&format!(r#"id="{id}@"#)).count(), 2, "{path}");
            assert!(
                html.contains(&format!(r#"openBrowserDialog,"{id}@"#)),
                "{path}"
            );
        }
    }
    // One isolated argument plan for the row proof and at most one per script.
    assert_eq!(scans, 1, "{plans} argument plans");
    assert!(
        (1..=1 + paths.len()).contains(&plans),
        "{plans} argument plans"
    );
    let (uncached, repeated, _) = publish(true);
    assert_eq!(repeated, paths.len());
    assert!(files == uncached, "sharing changed a published file");
}

#[test]
fn refusals_use_the_source_that_was_checked() {
    let source = r#"type Status = { ready: bool }
component App:
  resource status = exactActivities() as shape Status
  view:
    column:
      image "assets/icon.svg" alt="Status"
      text `${status.ready}`
"#;
    let (_temp, request) = crate::regressions_tests::fixture(source);
    std::fs::create_dir(request.app.join("assets")).unwrap();
    std::fs::write(request.app.join("assets/icon.svg"), "<svg/>").unwrap();
    let mut edited = false;
    let errors = crate::prepare_for(
        &request,
        &mut Census::default(),
        None,
        crate::ColdEntries::Automatic,
        crate::drawing::Transport::Worker,
        None,
        None,
        &mut |path| {
            let file = path.canonicalize()?;
            if path.ends_with("icon.svg") {
                std::fs::write(request.app.join("app.contract"), "unfinished edit")?;
                edited = true;
            }
            Ok(file)
        },
    )
    .err()
    .unwrap();
    assert!(edited);
    assert!(
        errors
            .iter()
            .any(|d| d.message.contains("`status` reads `exactActivities`")
                && d.range.as_ref().is_some_and(|r| r.line == 3)),
        "{errors:?}"
    );
}

#[test]
fn rows_with_their_own_subjects_share_the_scan_of_the_plan() {
    let scans = |groups: usize| {
        let mut source = String::from(
            r#"type Row = { id: number, size: number }
component App:
  state factor = 1
  state rows = [Row(id=1, size=23), Row(id=2, size=17)]
"#,
        );
        for i in 0..groups {
            source.push_str(&format!(
                "  derive scores{i} = rows.map(row => row with {{ size: row.size * factor + {i} }})\n"
            ));
        }
        source.push_str(
            "  action change:\n    factor = factor + 1\n  view:\n    column:\n      button \"Update\" press=change\n",
        );
        for i in 0..groups {
            source.push_str(&format!(
                "      for item in scores{i} key=item.id:\n        row width=item.size:\n          text \"Score\"\n"
            ));
        }
        let (_temp, request) = crate::regressions_tests::fixture(&source);
        let mut census = Census::default();
        crate::prepare_recorded(&request, &mut census).unwrap();
        census.publication_work.reach_walks.get()
    };
    assert_eq!(scans(2), scans(8));
}

#[test]
fn a_branch_reports_the_first_url_read_in_instruction_order() {
    let raw = contract::compile(
        r#"routes nav:
  home "/"
component App:
  state flag = false
  view:
    text ((flag ? "home" : top(nav).url) + fragment(top(nav)))
"#,
    )
    .unwrap();
    let input = crate::url_inputs::first_read(&Plan::new(&raw), false);
    assert_eq!(input.map(|(name, _)| name), Some("url"));
}

#[test]
fn projection_workers_share_style_analysis() {
    let raw = contract::compile(
        r#"component App:
  state n = 1
  derive width = n * 2
  action grow:
    n = n + 1
  view:
    button "Grow" width=width press=grow
"#,
    )
    .unwrap();
    let page = Plan::new(&raw);
    let body = |plan: &Plan, code| {
        let mut ptr = None;
        crate::active::visit(plan, vec![code], |ops, _| {
            ptr = Some(ops.as_ptr());
        });
        ptr.unwrap()
    };
    let width = page.derives[0].body;
    let grow = page.actions[0].body;
    let original = body(&page, width);
    let route = Plan::with_facts(&raw, page.facts.worker()());
    assert_eq!(original, body(&route, width));
    assert_eq!(route.facts.publication_work.decoded_locks.get(), 0);

    let later = body(&route, grow);
    assert_eq!(route.facts.publication_work.decoded_locks.get(), 1);
    let next = Plan::with_facts(&raw, page.facts.worker()());
    assert_eq!(later, body(&next, grow));
    assert_eq!(next.facts.publication_work.decoded_locks.get(), 1);

    let mut rewritten = Plan::new(&raw);
    rewritten.facts.view = page.facts.view.of_page();
    assert_ne!(original, body(&rewritten, width));

    let worker = page.view_worker()();
    page.facts.derive_cache.set(true);
    let first = page.style_probe();
    assert!(first.facts.derive_cache.get());
    let second = worker.style_probe();
    assert_eq!(original, body(&first, width));
    assert_eq!(original, body(&second, width));
    let reach = crate::active::reached(&first);
    assert!(std::ptr::eq(reach, crate::active::reached(&second)));
    assert!(!std::ptr::eq(reach, crate::active::reached(&page)));
    for probe in [&first, &second] {
        crate::visit_writes::finite_writes::prepare(probe);
        assert!(probe.facts.finite_writes.get().is_none());
        let writes = probe.facts.view.analysis.finite_writes.get().unwrap();
        assert!(writes.is_some());
        assert!(std::ptr::eq(
            writes,
            page.facts.view.analysis.finite_writes.get().unwrap()
        ));
    }
}

#[test]
fn large_plans_limit_projection_workers() {
    let mut census = Census::default();
    std::rc::Rc::get_mut(&mut census.publication_work)
        .unwrap()
        .available_threads = Some(8);
    assert_eq!(census.projection_workers(16_384), 8);
    assert_eq!(census.projection_workers(16_385), 2);
    census.jobs.limit = std::num::NonZeroUsize::new(1);
    assert_eq!(census.projection_workers(16_385), 1);
}

#[test]
fn projection_workers_keep_route_result_checks_local() {
    use crate::visit_writes::finite_writes::{prepare, Site};
    let raw = contract::compile(
        r#"
routes nav:
  edit "/" Editor:
    pick "/pick" Picker
    other "/other" Other
component App:
  view:
    main navigationKey=`${top(nav).id}`:
      outlet
component Editor:
  state n = 0
  action choose(value: number):
    n = value
  action show:
    nav = push(nav, path("pick"), result=choose)
  action accept(value: number):
    n = value
  action ask:
    nav = push(nav, path("other"), result=accept)
  view:
    button "Pick" press=show
    button "Ask" press=ask
component Picker:
  view:
    text "Pick"
component Other:
  state step = 0
  action select:
    nav = back(nav, result=1 / step)
  task returnLater when step == 0:
    after(500, select)
  view:
    button "Use" press=select
"#,
    )
    .unwrap();
    let page = Plan::new(&raw);
    let selected = page.select_timers(&[]);
    let probe = selected.style_probe();
    let checked_receivers = |plan: &Plan| {
        prepare(plan);
        plan.facts
            .finite_writes
            .get()
            .unwrap()
            .as_ref()
            .unwrap()
            .iter()
            .filter(|site| matches!(site, Site::Result(_)))
            .count()
    };
    assert_eq!(checked_receivers(&probe), 2);
    let second = page.style_probe();
    assert!(second.facts.finite_writes.get().is_some());
    assert_eq!(checked_receivers(&selected), 1);
    assert_eq!(checked_receivers(&page), 2);
    assert!(page.facts.view.analysis.finite_writes.get().is_none());
    assert!(std::ptr::eq(page.route_table(), probe.route_table()));
}
