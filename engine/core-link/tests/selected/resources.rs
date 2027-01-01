#[test]
fn a_reader_of_a_mutation_failure_selects_its_reply_diagnostic() {
    assert_failure_reader(include_str!(
        "../../../../apps/web-fixture/requests/app.contract"
    ));
}

#[test]
fn a_tail_failure_alone_selects_the_reply_diagnostic() {
    assert_failure_reader(
        r#"type Page = { token: string? }
source feed(c: string?) -> Page:
  url "https://requests.example/feed"
  method "POST"
  body json
component App:
  resource rows = feed(c) pages c: string next p => p.token limit 2
  view:
    text match failureMore(rows) { case some(f) => f.message, case none => "" }
"#,
    );
}

fn assert_failure_reader(source: &str) {
    let plan = contract::compile(source).unwrap();
    let mut links = exact_core_link::DYNAMIC.in_column(exact_core_plan::StyleColumn::Web);
    assert!(links.admit(&plan).unwrap().missing.is_empty());
    let emitted = exact_core_link::emit(&plan).unwrap();
    assert_eq!(
        emitted.contains(".with_pages()"),
        !plan.resource_pages.is_empty()
    );
    assert!(emitted.contains("exact_core_fetch::FAILURE_RECORDS"));
    let paginated = !plan.resource_pages.is_empty();
    assert_eq!(emitted.contains("exact_core_fetch::with_pages("), paginated);
    links.fetches = Some(exact_core_fetch::FETCHES);
    let mut pages = Vec::new();
    let admission = links
        .admit_with_sites(&plan, |site, key| {
            if key == "fetches.page-unlinked" {
                pages.push(site);
            }
        })
        .unwrap();
    assert_eq!(
        admission.missing.contains_key("fetches.page-unlinked"),
        paginated
    );
    assert_eq!(
        pages,
        plan.resource_pages
            .iter()
            .map(|p| exact_core_plan::AdmissionSite::Resource(p.resource))
            .collect::<Vec<_>>()
    );
    assert!(admission.missing.contains_key("fetches.failure-unlinked"));
}

#[test]
fn a_member_request_selects_its_reconciler() {
    let source = include_str!("../../../../apps/web-fixture/src3-items/app.contract");
    let plan = contract::compile(source).unwrap();
    let mut links = exact_core_link::DYNAMIC.in_column(exact_core_plan::StyleColumn::Web);
    assert!(links.admit(&plan).unwrap().missing.is_empty());
    assert!(exact_core_link::emit(&plan)
        .unwrap()
        .contains(".with_http_members()"));
    links.data = Some(exact_core_plan::READS);
    assert!(links
        .admit(&plan)
        .unwrap()
        .missing
        .contains_key("resources.members-unlinked"));
}

#[test]
fn ordinary_fetched_windows_omit_the_page_implementation() {
    let plan = contract::compile(
        r#"source feed() -> number[]:
  url "https://requests.example/feed"
component App:
  resource rows = feed() else empty()
  view:
    list virtualized=true estimated-item-height=24 height=96 width=120:
      for i in rows key=i:
        view height=24
"#,
    )
    .unwrap();
    let mask = super::generated_mask(&plan);
    assert_ne!(mask & exact_core_plan::WINDOWS, 0);
    assert_eq!(mask & exact_core_plan::PAGINATED, 0);
    assert!(!exact_core_link::emit(&plan)
        .unwrap()
        .contains(".with_pages()"));
}

