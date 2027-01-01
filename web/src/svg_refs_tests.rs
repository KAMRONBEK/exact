use crate::component_factories::component_dom;
use crate::projection::props::idref;

const BADGE: &str = r##"
component Badge(ink: string):
  view:
    svg width=40 height=40 viewBox="0 0 40 40":
      defs:
        linearGradient id="ink":
          stop offset=0 stop-color=ink
        clipPath id="edge":
          rect width=30 height=40
        path id="mark" d="M0 0h10v40h-10z"
      rect width=40 height=40 fill="url(#ink) none" clip-path="url(#edge)"
      use href="#mark"
"##;

fn publish(view: &str, development: bool) -> (Vec<String>, String) {
    let manifest = r#"{"app":{"id":"dev.exact.drawings","name":"Drawings"}}"#;
    let source = format!("component App:\n{view}{BADGE}");
    let (dir, result) = crate::tests::build_app(manifest, &source, development);
    let findings = result.findings.iter().map(|f| f.message.clone()).collect();
    let html = std::fs::read_to_string(dir.path().join("out/index.html"));
    (findings, html.unwrap_or_default())
}

fn page(view: &str, development: bool) -> String {
    let (findings, html) = publish(view, development);
    assert!(!html.is_empty(), "{findings:?}");
    html
}

fn count(html: &str, text: &str) -> usize {
    html.matches(text).count()
}

