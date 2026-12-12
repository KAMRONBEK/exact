//! @ref LLP 1038 D3–D5, D7, D11 — the boundary, not another router corpus.
#[path = "support/router.rs"]
mod fixture;
use exact_kernel::Kernel;
use exact_plan::{asm::Asm, Plan, Stdlib, Value};
use exact_route::{Route, Router, Table};
use exact_runner::{DataError, DataSource, Runner, RunnerError};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Default)]
struct Data(Rc<RefCell<Vec<Vec<Value>>>>);
impl DataSource for Data {
    fn query(&mut self, _: &str, args: &[Value]) -> Result<Value, DataError> {
        self.0.borrow_mut().push(args.to_vec());
        Ok(args.first().cloned().unwrap_or(Value::str("asked")))
    }
}
fn table() -> Table {
    Table {
        routes: [
            ("home", "/", None, true),
            ("thread", "/t/:thread", Some(0), false),
            ("details", "/t/:thread/details", Some(1), false),
            ("search", "/search", None, true),
            ("person", "/p/:person", Some(3), false),
        ]
        .into_iter()
        .map(|(n, p, parent, tab)| Route {
            name: n.into(),
            pattern: p.into(),
            parent,
            tab,
            notfound: false,
            ..Default::default()
        })
        .collect(),
        ..Default::default()
    }
}
fn boot(plan: Plan, launch: &str) -> Runner<Data> {
    Runner::boot(
        plan,
        Data::default(),
        Kernel::with_monospace(),
        Default::default(),
        launch,
    )
    .unwrap()
}
fn nav(r: &Runner<Data>) -> Router {
    r.carry().router.unwrap().1
}
fn act(r: &mut Runner<Data>, verb: &str, arg: &str) -> Option<exact_runner::RouterChange> {
    r.take_router_change();
    r.act(
        verb,
        if verb == "back" {
            vec![]
        } else {
            vec![Value::str(arg)]
        },
    )
    .unwrap();
    r.take_router_change()
}