#[test]
fn page_resources_and_scroll_actions_select_independent_links() {
    use exact_core_plan::{Links, PAGINATED, SCROLL_ACTIONS};
    let feed =
        "  resource rows = read(c) pages c: string next p => some(p) limit 2 as shape string\n";
    for (pages, resource) in [(false, ""), (true, feed)] {
        for (scroll, callback) in [
            (false, ""),
            (true, " scroll=moved"),
            (true, " scrollend=settled"),
        ] {
            let source = format!(
                r#"component App:
  state y = 0
{resource}  action moved(x: number, v: number, e: ScrollEvent):
    y = v
  action settled:
    y = 1
  view:
    scroll height=100{callback}:
      text "Label" height=200
"#
            );
            let plan = contract::compile(&source).unwrap();
            let links = Links {
                property_mask: super::generated_mask(&plan),
                ..exact_core_link::DYNAMIC
            };
            assert_eq!(links.selection() & SCROLL_ACTIONS != 0, scroll);
            assert_eq!(links.selection() & PAGINATED != 0, pages);
            let marker = exact_plan::code_links::RESOURCE_PAGES;
            assert_eq!(
                exact_core_link::emit(&plan).unwrap().contains(marker),
                pages
            );
            let archive = exact_core_link::archive_code(&plan).to_string();
            assert_eq!(archive.contains("+resource-pages"), pages);
            assert_eq!(
                links.admitted_tables_mask() & exact_plan::table_id::PAGINATED_MASK != 0,
                pages
            );
        }
    }
}

#[test]
fn failure_or_reply_handlers_alone_select_the_extension_and_scheduler() {
    let plain = r#"source store() -> number:
  url "https://requests.example/save"
component App:
  state note = ""
  mutation saved as shape number
  action save:
    send saved = store()
  view:
    column:
      button "Save" press=save
      text note
"#;
    let arm = plain.replace(
        "  action save:",
        "    on failed(e):\n      note = e.reason\n  action save:",
    );
    let replies = plain
        .replace("as shape number", "as shape number parallel then landed")
        .replace(
            "  view:",
            "  action landed(n):\n    note = n.toFixed(0)\n  view:",
        );
    let plan = contract::compile(&arm).unwrap();
    let base = contract::compile(plain).unwrap();
    let replies = contract::compile(&replies).unwrap();
    for (p, enabled) in [(&plan, true), (&replies, true), (&base, false)] {
        let product = exact_core_link::emit(p).unwrap();
        for selected in [
            ".with_failures()",
            "Decoder::with_failures",
            "SCHEDULED_HTTP_SENDS",
        ] {
            assert_eq!(
                product.contains(selected),
                enabled,
                "{selected} in {product}"
            );
        }
        // Only an action that receives a failure needs its decoded record.
        assert_eq!(product.contains("FAILURE_RECORDS"), std::ptr::eq(p, &plan));
        assert_eq!(
            p.populated_tables_mask() & exact_plan::table_id::FAILURE_MASK != 0,
            enabled
        );
        let bytes = p.encode();
        assert_eq!(
            exact_plan::Plan::decode_admitted::<{ exact_plan::table_id::BASE_MASK }>(&bytes)
                .is_err(),
            enabled
        );
        assert_eq!(exact_plan::Plan::decode(&bytes).unwrap().encode(), bytes);
    }
    let mut invalid = plan.clone();
    invalid
        .mutation_failures
        .push(plan.mutation_failures[0].clone());
    assert!(invalid.validate().is_err());
    invalid.mutation_failures.pop();
    invalid.mutation_failures[0].action = plan.handlers[0].action;
    assert!(invalid.validate().is_err());
    assert_failure_reader(&arm);
}

#[test]
fn a_keyed_send_alone_selects_the_code_that_tracks_keys() {
    let keyed = "component App:\n  mutation saved as shape number parallel\n  action save:\n    send saved = save() key=\"a\"\n  view:\n    button \"Save\" press=save\n";
    for (source, selected) in [
        (keyed.to_owned(), true),
        (keyed.replace(" key=\"a\"", ""), false),
    ] {
        let plan = contract::compile(&source).unwrap();
        let links = exact_core_link::DYNAMIC;
        assert!(links.admit(&plan).unwrap().missing.is_empty());
        let marker = exact_plan::code_links::SEND_KEYS;
        let emitted = exact_core_link::emit(&plan).unwrap();
        assert_eq!(emitted.contains(marker), selected);
        assert_eq!(emitted.contains("op::send_key"), selected);
    }
}

