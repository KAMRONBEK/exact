use super::*;
use std::{env, fs};

#[test]
fn literal_scalar_stages_two_string_writes_and_names_the_direct_lowering_refusal() {
    let source = r#"routes nav
  home "/" render=build
    item "/b" render=build
component App
  state first = ""
  state second = ""
  action writeBoth
    first = "A"
    second = "B"
  view
    column
      if top(nav).name == "home"
        button press=writeBoth
          text first
        text second
        link href=path("item")
          text "Item"
      if top(nav).name == "item"
        text "Item"
"#;
    let compiled = contract::compile(source).unwrap();
    let runner = projection::boot(compiled.clone(), "/").unwrap();
    let plan = Plan::new(&compiled);
    assert_eq!(
        script(&plan, &runner, false, None, false, false).unwrap_err(),
        "Cannot lower action writeBoth (resource action has several writes)"
    );
    let Activation::Scalar(script) = script(&plan, &runner, false, None, true, false).unwrap()
    else {
        panic!("expected a scalar region");
    };
    assert!(script.contains(r#"write(0,"A");write(1,"B");"#));
}

#[test]
fn publish_a_cold_scalar_bounded_list() {
    let source = r#"routes nav
  home "/" render=build
  detail "/detail" render=request
  notfound
component App
  state draft = "a,b"
  state excess = "a,b,c"
  state tags: string[2] = ["initial"]
  action save
    tags = draft.split(",")
  action refuse
    tags = excess.split(",")
  view
    column
      text tags.join(",") testId="tags"
      button press=save testId="save"
        text "Save"
      button press=refuse testId="refuse"
        text "Refuse"
"#;

    let compiled = contract::compile(source).unwrap();
    let plan = Plan::new(&compiled);
    let runner = projection::boot(compiled.clone(), "/").unwrap();
    // The publisher currently defers only literal scalar slots. Drive its
    // scalar renderer directly to check the selection it makes when called.
    assert!(!crate::regions::eligible(&plan));
    let Activation::Scalar(script) = script(&plan, &runner, false, None, false, false).unwrap()
    else {
        panic!("expected a scalar region");
    };
    assert!(plan.facts.list_maximum.get());
    let Some(output) = env::var_os("EXACT_COLD_SCALAR_LIST") else {
        return;
    };
    let site = |test_id| {
        let view = runner.find_views_by_test_id(test_id)[0];
        runner.view_site(view).unwrap().0
    };
    fs::write(
        output,
        format!(
            "<main><p data-k=n{} data-testid=tags>initial</p><button data-k=n{} data-testid=save>Save</button><button data-k=n{} data-testid=refuse>Refuse</button><script>(()=>{{const r=document.currentScript.parentElement,regionState={{slots:[]}};{script}}})();</script></main>",
            site("tags"), site("save"), site("refuse")
        ),
    )
    .unwrap();
}

#[test]
fn scalar_script_falls_back_when_non_href_or_region_reads_url() {
    let source = r#"routes nav
  home "/" render=build
    detail "/detail" render=request
component App
  state count = 0
  action inc
    count = count + 1
  action follow(url: string)
    nav = go(nav, url)
  view
    main navigationKey=`${top(nav).id}` navigate=follow
      if top(nav).name == "home"
        button press=inc
          text `${count}`
        text searchParam(top(nav), "q")
        link href="/detail"
          text "Detail"
      else
        text "Detail"
"#;
    let compiled = contract::compile(source).unwrap();
    let plan = Plan::new(&compiled);
    let runner = projection::boot(compiled.clone(), "/").unwrap();
    assert!(matches!(
        script(&plan, &runner, false, None, false, false).unwrap(),
        Activation::Dynamic
    ));
}

#[test]
fn only_safe_link_actions_can_run_as_browser_navigation() {
    // A small helper is inlined. Keep a direct call in the plan.
    let steps: String = (0..16).map(|i| format!("    let n{i} = {i}\n")).collect();
    let app = |body: &str| {
        contract::compile(&format!(
            r#"source read() -> string:
  url "https://example.test/item"
source write() -> string:
  url "https://example.test/item"
  method "POST"
routes nav:
  home "/" render=build
  about "/about" render=build
component App:
  state zero = 0
  state flag = false
  state computed = top(nav).name == "about"
  state stored = false persist
  resource latest = read() when false as shape string
  mutation reply as shape string
  action open(url: string):
{steps}    nav = push(nav, url)
  action follow(url: string):
    {body}
  view:
    main navigationKey=`${{top(nav).id}}` navigate=follow:
      link "About" href="/about"
"#
        ))
        .unwrap()
    };
    let push = "nav = push(nav, url)";
    let before = |effect: &str| app(&format!("{effect}\n    {push}"));

    // Only the root can navigate. Exercise a component's call at the plan boundary.
    let mut prop = contract::compile_at_tier(
        r#"component App:
  action save:
    setScheme("dark")
  view:
    column:
      Link(save=save)
      Link(save=save)
component Link(save: action()):
  action follow:
    save()
  view:
    button "Save" press=follow
"#,
        contract::ComponentTier::Frames,
    )
    .unwrap();
    prop.handlers[0].event = EventKind::Navigate;
    let calls = crate::plan::decode(&prop, prop.action(prop.handlers[0].action).body).unwrap();
    assert!(calls
        .iter()
        .any(|op| op.op == Opcode::CallActionProp && prop.direct_call(op).is_none()));

    let fixture =
        contract::compile_path(std::path::Path::new("../apps/web-fixture/app.contract")).unwrap();
    for (case, raw, native) in [
        ("plain", app(push), true),
        ("helper", app("open(url)"), true),
        ("fixture", fixture, true),
        ("division", before("let n = 1 / zero"), false),
        ("action prop", prop, false),
        ("request", before("refresh latest"), false),
        ("send", before("send reply = write()"), false),
        ("back", app("nav = push(back(nav), url)"), false),
        ("nested", app("nav = push(go(nav, url), url)"), false),
        (
            "router alias",
            app("let saved = nav\n    nav = go(saved, url)"),
            false,
        ),
        (
            "branch",
            before(r#"flag = url == "/about" ? true : false"#),
            false,
        ),
        ("computed start", before("computed = false"), false),
        ("persist", before("stored = false"), false),
        ("command", before(r#"setScheme("dark")"#), false),
    ] {
        assert_eq!(
            native_navigation(&Plan::new(&raw), &mut BTreeSet::new()),
            native,
            "{case}"
        );
    }
}
