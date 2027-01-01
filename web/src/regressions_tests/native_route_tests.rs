use crate::native_route::{prove, Proof, Reason, SlotReason};
use crate::plan::Plan;
use std::path::Path;

#[test]
fn prove_computes_route_invariants_once_per_plan() {
    let source = r#"routes nav:
  a "/" render=build
  b "/b" render=build
  c "/c" render=build
  notfound render=build
component Routes:
  state prefs = 0 persist
  state count = 0
  action bump:
    count = count + 1
  view:
    column:
      if top(nav).name == "a":
        text "A"
      if top(nav).name == "b":
        button "Add" press=bump
      if top(nav).name == "c":
        text `${prefs}`
"#;
    let app = Path::new(".");
    let (raw, map) =
        contract::compile_path_source_mapped(&app.join("app.contract"), source).unwrap();
    let plan = Plan::new(&raw);
    assert_eq!(prove(&plan, &map, app, "/", None), Proof::Static);
    assert!(matches!(
        prove(&plan, &map, app, "/b", None),
        Proof::Refused(Reason::Handler { .. })
    ));
    assert_eq!(
        prove(&plan, &map, app, "/c", None),
        Proof::Refused(Reason::Slot {
            slot: "prefs".into(),
            why: SlotReason::Persist,
        })
    );
    assert_eq!(plan.facts.publication_work.native_route_invariants.get(), 1);
}

#[test]
fn only_visible_handlers_extend_post_boot_writes() {
    let source = r#"source save() -> bool:
  url "https://example.test/save"
  method "POST"
routes nav:
  home "/" render=build
  edit "/edit" render=build
component App:
  state armed = false
  state wide = false
  mutation saved as shape bool then arm
  action submit:
    send saved = save()
  action arm:
    armed = true
  action widen:
    wide = true
  task reveal when armed:
    after(20, widen)
  view:
    column width=(wide ? 240 : 120):
      text "Details"
      if top(nav).name == "edit":
        button "Save" press=submit
        button "Retry" press=submit
"#;
    let app = Path::new(".");
    let (raw, map) =
        contract::compile_path_source_mapped(&app.join("app.contract"), source).unwrap();
    let plan = Plan::new(&raw);
    let work = &plan.facts.publication_work;
    assert!(matches!(
        prove(&plan, &map, app, "/edit", None),
        Proof::Refused(Reason::StateBinding { slot, .. }) if slot == "wide"
    ));
    // Both buttons reach the same chain. Its writes stay local to the editor.
    assert_eq!(prove(&plan, &map, app, "/", None), Proof::Static);
    assert_eq!(work.native_route_actions.get(), 3);
    assert_eq!(work.native_route_timer_checks.get(), 2);
}

/// A page of a declared split shows the lists below it, so its proof covers them too.
#[test]
fn a_static_detail_counts_the_lists_beside_it() {
    let source = r#"routes nav:
  home "/" SPLIT render=build:
    detail "/detail" render=build
    sheet "/sheet" modal render=build
  notfound render=build
component App:
  state count = 0
  action more:
    count = count + 1
  view:
    main navigationKey=`${top(nav).id}` navigationBack="back" position="relative" height=400:
      for visit in stack(nav) key=visit.id:
        if visit.name == "home":
          column navigationKey=`${visit.id}` navigationSplit="PANE" position="absolute" inset=0:
            button `Count ${count}` press=more
        if visit.name == "detail" || visit.name == "sheet":
          column navigationKey=`${visit.id}` position="absolute" inset=0:
            text visit.name
        if visit.name == "notfound":
          text "Missing"
"#;
    let button = "button `Count ${count}` press=more";
    let prove_in = |source: &str, split: &str, pane: &str, list: &str, url: &str| {
        let source = source
            .replace("SPLIT", split)
            .replace("\"PANE\"", pane)
            .replace(button, list);
        let app = Path::new(".");
        let (raw, map) =
            contract::compile_path_source_mapped(&app.join("app.contract"), &source).unwrap();
        prove(&Plan::new(&raw), &map, app, url, None)
    };
    let proof =
        |split: &str, pane: &str, list: &str, url: &str| prove_in(source, split, pane, list, url);
    let fixed = "split width=240 minWidth=600";
    let resized = "split width=240 minWidth=600 minPane=200 maxPane=500";
    let text = "text \"Home\"";
    let width = Proof::Refused(Reason::Unproved {
        why: "split column width",
    });
    assert_eq!(proof(fixed, "\"none\"", text, "/detail"), Proof::Static);
    let listed = proof(fixed, "\"none\"", button, "/detail");
    assert!(
        matches!(listed, Proof::Refused(Reason::Handler { .. })),
        "{listed:?}"
    );
    assert_eq!(proof(resized, "\"none\"", text, "/detail"), width);
    assert_eq!(proof(fixed, "\"300\"", text, "/detail"), width);
    // A stack without a declared split shows a computed list only once its script runs.
    for (pane, expected) in [("280", &width), ("none", &Proof::Static)] {
        let computed = format!("(count == 0 ? \"{pane}\" : \"0\")");
        // The author chooses the key of a pane.
        for source in [source, &source.replace(".id}", ".name}")] {
            for url in ["/detail", "/"] {
                let proved = prove_in(source, "", &computed, text, url);
                assert_eq!(proved, *expected, "{pane} {url}");
            }
        }
    }
    // The computed list of another tab is not on the page. The page of a route below a tab shows
    // another stack when its address names another tab.
    let context = Proof::Refused(Reason::Unproved {
        why: "the address can open this page over another tab",
    });
    let tabs =
        "tab other \"/other\" render=build:\n    deep \"/other/deep\" render=build\n  tab home";
    let tabs = source
        .replace("home \"/\"", &format!("{tabs} \"/\""))
        .replace(
            "      for visit in stack(nav)",
            "      for tab in nav.tabs key=tab.name:\n       for visit in tab.stack",
        );
    let computed = "(count == 0 ? \"280\" : \"none\")";
    for (url, expected) in [
        ("/detail", &width),
        ("/other", &Proof::Static),
        ("/other/deep", &context),
    ] {
        let proved = prove_in(&tabs, "", computed, text, url);
        assert_eq!(proved, *expected, "{url}");
    }
    // No one can use a list that hides its column or lies under a sheet.
    for source in [source, &source.replace(".id}", ".name}")] {
        let hidden = prove_in(source, resized, "\"collapsed\"", button, "/detail");
        assert_eq!(hidden, Proof::Static);
    }
    assert_eq!(proof(resized, "\"none\"", button, "/sheet"), Proof::Static);
}

/// A divider in an `outlet` needs the script even where no page has an action.
#[test]
fn a_divider_activates_an_app_of_static_pages() {
    let source = r#"routes nav:
  home "/" split Home width=240 minWidth=600 minPane=200 maxPane=500 render=build:
    detail "/detail" Detail render=build
  notfound Missing render=build
component App:
  view:
    main position="relative" height=400:
      outlet
component Home:
  view:
    column position="absolute" inset=0:
      link "Detail" href="/detail"
component Detail:
  view:
    column position="absolute" inset=0:
      text "Detail"
component Missing:
  props:
    url: string
  view:
    text url
"#;
    let divided = |source: &str| {
        let (_temp, mut request) = super::fixture(source);
        request.development = false;
        let site = crate::prepare(&request).unwrap();
        let html = std::str::from_utf8(&site.files["detail/index.html"]).unwrap();
        html.contains("function routeSplitSyncRail(")
    };
    assert!(divided(source));
    assert!(!divided(&source.replace(" minPane=200 maxPane=500", "")));
}