#[test]
fn a_product_links_the_code_for_moving_rows_only_if_its_plan_can_use_it() {
    use exact_plan::code_links::{LIST_REFRESH, MOVED_ROWS};
    let app = |view: &str, task: &str| {
        format!("component App:\n  state x = 0\n  action move:\n    x = x + 1\n{task}  view:\n    column:\n      button \"Move\" press=move\n      {view}\n")
    };
    let timer = "  task pulse mount:\n    every(frame, move)\n";
    let row = |attrs: &str| format!("for n in range(3) key=n:\n        view height=4 {attrs}");
    for (view, refreshes, moves) in [
        (row("opacity=(n > x ? 1 : 0.5)"), true, false),
        (row("translate=`${n + x}px 0px`"), true, true),
        ("view height=4 translate=`${x}px 0px`".into(), false, true),
        (row("translate=\"4px 0px\""), false, false),
        (
            row("width=8").replace(
                "view height",
                "button \"Go\" press=move opacity=(n > x ? 1 : 0.5) height",
            ),
            false,
            false,
        ),
        (
            row("opacity=(n > x ? 1 : 0.5):\n          text n"),
            false,
            false,
        ),
        ("text x".into(), false, false),
    ] {
        for (task, wanted) in [(timer, [refreshes, moves]), ("", [false; 2])] {
            let plan = contract::compile(&app(&view, task)).unwrap();
            let links = exact_core_link::emit(&plan).unwrap();
            let linked = [LIST_REFRESH, MOVED_ROWS].map(|marker| links.contains(marker));
            assert_eq!(linked, wanted, "{view}{task}");
        }
    }
}

#[test]
fn padding_of_an_inline_element_alone_selects_the_room_beside_its_text() {
    let marker = exact_plan::code_links::RUN_ROOM;
    for (paragraph, run, selected) in [
        ("", "padding=\"0 4px\"", true),
        ("", "padding-left=4", true),
        ("", "color=\"red\"", false),
        ("padding=8", "", false),
    ] {
        let source = format!(
            "component App:\n  view:\n    text {paragraph}:\n      text \"Run \"\n      text \"npm\" {run}\n"
        );
        let plan = contract::compile(&source).unwrap();
        for emit in [exact_core_link::emit_uikit, exact_core_link::emit_appkit] {
            let product = emit(&plan, false, false, true, false).unwrap();
            assert_eq!(product.contains(marker), selected, "{source}");
        }
        assert_eq!(exact_core_link::archive_code(&plan).links(marker), selected);
        let android = exact_core_link::emit_android(&plan).unwrap();
        assert_eq!(android.contains(marker), selected, "{source}");
        assert!(!exact_core_link::emit(&plan).unwrap().contains(marker));
    }
}

#[test]
fn literal_timers_do_not_admit_the_computed_delay_table() {
    let source = include_str!("../../../../semantics/corpus/timers/reconnect.contract");
    for (app, computed) in [
        (source.to_owned(), true),
        (source.replace("delayMs / divisor", "250"), false),
    ] {
        let plan = contract::compile(&app).unwrap();
        let product = exact_core_link::emit(&plan).unwrap();
        assert_eq!(product.contains("Decoder::with_timer_delays"), computed);
        assert_eq!(
            plan.populated_tables_mask() & exact_plan::table_id::TIMER_MASK != 0,
            computed
        );
    }
}

#[test]
fn seeded_http_refusal_fields_require_their_own_decoder() {
    let app = r#"source get() -> string:
  url "https://example.com/item"
  refusal "error"
component App:
  resource item = get()
  view:
    text match failure(item) { case some(f) => f.code, case none => "" }
"#;
    let mut plan = contract::compile(app).unwrap();
    let plain = contract::compile(&app.replace("  refusal \"error\"\n", "")).unwrap();
    for (p, enabled) in [(&plain, false), (&plan, true)] {
        let links = exact_core_link::emit(p).unwrap();
        assert_eq!(links.contains(".with_refusals()"), enabled);
        assert_eq!(links.contains("::REFUSAL_FIELDS"), enabled);
        let bytes = p.encode();
        let base = exact_plan::Plan::decode_admitted::<{ exact_plan::table_id::BASE_MASK }>(&bytes);
        assert_eq!(base.is_err(), enabled);
        let decoded = exact_plan::Plan::decode(&bytes).unwrap();
        assert_eq!(
            decoded.refusal_field(p.fetches[0].source),
            enabled.then_some("error")
        );
        assert_eq!(decoded.encode(), bytes);
    }
    plan.refusals.push(plan.refusals[0].clone());
    assert!(plan.validate().is_err());
}

