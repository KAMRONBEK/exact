//! Bodies that hold a drawing or a view of a package, and calls that need their place.

use super::bare_actions::{shares_alike, uses};
use super::{accepted, compare, Outcome, Plan};
use contract_lower::{ComponentTier, DeclaredView, LowerOptions};

/// Four calls of `Card`, whose arguments follow a state, and one press in each.
fn cards(body: &str) -> String {
    let calls = "      Card(on=on, size=size)\n      Card(on=!on, size=12)\n".repeat(2);
    format!(
        r#"component App:
  state on = true
  state size = 10
  action flip:
    on = !on
    size = size + 1
  view:
    column:
      button "Flip" press=flip
{calls}component Card(on: bool, size: number):
  state n = 0
  action tap:
    n = n + 1
  view:
    row:
      button press=tap appearance="none":
        text `${{n}}`
{body}"#
    )
}

/// The calls stay out of a shared body, and the page is the one with every call expanded.
fn stays_inline(name: &str, src: &str) {
    let (shared, inline) = accepted(src);
    assert_eq!(uses(&shared), [], "{name}");
    assert_eq!(shared.encode(), inline.encode(), "{name}");
}

#[test]
fn a_body_shares_the_fixed_drawings_in_it() {
    let svg = r#"      svg width=size height=size viewBox="0 0 10 10" color="red" aria-hidden=true:
        g:
          path d="M0 0L10 10" stroke="currentColor"
"#;
    let arm = format!("      if on:\n{}", svg.replace("      ", "        "));
    for (name, body) in [("in a row", svg), ("in an arm", &arm)] {
        shares_alike(name, &cards(body), &[("Card", 4)]);
    }
}

#[test]
fn a_drawing_that_reads_the_body_stays_with_its_call() {
    let svg = |inner: &str| {
        format!("      svg width=10 height=10 viewBox=\"0 0 10 10\":\n        {inner}\n")
    };
    for (name, body) in [
        ("a prop in a shape", svg("circle cx=5 cy=5 r=size")),
        ("a state in a shape", svg("circle cx=5 cy=5 r=n")),
        (
            "a condition",
            svg("if on:\n          path d=\"M0 0L10 10\""),
        ),
        (
            "a prop on the drawing",
            svg("path d=\"M0 0L10 10\"").replace("height=10", "height=10 stroke-width=size"),
        ),
    ] {
        stays_inline(name, &cards(&body));
    }
}

/// Lowering reads what stands around these calls, or directly in the element around them.
#[test]
fn a_call_stays_inline_where_its_place_reads_it() {
    let label = r#"component App:
  state text = ""
  view:
    column:
      Field(name="First")
      Field(name="Last")
      label:
        text "City"
        Field(name="City")
      label:
        text "Street"
        Field(name="Street")
component Field(name: string):
  state value = ""
  action type(s: string):
    value = s
  view:
    row:
      input value=value input=type aria-label=name
"#;
    let swipe = r#"component App:
  view:
    column:
      scroll swipeTrailing=SwipeActions(ids=["pin"]) swipeContent="a":
        Mail(name="a")
        Pin()
      scroll swipeTrailing=SwipeActions(ids=["pin"]) swipeContent="a":
        Mail(name="a")
        Pin()
component Mail(name: string):
  view:
    column id="a" width="100%":
      text name
component Pin:
  state on = false
  action pin:
    on = !on
  view:
    button "Pin" id="pin" press=pin
"#;
    let popover = r#"component App:
  state on = true
  action flip:
    on = !on
  view:
    column:
      button "Flip" press=flip
      view id="menu" popover="auto":
        Outer(on=on)
        Outer(on=!on)
component Outer(on: bool):
  view:
    Inner(on=on)
component Inner(on: bool):
  state n = 0
  action tap:
    n = n + 1
  view:
    button press=tap appearance="none":
      text on ? `on ${n}` : `off ${n}`
"#;
    for (name, src) in [("label", label), ("swipe", swipe), ("popover", popover)] {
        let (shared, inline) = accepted(src);
        let plans = (Outcome::Accepted(shared), Outcome::Accepted(inline));
        compare(name, plans, &[]).unwrap();
    }
}

