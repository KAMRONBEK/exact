fn row(line: &str, rest: &str) -> String {
    format!(
        r#"component App:
  state log = ""
  action swiped(event: ToggleEvent):
    log = event.newState
  action act:
    log = "act"
  view:
    column:
      text log
      {line}:
        row id="word" width="100%" flex-shrink=0:
          text "Word"
{rest}"#
    )
}

const ARCHIVE: &str = "        button \"Archive\" id=\"archive\" press=act flex-shrink=0\n";

#[test]
fn only_a_page_with_a_swipe_brings_its_script() {
    let swipe = r#"scroll swipeContent="word" swipeTrailing=SwipeActions(ids=["archive"])"#;
    let html = crate::expr_tests::build(&row(&format!("{swipe} toggle=swiped"), ARCHIVE)).unwrap();
    for part in [
        " data-exact-swipe=\"0\"",
        "'scrollend'",
        "._swiped=()=>",
        super::RULE,
        "[data-exact-swipe=\"0\"]>:nth-child(1){scroll-snap-align:start!important",
    ] {
        assert!(html.contains(part), "{part}: {html}");
    }
    // A row that nothing listens to still closes, and its page carries no hook for it.
    let quiet = crate::expr_tests::build(&row(swipe, ARCHIVE)).unwrap();
    assert!(quiet.contains("'scrollend'") && !quiet.contains("._swiped=()=>"));
    let plain = crate::expr_tests::build(&row("scroll height=80", ARCHIVE)).unwrap();
    assert!(!plain.contains("exact-swipe") && !plain.contains("_swiped"));
}

#[test]
fn only_a_page_with_leading_actions_measures_where_its_content_is() {
    let pin = "        button \"Pin\" id=\"pin\" press=act flex-shrink=0\n";
    let page = |edges: &str, rest: &str| {
        let line = format!("scroll swipeContent=\"word\" {edges}");
        crate::expr_tests::build(&row(&line, rest)).unwrap()
    };
    let parts = [
        "@keyframes exact-swipe{",
        "animation:exact-swipe",
        "function away(",
    ];
    let leading = "swipeLeading=SwipeActions(ids=[\"pin\", \"archive\"])";
    let alone = page(leading, &format!("{ARCHIVE}{pin}"));
    let both = page(
        "swipeLeading=SwipeActions(ids=[\"pin\"]) swipeTrailing=SwipeActions(ids=[\"archive\"])",
        &format!("{ARCHIVE}{pin}"),
    );
    for (html, place) in [(&alone, 2), (&both, 1)] {
        assert!(
            html.contains(&format!(" data-exact-swipe=\"{place}\"")),
            "{html}"
        );
        let content = format!("[data-exact-swipe=\"{place}\"]>:nth-child({})", place + 1);
        for part in parts.into_iter().chain([content.as_str()]) {
            assert!(html.contains(part), "{part}: {html}");
        }
    }
    let trailing = page("swipeTrailing=SwipeActions(ids=[\"archive\"])", ARCHIVE);
    for part in parts {
        assert!(!trailing.contains(part), "{part}: {trailing}");
    }
}

#[test]
fn a_static_route_beside_a_swipe_ships_neither_rules_nor_script() {
    let html = crate::expr_tests::build(
        r#"routes nav:
  home "/" render=build
  words "/words" render=build
component App:
  state seen = ""
  action note:
    seen = "done"
  view:
    column:
      if top(nav).name == "words":
        scroll swipeContent="word" swipeTrailing=SwipeActions(ids=["archive"]):
          text "Hello" id="word" width="100%" flex-shrink=0
          button "Archive" id="archive" press=note flex-shrink=0
        text seen
      else:
        text "Home"
"#,
    )
    .unwrap();
    assert!(
        html.contains("Home") && !html.contains("data-exact-swipe"),
        "{html}"
    );
}

#[test]
fn the_web_names_the_swipes_that_it_does_not_do() {
    let hand = "overflow-x=\"scroll\" overflow-y=\"hidden\" scroll-snap-type=\"x mandatory\"";
    for (line, rest, says) in [
        (r#"scroll swipeContent="word" swipeTrailing=SwipeActions(ids=["archive"], allowsFullSwipe=true)"#.to_owned(), ARCHIVE, "presses none"),
        (r#"scroll swipeContent="word" swipeLeading=SwipeActions(ids=["archive"], allowsFullSwipe=true)"#.to_owned(), ARCHIVE, "presses none"),
        (r#"scroll swipeContent="word" swipeLeading=SwipeActions(ids=["archive"])"#.to_owned(), "        button \"Archive\" id=\"archive\" press=act animation=\"grow 1s\"\nkeyframes grow:\n  from opacity=0\n", "no `animation` of its own"),
        (format!(r#"scroll swipeContent="word" swipeTrailing="archive" {hand}"#), ARCHIVE, "only from `SwipeActions`"),
        ("list:\n       row delete=act toggle=swiped".to_owned(), "", "no swipe for `delete`"),
    ] {
        let said = format!("{:?}", crate::expr_tests::build(&row(&line, rest)).unwrap_err());
        assert!(said.contains(says), "{line}: {said}");
    }
}

#[test]
fn an_embedded_module_stops_watching_when_it_ends() {
    let swipe = r#"scroll swipeContent="word" swipeTrailing=SwipeActions(ids=["archive"])"#;
    let (_dir, mut request) = crate::regressions_tests::fixture(&row(swipe, ARCHIVE));
    request.development = false;
    let built = crate::build_embed(&request, &Default::default());
    assert_eq!(built.exit_code, 0, "{:?}", built.findings);
    let module = std::fs::read_to_string(request.out.join("index.js")).unwrap();
    assert!(
        module.contains("'abort',()=>{end.abort();boxes.disconnect();}"),
        "{module}"
    );
}
