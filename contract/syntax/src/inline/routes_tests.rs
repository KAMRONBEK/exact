//! Routes, their panes and visits through the expansion of components.
use crate::ast::Expr;

/// A tab panel's contents are one arm (LLP 1075.003 §9.14) in typed
/// expansion as in ordinary: a role passed as a typed prop reaches the
/// element ascribed, and is still the literal `"tabpanel"`.
#[test]
fn a_tab_panel_is_one_arm_in_both_expansions() {
    use crate::Node;
    let src = "routes nav
  tab a \"/\"
  tab b \"/b\"

component App
  view
    main navigationKey=`${top(nav).id}` navigationBack=\"back\"
      for t in nav.tabs key=t.name
        Panel(kind=\"tabpanel\", name=t.name)

component Panel
  props
    kind: string
    name: string
  view
    column role=kind id=`panel-${name}`
      Editor()

component Editor
  state draft = \"\"
  view
    text draft
    Label()

component Label
  view
    text \"edit\"
";
    for role in [
        r#""tabpanel""#,
        r#"`tab${"panel"}`"#,
        r#"`${"tab"}pa${"nel"}`"#,
    ] {
        let source = src.replace(r#""tabpanel""#, role);
        let file = crate::parse(&source).unwrap();
        let plain = super::expand(&file).unwrap();
        let (typed, errors) = super::expand_typed(&file);
        assert!(errors.is_empty(), "{errors:?}");
        let checked = super::Expanded {
            decided_arms: true,
            ..Default::default()
        };
        let (app, bodies, errors) =
            super::expand_selective_sites(&file, &["Editor".into()].into(), None, false, &checked);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(app.root.name, "App");
        assert_eq!(app.root.states[0].name, "nav");
        assert!(
            matches!(&bodies[2].view[1], Node::Element { tag, instance: 1, .. } if tag == "text")
        );

        fn whens(nodes: &[Node]) -> usize {
            Node::walk(nodes)
                .filter(|n| matches!(n, Node::When { .. }))
                .count()
        }
        assert_eq!(whens(&plain.root.view), 1);
        assert_eq!(whens(&typed.root.view), 1);
        let implicit = source.replace(r#" navigationBack="back""#, "");
        let implicit = crate::parse(&implicit).unwrap();
        let (implicit, errors) = super::expand_typed(&implicit);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(whens(&implicit.root.view), 1);
        assert_eq!(implicit.owners, plain.owners);
        assert_eq!(plain.owners, typed.owners);
        assert!(matches!(
            plain.owners.last(),
            Some(super::Owner::Arm { arm: 0, .. })
        ));
    }
    let dynamic = src.replace(r#""tabpanel""#, "`tab${t.name}`");
    let expanded = super::expand(&crate::parse(&dynamic).unwrap()).unwrap();
    assert!(!Node::walk(&expanded.root.view).any(|n| matches!(n, Node::When { .. })));
}

#[test]
fn only_a_visit_in_the_routers_tab_stack_declares_a_sheet() {
    let source = r#"
routes nav:
  tab feed "/":
    edit "/edit"
  tab search "/search"
component App:
  view:
    main navigationKey=`${top(nav).id}`:
      for tab in nav.tabs key=tab.name:
        column role="tabpanel" id=`panel-${tab.name}`:
          for visit in tab.stack key=visit.id:
            if visit.name == "edit":
              column navigationKey=`${visit.id}` navigationPresentation="modal"
"#;
    let presentation = |src: &str| {
        crate::parse(src).unwrap().routes.unwrap().rows[1]
            .presentation
            .clone()
    };
    assert_eq!(presentation(source).as_deref(), Some("modal"));
    for src in [
        source.replace("nav.tabs", "data.tabs"),
        source.replace("tabpanel", "group"),
        source.replace("tab.stack", "data.stack"),
        source.replace("key=visit.id", "key=visit.name"),
        source.replace("`${visit.id}`", "`${tab.name}`"),
    ] {
        assert_eq!(presentation(&src), None, "{src}");
    }
}

#[test]
fn a_route_and_its_pane_can_both_ask_for_the_inspector() {
    let source = r#"
routes nav:
  home "/":
    info "/info" inspector
component App:
  view:
    main navigationKey=`${top(nav).id}`:
      for visit in stack(nav) key=visit.id:
        if visit.name == "info":
          column navigationKey=`${visit.id}` navigationPresentation="modal" navigationInspector=true
"#;
    for route in ["inspector", "modal", ""] {
        let file = crate::parse(&source.replace("inspector\n", &format!("{route}\n"))).unwrap();
        let info = &file.routes.as_ref().unwrap().rows[1];
        assert_eq!(info.presentation.as_deref(), Some("inspector"), "{route}");
        let app = super::expand(&file).unwrap();
        let left = crate::Node::walk(&app.root.view).any(|node| {
            matches!(node, crate::Node::Element { attrs, .. }
                if attrs.iter().any(|a| a.name == "navigationInspector"))
        });
        assert!(!left, "{route}");
    }
}

#[test]
fn only_the_outlet_panel_owns_a_lazy_arm() {
    use crate::Node;
    let file = crate::parse(
        r#"routes nav:
  tab home "/" Screen
  tab saved "/saved" Screen
component App:
  view:
    main:
      outlet
component Screen:
  view:
    column:
      column role="tabpanel":
        text "Local"
"#,
    )
    .unwrap();
    let app = super::expand(&file).unwrap();
    let panels: Vec<_> = Node::walk(&app.root.view)
        .filter_map(|node| match node {
            Node::Element {
                attrs, children, ..
            } if attrs.iter().any(|a| a.name == "role") => Some(matches!(
                children.as_slice(),
                [Node::When {
                    cond: Expr::Bool(true, _),
                    ..
                }]
            )),
            _ => None,
        })
        .collect();
    assert_eq!(panels, [true, false]);
}

#[test]
fn route_screens_and_their_subsections_refuse_visit_owned_pages() {
    for screen in ["Screen", "Feed"] {
        let file = crate::parse(&format!(
            r#"routes nav:
  home "/" {screen}
component App:
  view:
    outlet
component Screen:
  view:
    Feed()
component Feed:
  resource rows = fetch(cursor)
    pages cursor: string
    next page => some(page)
    limit 3
    as shape string
  view:
    text rows.length.toString()
"#
        ))
        .unwrap();
        let error = super::expand(&file).unwrap_err();
        assert_eq!(error.id, "syntax-resource-pages-for", "{screen}: {error}");
        assert_eq!(
            error.span,
            file.components.last().unwrap().resources[0].span
        );
    }
}

#[test]
fn route_resource_status_calls_resolve_inside_a_slot_fill() {
    let file = crate::parse(
        r#"routes nav:
  home "/" Home

component App:
  view:
    main:
      outlet

component Frame:
  slot
  view:
    column:
      children

component Home:
  resource r = load() as shape string else empty()
  view:
    Frame():
      if pending(r):
        text "loading"
      if failed(r):
        text "error"
      text r
"#,
    )
    .unwrap();
    let (expanded, errors) = super::expand_typed(&file);
    assert!(errors.is_empty(), "{errors:?}");
    let lifted = &expanded.root.resources[0].name;
    let mut calls = Vec::new();
    for node in crate::Node::walk(&expanded.root.view) {
        match node {
            crate::Node::When {
                cond: Expr::Call(name, args, _),
                ..
            } if matches!(name.as_str(), "pending" | "failed") => {
                let [Expr::Ident(id, _), visit] = &args[..] else {
                    panic!("{args:?}")
                };
                assert_eq!(id, lifted);
                assert!(crate::ast::visit_id(visit).is_some(), "{visit:?}");
                calls.push(name.as_str());
            }
            _ => {}
        }
    }
    assert_eq!(calls, ["pending", "failed"]);
}

#[test]
fn a_refused_visit_request_keeps_no_partial_inputs() {
    for (declarations, reason) in [
        (
            r#"state query = ""
  resource hits = lookup(query, later) as shape string
  resource later = read() as shape string"#,
            "declare `later` above `hits`",
        ),
        (
            r#"resource item = read() as shape string
  state query = item
  resource hits = lookup(query) as shape string"#,
            "before its input state initializes",
        ),
        // The next request reads the refused one, which is no second mistake.
        (
            r#"state query = ""
  resource hits = lookup(query) when !pending(hits) as shape string
  resource more = lookup(hits) when !pending(hits) as shape string"#,
            "its own answer or status",
        ),
    ] {
        let file = crate::parse(&format!(
            r#"routes nav:
  search "/" Search
component App:
  view:
    main:
      outlet
component Search:
  {declarations}
  view:
    text hits
"#,
        ))
        .unwrap();
        let (expanded, errors) = super::expand_typed(&file);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].id, "syntax-child-request-state");
        assert!(errors[0].message.contains(reason), "{errors:?}");
        assert!(
            expanded.visit_inputs.is_empty(),
            "{:?}",
            expanded.visit_inputs
        );
    }
}

/// A second source that cannot stand in is refused by its authored name, never dropped.
#[test]
fn a_screen_or_a_row_refuses_a_second_source_it_cannot_ask() {
    let row = r#"for id in ["a"] key=id:
        Row(id=id)"#;
    let screen = "resource x = first() as shape string else second()";
    for (load, root, home, reason) in [
        (screen, "outlet", "text x", "a declared `source`"),
        ("", row, r#"text "Home""#, "a custom placeholder"),
    ] {
        let file = crate::parse(&format!(
            r#"routes nav:
  home "/" Home
source second() -> string:
  url "https://menu.example/standard"
source one(id: string) -> string:
  url "https://menu.example/{{id}}"
component App:
  view:
    main:
      {root}
component Home:
  {load}
  view:
    {home}
component Row:
  props:
    id: string
  resource x = one(id) as shape string else second()
  view:
    text x
"#
        ))
        .unwrap();
        let (_, errors) = super::expand_typed(&file);
        let error = errors.first().expect("a refusal");
        assert_eq!(error.id, "syntax-child-request-place");
        assert!(
            error.message.contains("`x`") && error.message.contains(reason),
            "{errors:?}"
        );
        assert!(
            errors.iter().all(|e| !e.message.contains('@')),
            "{errors:?}"
        );
    }
}

/// An `outlet` keys its pages by visit, so the root's key is the compiler's to choose, also when
/// every screen has a key of its own.
#[test]
fn the_root_key_is_the_authors_only_when_it_names_the_open_visit() {
    use crate::Node;
    let written = |root: &str, screen: &str| {
        let source = format!(
            "routes nav:\n  home \"/\" Home\n  far \"/far\" Far\ncomponent App:\n  view:\n    main navigationKey={root}:\n      outlet\n\
             component Home:\n  view:\n    {screen}\n\
             component Far:\n  view:\n    column navigationKey=\"/far\":\n      text \"Far\"\n"
        );
        let file = crate::parse(&source).unwrap();
        let view = super::routes::expand_outlets(&file, &file.components[0].view).unwrap();
        let [Node::Element { attrs, .. }] = &view[..] else {
            panic!("the root is an element")
        };
        attrs[0].written
    };
    for screen in [
        "text \"Home\"",
        "column navigationKey=\"/\":\n      text \"Home\"",
    ] {
        for (root, own) in [
            ("top(nav).url", false),
            ("`page-${top(nav).id}`", false),
            ("key", false),
            ("nav.tab", false),
            ("\"home\"", false),
            ("`${top(nav).id}`", true),
            ("top(nav).id", true),
        ] {
            assert_eq!(written(root, screen), own, "{root} {screen}");
        }
    }
}

/// Every visit stays mounted, so the open visit's key on a screen is on all of them at once.
#[test]
fn a_screen_of_an_outlet_cannot_take_the_key_of_the_open_visit() {
    let refused = |screen: &str| {
        let source = format!(
            "routes nav:\n  tab one \"/\" One\n  tab two \"/two\" Two\n\
             component App:\n  view:\n    main navigationKey=`${{top(nav).id}}`:\n      outlet\n\
             component One(visitId: string, entry: Entry):\n{screen}\n      text \"One\"\n\
             component Two:\n  view:\n    column:\n      text \"Two\"\n"
        );
        let file = crate::parse(&source).unwrap_or_else(|e| panic!("{e:?}: {source}"));
        super::expand(&file).err().map(|e| e.id)
    };
    for (screen, takes) in [
        ("  view:\n    column navigationKey=`${top(nav).id}`:", true),
        ("  view:\n    column navigationKey=top(nav).id.toString():", true),
        ("  derive open = top(nav)\n  view:\n    column navigationKey=`${open.id}`:", true),
        ("  state n = 0\n  view:\n    if n == 0:\n      column navigationKey=`${top(nav).id}`:\n        text \"None\"\n    column:", true),
        ("  view:\n    column navigationKey=visitId:", false),
        ("  view:\n    column navigationKey=`${entry.id}`:", false),
        ("  view:\n    column:", false),
    ] {
        let expected = takes.then_some("syntax-outlet-key");
        assert_eq!(refused(screen), expected, "{screen}");
    }
}

#[test]
fn outlet_rejects_unused_content_at_its_source() {
    for (suffix, name, line, col) in [
        (" padding=20", "padding", 3, 12),
        (" e", "argument", 3, 12),
        (" nav padding=20", "argument", 3, 12),
        (":\n      text \"Child\"", "child", 4, 7),
    ] {
        let source = format!("component App:\n  view:\n    outlet{suffix}\n");
        let error = crate::parse(&source).err().expect("unused outlet content");
        assert_eq!(error.id, "syntax-outlet-content");
        assert_eq!((error.span.line, error.span.col), (line, col));
        assert!(error.message.contains(name) && error.message.contains("box around"));
    }
}

/// The routes of each arm of the `outlet` in an app with these routes.
fn arms(routes: &str) -> Vec<String> {
    let source = format!(
        r#"routes nav
{routes}
component App
  state allowed = true
  state known = true
  view
    main
      outlet

component Page
  props
    slug: string = ""
  view
    text slug

component Draft
  provide
    draft = "text"
  view
    text "Draft"

component Field
  inject
    draft: string
  view
    text draft
"#
    );
    let file = crate::parse(&source).unwrap();
    let view = super::routes::expand_outlets(&file, &file.components[0].view).unwrap();
    crate::Node::walk(&view)
        .filter_map(|node| match node {
            crate::Node::When { cond, .. } => super::routes::named_routes(cond),
            _ => None,
        })
        .map(|(names, _)| names.join(" "))
        .collect()
}

#[test]
fn routes_that_open_a_screen_alike_share_its_arm() {
    let same = r#"  a "/a/:slug" Page
  other "/other" Draft
  b "/b/:slug" Page
  c "/c/:slug" Page
"#;
    assert_eq!(arms(same), ["a b c", "other"]);
    for (first, second, why) in [
        (r#""/a/:slug" Page"#, r#""/b" Page"#, "arguments"),
        (
            r#""/a/:slug" Page"#,
            r#""/b" ?slug: string = "x" Page"#,
            "a query",
        ),
        (
            r#""/a/:slug" Page scroll="one""#,
            r#""/b/:slug" Page scroll="two""#,
            "scrollers",
        ),
        (
            "\"/a/:slug\" Page\n    when allowed else redirect home",
            "\"/b/:slug\" Page\n    when known else redirect home",
            "guards",
        ),
        (
            "\"/a/:slug\" Page\n    when allowed else redirect home",
            r#""/b/:slug" Page"#,
            "one guard",
        ),
    ] {
        let routes = format!("  home \"/\" Draft\n  a {first}\n  b {second}\n");
        assert_eq!(arms(&routes), ["home", "a", "b"], "{why}");
    }
    let guarded = r#"  home "/" Draft
  a "/a/:slug" Page
    when allowed else redirect home
  b "/b/:slug" Page
    when allowed else redirect home
"#;
    assert_eq!(arms(guarded), ["home", "a b"]);
}

/// Each parent presents the next visit in its own arm. The children of one parent share an arm.
#[test]
fn a_shared_arm_stays_inside_the_screen_that_provides_for_it() {
    let nested = r#"  x "/x" Draft
    a "/x/a" Field
    b "/x/b" Field
  y "/y" Draft
    c "/y/c" Field
"#;
    assert_eq!(arms(nested), ["x", "a b", "y", "c"]);
}

#[test]
fn an_arm_of_hundreds_of_routes_expands() {
    let rows: String = (0..600)
        .map(|i| format!("  r{i} \"/r{i}/:slug\" Page\n"))
        .collect();
    let arms = arms(&rows);
    assert_eq!(arms.len(), 1);
    assert_eq!(arms[0].split(' ').count(), 600);
}

#[test]
fn stack_reads_need_the_visit_key_and_a_whole_route_arm() {
    let source = r#"routes nav:
  home "/"
  detail "/detail"

component App:
  state enabled = true
  view:
    main:
      for item in stack(nav) key=item.id:
        if item.name == "home":
          text "Home"
        elif item.name == "detail":
          Detail()

component Detail:
  resource title = load() as shape string
  view:
    text title
"#;
    let expand = |src: &str| super::expand_typed(&crate::parse(src).unwrap());
    let (expanded, errors) = expand(source);
    assert!(errors.is_empty(), "{errors:?}");
    assert!(expanded.root.resources[0].each.is_some());
    for invalid in [
        source.replace("key=item.id", "key=item.name"),
        source.replacen("if item.name", "if enabled && item.name", 1),
        source.replace(r#"== "home""#, r#"== "detail""#),
        source.replace("Detail()", "if enabled:\n            Detail()"),
    ] {
        let (_, errors) = expand(&invalid);
        assert!(
            errors
                .iter()
                .any(|error| error.id == "syntax-child-request-place"
                    && error.message.contains("key=item.id")),
            "{invalid}\n{errors:?}"
        );
    }
}