#[test]
fn live_sources_require_their_own_decoder_and_a_clock() {
    let app = r#"source get() -> string:
  url "https://example.com/item"
  live
component App:
  resource item = get()
  view:
    text item
"#;
    let mut plan = contract::compile(app).unwrap();
    let plain = contract::compile(&app.replace("  live\n", "")).unwrap();
    for (p, enabled) in [(&plain, false), (&plan, true)] {
        let links = exact_core_link::emit(p).unwrap();
        assert_eq!(links.contains(".with_live_reads()"), enabled);
        let mac = exact_core_link::emit_appkit(p, false, false, true, false).unwrap();
        assert_eq!(mac.contains(".with_page()"), enabled);
        // The read is the app's only timing need.
        assert_eq!(exact_core_plan::never_wakes(p), !enabled);
        assert_eq!(
            exact_core_plan::host_facts::reads_window_visibility(p),
            enabled
        );
        let bytes = p.encode();
        let base = exact_plan::Plan::decode_admitted::<{ exact_plan::table_id::BASE_MASK }>(&bytes);
        assert_eq!(base.is_err(), enabled);
        let decoded = exact_plan::Plan::decode(&bytes).unwrap();
        assert_eq!(decoded.is_live(p.fetches[0].source), enabled);
        assert_eq!(decoded.encode(), bytes);
    }
    plan.lives.push(plan.lives[0].clone());
    assert!(plan.validate().is_err());
}

#[test]
fn a_timeout_requires_its_own_decoder_and_a_clock() {
    let app = r#"source get() -> string:
  url "https://example.com/item"
  timeout 500
component App:
  resource item = get()
  view:
    text item
"#;
    let mut plan = contract::compile(app).unwrap();
    let plain = contract::compile(&app.replace("  timeout 500\n", "")).unwrap();
    for (p, limit) in [(&plain, None), (&plan, Some(500))] {
        let links = exact_core_link::emit(p).unwrap();
        assert_eq!(links.contains(".with_timeouts()"), limit.is_some());
        // The limit is the app's only timing need.
        assert_eq!(exact_core_plan::never_wakes(p), limit.is_none());
        let bytes = p.encode();
        let base = exact_plan::Plan::decode_admitted::<{ exact_plan::table_id::BASE_MASK }>(&bytes);
        assert_eq!(base.is_err(), limit.is_some());
        let decoded = exact_plan::Plan::decode(&bytes).unwrap();
        assert_eq!(decoded.request_timeout(p.fetches[0].source), limit);
        assert_eq!(decoded.encode(), bytes);
    }
    plan.timeouts.push(plan.timeouts[0].clone());
    assert!(plan.validate().is_err());
}

#[test]
fn only_app_members_select_the_array_writer() {
    let family = "  resource files = path(id) for id in ids key=id as shape string";
    let http = "  resource answers = read(id) for id in ids key=id as shape number";
    for (resource, calls) in [
        (http.to_owned(), false),
        (family.to_owned(), true),
        (format!("{http}\n{family}"), true),
    ] {
        let plan = contract::compile(&format!(
            r#"source read(id: number) -> number:
  url "https://requests.example/{{id}}"
component App:
  state ids = range(17)
{resource}
  view:
    text "Grid"
"#
        ))
        .unwrap();
        let emitted = exact_core_link::emit(&plan).unwrap();
        assert_eq!(emitted.contains(".with_members()"), calls);
        assert_eq!(emitted.contains(".with_http_members()"), !calls);
        let mut links = exact_core_link::DYNAMIC.in_column(exact_core_plan::StyleColumn::Web);
        links.data = Some(const { &exact_core_plan::READS.with_http_members() });
        assert_eq!(
            links
                .admit(&plan)
                .unwrap()
                .missing
                .contains_key("resources.members-unlinked"),
            calls
        );
        if calls {
            links.data = Some(const { &exact_core_plan::READS.with_members() });
        }
        let mut session =
            exact_core_plan::boot_selected(&plan, 1, Default::default(), "/", 0., links).unwrap();
        let last = plan.resources.len() - 1;
        assert_eq!(session.member_call_write(last, &mut String::new()), calls);
    }
}