/// Both plans of a page that places the view `glass-card` of a package.
fn with_view(src: &str) -> (Outcome, Outcome) {
    let props = [
        ("title", "string"),
        ("tone", "option<enum<soft|loud>>"),
        ("tags", "string[]"),
    ];
    let view = DeclaredView {
        slot: true,
        extension: "local/card".into(),
        props: props.map(|(name, ty)| (name.into(), ty.into())).into(),
        events: std::sync::Arc::new(
            [("picked", "string"), ("change", "number")]
                .map(|(name, ty)| (name.into(), vec![ty.into()]))
                .into(),
        ),
        ..Default::default()
    };
    let mut file = contract_syntax::parse(src).unwrap();
    file.view_events
        .insert("glass-card".into(), view.events.clone());
    let checked = contract_types::check(&file, contract_lower::is_module_tag).unwrap();
    let analysis = contract_analyze::check(&checked).unwrap();
    let lower = |tier| {
        let mut options = LowerOptions::default();
        options
            .declared_views
            .insert("glass-card".into(), view.clone());
        let profile = contract_lower::Profile::Web;
        let lowered = contract_lower::lower_all_with_options(
            &checked, &analysis, None, false, profile, None, tier, options, None,
        );
        match lowered {
            Ok((plan, _)) => Outcome::Accepted(plan),
            Err(errors) => Outcome::Refused(errors[0].id.into()),
        }
    };
    (lower(ComponentTier::Frames), lower(ComponentTier::Inline))
}

#[test]
fn a_body_shares_a_view_whose_props_fit_in_it() {
    let page = |ty: &str, attrs: &str| {
        format!(
            r#"component App:
  state log = "none"
  action keep(id: string):
    log = id
  action flip:
    log = `${{log}}!`
  view:
    column:
      button log press=flip
      Card(value="soft", title=log, pick=keep):
        text log
      Card(value="loud", title="b", pick=keep):
        text "second"
component Card(value: {ty}, title: string, pick: action(string)):
  slot
  state n = 0
  action tap:
    n = n + 1
  view:
    glass-card {attrs} picked=pick:
      button press=tap appearance="none":
        text `${{title}} ${{n}}`
      children
"#
        )
    };
    let case = "enum<\"soft\", \"loud\">";
    for (name, ty, attrs, shared) in [
        ("a string", "string", "title=title", 2),
        ("a state", "string", "title=`${title} ${n}`", 2),
        ("a case", case, "title=title tone=value", 2),
        ("a string for a case", "string", "title=title tone=value", 0),
        ("a list", "string", "title=title tags=[value]", 0),
        ("a fixed list", "string", "title=title tags=[\"a\"]", 2),
        ("a fixed id", "string", "title=title id=\"card\"", 2),
        ("an id from the call", "string", "id=title", 0),
    ] {
        let outcomes = with_view(&page(ty, attrs));
        let Outcome::Accepted(plan) = &outcomes.0 else {
            panic!("{name}: {outcomes:?}");
        };
        let expected = if shared == 0 {
            vec![]
        } else {
            vec![("Card", shared)]
        };
        assert_eq!(uses(plan), expected, "{name}");
        compare(name, outcomes, &[]).unwrap_or_else(|e| panic!("{e}"));
    }
}

/// `change=` carries a string on an `input`, but this view declares a number for it.
#[test]
fn a_declared_event_with_the_name_of_a_host_event_keeps_its_own_payload() {
    let src = r#"component App:
  state total = 0
  action add(n: number):
    total = total + n
  view:
    column:
      text `${total}`
      Card(pick=add)
      Card(pick=add)
component Card(pick: action):
  state n = 0
  action tap:
    n = n + 1
  view:
    glass-card change=pick:
      button press=tap appearance="none":
        text `${n}`
"#;
    for (name, src) in [
        ("bare", src.to_owned()),
        ("typed", src.replace("pick: action", "pick: action(number)")),
    ] {
        let outcomes = with_view(&src);
        assert!(matches!(outcomes.0, Outcome::Accepted(_)), "{name}");
        compare(name, outcomes, &[]).unwrap_or_else(|e| panic!("{e}"));
    }
}

