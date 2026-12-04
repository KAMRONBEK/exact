use super::*;
use std::cell::Cell;

thread_local! {
    pub(super) static DECODES: Cell<usize> = const { Cell::new(0) };
}

#[test]
fn unrelated_commits_do_not_decode_the_router_at_any_stack_depth() {
    let table = Table {
        routes: [
            ("home", "/", None, true),
            ("thread", "/t/:thread", Some(0), false),
        ]
        .into_iter()
        .map(|(name, pattern, parent, tab)| exact_route::Route {
            name: name.into(),
            pattern: pattern.into(),
            parent,
            tab,
            notfound: false,
            ..Default::default()
        })
        .collect(),
        ..Default::default()
    };
    let mut decodes = Vec::new();
    for depth in [1, 4, 16] {
        let mut runner = Runner::boot(
            test_fixture::plan(&table),
            (),
            exact_kernel::Kernel::with_monospace(),
            Default::default(),
            "/",
        )
        .unwrap();
        for visit in 1..=depth {
            runner
                .act("push", vec![Value::str(&format!("/t/{visit}"))])
                .unwrap();
        }
        runner.take_router_change();
        runner.act("back", vec![]).unwrap();
        let value = runner.slot("nav").unwrap().clone();
        assert_eq!(runner.derive("depth"), Some(&Value::Number(depth as f64)));
        let before = DECODES.get();
        for edit in 0..100 {
            runner
                .act("encode", vec![Value::str(&format!("edit {edit}"))])
                .unwrap();
        }
        decodes.push(DECODES.get() - before);
        assert_eq!(runner.slot("encoded"), Some(&Value::str("edit%2099")));
        assert!(crate::compare::same(runner.slot("nav").unwrap(), &value));
        assert_eq!(runner.location_ahead(), Some(format!("/t/{depth}")));
        let pending = runner.take_router_change().unwrap();
        assert_eq!(pending.visits.len(), depth);
        assert_eq!(pending.removed.len(), 1);
        runner
            .act("encode", vec![Value::str("after drain")])
            .unwrap();
        assert!(runner.take_router_change().is_none());
    }
    assert_eq!(
        decodes,
        [0, 0, 0],
        "100 unrelated commits at depths 1, 4 and 16"
    );
}

#[test]
fn tab_back_target_is_cached_with_zero_decodes_at_scale() {
    let mut routes = vec![
        exact_route::Route {
            name: "today".into(),
            pattern: "/".into(),
            parent: None,
            tab: true,
            ..Default::default()
        },
        exact_route::Route {
            name: "history".into(),
            pattern: "/history".into(),
            parent: None,
            tab: true,
            ..Default::default()
        },
    ];
    for i in 0..97 {
        routes.push(exact_route::Route {
            name: format!("item_{i}"),
            pattern: format!("/item/{i}"),
            parent: Some(0),
            tab: false,
            ..Default::default()
        });
    }
    let table = Table {
        routes,
        ..Default::default()
    };
    let mut runner = Runner::boot(
        test_fixture::plan(&table),
        (),
        exact_kernel::Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    assert_eq!(runner.tab_back_target(), None, "first tab root");
    for i in 0..64 {
        runner
            .act("push", vec![Value::str(&format!("/item/{i}"))])
            .unwrap();
    }
    assert_eq!(runner.tab_back_target(), None, "first tab pushed route");
    runner.act("select", vec![Value::str("history")]).unwrap();
    let target = runner.tab_back_target().expect("later tab root").clone();
    assert_eq!(target.tab, "today");
    assert_eq!(target.location, "/item/63");
    let before = DECODES.get();
    for edit in 0..100 {
        runner
            .act("encode", vec![Value::str(&format!("label {edit}"))])
            .unwrap();
        assert_eq!(runner.tab_back_target(), Some(&target));
        assert_eq!(runner.location_beneath(target.from), None);
    }
    assert_eq!(
        DECODES.get() - before,
        0,
        "label updates and Back target reads must perform zero router decodes"
    );
    // Pushed route on the later tab: tab_back_target is None (a pop runs instead).
    runner.act("push", vec![Value::str("/item/0")]).unwrap();
    assert_eq!(runner.tab_back_target(), None);

    // Untabbed table: tab_back_target is always None.
    let untabbed = Table {
        routes: vec![
            exact_route::Route {
                name: "home".into(),
                pattern: "/".into(),
                ..Default::default()
            },
            exact_route::Route {
                name: "detail".into(),
                pattern: "/detail".into(),
                parent: Some(0),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let mut runner = Runner::boot(
        test_fixture::plan(&untabbed),
        (),
        exact_kernel::Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    assert_eq!(runner.tab_back_target(), None);
    runner.act("push", vec![Value::str("/detail")]).unwrap();
    assert_eq!(runner.tab_back_target(), None);
}

#[test]
fn host_tab_back_handles_rooted_launch_and_webview_root() {
    let table = Table {
        routes: vec![
            exact_route::Route {
                name: "today".into(),
                pattern: "/".into(),
                tab: true,
                ..Default::default()
            },
            exact_route::Route {
                name: "history".into(),
                pattern: "/history".into(),
                tab: true,
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let plan = |webview: bool, with_navigate: bool| {
        let mut b = test_fixture::builder(&table);
        let root_node = if webview {
            exact_kernel::NodeType::WebView as u8
        } else {
            exact_kernel::NodeType::View as u8
        };
        let go = b
            .plan()
            .actions
            .iter()
            .position(|a| b.plan().str(a.name) == "go")
            .map(|i| exact_plan::ActionsId(i as u32))
            .expect("test fixture defines go action");
        let handlers = if with_navigate {
            vec![(EventKind::Navigate, go, &[][..])]
        } else {
            vec![]
        };
        b.node(
            root_node,
            Some(exact_plan::NodesId(0)),
            None,
            0,
            &[],
            &handlers,
            None,
        );
        b.finish().unwrap()
    };
    // Rooted launch at "/history": `today` is not yet in `nav.tabs`.
    // Both with `navigate=go` and without `navigate`, host_tab_back seats and selects `today`.
    for (webview, with_navigate) in [(false, true), (false, false), (true, true)] {
        let built = plan(webview, with_navigate);
        let mut runner = crate::time::launching_with(
            crate::time::Launch {
                rooted: true,
                ..Default::default()
            },
            || {
                Runner::boot(
                    built,
                    (),
                    exact_kernel::Kernel::with_monospace(),
                    Default::default(),
                    "/history",
                )
                .unwrap()
            },
        );
        let target = runner.tab_back_target().expect("rooted history").clone();
        assert_eq!(target.tab, "today");
        assert_eq!(target.location, "/");
        let root_view = runner.kernel().node(runner.roots()[0]).unwrap().children()[0];
        let advanced = runner.host_navigation_at(
            crate::runner::NativeNavigation::BackToFirstTab {
                root: root_view,
                from: target.from,
            },
            10.,
        );
        assert!(
            advanced.error.is_none(),
            "webview={webview} with_navigate={with_navigate}: {:?}",
            advanced.error
        );
        assert_eq!(
            runner.selected_tab().as_deref(),
            Some("today"),
            "webview={webview} with_navigate={with_navigate}"
        );
        assert_eq!(runner.tab_back_target(), None);
        // Must have selected `today` (depth 1 on today), not pushed "/" onto history.
        assert_eq!(runner.derive("depth"), Some(&Value::Number(1.0)));
    }
}