#[test]
fn field_defaults_require_their_own_decoder() {
    let app = r#"type Row = { pin: bool = true }
component App:
  resource item = read() as shape Row
  view:
    text "item"
"#;
    for enabled in [false, true] {
        let p = contract::compile(&if enabled {
            app.into()
        } else {
            app.replace(" = true", "")
        })
        .unwrap();
        let bytes = p.encode();
        let schema = exact_plan::Plan::decode_schema(&bytes).unwrap();
        assert_eq!(schema.fields, p.fields);
        let links = exact_core_link::emit(&p).unwrap();
        assert_eq!(links.contains(".with_field_defaults()"), enabled);
        let base = exact_plan::Plan::decode_admitted::<{ exact_plan::table_id::BASE_MASK }>(&bytes);
        if enabled {
            assert!(matches!(
                base,
                Err(exact_plan::PlanError::UnadmittedTable {
                    table: "field_defaults",
                    ..
                })
            ));
        } else {
            base.unwrap();
        }
        assert_eq!(exact_plan::Plan::decode(&bytes).unwrap().encode(), bytes);
    }
}

#[test]
fn only_conditional_sends_select_mutation_owners() {
    let source = r#"source store() -> number:
  url "https://requests.example/save"
component App:
  state editing = true
  view:
    column:
      if editing:
        Editor()
component Editor:
  mutation saved as shape number
  action save:
    send saved = store()
  view:
    button "Save" press=save
"#;
    let direct = source.replace("if editing:\n        ", "");
    for (app, conditional) in [(source, true), (direct.as_str(), false)] {
        let plan = exact_plan::Plan::decode(&contract::compile(app).unwrap().encode()).unwrap();
        let emitted = exact_core_link::emit(&plan).unwrap();
        assert_eq!(emitted.contains(".with_mutation_owners()"), conditional);
        let mut links = exact_core_link::DYNAMIC.in_column(exact_core_plan::StyleColumn::Web);
        links.data = Some(exact_core_plan::HTTP_SENDS);
        let bit = exact_core_plan::MUTATION_OWNERS;
        assert_eq!(links.selection() & bit, 0);
        links.data = Some(const { &exact_core_plan::HTTP_SENDS.with_mutation_owners() });
        assert_eq!(links.selection() & bit, bit);
        assert_eq!(
            links
                .admit_linked::<true, { u32::MAX & !exact_core_plan::MUTATION_OWNERS }>(&plan)
                .unwrap()
                .missing
                .contains_key("mutations.owner-unlinked"),
            conditional
        );
        links.data = Some(exact_core_plan::HTTP_SENDS);
        let missing = links.admit(&plan).unwrap().missing;
        assert_eq!(
            missing.contains_key("mutations.owner-unlinked"),
            conditional
        );
    }
}