#[test]
fn shapes_round_trip_launch_precedes_initializers_and_state_is_named_json() {
    let table = table();
    let mut r = boot(fixture::plan(&table), "/t/a%2Fb/details?q=hello+world");
    let expected = Router::launch(&table, "/t/a%2Fb/details?q=hello+world").0;
    assert_eq!(nav(&r), expected);
    assert_eq!(
        r.slot("initial_url"),
        Some(&Value::str("/t/a%2Fb/details?q=hello+world"))
    );
    let slot = r.slot("nav").unwrap().clone();
    assert!(slot.conforms(r.plan(), r.plan().slot(r.plan().router.unwrap()).ty));
    r.take_router_change();
    r.act("set", vec![slot.clone()]).unwrap();
    assert!(r.take_router_change().is_none());
    assert_eq!(r.slot("nav"), Some(&slot));
    assert_eq!(nav(&r), expected);
    assert_eq!(r.derive("depth"), Some(&Value::Number(3.0)));
    assert!(matches!(r.derive("stack"), Some(Value::List(v)) if v.len() == 3));
    assert!(matches!(r.derive("top"), Some(Value::Record(v)) if v.len() == 6));
    let state = exact_runner::agent::state(&r);
    assert!(state.contains(r#""nav":{"tab":"home","tabs":[{"name":"home","stack":[{"id":0,"name":"home","url":"/","tab":"home","params":{"thread":"","person":""},"fragment":""}"#), "{state}");
    assert!(state.contains(r#""params":{"thread":"a/b","person":""}"#));
    assert!(act(&mut r, "readParams", "thread").is_none());
    assert_eq!(
        r.slot("read_params"),
        Some(&Value::list(vec![Value::str("a/b"), Value::str("a/b")]))
    );
    act(&mut r, "readSearch", "q");
    assert_eq!(r.slot("read_search"), Some(&Value::str("hello world")));
    act(&mut r, "readSearch", "absent");
    assert_eq!(r.slot("read_search"), Some(&Value::str("")));
    act(&mut r, "encode", "a/b ?é");
    assert_eq!(r.slot("encoded"), Some(&Value::str("a%2Fb%20%3F%C3%A9")));
}

/// The scroll commands a drain carries: `scrollToFragment(visit, fragment,
/// activation)`.
fn fragment_scrolls(r: &mut Runner<Data>) -> Vec<Vec<Value>> {
    (r.take_commands().into_iter())
        .filter(|c| c.name == "scrollToFragment")
        .map(|c| c.args)
        .collect()
}

fn scroll(visit: &Value, fragment: &str, activation: u64) -> Vec<Value> {
    let activation = Value::Number(activation as f64);
    vec![visit.clone(), Value::str(fragment), activation]
}

/// @ref LLP 1153 D5 — the fragment rides on the visit; a host is told to
/// scroll to it on a new visit, a changed fragment or a navigation to it,
/// never on a return by Back or by a location without one.
#[test]
fn a_fragment_rides_on_the_visit_and_asks_one_scroll_per_activation() {
    let mut r = boot(fixture::plan(&table()), "/t/7#moves");
    assert_eq!(r.derive("fragment"), Some(&Value::str("moves")));
    let launched = r.take_router_change().unwrap();
    assert_eq!(
        (
            launched.url.as_str(),
            launched.fragment.as_str(),
            launched.scroll
        ),
        ("/t/7", "moves", true)
    );
    assert_eq!(launched.location(), "/t/7#moves");
    let visit = Value::Number(launched.top as f64);
    assert_eq!(launched.activation, 1);
    assert_eq!(fragment_scrolls(&mut r), [scroll(&visit, "moves", 1)]);
    assert!(fragment_scrolls(&mut r).is_empty(), "asked once");

    // A fragment-only change is the same visit, and scrolls again.
    let change = act(&mut r, "push", "/t/7#stats").unwrap();
    assert_eq!((change.top, change.scroll), (launched.top, true));
    assert_eq!(nav(&r).tabs[0].stack.len(), 2);
    assert_eq!(fragment_scrolls(&mut r), [scroll(&visit, "stats", 2)]);
    // The same fragment again changes no value and scrolls again, as a
    // browser's link to it does: a change of its own, a new activation.
    let repeated = act(&mut r, "go", "/t/7#stats").unwrap();
    assert_eq!((repeated.scroll, repeated.activation), (true, 3));
    assert_eq!(fragment_scrolls(&mut r), [scroll(&visit, "stats", 3)]);

    // A new visit without one asks nothing; the return to /t/7 by Back, or
    // by a location without a fragment, keeps its fragment and its place.
    assert!(!act(&mut r, "push", "/t/7/details").unwrap().scroll);
    let details = nav(&r).tabs[0].stack[2].id;
    assert_eq!(r.location_beneath(details).as_deref(), Some("/t/7"));
    let back = act(&mut r, "back", "").unwrap();
    assert_eq!(
        (back.top, back.fragment.as_str(), back.scroll),
        (launched.top, "stats", false)
    );
    assert!(fragment_scrolls(&mut r).is_empty());
    act(&mut r, "push", "/t/7/details");
    let returned = act(&mut r, "go", "/t/7").unwrap();
    assert_eq!(
        (returned.fragment.as_str(), returned.scroll),
        ("stats", false)
    );
    assert!(fragment_scrolls(&mut r).is_empty());
    assert_eq!(r.visit_location(launched.top).as_deref(), Some("/t/7"));
    // A navigation back to it with its fragment scrolls.
    act(&mut r, "push", "/t/7/details");
    let again = act(&mut r, "go", "/t/7#stats").unwrap();
    assert_eq!((again.top, again.scroll), (launched.top, true));
    assert_eq!(fragment_scrolls(&mut r), [scroll(&visit, "stats", 4)]);

    // `go` to the shown visit without a fragment clears it, and its route
    // goes to its top (the host's `top` or no match).
    let cleared = act(&mut r, "go", "/t/7").unwrap();
    assert_eq!((cleared.fragment.as_str(), cleared.scroll), ("", true));
    assert_eq!(fragment_scrolls(&mut r), [scroll(&visit, "", 5)]);
    assert_eq!(r.derive("fragment"), Some(&Value::str("")));

    // A verb judges its location without an `_exact_share` no claim admits (LLP 1133.024 D3):
    // to the fragment shown, it is the same visit and a new activation.
    act(&mut r, "go", "/t/7#stats");
    fragment_scrolls(&mut r);
    let stripped = act(&mut r, "go", "/t/7?_exact_share=forged#stats").unwrap();
    assert_eq!(
        (stripped.top, stripped.url.as_str(), stripped.activation),
        (launched.top, "/t/7", 7)
    );
    assert_eq!(fragment_scrolls(&mut r), [scroll(&visit, "stats", 7)]);
}

/// @ref LLP 1153 D5.1 — the same visit at another path is a new page: its
/// route is asked to its opening position (no fragment), or to the fragment
/// the location names; a new query alone keeps its place.
#[test]
fn a_visit_replaced_at_another_path_arrives_at_its_opening_position() {
    let mut r = boot(fixture::plan(&table()), "/t/7");
    let top = r.take_router_change().unwrap().top;
    let visit = Value::Number(top as f64);
    assert!(fragment_scrolls(&mut r).is_empty());
    let swapped = act(&mut r, "replace", "/t/8").unwrap();
    assert_eq!(
        (swapped.top, swapped.fragment.as_str(), swapped.scroll),
        (top, "", true)
    );
    assert_eq!(fragment_scrolls(&mut r), [scroll(&visit, "", 1)]);
    assert!(!act(&mut r, "replace", "/t/8?q=a").unwrap().scroll);
    assert!(fragment_scrolls(&mut r).is_empty());
    let anchored = act(&mut r, "replace", "/t/9#moves").unwrap();
    assert_eq!(
        (anchored.fragment.as_str(), anchored.scroll),
        ("moves", true)
    );
    assert_eq!(fragment_scrolls(&mut r), [scroll(&visit, "moves", 2)]);
}

/// @ref LLP 1153 D5 — a navigation is a router value assigned to the
/// router's slot by a commit that lands: a `go` merely computed, or one
/// whose commit is refused, scrolls nothing and spends no activation.
#[test]
fn only_a_navigation_assigned_to_the_router_scrolls() {
    let mut r = boot(fixture::plan(&table()), "/t/7#moves");
    let visit = Value::Number(r.take_router_change().unwrap().top as f64);
    assert_eq!(fragment_scrolls(&mut r), [scroll(&visit, "moves", 1)]);
    assert!(act(&mut r, "peek", "/t/7#moves").is_none());
    assert_eq!(r.slot("peeked"), Some(&Value::str("moves")));
    assert!(
        fragment_scrolls(&mut r).is_empty(),
        "computed, not assigned"
    );
    let before = r.slot("nav").cloned();
    let refused = r.act("goAndTrap", vec![Value::str("/t/7#moves")]);
    assert!(refused.is_err(), "{refused:?}");
    assert_eq!(r.slot("nav"), before.as_ref());
    assert!(r.take_router_change().is_none());
    assert!(fragment_scrolls(&mut r).is_empty(), "refused");
    assert_eq!(act(&mut r, "go", "/t/7#moves").unwrap().activation, 2);
    assert_eq!(fragment_scrolls(&mut r), [scroll(&visit, "moves", 2)]);
}

/// A table counts its locations without the `notfound` row; a push of the
/// one location it declares is no new visit.
#[test]
fn a_table_of_one_location_says_so() {
    let route = |name: &str, pattern: &str, notfound: bool| Route {
        name: name.into(),
        pattern: pattern.into(),
        parent: None,
        tab: false,
        notfound,
        ..Default::default()
    };
    let one = |routes: Vec<Route>| {
        boot(
            fixture::plan(&Table {
                routes,
                ..Default::default()
            }),
            "/",
        )
        .route_one_location()
    };
    assert!(one(vec![route("home", "/", false)]));
    assert!(!one(vec![
        route("home", "/", false),
        route("add", "/add", false)
    ]));
    assert!(one(vec![
        route("home", "/", false),
        route("notfound", "", true)
    ]));
    assert!(!boot(fixture::plan(&table()), "/").route_one_location());
    let mut r = boot(
        fixture::plan(&Table {
            routes: vec![route("home", "/", false)],
            ..Default::default()
        }),
        "/",
    );
    act(&mut r, "push", "/");
    assert_eq!(
        nav(&r).tabs[0].stack.len(),
        1,
        "a push of the one location is no visit"
    );
}

// #527: a reloaded web page launches with the visits Back returns to beneath
// it, one a line before the location, as `go` to each in turn leaves them.
#[test]
fn a_launch_after_earlier_visits_has_them_beneath_and_back_pops_to_each() {
    let table = table();
    let urls = |r: &Runner<Data>| -> Vec<String> {
        nav(r).tabs[0].stack.iter().map(|e| e.url.clone()).collect()
    };
    let mut r = boot(fixture::plan(&table), "/\n/t/a\n/t/b\n/t/b/details");
    let expected = ["/t/b", "/t/b/details"]
        .into_iter()
        .fold(Router::launch(&table, "/t/a").0, |r, v| {
            exact_route::follow(&table, r, v).0
        });
    assert_eq!(nav(&r), expected);
    assert_eq!(urls(&r), ["/", "/t/a", "/t/b", "/t/b/details"]);
    // A location the history holds twice is two visits, one per entry, as a link to each left them
    let twice = boot(fixture::plan(&table), "/\n/t/a\n/\n/t/a");
    assert_eq!(urls(&twice), ["/", "/t/a", "/", "/t/a"]);
    assert_eq!(r.slot("initial_url"), Some(&Value::str("/t/b/details")));
    // The browser's Back hands the root's `navigate` the visit beneath: `go` pops to it.
    act(&mut r, "go", "/t/b");
    assert_eq!(urls(&r), ["/", "/t/a", "/t/b"]);
    act(&mut r, "go", "/t/a");
    assert_eq!(urls(&r), ["/", "/t/a"]);

    // A visit the table no longer matches is left out; with none left, the launch is the location's chain.
    let r = boot(fixture::plan(&table), "/gone\n/t/a\n/t/b/details");
    assert_eq!(urls(&r), ["/", "/t/a", "/t/b/details"]);
    let r = boot(fixture::plan(&table), "/gone\n/t/b/details");
    assert_eq!(nav(&r), Router::launch(&table, "/t/b/details").0);

    // A refused location launches `/` alone, whatever came before it.
    let mut r = boot(fixture::plan(&table), "/t/a\n/absent");
    assert_eq!(nav(&r), Router::launch(&table, "/").0);
    assert_eq!(
        r.journal()
            .filter(|l| l.contains("router launch refused"))
            .count(),
        1
    );
    r.take_router_change();
}

#[test]
fn launch_fallback_is_journaled_and_notfound_preserves_the_location() {
    let mut table = table();
    let mut r = boot(fixture::plan(&table), "/absent?_exact_share=forged");
    assert_eq!(nav(&r), Router::launch(&table, "/").0);
    assert_eq!(r.take_router_change().unwrap().url, "/");
    // The refusal names the location without an `_exact_share` no claim admits (LLP 1133.024 D3).
    assert_eq!(
        r.journal()
            .filter(|l| l.contains("router launch refused"))
            .collect::<Vec<_>>(),
        ["t=0 router launch refused: no route matches /absent"]
    );
    table.routes.push(Route {
        name: "notfound".into(),
        pattern: "".into(),
        parent: None,
        tab: false,
        notfound: true,
        ..Default::default()
    });
    let mut r = boot(fixture::plan(&table), "/absent?q=1");
    assert_eq!(r.take_router_change().unwrap().url, "/absent?q=1");
    assert!(!r.journal().any(|l| l.contains("refused")));
    let mut table = self::table();
    table.routes[0].pattern = "/home".into();
    assert!(matches!(
        Runner::boot(
            fixture::plan(&table),
            Data::default(),
            Kernel::with_monospace(),
            Default::default(),
            "/absent"
        ),
        Err(RunnerError::Router(_))
    ));
}

#[test]
fn drained_changes_describe_commits_across_all_tabs_and_refusals_do_not_change_slots() {
    let mut r = boot(fixture::plan(&table()), "/");
    let boot = r.take_router_change().unwrap();
    assert_eq!(boot.top, 0);
    assert!(boot.removed.is_empty());
    assert!(act(&mut r, "back", "").is_none());
    let pushed = act(&mut r, "push", "/t/1").unwrap();
    assert_eq!(pushed.url, "/t/1");
    assert!(pushed.removed.is_empty());
    let replaced = act(&mut r, "replace", "/t/2").unwrap();
    assert_eq!(replaced.top, pushed.top);
    assert_eq!(replaced.url, "/t/2");
    let selected = act(&mut r, "select", "search").unwrap();
    assert!(selected.removed.is_empty());
    act(&mut r, "push", "/p/3");
    let searched = nav(&r).tabs[1].stack.last().unwrap().id;
    let opened = act(&mut r, "open", "/t/4/details").unwrap();
    assert_eq!(opened.removed, vec![pushed.top]);
    assert!(nav(&r).tabs[1].stack.iter().any(|e| e.id == searched));
    let before = nav(&r);
    let gone = act(&mut r, "go", "/").unwrap();
    assert_eq!(
        gone.removed,
        before.tabs[0].stack[1..]
            .iter()
            .map(|e| e.id)
            .collect::<Vec<_>>()
    );
    assert_eq!(gone.top, 0);
    let before = r.slot("nav").cloned();
    for _ in 0..2 {
        assert!(act(&mut r, "twice", "/absent").is_none());
    }
    assert_eq!(r.slot("nav"), before.as_ref());
    assert_eq!(
        r.journal()
            .filter(|l| l.contains("router push refused"))
            .count(),
        2
    );
    assert!(act(&mut r, "select", "absent").is_none());
    assert_eq!(r.slot("nav"), before.as_ref());
}

#[test]
fn carry_checks_every_retained_entry_and_restarts_at_the_old_top() {
    let t = table();
    let mut r = boot(fixture::plan(&t), "/t/1/details");
    act(&mut r, "select", "search");
    act(&mut r, "push", "/p/2");
    let carried = r.carry();
    let reload = |t: &Table| {
        Runner::boot_carrying(
            fixture::plan(t),
            Data::default(),
            Kernel::with_monospace(),
            &carried,
            Default::default(),
            "/",
        )
        .unwrap()
    };
    assert_eq!(nav(&reload(&t)), nav(&r));
    let mut renamed = t.clone();
    renamed.routes[1].name = "conversation".into();
    let again = reload(&renamed);
    assert_eq!(nav(&again), Router::launch(&renamed, "/p/2").0);
    assert_eq!(again.derive("url"), Some(&Value::str("/p/2")));
    let mut missing_top = t.clone();
    missing_top.routes[4].pattern = "/people/:person".into();
    assert_eq!(reload(&missing_top).derive("url"), Some(&Value::str("/")));
    let mut renamed_param = t.clone();
    renamed_param.routes[4].pattern = "/p/:member".into();
    let again = reload(&renamed_param);
    assert_eq!(nav(&again).next, nav(&r).next);
    assert_eq!(
        exact_route::top(&nav(&again)).unwrap().params["member"],
        "2"
    );
}

#[test]
fn compiled_resources_are_keyed_by_the_evaluated_boot_arguments() {
    let mut b = fixture::builder(&table());
    let nav = b.plan().router.unwrap();
    let string = b.plan().slots[0].ty;
    let mut arg = Asm::new();
    arg.load_slot(nav).call(Stdlib::Top).field(2);
    let arg = b.code(arg);
    let cached = b.resource(
        "page",
        "page",
        &[arg],
        string,
        Some(&Value::str("compiled")),
    );
    b.set_resource_initial_args(cached, &[Value::str("/")]);
    b.resource(
        "static",
        "static",
        &[],
        string,
        Some(&Value::str("static cache")),
    );
    let plan = b.finish().unwrap();
    for (launch, value, queries) in [("/", "compiled", 0), ("/t/42", "/t/42", 1)] {
        let data = Data::default();
        let calls = data.0.clone();
        let r = Runner::boot(
            plan.clone(),
            data,
            Kernel::with_monospace(),
            Default::default(),
            launch,
        )
        .unwrap();
        assert_eq!(r.resource("page"), Some(&Value::str(value)));
        assert_eq!(calls.borrow().len(), queries);
        assert_eq!(
            r.resource_args("page"),
            Some([Value::str(launch)].as_slice())
        );
        assert_eq!(r.resource("static"), Some(&Value::str("static cache")));
    }
}

#[test]
fn deferred_deep_launch_uses_a_placeholder_then_asks_the_current_arguments() {
    #[derive(Default)]
    struct Deferred {
        ready: bool,
        asked: Vec<Vec<Value>>,
    }
    impl DataSource for Deferred {
        fn ready(&self) -> bool {
            self.ready
        }
        fn query(&mut self, _: &str, args: &[Value]) -> Result<Value, DataError> {
            assert!(self.ready, "no app source may run before first pixel");
            self.asked.push(args.to_vec());
            Ok(args[0].clone())
        }
    }
    let mut b = fixture::builder(&table());
    let mut arg = Asm::new();
    arg.load_slot(b.plan().router.unwrap())
        .call(Stdlib::Top)
        .field(2);
    let arg = b.code(arg);
    let string = b.plan().slots[0].ty;
    let page = b.resource(
        "page",
        "page",
        &[arg],
        string,
        Some(&Value::str("placeholder")),
    );
    b.set_resource_initial_args(page, &[Value::str("/")]);
    let plan = b.finish().unwrap();
    // The rule applies to ordinary resources as well as store readers.
    for reader in [false, true] {
        let mut plan = plan.clone();
        plan.resources[0].reader = reader;
        let mut r = Runner::boot(
            plan,
            Deferred::default(),
            Kernel::with_monospace(),
            Default::default(),
            "/t/42/details",
        )
        .unwrap();
        assert_eq!(r.resource("page"), Some(&Value::str("placeholder")));
        assert_eq!(r.derive("depth"), Some(&Value::Number(3.0)));
        assert_eq!(
            r.resource_args("page"),
            Some([Value::str("/t/42/details")].as_slice())
        );
        assert!(r.data_ref().asked.is_empty());
        assert!(r.data_ready().unwrap().is_none());
        r.data().ready = true;
        assert!(r.data_ready().unwrap().is_some());
        assert_eq!(r.data_ref().asked, [vec![Value::str("/t/42/details")]]);
        assert_eq!(r.resource("page"), Some(&Value::str("/t/42/details")));
        assert!(r.data_ready().unwrap().is_none());
        assert_eq!(r.data_ref().asked.len(), 1);
    }
}

#[test]
fn malformed_shapes_and_fractional_ids_are_typed_refusals() {
    let mut plan = fixture::plan(&table());
    let router = plan.slot(plan.router.unwrap()).ty;
    plan.types[router.0 as usize].fields.len = 2;
    assert!(matches!(
        Runner::boot(
            plan,
            Data::default(),
            Kernel::with_monospace(),
            Default::default(),
            "/"
        ),
        Err(RunnerError::Router(_))
    ));
    let mut r = boot(fixture::plan(&table()), "/");
    let before = r.slot("nav").unwrap().clone();
    let Value::Record(v) = &before else { panic!() };
    let mut fields = v.to_vec();
    fields[2] = Value::Number(0.5);
    assert!(matches!(
        r.act("set", vec![Value::record(fields)]),
        Err(RunnerError::Router(_))
    ));
    assert_eq!(r.slot("nav"), Some(&before));
    assert!(!r.is_poisoned());
    assert!(act(&mut r, "push", "/t/1").is_some());
}

#[test]
fn a_resource_refusal_rolls_back_navigation_and_the_next_change_uses_the_committed_value() {
    struct Fail;
    impl DataSource for Fail {
        fn query(&mut self, _: &str, args: &[Value]) -> Result<Value, DataError> {
            if args == [Value::str("/t/fail")] {
                Err(DataError::Unavailable("refused".into()))
            } else {
                Ok(args[0].clone())
            }
        }
    }
    let mut b = fixture::builder(&table());
    let mut args = Asm::new();
    args.load_slot(b.plan().router.unwrap())
        .call(Stdlib::Top)
        .field(2);
    let args = b.code(args);
    let string = b.plan().slots[0].ty;
    b.resource("page", "page", &[args], string, None);
    let mut r = Runner::boot(
        b.finish().unwrap(),
        Fail,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    r.take_router_change();
    let before = r.kernel().epoch();
    let slot = r.slot("nav").cloned();
    assert!(matches!(
        r.act("push", vec![Value::str("/t/fail")]),
        Err(RunnerError::Data { .. })
    ));
    assert_eq!(r.kernel().epoch(), before);
    assert!(r.take_router_change().is_none());
    assert_eq!(r.slot("nav"), slot.as_ref());
    let receipt: exact_kernel::CommitReceipt = r.act("push", vec![Value::str("/t/ok")]).unwrap();
    assert_eq!(
        receipt.epoch, before,
        "navigation alone emits no kernel ops"
    );
    assert_eq!(receipt.batch, 2);
    let change = r.take_router_change().unwrap();
    assert_eq!(change.top, 2);
    assert!(change.removed.is_empty());
}

#[test]
fn a_deep_launch_answering_later_cannot_show_another_locations_compiled_value() {
    struct Later(Rc<RefCell<usize>>);
    impl DataSource for Later {
        fn query(&mut self, _: &str, _: &[Value]) -> Result<Value, DataError> {
            unreachable!()
        }
        fn answer(
            &mut self,
            _: &mut exact_runner::Store,
            _: &str,
            _: &[Value],
        ) -> Result<exact_runner::Answer, DataError> {
            *self.0.borrow_mut() += 1;
            Ok(exact_runner::Answer::Later(exact_runner::Request::get(
                "https://example.test/data",
            )))
        }
    }
    let mut b = fixture::builder(&table());
    let mut arg = Asm::new();
    arg.load_slot(b.plan().router.unwrap())
        .call(Stdlib::Top)
        .field(2);
    let arg = b.code(arg);
    let string = b.plan().slots[0].ty;
    let resource = b.resource(
        "page",
        "page",
        &[arg],
        string,
        Some(&Value::str("home only")),
    );
    b.set_resource_initial_args(resource, &[Value::str("/")]);
    let plan = b.finish().unwrap();
    let calls = Rc::new(RefCell::new(0));
    // @ref LLP 1054.000.002 D1 — the deep launch shows the type's zero,
    // pending, never another location's compiled value.
    let mut deep = Runner::boot(
        plan.clone(),
        Later(calls.clone()),
        Kernel::with_monospace(),
        Default::default(),
        "/t/42",
    )
    .unwrap();
    assert_eq!(deep.resource("page"), Some(&Value::str("")));
    assert_eq!(deep.take_requests().len(), 1);
    assert_eq!(*calls.borrow(), 1);
    let mut r = Runner::boot(
        plan,
        Later(calls.clone()),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    assert_eq!(*calls.borrow(), 1);
    r.act("push", vec![Value::str("/t/42")]).unwrap();
    assert_eq!(*calls.borrow(), 2);
    assert_eq!(r.take_requests().len(), 1);
    assert_eq!(
        r.resource("page"),
        Some(&Value::str("home only")),
        "an already settled value may remain while pending"
    );
}

#[test]
fn router_changes_drain_once_and_survive_unchanged_or_refused_commits() {
    let mut r = boot(fixture::plan(&table()), "/");
    // Boot's change remains pending even if the first action changes nothing.
    let receipt: exact_kernel::CommitReceipt = r.act("back", vec![]).unwrap();
    assert_eq!(receipt.batch, 2);
    assert!(
        receipt.created.is_empty() && receipt.touched.is_empty() && receipt.destroyed.is_empty()
    );
    assert_eq!(r.take_router_change().unwrap().url, "/");
    assert!(r.take_router_change().is_none());
    r.act("push", vec![Value::str("/t/1")]).unwrap();
    let epoch = r.kernel().epoch();
    assert!(r.act("unknown", vec![]).is_err());
    assert_eq!(r.kernel().epoch(), epoch);
    assert_eq!(r.take_router_change().unwrap().url, "/t/1");
    assert!(r.take_router_change().is_none());
    r.act("go", vec![Value::str("/t/1")]).unwrap();
    assert!(r.take_router_change().is_none());
}

#[test]
fn several_commits_before_a_take_keep_the_latest_top_and_all_removals() {
    let mut b = fixture::builder(&table());
    let back = b
        .plan()
        .actions
        .iter()
        .position(|a| b.plan().str(a.name) == "back")
        .unwrap();
    b.timer(1000, exact_plan::ActionsId(back as u32), false);
    let mut r = boot(b.finish().unwrap(), "/t/1/details");
    let before = nav(&r);
    r.take_router_change();
    // One seek makes two removals before a drain; its third firing changes nothing.
    let receipts: Vec<exact_kernel::CommitReceipt> = r.advance(3000.0).unwrap();
    assert_eq!(receipts.len(), 2);
    let change = r.take_router_change().unwrap();
    assert_eq!(change.top, before.tabs[0].stack[0].id);
    assert_eq!(change.url, "/");
    assert_eq!(
        change.removed,
        before.tabs[0].stack[1..]
            .iter()
            .rev()
            .map(|e| e.id)
            .collect::<Vec<_>>()
    );
    assert!(r.take_router_change().is_none());
}

#[test]
fn assigned_router_entries_must_be_canonical_and_match_name_and_params() {
    let mut r = boot(fixture::plan(&table()), "/t/1");
    r.take_router_change();
    let before = r.slot("nav").unwrap().clone();
    let epoch = r.kernel().epoch();
    // Top, root, and an inactive tab all cross the same slot boundary.
    for (tab, entry, field, replacement) in [
        (0, 1, 1, Value::str("home")),
        (0, 1, 2, Value::str("/foo")),
        (0, 1, 2, Value::str("/t/./1")),
        (
            0,
            1,
            4,
            Value::record(vec![Value::str("2"), Value::str("")]),
        ),
        (0, 0, 2, Value::str("/foo")),
        (1, 0, 2, Value::str("/foo")),
    ] {
        let mut path = vec![1, tab, 1, entry, field];
        let mut value = replaced(&before, &path, replacement);
        // The review's exact case: top /foo named home.
        if field == 2 && tab == 0 && entry == 1 && at(&value, &path) == &Value::str("/foo") {
            path[4] = 1;
            value = replaced(&value, &path, Value::str("home"));
        }
        assert!(value.conforms(r.plan(), r.plan().slot(r.plan().router.unwrap()).ty));
        assert!(matches!(
            r.act("set", vec![value]),
            Err(RunnerError::Router(_))
        ));
        assert_eq!(r.slot("nav"), Some(&before));
        assert_eq!(r.kernel().epoch(), epoch);
        assert!(r.take_router_change().is_none());
        assert!(r.journal().last().unwrap().contains("refused: Router"));
        assert!(!r.is_poisoned());
    }
    assert!(act(&mut r, "push", "/t/2").is_some());
}

#[test]
fn carry_rebuilds_when_tab_names_or_order_change() {
    let t = table();
    let r = boot(fixture::plan(&t), "/t/1/details");
    let carried = r.carry();
    let mut added = t.clone();
    added.routes.push(Route {
        name: "settings".into(),
        pattern: "/settings".into(),
        parent: None,
        tab: true,
        notfound: false,
        ..Default::default()
    });
    let mut reordered = t.clone();
    let new_index = [2, 3, 4, 0, 1];
    reordered.routes = [3, 4, 0, 1, 2]
        .into_iter()
        .map(|i| {
            let mut route = t.routes[i].clone();
            route.parent = route.parent.map(|p| new_index[p]);
            route
        })
        .collect();
    let mut removed = t.clone();
    removed.routes[3].tab = false;
    for changed in [&added, &reordered, &removed] {
        let mut next = Runner::boot_carrying(
            fixture::plan(changed),
            Data::default(),
            Kernel::with_monospace(),
            &carried,
            Default::default(),
            "/",
        )
        .unwrap();
        assert_eq!(nav(&next), Router::launch(changed, "/t/1/details").0);
        if changed == &added {
            assert_eq!(
                act(&mut next, "select", "settings").unwrap().url,
                "/settings"
            );
            act(&mut next, "select", "home");
            assert_eq!(
                act(&mut next, "open", "/settings").unwrap().url,
                "/settings"
            );
        }
    }
}

/// Answers `later` with a request; everything else as [`Data`] does.
struct Replies(Data);
impl DataSource for Replies {
    fn query(&mut self, source: &str, args: &[Value]) -> Result<Value, DataError> {
        self.0.query(source, args)
    }
    fn answer(
        &mut self,
        _: &mut exact_runner::Store,
        source: &str,
        args: &[Value],
    ) -> Result<exact_runner::Answer, DataError> {
        Ok(if source == "later" {
            exact_runner::Answer::Later(exact_runner::Request::get("https://fixture.invalid/"))
        } else {
            exact_runner::Answer::Now(self.query(source, args)?)
        })
    }
    fn parse(
        &mut self,
        _: &mut exact_runner::Store,
        _: &str,
        _: &[Value],
        _: exact_runner::Outcome,
    ) -> Result<exact_runner::Answer, DataError> {
        Ok(exact_runner::Answer::Now(Value::str("replied")))
    }
}

#[test]
fn a_refused_navigation_does_not_carry_its_refresh_into_the_next_commit() {
    let mut b = fixture::builder(&table());
    let string = b.primitive(exact_plan::TypeKind::String);
    let (index, nav) = b
        .plan()
        .slots
        .iter()
        .enumerate()
        .find(|(_, s)| b.plan().str(s.name) == "nav")
        .map(|(i, s)| (exact_plan::SlotsId(i as u32), s.ty))
        .unwrap();
    let rows = b.resource("rows", "rows", &[], string, None);
    let later = b.resource("later", "later", &[], string, Some(&Value::str("baked")));
    b.set_resource_initial_args(later, &[]);
    for (name, resource, set) in [
        ("refreshLater", later, false),
        ("refreshAndSet", rows, true),
    ] {
        let mut a = Asm::new();
        a.refresh(resource);
        if set {
            a.load_param(0).store_slot(index);
        }
        a.op(exact_plan::Opcode::Unit, &[]);
        let code = b.code(a);
        let (params, writes) = if set {
            (vec![("value", nav)], vec![index])
        } else {
            (vec![], vec![])
        };
        b.action(name, &params, &writes, code);
    }
    let mut r = Runner::boot(
        b.finish().unwrap(),
        Replies(Data::default()),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    r.act("refreshLater", vec![]).unwrap();
    let ticket = r.take_requests().remove(0).ticket;
    let asked = r.data().0 .0.borrow().len();
    // Shape-correct but not a router: `next` must exceed every visit id.
    let Some(Value::Record(fields)) = r.slot("nav").cloned() else {
        panic!("router record")
    };
    let mut forged = fields.to_vec();
    forged[2] = Value::Number(0.);
    assert!(matches!(
        r.act("refreshAndSet", vec![Value::record(forged)]),
        Err(RunnerError::Router(_))
    ));
    r.fulfill(ticket, exact_runner::Outcome::Storage(Vec::new()))
        .unwrap()
        .unwrap();
    assert_eq!(r.resource("later"), Some(&Value::str("replied")));
    assert_eq!(
        r.data().0 .0.borrow().len(),
        asked,
        "the refused refresh never reaches the source"
    );
}

/// `v` with the item at `path` (positions through records and lists)
/// replaced.
fn replaced(v: &Value, path: &[usize], new: Value) -> Value {
    let Some((&first, rest)) = path.split_first() else {
        return new;
    };
    let (Value::Record(items) | Value::List(items)) = v else {
        panic!("a record or a list")
    };
    let mut items = items.to_vec();
    items[first] = replaced(&items[first], rest, new);
    match v {
        Value::Record(_) => Value::record(items),
        _ => Value::list(items),
    }
}

fn at<'a>(v: &'a Value, path: &[usize]) -> &'a Value {
    path.iter().fold(v, |v, &i| match v {
        Value::Record(items) | Value::List(items) => &items[i],
        _ => panic!("a record or a list"),
    })
}

/// LLP 1115 D5: a host's own Back for a route with no Back control goes to
/// the location of the visit beneath it, on whichever stack holds it.
#[test]
fn the_location_beneath_a_visit_is_its_stacks_previous_entry() {
    let mut r = boot(fixture::plan(&table()), "/t/1/details");
    let stack = nav(&r).tabs[0].stack.clone();
    assert_eq!(stack.len(), 3);
    assert_eq!(r.location_beneath(stack[2].id).as_deref(), Some("/t/1"));
    assert_eq!(r.location_beneath(stack[1].id).as_deref(), Some("/"));
    assert_eq!(r.location_beneath(stack[0].id), None);
    assert_eq!(r.location_beneath(u64::MAX), None);
    assert_eq!(r.location_behind().as_deref(), Some("/t/1"));
    assert_eq!(
        r.visit_location(stack[2].id).as_deref(),
        Some("/t/1/details")
    );
    assert_eq!(r.visit_location(u64::MAX), None);
    // A retained tab's visit answers too; going there pops as `back` would.
    act(&mut r, "select", "search");
    assert_eq!(r.location_beneath(stack[2].id).as_deref(), Some("/t/1"));
    assert_eq!(r.location_behind(), None, "the selected stack's root");
    act(&mut r, "select", "home");
    let to = r.location_beneath(stack[2].id).unwrap();
    let change = act(&mut r, "go", &to).unwrap();
    assert_eq!(
        (change.top, change.removed),
        (stack[1].id, vec![stack[2].id])
    );
}

/// LLP 1115 D5 with no `navigate` handler: the host's own Back is the
/// router's `back`, one commit journaled as `host back`, and only from the
/// selected top that has a visit beneath it.
#[test]
fn a_host_back_pops_the_selected_top_as_its_own_commit() {
    let mut r = boot(fixture::plan(&table()), "/t/1/details");
    r.take_router_change();
    let stack = nav(&r).tabs[0].stack.clone();
    assert!(r.host_back(stack[1].id).unwrap().is_none(), "not the top");
    assert!(r.host_back(u64::MAX).unwrap().is_none());
    assert!(r.take_router_change().is_none());
    assert!(r.host_back(stack[2].id).unwrap().is_some());
    let change = r.take_router_change().unwrap();
    assert_eq!(
        (change.top, change.url.as_str(), change.removed),
        (stack[1].id, "/t/1", vec![stack[2].id])
    );
    assert_eq!(r.journal().filter(|l| l.contains("host back")).count(), 1);
    r.host_back(stack[1].id).unwrap();
    assert!(
        r.host_back(stack[0].id).unwrap().is_none(),
        "a stack's root has nowhere to go"
    );
    assert_eq!(nav(&r).tabs[0].stack.len(), 1);
}

#[test]
fn a_host_history_jump_selects_the_exact_visit_in_one_commit() {
    let mut r = boot(fixture::plan(&table()), "/t/1/details");
    act(&mut r, "push", "/t/1");
    act(&mut r, "push", "/t/1/details");
    let stack = nav(&r).tabs[0].stack.clone();
    assert_eq!(stack.len(), 5);
    assert_eq!(stack[1].url, stack[3].url);
    let source = stack[4].id;
    let target = stack[1].id;
    let other = nav(&r).tabs[1].stack[0].id;
    r.take_router_change();
    for (from, to) in [
        (source, source),
        (stack[3].id, target),
        (source, other),
        (u64::MAX, target),
        (source, u64::MAX),
    ] {
        assert!(r.host_back_to(from, to).unwrap().is_none());
        assert!(r.take_router_change().is_none());
        assert_eq!(nav(&r).tabs[0].stack, stack);
    }
    act(&mut r, "select", "search");
    assert!(
        r.host_back_to(source, target).unwrap().is_none(),
        "the source must be selected"
    );
    act(&mut r, "select", "home");
    assert!(r.host_back_to(source, target).unwrap().is_some());
    let change = r.take_router_change().unwrap();
    assert_eq!(change.top, target);
    assert_eq!(change.url, "/t/1");
    assert_eq!(
        change.removed,
        stack[2..].iter().map(|entry| entry.id).collect::<Vec<_>>()
    );
    assert_eq!(nav(&r).tabs[0].stack, stack[..2]);
    assert_eq!(
        r.journal()
            .filter(|line| line.contains("host back to"))
            .count(),
        1
    );
    assert!(
        r.host_back_to(source, target).unwrap().is_none(),
        "replaying a completed jump does nothing"
    );
    assert_eq!(r.visit_location(source), None);
    assert!(
        r.host_back_to(target, source).unwrap().is_none(),
        "a removed destination cannot be revisited"
    );
    assert!(r.take_router_change().is_none());
}

/// LLP 1115.000 D4.3 with no `navigate` handler: the host's own navigation
/// to a location (the browser's Forward, a link to a declared route) is the
/// router's `go`, one commit journaled as `host go`; nothing when `go`
/// leaves the router as it is.
#[test]
fn a_host_go_goes_to_a_location_as_its_own_commit() {
    let mut r = boot(fixture::plan(&table()), "/t/1");
    r.take_router_change();
    let stack = nav(&r).tabs[0].stack.clone();
    // Forward to a visit that was popped: a push.
    assert!(r.host_go("/t/1/details", None).unwrap().is_some());
    let change = r.take_router_change().unwrap();
    assert_eq!(
        (
            change.url.as_str(),
            change.removed,
            nav(&r).tabs[0].stack.len()
        ),
        ("/t/1/details", vec![], 3)
    );
    // A location beneath the top: back to it, however many visits away.
    assert!(r.host_go("/", None).unwrap().is_some());
    let change = r.take_router_change().unwrap();
    assert_eq!((change.top, change.removed.len()), (stack[0].id, 2));
    // Another tab's top: that tab is selected.
    assert!(r.host_go("/search", None).unwrap().is_some());
    assert_eq!(nav(&r).tab, "search");
    assert_eq!(r.journal().filter(|l| l.contains("host go")).count(), 3);
    // The location on top, and one no route matches: no commit, and the refusal is journaled.
    r.take_router_change();
    assert!(r.host_go("/search", None).unwrap().is_none());
    assert!(r.host_go("/nowhere", None).unwrap().is_none());
    assert!(r.take_router_change().is_none());
    assert_eq!(r.journal().filter(|l| l.contains("host go")).count(), 3);
    assert_eq!(
        r.journal()
            .filter(|l| l.contains("refused") && l.contains("/nowhere"))
            .count(),
        1
    );
}

#[test]
fn a_refused_forward_keeps_history_and_does_not_mark_the_next_commit() {
    for handler in ["goAndTrap", "peek"] {
        let mut b = fixture::builder(&table());
        let action = b
            .plan()
            .actions
            .iter()
            .position(|a| b.plan().str(a.name) == handler)
            .unwrap();
        b.node(
            exact_kernel::NodeType::View as u8,
            Some(exact_plan::NodesId(0)),
            None,
            1,
            &[],
            &[(
                exact_plan::EventKind::Navigate,
                exact_plan::ActionsId(action as u32),
                &[],
            )],
            None,
        );
        let mut r = boot(b.finish().unwrap(), "/");
        for location in ["/t/a", "/t/b", "/t/a"] {
            act(&mut r, "push", location);
        }
        act(&mut r, "back", "");
        let before = nav(&r);
        let root = r.roots()[0];
        let target = r.kernel().node(root).unwrap().children()[0];
        let result = r.host_forward(target);
        assert_eq!(result.is_err(), handler == "goAndTrap", "{result:?}");
        assert_eq!(nav(&r), before);
        assert_eq!(r.location_ahead().as_deref(), Some("/t/a"));
        // This is an ordinary Back to the same URL the refused Forward named.
        act(&mut r, "go", "/t/a");
        assert_eq!(r.location_ahead().as_deref(), Some("/t/b"));
        let fallback_root = r.roots()[0];
        r.host_forward(fallback_root).unwrap();
        assert_eq!(r.location_ahead().as_deref(), Some("/t/a"));
        r.host_forward(fallback_root).unwrap();
        assert_eq!(r.location_ahead(), None);
        assert!(r.host_forward(fallback_root).unwrap().is_none());

        act(&mut r, "push", "/t/a");
        act(&mut r, "push", "/t/b");
        act(&mut r, "back", "");
        act(&mut r, "replace", "/t/b#draft");
        let before = nav(&r);
        let result = r.host_forward(target);
        assert_eq!(result.is_err(), handler == "goAndTrap", "{result:?}");
        assert_eq!(nav(&r), before);
        assert_eq!(r.location_ahead().as_deref(), Some("/t/b"), "{handler}");
    }
}

#[test]
fn forward_to_the_current_location_consumes_one_destination() {
    for handler in [None, Some("go")] {
        let mut b = fixture::builder(&table());
        if let Some(handler) = handler {
            let action = b
                .plan()
                .actions
                .iter()
                .position(|a| b.plan().str(a.name) == handler)
                .unwrap();
            b.node(
                exact_kernel::NodeType::View as u8,
                Some(exact_plan::NodesId(0)),
                None,
                1,
                &[],
                &[(
                    exact_plan::EventKind::Navigate,
                    exact_plan::ActionsId(action as u32),
                    &[],
                )],
                None,
            );
        }
        let mut r = boot(b.finish().unwrap(), "/");
        for location in ["/t/a", "/t/b"] {
            act(&mut r, "push", location);
        }
        act(&mut r, "replace", "/t/a");
        act(&mut r, "push", "/t/b");
        act(&mut r, "back", "");
        act(&mut r, "back", "");
        let before = nav(&r);
        let root = r.roots()[0];
        let target = match handler {
            Some(_) => r.kernel().node(root).unwrap().children()[0],
            None => root,
        };
        assert!(r.host_forward(target).unwrap().is_some(), "{handler:?}");
        assert_eq!(nav(&r), before);
        assert_eq!(r.location_ahead().as_deref(), Some("/t/b"));
        r.host_forward(target).unwrap();
        assert_eq!(exact_route::top(&nav(&r)).unwrap().url, "/t/b");
        assert_eq!(r.location_ahead(), None);
    }
}

/// LLP 1132 D1, "Cause": work that fell due runs before an input's own
/// action in its dispatch, and a navigation it makes there is its own, not
/// the input's.
#[test]
fn a_change_says_whether_work_that_fell_due_made_it() {
    let plan = contract::compile(
        r#"routes nav
  home "/"
  later "/later"
  now "/now"

component App
  state armed = false
  state count = 0
  task soon when armed
    after(1000, later)
  action arm
    armed = true
  action later
    armed = false
    nav = push(nav, "/later")
  action bump
    count = count + 1
  action now
    nav = push(nav, "/now")
  view
    main navigationKey=`${top(nav).id}` testId="navigation"
      for e in stack(nav) key=e.id
        column navigationKey=`${e.id}`
          button "arm" press=arm testId=`arm-${e.id}`
          button "bump" press=bump testId=`bump-${e.id}`
          button "now" press=now testId=`now-${e.id}`
"#,
    )
    .unwrap();
    let mut r = Runner::boot(
        plan,
        Data::default(),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    let view = |r: &Runner<Data>, id: &str| {
        let key = r.kernel().find_first_by_test_id(id).unwrap();
        r.kernel().node_by_key(key).unwrap().id
    };
    let home = nav(&r).tabs[0].stack[0].id;
    let press = |r: &mut Runner<Data>, id: String, at: f64| {
        let a = r.dispatch_at(view(r, &id), exact_runner::Event::Press, at);
        assert!(a.error.is_none(), "{:?}", a.error);
    };
    press(&mut r, format!("arm-{home}"), 0.0);
    r.take_router_change();
    // The timer is overdue when the press arrives: it pushes before `bump` runs
    press(&mut r, format!("bump-{home}"), 1500.0);
    let change = r.take_router_change().unwrap();
    assert_eq!(change.url, "/later");
    assert!(change.due, "the timer's push");
    press(&mut r, format!("now-{home}"), 1600.0);
    let change = r.take_router_change().unwrap();
    assert_eq!(change.url, "/now");
    assert!(!change.due, "the press's own push");
}

#[test]
fn external_route_policy_enforces_cold_warm_and_preserves_internal_navigation() {
    let plan = contract::compile(
        r#"routes nav external=none fallback=notifUnknown
  home "/"
  notifItem "/notifications/item/:id" external=link
  notifUnknown "/notifications/unknown" external=link
  transfer "/transfer"
  secret "/secret" external=none
  notfound
component App
  action goTransfer
    nav = push(nav, "/transfer")
  action goSecret
    nav = go(nav, "/secret")
  view
    text top(nav).url
"#,
    )
    .unwrap();
    // Wait: `secret` inherits table fallback unless no table fallback exists; also test a table without fallback.
    let no_fb_plan = contract::compile(
        r#"routes nav
  home "/"
  secret "/secret" external=none
component App
  action goSecret
    nav = push(nav, "/secret")
  view
    text top(nav).url
"#,
    )
    .unwrap();

    // 1. Normal app icon launch (external_launch == false) opens `/` even when `home` is `external=none`.
    let mut normal = Runner::boot(
        plan.clone(),
        Data::default(),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    assert_eq!(nav(&normal).tabs[0].stack[0].name, "home");
    assert!(!normal.journal().any(|l| l.contains("refused")));

    // 2. Internal Contract navigation still reaches `external=none` routes freely.
    normal.act("goTransfer", vec![]).unwrap();
    assert_eq!(exact_route::top(&nav(&normal)).unwrap().url, "/transfer");
    normal.act("goSecret", vec![]).unwrap();
    assert_eq!(exact_route::top(&nav(&normal)).unwrap().url, "/secret");
    assert!(!normal.journal().any(|l| l.contains("refused")));

    // 3. Warm `resolve_external` admits allowlisted route, redirects disallowed & unknown routes.
    assert_eq!(
        normal
            .resolve_external("/notifications/item/42?src=push")
            .unwrap(),
        "/notifications/item/42?src=push"
    );
    // An admitted location is handed on without an `_exact_share` no claim admits
    // (LLP 1133.024 D3). A plan with no router has nothing to strip it and hands the location
    // on as given.
    assert_eq!(
        normal
            .resolve_external("/notifications/item/42?src=push&_exact_share=forged#top")
            .unwrap(),
        "/notifications/item/42?src=push#top"
    );
    let no_router = contract::compile("component App\n  view\n    text \"hi\"\n").unwrap();
    assert_eq!(
        boot(no_router, "/")
            .resolve_external("/item?_exact_share=forged")
            .unwrap(),
        "/item?_exact_share=forged"
    );
    assert_eq!(
        normal.resolve_external("/transfer").unwrap(),
        "/notifications/unknown"
    );
    assert_eq!(
        normal.resolve_external("/bogus/path").unwrap(),
        "/notifications/unknown"
    );
    assert!(normal
        .journal()
        .any(|l| l.contains("router external refused: route `transfer`")));
    assert!(normal
        .journal()
        .any(|l| l.contains("router external refused: route `notfound`")));

    // 4. Cold external launch (external_launch == true): admitted vs redirected.
    let ext_launch = exact_runner::time::Launch {
        external_launch: true,
        ..exact_runner::time::Launch::NONE
    };
    let admitted = exact_runner::time::launching_with(ext_launch.clone(), || {
        Runner::boot(
            plan.clone(),
            Data::default(),
            Kernel::with_monospace(),
            Default::default(),
            "/notifications/item/9",
        )
        .unwrap()
    });
    assert_eq!(
        exact_route::top(&nav(&admitted)).unwrap().url,
        "/notifications/item/9"
    );
    let redirected = exact_runner::time::launching_with(ext_launch.clone(), || {
        Runner::boot(
            plan.clone(),
            Data::default(),
            Kernel::with_monospace(),
            Default::default(),
            "/transfer?amount=999",
        )
        .unwrap()
    });
    assert_eq!(
        exact_route::top(&nav(&redirected)).unwrap().url,
        "/notifications/unknown"
    );
    assert!(redirected
        .journal()
        .any(|l| l.contains("router external launch refused: route `transfer`")));

    // 5. Cold external launch without fallback boots cleanly at `/` and journals refusal.
    let refused_cold = exact_runner::time::launching_with(ext_launch, || {
        Runner::boot(
            no_fb_plan.clone(),
            Data::default(),
            Kernel::with_monospace(),
            Default::default(),
            "/secret",
        )
        .unwrap()
    });
    assert_eq!(exact_route::top(&nav(&refused_cold)).unwrap().url, "/");
    assert!(refused_cold
        .journal()
        .any(|l| l.contains("router external launch refused: route `secret`")));

    // 6. Headless-wake `host_launch` redirects with fallback and refuses without fallback.
    let mut wake = Runner::boot(
        plan,
        Data::default(),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    assert!(wake.host_launch("/transfer").unwrap().is_some());
    assert_eq!(
        exact_route::top(&nav(&wake)).unwrap().url,
        "/notifications/unknown"
    );

    let mut wake_no_fb = Runner::boot(
        no_fb_plan,
        Data::default(),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    assert!(wake_no_fb.host_launch("/secret").unwrap().is_none());
    assert_eq!(exact_route::top(&nav(&wake_no_fb)).unwrap().url, "/");
    assert!(wake_no_fb.resolve_external("/secret").is_err());
}