/// Both plans of `src` for the web, or for no named host.
pub(super) fn lowered_for(src: &str, web_target: bool) -> (Plan, Plan) {
    let file = contract_syntax::parse(src).unwrap();
    let checked = contract_types::check(&file, contract_lower::tags::style).unwrap();
    let analysis = contract_analyze::check(&checked).unwrap();
    let lower = |tier| {
        let mut options = LowerOptions::default();
        options.web_target = web_target;
        let profile = contract_lower::Profile::Web;
        contract_lower::lower_all_with_options(
            &checked, &analysis, None, false, profile, None, tier, options, None,
        )
        .unwrap()
        .0
    };
    (lower(ComponentTier::Frames), lower(ComponentTier::Inline))
}

/// The web shares the bodies that `shared` names and shows the page of the expanded calls. The
/// other hosts share none.
#[track_caller]
fn only_the_web_shares(name: &str, src: &str, shared: &[(&str, usize)]) {
    let (web, inline) = lowered_for(src, true);
    assert_eq!(uses(&web), shared, "{name}");
    let plans = (Outcome::Accepted(web), Outcome::Accepted(inline));
    compare(name, plans, &[]).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(uses(&lowered_for(src, false).0), [], "{name}");
}

#[test]
fn the_web_shares_a_body_with_a_computed_drawing() {
    let svg = |inner: &str| {
        cards(&format!(
            "      svg width=10 height=10 viewBox=\"0 0 10 10\":\n        {inner}\n"
        ))
    };
    let shared = [("Card", 4)];
    for (name, inner) in [
        ("a prop", "circle cx=5 cy=5 r=size"),
        ("a state", "g:\n          circle cx=5 cy=5 r=n"),
        ("a condition", "if on:\n          path d=\"M0 0L10 10\""),
    ] {
        only_the_web_shares(name, &svg(inner), &shared);
    }
    // Each row expands its own copy of an `id`, which a button can name.
    let named = svg("circle cx=5 cy=5 r=size")
        + "      button \"More\" popovertarget=\"more\"\n      column id=\"more\" popover=\"auto\":\n        text \"More\"\n";
    only_the_web_shares("an id", &named, &[]);
    let nested = svg("circle cx=5 cy=5 r=size")
        + "      Name()\ncomponent Name():\n  view:\n    text \"Name\" id=\"name\"\n";
    let (web, inline) = lowered_for(&nested, true);
    assert!(uses(&web).contains(&("Card", 4)));
    compare(
        "nested id",
        (Outcome::Accepted(web), Outcome::Accepted(inline)),
        &[],
    )
    .unwrap();
    let inside = svg("circle id=\"dot\" cx=5 cy=5 r=size");
    only_the_web_shares("an id on a shape", &inside, &[]);
    let root = svg("circle cx=5 cy=5 r=size").replace("svg width", "svg id=\"icon\" width");
    only_the_web_shares("an id on the drawing", &root, &[]);
    // The caller lowers these shapes outside the `svg`.
    let filled = svg("children")
        .replace(
            "size=size)\n",
            "size=size):\n        circle cx=5 cy=5 r=size\n",
        )
        .replace("size=12)\n", "size=12):\n        path d=\"M0 0L10 10\"\n")
        .replace("  state n = 0\n", "  slot\n  state n = 0\n");
    only_the_web_shares("children", &filled, &[]);
}

/// The caller of a shared body lowers its `children`, and shapes need the `svg` around them.
#[test]
fn a_root_svg_with_children_stays_inline() {
    let marks = "Marks(line=\"M0 0L10 10\")";
    for (inner, fill) in [
        ("children", marks),
        ("children", "path d=\"M0 0L10 10\""),
        ("children", "text \"A\" x=1 y=5"),
        ("g opacity=0.5:\n        children", marks),
    ] {
        let src = format!(
            r#"component App:
  view:
    column:
      Box(height=20):
        {fill}
      Box(height=40):
        {fill}
component Box(height: number):
  slot
  view:
    svg viewBox="0 0 10 10" width=100 height=height:
      {inner}
component Marks(line: string):
  view:
    path d=line fill="red"
    path d=line fill="none" stroke="blue"
"#
        );
        only_the_web_shares(&format!("{fill} in {inner}"), &src, &[]);
    }
}