#[test]
fn an_inline_element_takes_a_solid_border_and_only_apple_hosts_send_its_hover_box() {
    type Emit = fn(&exact_plan::Plan) -> Result<String, String>;
    let uikit: Emit = |p| exact_core_link::emit_uikit(p, false, false, true, false);
    let appkit: Emit = |p| exact_core_link::emit_appkit(p, false, false, true, false);
    let source = |run: &str| {
        // The type exists only in an app that takes the event.
        let action = match run {
            "hover=boxed" => "boxed(inside: bool, e: HoverEvent):\n    box = e.x",
            _ => "over(inside: bool):\n    box = 0",
        };
        format!(
            "component App:\n  state box = 0\n  action {action}\n  view:\n    text:\n      text \"Run \"\n      text \"npm\" {run}\n"
        )
    };
    for (run, apple, others) in [
        ("border=\"1px solid red\"", None, None),
        ("border=\"1px dashed red\"", Some("border_style"), None),
        (
            "border=(box == 0 ? \"1px solid red\" : \"none\")",
            Some("border_style"),
            None,
        ),
        ("hover=over", None, None),
        ("hover=boxed", None, Some("handlers.hover-event")),
    ] {
        let plan = contract::compile(&source(run)).unwrap();
        for (emit, refusal) in [
            (uikit, apple),
            (appkit, apple),
            (exact_core_link::emit_android as Emit, others),
            (exact_core_link::emit_terminal as Emit, others),
        ] {
            let result = emit(&plan);
            match refusal {
                None => assert!(result.is_ok(), "{run}: {:?}", result.err()),
                Some(key) => assert!(result.unwrap_err().contains(key), "{run}"),
            }
        }
    }
}

#[test]
fn a_symbol_with_a_size_stands_among_the_runs_of_a_paragraph_on_apple_hosts() {
    let source = |image: &str| {
        format!(
            "component App:\n  state on = true\n  action go:\n    on = false\n  view:\n    text:\n      text \"Uses \"\n      text padding-left=4:\n        {image}\n        text \"chip\"\n"
        )
    };
    for (image, placed) in [
        (
            "image \"symbol:star\" width=12 height=12 color=\"red\" aria-label=\"Star\"",
            true,
        ),
        (
            "if on:\n          text:\n            image \"symbol:star\" width=\"12px\" height=12",
            true,
        ),
        (
            "if on:\n          image \"symbol:star\" width=12 height=12",
            false,
        ),
        ("image \"symbol:star\" width=12", false),
        (
            "image \"symbol:star\" width=(on ? 12 : 20) height=12",
            false,
        ),
        (
            "image \"symbol:star\" width=12 height=12 margin-right=4",
            false,
        ),
        (
            "image \"symbol:star\" width=12 height=12 press=go role=\"button\"",
            false,
        ),
        ("image \"photo.png\" width=12 height=12", false),
    ] {
        let plan = contract::compile(&source(image)).unwrap();
        for emit in [exact_core_link::emit_uikit, exact_core_link::emit_appkit] {
            let product = emit(&plan, true, false, true, false);
            assert_eq!(product.is_ok(), placed, "{image}: {:?}", product.err());
        }
        assert!(exact_core_link::emit_android(&plan).is_err(), "{image}");
    }
}

#[test]
fn request_writers_follow_the_body_encoding() {
    let source = include_str!("../fixtures/products/fetch.contract");
    let plan = contract::compile(source).unwrap();
    let mut links = exact_core_link::emit(&plan).unwrap();
    let marker = exact_plan::code_links::REQUEST_BODIES;
    assert!(!links.contains(marker));
    for body in [
        "graphql \"query { answer }\"",
        "method \"POST\"\n  body json",
    ] {
        let post = source.replace("\n\n", &format!("\n  {body}\n\n"));
        let plan = contract::compile(&post).unwrap();
        assert!(
            exact_core_link::emit(&plan).unwrap().contains(marker),
            "{body}"
        );
    }
    exact_core_link::enable_plan_updates(&mut links);
    assert!(links.contains(marker));
}

#[test]
fn a_server_that_an_argument_names_selects_the_address_rule() {
    let [fixed, chosen] = ["https://one.example", "{server}"].map(|server| {
        contract::compile(&format!(
            "source load(server: string) -> string:\n  url \"{server}/item\"\n  header \"X-From\" \"{{server}}\"\n  live\ncomponent App:\n  resource item = load(\"https://one.example\") else empty()\n  view:\n    text item\n"
        ))
        .unwrap()
    });
    let rule = "exact_core_fetch::with_servers(exact_core_fetch::FETCHES)";
    assert!(exact_core_link::emit(&chosen).unwrap().contains(rule));
    let mut links = exact_core_link::emit(&fixed).unwrap();
    assert!(!links.contains("with_servers"));
    // A later plan can have such a source.
    exact_core_link::enable_plan_updates(&mut links);
    assert_eq!(links.matches(rule).count(), 1, "{links}");
    let development = exact_core_link::emit_module_development(&fixed, false, false).unwrap();
    assert!(development.contains(rule));
}