#[test]
fn a_second_copy_of_a_drawing_reads_its_own_definitions() {
    let one = page("  view:\n    main:\n      Badge(ink=\"red\")\n", false);
    for text in [
        r#"id="ink""#,
        "fill:url(#ink) none",
        "clip-path:url(#edge)",
        r##"href="#mark""##,
    ] {
        assert_eq!(count(&one, text), 1, "{text} in {one}");
    }
    assert!(!one.contains('@'), "{one}");

    let two = page(
        "  view:\n    main:\n      Badge(ink=\"red\")\n      Badge(ink=\"blue\")\n",
        false,
    );
    for (id, reference) in [
        ("ink", "fill:url(#ID) none"),
        ("edge", "clip-path:url(#ID)"),
        ("mark", r##"href="#ID""##),
    ] {
        let (_, own) = two.split_once(&format!("id=\"{id}@")).unwrap();
        let own = format!("{id}@{}", own.split_once('"').unwrap().0);
        for id in [id, own.as_str()] {
            assert_eq!(count(&two, &format!("id=\"{id}\"")), 1, "{id} in {two}");
            let reference = reference.replace("ID", id);
            assert_eq!(count(&two, &reference), 1, "{reference} in {two}");
        }
    }
}

#[test]
fn a_style_for_a_wide_window_reads_its_own_definition() {
    let sky = r#"svg width=40 height=40:
        linearGradient id="ink":
          stop offset=0 stop-color="red"
        rect width=40 height=40 fill="black":
          @media (min-width: 600px):
            fill="url(#ink)"
"#;
    let one = page(&format!("  view:\n    main:\n      {sky}"), false);
    assert!(
        one.contains("fill:url(#ink)") && one.contains("@media"),
        "{one}"
    );

    let two = page(
        &format!("  view:\n    main:\n      {sky}      {sky}"),
        false,
    );
    let (_, own) = two.split_once(r#"id="ink@"#).unwrap();
    let own = format!("url(#ink@{})", own.split_once('"').unwrap().0);
    assert!(two.contains(&own), "{own} in {two}");

    let rows = page(
        &format!(
            "  view:\n    main:\n      for n in [1, 2] key=n:\n        {}",
            sky.replace("\n", "\n  ")
        ),
        false,
    );
    assert!(!rows.contains("url(#ink)"), "{rows}");
}

#[test]
fn a_definition_that_a_condition_replaces_keeps_its_id() {
    let html = page(
        r#"  state night = false
  action turn:
    night = !night
  view:
    column:
      button "Turn" press=turn
      svg width=40 height=40:
        if night:
          linearGradient id="sky":
            stop offset=0 stop-color="navy"
        else:
          linearGradient id="sky":
            stop offset=0 stop-color="gold"
        rect width=40 height=40 fill="url(#sky)"
"#,
        false,
    );
    assert!(
        html.contains("fill:url(#sky)") && !html.contains("sky@"),
        "{html}"
    );
}

#[test]
fn each_row_reads_its_own_definitions_after_every_turn() {
    let view = r#"  state names = ["a b", "c"]
  state clear = false
  action turn:
    names = ["c", "d')", "a b"]
    clear = true
  view:
    column:
      button "Turn" press=turn
      for name in names key=name:
        column:
          Badge(ink=(name == "c" ? "red" : "blue"))
          svg width=40 height=40:
            defs:
              linearGradient id="wash":
                stop offset=0 stop-color=(name == "c" ? "red" : "blue")
            for part in [1, 2] key=part:
              rect width=(part * 10) height=40 fill=(clear ? "none" : "url(#wash)") stroke="url(#wash)"
"#;
    for development in [false, true] {
        let html = page(view, development);
        component_dom::run(
            &component_dom::extract_scripts(&html),
            r##"
const all = node => [node, ...node.children.flatMap(all)];
function check(rows, fills) {
  const ids = new Set();
  const drawings = all(root).filter(node => node.tagName.toLowerCase() === 'svg');
  if (drawings.length !== rows * 2) throw Error('drawings ' + drawings.length);
  for (const drawing of drawings) {
    const parts = all(drawing), own = new Set();
    for (const id of parts.map(node => node.getAttribute('id')).filter(Boolean)) {
      if (ids.has(id) || id.includes('%')) throw Error('id ' + id);
      ids.add(id), own.add(id);
    }
    let found = 0;
    for (const node of parts) {
      const style = node.getAttribute('style') ?? '';
      const names = [...style.matchAll(/url\("#([^"]*)"\)/g)].map(match => match[1]);
      const href = node.getAttribute('href');
      if (href) names.push(href.slice(1));
      for (const name of names) if (!own.has(name)) throw Error(name + ' in ' + [...own]);
      found += names.length;
    }
    if (found !== (own.size === 3 ? 3 : fills)) throw Error('references ' + found);
  }
}
check(2, 4);
buttons(root)[0].onclick(ev());
check(3, 2);
"##,
        );
    }
}

#[test]
fn branches_that_all_hold_a_definition_follow_their_copy() {
    let view = r#"  state night = false
  action turn:
    night = !night
  view:
    column:
      button "Turn" press=turn
      Sky(night=night)
      Sky(night=night)
      for name in ["a", "b"] key=name:
        Sky(night=night)

component Sky(night: bool):
  view:
    svg width=40 height=40:
      if night:
        linearGradient id="sky":
          stop offset=0 stop-color="navy"
      else:
        linearGradient id="sky":
          stop offset=0 stop-color="gold"
      rect width=40 height=40 fill="url(#sky)"
"#;
    for development in [false, true] {
        let html = page(view, development);
        let gradients: Vec<_> = html.split("<linearGradient ").skip(1).collect();
        assert_eq!(gradients.len(), 4, "{html}");
        for gradient in gradients {
            let (_, id) = gradient.split_once("id=\"").unwrap();
            let fill = format!("fill:url(#{});\"></rect>", id.split_once('"').unwrap().0);
            assert_eq!(count(&html, &fill), 1, "{fill} in {html}");
        }
        component_dom::run(
            &component_dom::extract_scripts(&html),
            r##"
const all = node => [node, ...node.children.flatMap(all)];
function check() {
  const ids = new Set();
  for (const drawing of all(root).filter(node => node.tagName.toLowerCase() === 'svg')) {
    const parts = all(drawing);
    const own = parts.map(node => node.getAttribute('id')).filter(Boolean);
    const style = parts.map(node => node.getAttribute('style') ?? '').join();
    const [, name] = style.match(/url\("?#([^")]*)/);
    if (own.length !== 1 || own[0] !== name) throw Error(name + ' in ' + own);
    ids.add(name);
  }
  if (ids.size !== 4) throw Error([...ids].join());
}
buttons(root)[0].onclick(ev());
check();
buttons(root)[0].onclick(ev());
check();
"##,
        );
    }
}

#[test]
fn a_shared_body_does_not_pick_one_of_several_copies() {
    let view = r#"  state n = 0
  action turn:
    n = n + 1
  view:
    column:
      button "Turn" press=turn
      Badge(ink="red")
      Badge(ink="blue")
      Card():
        text `one ${n}`
      Card():
        text `two ${n}`

component Card:
  slot
  view:
    column:
      svg width=40 height=40:
        rect width=40 height=40 fill="url(#ink)"
      children
"#;
    let (findings, html) = publish(view, false);
    assert!(html.is_empty());
    assert!(
        findings[0].contains(r#"id "ink" matches 2 elements"#),
        "{findings:?}"
    );
}

#[test]
fn a_clip_needs_a_clip_path_with_its_id() {
    let view = |id: &str| {
        format!(
            "  view:\n    column:\n      svg width=40 height=40:\n        clipPath id=\"wash\"\n      svg width=40 height=40:\n        linearGradient id=\"wash\"\n        rect width=40 height=40 clip-path=\"url(#{id})\"\n"
        )
    };
    for id in ["wash", "missing"] {
        let (findings, html) = publish(&view(id), false);
        assert!(html.is_empty());
        let [why] = findings.as_slice() else {
            panic!("{findings:?}")
        };
        assert!(why.contains(&format!("clip-path names {id:?}")), "{why}");
    }
}

#[test]
fn a_changing_reference_to_a_copy_refuses_a_script_address() {
    let drawing = |href: &str| {
        format!(
            "      svg width=40 height=40:\n        path id=\"mark\" d=\"M0 0h10v40h-10z\"\n        use href={href}\n"
        )
    };
    // The first drawing keeps the authored id, so only the second has a rewritten reference.
    let view = format!(
        "  state on = true\n  action turn:\n    on = !on\n  view:\n    column:\n      button \"Turn\" press=turn\n{}{}",
        drawing("\"#mark\""),
        drawing("(on ? \"#mark\" : \"javascript:alert(1)\")"),
    );
    for development in [false, true] {
        let html = page(&view, development);
        component_dom::run(
            &component_dom::extract_scripts(&html),
            r##"
const all = node => [node, ...node.children.flatMap(all)];
const links = () => all(root).map(node => node.getAttribute('href')).filter(Boolean);
const before = links();
if (before.length !== 2 || before[0] === before[1]) throw Error(before.join());
buttons(root)[0].onclick(ev());
if (links().join() !== before.join()) throw Error(links().join());
"##,
        );
    }
}

#[test]
fn only_a_definition_that_a_drawing_names_has_a_row_key_for_urls() {
    let view = |fill: &str| {
        format!(
            r#"  state names = ["a"]
  action turn:
    names = ["b"]
  view:
    column:
      button "Turn" press=turn
      for name in names key=name:
        svg width=40 height=40:
          linearGradient id="wash":
            stop offset=0 stop-color="red"
          rect width=40 height=40 fill="{fill}"
"#
        )
    };
    for (fill, keys) in [("red", 0), ("url(#wash)", 2)] {
        let html = page(&view(fill), false);
        assert_eq!(count(&html, ".replaceAll('%',':')"), keys, "{html}");
    }
}

#[test]
fn a_page_with_public_row_ids_keeps_the_id_that_a_style_names() {
    let view = r#"component App:
  view:
    column:
      for name in ["a"] key=name:
        column:
          text "Name" id="label"
          input aria-labelledby="label"
          svg width=40 height=40:
            linearGradient id="wash":
              stop offset=0 stop-color="red"
            rect width=40 height=40 fill="url(#wash)"
"#;
    let manifest =
        r#"{"app":{"id":"dev.exact.drawings","name":"Drawings"},"web_mounted_references":true}"#;
    let guard = "&&!target.ownerSVGElement";
    for (view, guarded) in [
        (view.to_owned(), true),
        (view.replace("url(#wash)", "red"), false),
    ] {
        let (dir, result) = crate::tests::build_app(manifest, &view, false);
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        let html = std::fs::read_to_string(dir.path().join("out/index.html")).unwrap();
        assert!(html.contains("scopedIds"), "{html}");
        assert_eq!(html.contains(guard), guarded);
    }
}

/// The ids of the published definitions named `mark`, and the references of the drawings to them.
fn marks(html: &str) -> [Vec<&str>; 2] {
    ["id=\"mark", "href=\"#mark"].map(|start| {
        let found = html.split(start).skip(1);
        found.map(|text| text.split_once('"').unwrap().0).collect()
    })
}

#[test]
fn a_routed_page_publishes_an_id_for_each_copy_of_a_linked_drawing() {
    let source = |second: &str| {
        format!(
            r##"routes nav:
  home "/" Home render=build

component App:
  view:
    main navigationKey=`${{top(nav).id}}`:
      outlet

component Home:
  view:
    column:
      Mark(ink="red")
{second}
component Mark(ink: string):
  view:
    svg width=40 height=40:
      path id="mark" d="M0 0h10v40h-10z" fill=ink
      use href="#mark" x=20
"##
        )
    };
    let manifest = r#"{"app":{"id":"dev.exact.drawings","name":"Drawings"}}"#;
    for (second, copies) in [("      Mark(ink=\"blue\")\n", 2), ("", 1)] {
        let (dir, result) = crate::tests::build_app(manifest, &source(second), false);
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        let html = std::fs::read_to_string(dir.path().join("out/index.html")).unwrap();
        let [ids, references] = marks(&html);
        assert_eq!(ids.len(), copies, "{html}");
        assert_eq!(ids, references, "{html}");
        let own: std::collections::BTreeSet<_> = ids.iter().collect();
        assert_eq!(own.len(), copies, "{html}");
        // A link to a part of a page needs the authored id.
        assert_eq!(copies == 1, ids[0].is_empty(), "{html}");
    }
}

#[test]
fn a_clip_that_comes_and_goes_needs_an_id_that_only_clip_paths_have() {
    let view = |id: &str| {
        format!(
            r#"  state on = true
  action turn:
    on = !on
  view:
    column:
      button "Turn" press=turn
      text "Edge" id="{id}"
      svg width=40 height=40:
        if on:
          clipPath id="edge":
            rect width=20 height=40
        rect width=40 height=40 clip-path="url(#edge)"
"#
        )
    };
    let (findings, html) = publish(&view("edge"), false);
    assert!(
        html.is_empty() && findings[0].contains(r#"clip-path names "edge""#),
        "{findings:?}"
    );
    assert!(page(&view("other"), false).contains("clip-path:url(#edge)"));
}

#[test]
fn the_app_reads_the_authored_id_of_a_copy() {
    let view = |drawings: &str| {
        let source = format!(
            "component App:\n  state names = [\"a\"]\n  action turn:\n    names = [\"b\"]\n  view:\n    column:\n      button \"Turn\" press=turn\n{drawings}{BADGE}"
        );
        let plan = contract::compile(&source).unwrap();
        idref::field::authored(&crate::plan::Plan::new(&plan))
    };
    let one = "      Badge(ink=\"red\")\n";
    assert_eq!(view(one), None);
    let rows = "      for name in names key=name:\n        Badge(ink=\"red\")\n";
    for (drawings, id) in [
        (one.repeat(2), "mark@11:"),
        (rows.to_owned(), "mark@11::5B:22a:22:5D"),
        (format!("{one}{rows}"), "mark@11:%5B%22a%22%5D"),
    ] {
        let calls = view(&drawings).unwrap();
        component_dom::run(
            "",
            &format!("const id='{id}'{calls};if(id!=='mark')throw Error(id);"),
        );
    }
}

#[test]
fn a_changing_reference_reads_the_state_of_its_own_component() {
    let source = r##"component App:
  state n = 0
  view:
    column:
      for name in ["x", "y"] key=name:
        Pick():
          text `one ${n}`

component Pick:
  slot
  state own = true
  action flip:
    own = !own
  view:
    column:
      button "Flip" press=flip
      svg width=40 height=40:
        path id="a" d="M0 0h10v40h-10z"
        path id="b" d="M0 0h20v40h-20z"
        use href=(own ? "#b" : "#a")
      children
"##;
    let manifest = r#"{"app":{"id":"dev.exact.drawings","name":"Drawings"}}"#;
    for development in [false, true] {
        let (dir, result) = crate::tests::build_app(manifest, source, development);
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        let html = std::fs::read_to_string(dir.path().join("out/index.html")).unwrap();
        component_dom::run(
            &component_dom::extract_scripts(&html),
            r##"
const all = node => [node, ...node.children.flatMap(all)];
function check(wanted) {
  const drawings = all(root).filter(node => node.tagName.toLowerCase() === 'svg');
  const names = drawings.map(drawing => {
    const [a, b, use] = all(drawing).slice(1).map(node => node.getAttribute('id') ?? node.getAttribute('href'));
    return use === '#' + a ? 'a' : use === '#' + b ? 'b' : use;
  });
  if (names.join() !== wanted) throw Error(names.join() + ', not ' + wanted);
}
check('b,b');
buttons(root)[0].onclick(ev());
check('a,b');
"##,
        );
    }
}