#[test]
fn fixed_products_only_link_the_timing_readers_they_use() {
    use exact_plan::code_links::{LIVE_TIME, TRANSITIONS};
    let error = contract::compile("component App\n  view\n    progress end=1000\n").unwrap_err();
    assert_eq!(error.id, "lower-progress-interval");
    for (element, time, transitions) in [
        ("view", false, false),
        ("progress start=0 end=1000", true, false),
        ("time datetime=0 format=\"relative\"", true, false),
        ("view transition=\"opacity 200ms linear\"", false, true),
        (
            "view -exact-layout-transition=\"250ms ease-in-out\"",
            false,
            true,
        ),
    ] {
        let source = format!("component App:\n  view:\n    {element}\n");
        let plan = contract::compile(&source).unwrap();
        let mut links = exact_core_link::emit_uikit(&plan, false, false, true, false).unwrap();
        for (marker, expected) in [(LIVE_TIME, time), (TRANSITIONS, transitions)] {
            assert_eq!(links.contains(marker), expected, "{element}");
        }
        exact_core_link::enable_plan_updates(&mut links);
        assert!(links.contains(LIVE_TIME) && links.contains(TRANSITIONS));
    }
}

#[test]
fn a_table_selects_the_grid_solver_without_a_grid_display() {
    for (content, grid) in [
        ("view", false),
        (
            "table\n      tbody\n        tr\n          td\n            text \"Photo\"",
            true,
        ),
    ] {
        let plan = contract::compile(&format!("component App\n  view\n    {content}\n")).unwrap();
        let mut links = exact_core_link::emit(&plan).unwrap();
        assert_eq!(links.contains("grid: true"), grid, "{content}");
        let development = exact_core_link::emit_module_development(&plan, false, false).unwrap();
        assert!(development.contains("grid: true"));
        exact_core_link::enable_plan_updates(&mut links);
        assert!(
            links.contains("grid: true") && links.contains("driver_grid_"),
            "{links}"
        );
    }
}

#[test]
fn font_leading_is_selected_for_both_apple_products() {
    let marker = exact_plan::code_links::FONT_LEADING;
    for (height, selected) in [
        ("normal", false),
        ("-exact-tight", true),
        ("-exact-loose", true),
    ] {
        let source = format!("component App:\n  view:\n    text \"One\" font=\"-exact-body\" line-height=\"{height}\"\n");
        let plan = contract::compile(&source).unwrap();
        for emit in [exact_core_link::emit_uikit, exact_core_link::emit_appkit] {
            let product = emit(&plan, false, false, true, false).unwrap();
            assert_eq!(product.contains(marker), selected, "{source}");
        }
        assert_eq!(exact_core_link::archive_code(&plan).links(marker), selected);
    }
}

#[test]
fn only_guarded_mutations_link_sibling_send_retirement() {
    let marker = exact_plan::code_links::FENCED_SENDS;
    for (guard, send) in [(false, true), (true, false), (true, true)] {
        let condition = if guard {
            ":\n    when signedIn else redirect home"
        } else {
            ""
        };
        let mutation = if send {
            "  mutation saved as shape number queue\n  action save:\n    send saved = saveOne()\n"
        } else {
            ""
        };
        let source = format!(
            r#"routes nav:
  home "/"
  detail "/detail"{condition}
component App:
  state signedIn = true
{mutation}  view:
    text "Home"
"#
        );
        let plan = contract::compile(&source).unwrap();
        let mut links = exact_core_link::emit_appkit(&plan, false, false, true, false).unwrap();
        assert_eq!(
            exact_core_link::archive_code(&plan).links(marker),
            guard && send
        );
        assert_eq!(links.contains(marker), guard && send);
        exact_core_link::enable_plan_updates(&mut links);
        assert_eq!(links.matches(marker).count(), 1);
    }
}
