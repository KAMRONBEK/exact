//! ARIA states the Contract carries by their web names.

use crate::exact_runner::Kernel;
use crate::exact_runner::{DataError, DataSource, Event, Runner, Value};
use exact_kernel_style::PropId;

struct NoData;

impl DataSource for NoData {
    fn query(&mut self, source: &str, _args: &[Value]) -> Result<Value, DataError> {
        Err(DataError::UnknownSource(source.to_string()))
    }
}

fn boot(src: &str) -> Runner<NoData> {
    run(contract::compile(src).unwrap_or_else(|e| panic!("{e}")))
}

fn run(plan: exact_plan::Plan) -> Runner<NoData> {
    Runner::boot(
        plan,
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap()
}

fn view_of(r: &Runner<NoData>, test_id: &str) -> u32 {
    let key = r.kernel().find_by_test_id(test_id)[0];
    r.kernel().node_by_key(key).unwrap().id
}

fn prop(r: &Runner<NoData>, test_id: &str, id: PropId) -> Option<String> {
    let node = r.kernel().node(view_of(r, test_id)).unwrap();
    node.props.str(id).map(str::to_string)
}

/// `aria-pressed` makes a button a toggle button (ARIA 1.2): a bool is
/// written as `true`/`false`, and `mixed` is the third state. The forest
/// game's twelve toggle buttons were refused (`button has no attribute
/// aria-pressed`) before.
#[test]
fn aria_pressed_is_a_toggle_buttons_tristate() {
    let mut r = boot(
        "component App:\n  state on = false\n  action flip:\n    on = !on\n  view:\n    column:\n      button press=flip aria-pressed=on testId=\"flash\":\n        text \"Flashlight\"\n      button press=flip aria-pressed=\"mixed\" testId=\"some\":\n        text \"Some\"\n      button press=flip aria-pressed=true testId=\"lit\":\n        text \"Lit\"\n      button press=flip testId=\"plain\":\n        text \"Plain\"\n",
    );
    assert_eq!(
        prop(&r, "flash", PropId::AccessibilityPressed).as_deref(),
        Some("false")
    );
    assert_eq!(
        prop(&r, "some", PropId::AccessibilityPressed).as_deref(),
        Some("mixed")
    );
    assert_eq!(
        prop(&r, "lit", PropId::AccessibilityPressed).as_deref(),
        Some("true")
    );
    assert_eq!(prop(&r, "plain", PropId::AccessibilityPressed), None);
    let flash = view_of(&r, "flash");
    r.dispatch(flash, Event::Press).unwrap();
    assert_eq!(
        prop(&r, "flash", PropId::AccessibilityPressed).as_deref(),
        Some("true")
    );
}

#[test]
fn aria_pressed_refuses_a_word_aria_does_not_have_and_a_number() {
    for (value, says) in [
        (
            "\"yes\"",
            "`aria-pressed` takes a bool or \"true\", \"false\" or \"mixed\"",
        ),
        ("3", "`aria-pressed` takes a string"),
    ] {
        let e = contract::compile(&format!(
            "component App\n  view\n    button aria-pressed={value}\n      text \"A\"\n"
        ))
        .unwrap_err()
        .to_string();
        assert!(e.contains(says), "{value}: {e}");
    }
}

#[test]
fn aria_disabled_is_accepted_on_a_button_and_focusable_role() {
    let mut r = boot(
        "component App\n  state unavailable = false\n  action block\n    unavailable = true\n  view\n    column\n      button aria-disabled=\"true\" press=block testId=\"button\"\n        text \"Check for updates\"\n      box role=\"button\" tabindex=0 aria-disabled=unavailable press=block testId=\"role\"\n        text \"Other\"\n",
    );
    let disabled = |r: &Runner<NoData>, id: &str| {
        r.kernel()
            .node(view_of(r, id))
            .unwrap()
            .props
            .bool(PropId::AccessibilityDisabled)
    };
    assert_eq!(disabled(&r, "button"), Some(true));
    assert_eq!(disabled(&r, "role"), Some(false));
    assert_eq!(
        r.kernel()
            .node(view_of(&r, "button"))
            .unwrap()
            .props
            .bool(PropId::Disabled),
        None
    );
    let button = view_of(&r, "button");
    r.dispatch(button, Event::Press).unwrap();
    assert_eq!(disabled(&r, "role"), Some(true));
}

/// A bool ARIA state takes the WAI-ARIA token as written in HTML, `aria-hidden="true"`, as
/// it takes `aria-hidden=true`.
#[test]
fn a_bool_aria_state_takes_its_token_in_quotes() {
    let r = boot(
        "component App\n  view\n    column\n      view aria-hidden=\"true\" testId=\"hidden\"\n      view aria-hidden=\"false\" testId=\"shown\"\n      column role=\"dialog\" aria-modal=\"true\" testId=\"sheet\"\n",
    );
    let prop = |id: &str, prop| r.kernel().node(view_of(&r, id)).unwrap().props.bool(prop);
    assert_eq!(
        prop("hidden", PropId::AccessibilityElementsHidden),
        Some(true)
    );
    assert_eq!(
        prop("shown", PropId::AccessibilityElementsHidden),
        Some(false)
    );
    assert_eq!(prop("sheet", PropId::AccessibilityModal), Some(true));
}

/// `aria-modal` (LLP 1080.003) lowers to `accessibilityModal` and follows
/// its state; Signal Clone's call screen and menus had no way to say it.
#[test]
fn aria_modal_lowers_and_follows_state() {
    let mut r = boot(
        "component App\n  state open = true\n  action close\n    open = false\n  view\n    column\n      column role=\"dialog\" aria-modal=open testId=\"sheet\"\n        button press=close testId=\"close\"\n          text \"Close\"\n      column testId=\"plain\"\n",
    );
    let modal = |r: &Runner<NoData>, id: &str| {
        let node = r.kernel().node(view_of(r, id)).unwrap();
        node.props.bool(PropId::AccessibilityModal)
    };
    assert_eq!(modal(&r, "sheet"), Some(true));
    assert_eq!(modal(&r, "plain"), None);
    let close = view_of(&r, "close");
    r.dispatch(close, Event::Press).unwrap();
    assert_eq!(modal(&r, "sheet"), Some(false));
}

/// A form's states  and a menu button's,
/// by their ARIA names: `aria-invalid` and `aria-haspopup` take their words
/// or a bool, `aria-required` a bool, `aria-describedby` ids.
#[test]
fn form_states_and_haspopup_lower_by_their_aria_names() {
    let mut r = boot(
        "component App\n  state bad = false\n  action check\n    bad = true\n  view\n    column\n      input aria-invalid=bad aria-required=true aria-describedby=\"email-error\" testId=\"email\" aria-label=\"Email\"\n      text \"Enter an email\" id=\"email-error\"\n      button press=check aria-haspopup=\"menu\" aria-expanded=false testId=\"menu\"\n        text \"File\"\n      button press=check aria-haspopup=bad aria-invalid=\"spelling\" testId=\"other\"\n        text \"Other\"\n",
    );
    let required = r
        .kernel()
        .node(view_of(&r, "email"))
        .unwrap()
        .props
        .bool(PropId::AccessibilityRequired);
    assert_eq!(required, Some(true));
    assert_eq!(
        prop(&r, "email", PropId::AccessibilityDescribedBy).as_deref(),
        Some("email-error")
    );
    assert_eq!(
        prop(&r, "email", PropId::AccessibilityInvalid).as_deref(),
        Some("false")
    );
    assert_eq!(
        prop(&r, "menu", PropId::AccessibilityHasPopup).as_deref(),
        Some("menu")
    );
    assert_eq!(
        prop(&r, "other", PropId::AccessibilityHasPopup).as_deref(),
        Some("false")
    );
    assert_eq!(
        prop(&r, "other", PropId::AccessibilityInvalid).as_deref(),
        Some("spelling")
    );
    let menu = view_of(&r, "menu");
    r.dispatch(menu, Event::Press).unwrap();
    assert_eq!(
        prop(&r, "email", PropId::AccessibilityInvalid).as_deref(),
        Some("true")
    );
    for (attr, value, says) in [
        (
            "aria-invalid",
            "\"wrong\"",
            "`aria-invalid` takes a bool or \"true\", \"false\", \"grammar\" or \"spelling\"",
        ),
        (
            "aria-haspopup",
            "\"popup\"",
            "`aria-haspopup` takes a bool or \"true\", \"false\", \"menu\", \"listbox\", \"tree\", \"grid\" or \"dialog\"",
        ),
        ("aria-required", "\"yes\"", "`aria-required` takes a bool"),
        (
            "aria-current",
            "\"here\"",
            "`aria-current` takes a bool or \"true\", \"false\", \"page\", \"step\", \"location\", \"date\" or \"time\"",
        ),
    ] {
        let e = contract::compile(&format!(
            "component App\n  view\n    input {attr}={value}\n"
        ))
        .unwrap_err()
        .to_string();
        assert!(e.contains(says), "{attr}={value}: {e}");
    }
}

/// HTML's `tabindex` (LLP 1088 D7.3) and ARIA's `aria-labelledby`
/// on any element and on a module tag's box: `tabindex` is the
/// kernel's `tabIndex`, absent when unwritten, and may follow state; its
/// DOM-property spelling is refused naming the attribute.
/// A navigation link's `aria-current`: its ARIA word, or a bool
/// written as `true`/`false`, following state.
#[test]
fn aria_current_lowers_by_its_aria_name() {
    let mut r = boot(
        "component App\n  state onHome = true\n  action away\n    onHome = false\n  view\n    column\n      button press=away aria-current=(onHome ? \"page\" : \"false\") testId=\"home\"\n        text \"Home\"\n      button press=away aria-current=onHome testId=\"step\"\n        text \"Step\"\n",
    );
    assert_eq!(
        prop(&r, "home", PropId::AccessibilityCurrent).as_deref(),
        Some("page")
    );
    assert_eq!(
        prop(&r, "step", PropId::AccessibilityCurrent).as_deref(),
        Some("true")
    );
    let home = view_of(&r, "home");
    r.dispatch(home, Event::Press).unwrap();
    assert_eq!(
        prop(&r, "home", PropId::AccessibilityCurrent).as_deref(),
        Some("false")
    );
    assert_eq!(
        prop(&r, "step", PropId::AccessibilityCurrent).as_deref(),
        Some("false")
    );
}

/// A sortable table's `aria-sort`: one of its four words, following state; it takes no bool.
#[test]
fn aria_sort_lowers_by_its_aria_name() {
    let mut r = boot(
        "component App\n  state up = true\n  action flip\n    up = !up\n  view\n    column role=\"table\"\n      row role=\"row\"\n        button role=\"columnheader\" press=flip aria-sort=(up ? \"ascending\" : \"descending\") testId=\"name\"\n          text \"Name\"\n",
    );
    assert_eq!(
        prop(&r, "name", PropId::AccessibilitySort).as_deref(),
        Some("ascending")
    );
    let name = view_of(&r, "name");
    r.dispatch(name, Event::Press).unwrap();
    assert_eq!(
        prop(&r, "name", PropId::AccessibilitySort).as_deref(),
        Some("descending")
    );
    for (value, says) in [
        (
            "\"up\"",
            "`aria-sort` takes \"ascending\", \"descending\", \"none\" or \"other\"",
        ),
        ("true", "aria-sort"),
    ] {
        let e = contract::compile(&format!(
            "component App\n  view\n    text \"Name\" role=\"columnheader\" aria-sort={value}\n"
        ))
        .unwrap_err()
        .to_string();
        assert!(e.contains(says), "aria-sort={value}: {e}");
    }
}

/// An `aria-*` name Contract refuses says whether ARIA has it, and lists
/// the ones Contract carries.
#[test]
fn an_unknown_aria_name_lists_the_carried_ones() {
    let refused = |attr: &str| {
        contract::compile(&format!(
            "component App\n  view\n    button {attr}=\"x\"\n      text \"a\"\n"
        ))
        .unwrap_err()
        .to_string()
    };
    let flow = refused("aria-flowto");
    assert!(
        flow.contains("`aria-flowto` is ARIA's, and Contract does not carry it yet; Contract carries aria-actions, aria-activedescendant, aria-atomic, aria-busy, aria-checked, "),
        "{flow}"
    );
    assert!(
        flow.contains("aria-current") && flow.contains("aria-sort"),
        "{flow}"
    );
    let typo = refused("aria-curent");
    assert!(
        typo.contains("`aria-curent` is not ARIA's (did you mean `aria-current`?)"),
        "{typo}"
    );
}

#[test]
fn tabindex_and_labelledby_bind_by_their_html_names() {
    let mut r = boot(
        "component App\n  state open = false\n  action reveal\n    open = true\n  view\n    column\n      text \"Currency\" id=\"currency-heading\"\n      row role=\"radiogroup\" aria-labelledby=\"currency-heading\" testId=\"group\"\n        box tabindex=0 testId=\"stop\" width=10 height=10\n        button press=reveal tabindex=(open ? 0 : -1) testId=\"delete\"\n          text \"Delete\"\n        box testId=\"plain\" width=10 height=10\n      map-view tabindex=-1 testId=\"module\" width=10 height=10\n",
    );
    let index = |r: &Runner<NoData>, id: &str| {
        r.kernel()
            .node(view_of(r, id))
            .unwrap()
            .props
            .get(PropId::TabIndex)
            .and_then(|v| v.as_int())
    };
    assert_eq!(index(&r, "stop"), Some(0));
    assert_eq!(index(&r, "delete"), Some(-1));
    assert_eq!(index(&r, "plain"), None, "absent is not 0");
    assert_eq!(index(&r, "module"), Some(-1), "a module tag's box takes it");
    assert_eq!(
        prop(&r, "group", PropId::AccessibilityLabelledBy).as_deref(),
        Some("currency-heading")
    );
    let delete = view_of(&r, "delete");
    r.dispatch(delete, Event::Press).unwrap();
    assert_eq!(
        index(&r, "delete"),
        Some(0),
        "a bound tabindex follows state"
    );
    let e = contract::compile("component App\n  view\n    box tabIndex=0 width=1 height=1\n")
        .unwrap_err()
        .to_string();
    assert!(e.contains("`tabIndex` is spelled `tabindex` here"), "{e}");
}

/// Android, UIKit and AppKit take a description as text, so the compiler reads the texts that
/// `aria-describedby` names. The other hosts resolve the ids themselves.
#[test]
fn a_described_control_carries_the_text_where_the_host_resolves_no_id() {
    let source = r#"component App:
  state note = "Sent  daily"
  action clear:
    note = ""
  view:
    column:
      button "Clear" press=clear testId="clear"
      input aria-label="One" aria-describedby="note" testId="one"
      input aria-label="Two" aria-describedby="note missing more" testId="two"
      input aria-label="Own" aria-describedby="note" aria-description="Own words" testId="own"
      input aria-label="Lost" aria-describedby="missing" aria-description="Kept" testId="lost"
      text "Guide" href="https://example.com/" aria-describedby="more" testId="link"
      Field(by="note")
      text note id="note"
      text "Free" id="more"
component Field(by: string):
  view:
    input aria-label="Part" aria-describedby=by testId="part"
"#;
    let path = std::path::Path::new("described.contract");
    let mut session = contract::CompileSession::new();
    session.set_contract_overlay(path, source.to_owned());
    for host in ["ios", "macos", "android", "linux", "windows", "web"] {
        let bound = matches!(host, "ios" | "macos" | "android");
        let app = session.check_target(path, Some(host), &mut Default::default());
        let Ok(contract::PortCompiled::Ordinary(plan, _)) = app else {
            panic!("{host} refuses the page");
        };
        let mut r = run(plan);
        let says = |r: &Runner<NoData>, id| prop(r, id, PropId::AccessibilityHint);
        let check = |r: &Runner<NoData>, texts: [Option<&str>; 6]| {
            for (id, text) in ["one", "two", "own", "lost", "link", "part"]
                .iter()
                .zip(texts)
            {
                assert_eq!(says(r, id).as_deref(), text, "{id} on {host}");
            }
        };
        let own = [None, None, Some("Own words"), Some("Kept"), None, None];
        let texts = [
            Some("Sent daily"),
            Some("Sent daily Free"),
            Some("Sent daily"),
            Some("Kept"),
            Some("Free"),
            Some("Sent daily"),
        ];
        check(&r, if bound { texts } else { own });
        let clear = view_of(&r, "clear");
        r.dispatch(clear, Event::Press).unwrap();
        let texts = [
            None,
            Some("Free"),
            Some("Own words"),
            Some("Kept"),
            Some("Free"),
            None,
        ];
        check(&r, if bound { texts } else { own });
        assert_eq!(
            prop(&r, "one", PropId::AccessibilityDescribedBy).as_deref(),
            Some("note")
        );
    }
}

/// LLP 1116 D8: ARIA's range values on a drawn bar (`role="progressbar"`),
/// numbers written as HTML writes them, a bound one following its state;
/// `aria-valuetext` is the words a reader speaks instead.
#[test]
fn aria_range_values_are_carried_as_htmls_numbers() {
    let mut r = boot(
        "component App\n  state done = 30\n  action more\n    done = done + 12.5\n  view\n    column\n      box role=\"progressbar\" aria-valuenow=done aria-valuemin=0 aria-valuemax=100 aria-valuetext=`${done} of 100` aria-label=\"Download\" testId=\"bar\" width=200 height=8\n      box role=\"slider\" aria-valuenow=\"7\" testId=\"knob\" aria-label=\"Knob\"\n      button press=more testId=\"more\"\n        text \"More\"\n",
    );
    let values = |r: &Runner<NoData>, t: &str| {
        [
            PropId::AccessibilityValueNow,
            PropId::AccessibilityValueMin,
            PropId::AccessibilityValueMax,
            PropId::AccessibilityValueText,
        ]
        .map(|id| prop(r, t, id))
    };
    let some = |s: &str| Some(s.to_string());
    assert_eq!(
        values(&r, "bar"),
        [some("30"), some("0"), some("100"), some("30 of 100")]
    );
    assert_eq!(values(&r, "knob"), [some("7"), None, None, None]);
    let more = view_of(&r, "more");
    r.dispatch(more, Event::Press).unwrap();
    assert_eq!(
        values(&r, "bar"),
        [some("42.5"), some("0"), some("100"), some("42.5 of 100")]
    );
}

/// A `button` holding a Listen pill: the
/// inner button is named (`lower-nested-button`), once, through an `if`;
/// two buttons side by side are not. A press is the inner one's alone.
#[test]
fn a_button_in_a_button_is_named_and_presses_alone() {
    let app = |view: &str| {
        let view: String = view.lines().map(|l| format!("      {l}\n")).collect();
        format!("component App\n  state rows = 0\n  state listens = 0\n  action row\n    rows = rows + 1\n  action listen\n    listens = listens + 1\n  view\n    column\n{view}")
    };
    let nested = app("button press=row testId=\"row\"\n  text \"Note\"\n  if rows >= 0\n    button press=listen testId=\"listen\"\n      text \"Listen\"");
    assert_eq!(
        crate::warnings::warned(&nested),
        [("lower-nested-button".to_string(), 13)]
    );
    let (_, warnings) = contract::compile_warned(&nested);
    assert!(warnings[0].message.contains("side by side"), "{warnings:?}");
    let beside = app("row\n  button press=row flex=1\n    text \"Note\"\n  button press=listen\n    text \"Listen\"");
    assert_eq!(crate::warnings::warned(&beside), []);
    let mut r = boot(&nested);
    let listen = view_of(&r, "listen");
    r.dispatch(listen, Event::Press).unwrap();
    assert_eq!(
        (r.slot("rows"), r.slot("listens")),
        (Some(&Value::Number(0.0)), Some(&Value::Number(1.0)))
    );
}

#[test]
fn unknown_roles_are_refused_with_unambiguous_spelling() {
    for (role, hint) in [
        ("tabpanle", Some("tabpanel")),
        ("buton", Some("button")),
        ("tabpanex", Some("tabpanel")),
        ("not-a-role", None),
        ("tabe tabpanle", None),
        ("future tabpanle", Some("tabpanel")),
    ] {
        let error = contract::compile(&format!("component App\n  view\n    box role=\"{role}\"\n"))
            .unwrap_err()
            .to_string();
        assert!(error.contains("lower-unknown-role"), "{error}");
        if let Some(hint) = hint {
            assert!(
                error.contains(&format!("did you mean `{hint}`?")),
                "{error}"
            );
        } else {
            assert!(!error.contains("did you mean"), "{error}");
        }
    }
}

#[test]
fn abstract_roles_need_a_concrete_fallback() {
    for role in [
        "command",
        "composite",
        "input",
        "landmark",
        "range",
        "roletype",
        "section",
        "sectionhead",
        "select",
        "structure",
        "widget",
        "window",
    ] {
        let error = contract::compile(&format!(
            "component App\n  view\n    box role=\"future {role}\"\n"
        ))
        .unwrap_err()
        .to_string();
        assert!(error.contains("lower-unknown-role"), "{error}");
        assert!(
            error.contains("ARIA forbids authors to write an abstract role"),
            "{error}"
        );
        boot(&format!(
            "component App\n  view\n    box role=\"{role} list\"\n"
        ));
    }
}

#[test]
fn role_fallbacks_and_computed_roles_compile() {
    boot(include_str!("../fixtures/list-items.contract"));
    boot("component App\n  state dynamic = \"future-role\"\n  view\n    column\n      box role=dynamic\n      box role=(dynamic == \"future-role\" ? \"status\" : \"alert\")\n      box role=\"future\tLIST\"\n");
    let error = contract::compile("component App\n  state done = false\n  view\n    box role=(done ? \"status\" : \"tabpanle\")\n")
        .unwrap_err().to_string();
    assert!(error.contains("did you mean `tabpanel`?"), "{error}");
    boot("component App\n  state on = false\n  view\n    box role=(on ? \"status\" : \"\")\n");
    for role in exact_kernel_style::ARIA_ROLES {
        boot(&format!(
            "component App\n  view\n    box role=\"{role}\" aria-label=\"{role}\"\n"
        ));
    }
}

#[test]
fn an_active_descendant_is_carried_on_any_element_and_follows_state() {
    let mut r = boot("component App\n  state active = \"option-a\"\n  action clear\n    active = \"\"\n  view\n    column\n      input role=\"combobox\" aria-activedescendant=active testId=\"field\" aria-label=\"Field\"\n      box aria-activedescendant=\"option-b\" testId=\"box\"\n      button \"Clear\" press=clear testId=\"clear\"\n");
    let id = PropId::AccessibilityActiveDescendant;
    assert_eq!(prop(&r, "field", id).as_deref(), Some("option-a"));
    assert_eq!(prop(&r, "box", id).as_deref(), Some("option-b"));
    let clear = view_of(&r, "clear");
    r.dispatch(clear, Event::Press).unwrap();
    assert_eq!(prop(&r, "field", id).as_deref(), Some(""));
}

#[test]
fn composite_attributes_check_the_role_and_literal_bounds() {
    let compile = |line: &str| {
        contract::compile(&format!(
            "component App:\n  state many = true\n  view:\n    {line}\n"
        ))
    };
    for (line, remedy) in [
        (
            r#"row role="option" aria-label="Item" aria-posinset=(many ? 0 : 2)"#,
            "whole number",
        ),
        (
            r#"row role="option" aria-label="Item" aria-setsize=some(many ? 5 : -2)"#,
            "whole number",
        ),
        (
            r#"row role="option" aria-label="Item" aria-posinset=(match some(1) { case some(n) => n, case none => 0 })"#,
            "whole number",
        ),
        (
            r#"box role="grid" aria-roledescription=(many ? "  " : "x")"#,
            "nonempty",
        ),
        (
            r#"select role="group" aria-readonly=true aria-label="Name""#,
            "combobox",
        ),
        (
            r#"input type="radio" aria-readonly=true aria-label="Choice""#,
            "radiogroup",
        ),
        (r#"row role="option" aria-posinset=0"#, "1 to 2147483647"),
        (r#"box role="treeitem" aria-setsize=-2"#, "-1 to 2147483647"),
        (r#"box role="row" aria-rowindex=1.5"#, "whole number"),
        (r#"box role="grid" aria-colcount=2147483648"#, "2147483647"),
        (
            r#"box role="radiogroup" aria-multiselectable=true"#,
            "listbox",
        ),
        (
            r#"box role=(many ? "grid" : "table") aria-colindex=1"#,
            "gridcell",
        ),
        (r#"box role="tab option" aria-readonly=true"#, "textbox"),
        (
            r#"input role="textbox" aria-readonly=false aria-label="Text""#,
            "`readonly`",
        ),
        (r#"box aria-roledescription="carousel""#, "role="),
        (r#"box role="region" aria-roledescription="  ""#, "nonempty"),
        (r#"box role="listbox" aria-multiselectable=1"#, "bool"),
    ] {
        let error = compile(line).unwrap_err().to_string();
        assert!(error.contains(remedy), "{line}: {error}");
    }
    for line in [
        r#"box role=(many ? "grid" : "group") aria-multiselectable=some(false) aria-rowcount=-1 aria-colcount=0"#,
        r#"box role="unknown TREEITEM" aria-label="Folder" aria-posinset=2147483647 aria-setsize=0"#,
        r#"button "Next" aria-roledescription="slide control""#,
        r#"table aria-rowcount=0"#,
        r#"box role="listbox" aria-multiselectable=some("true")"#,
        r#"select aria-readonly=false aria-label="Name""#,
        r#"input type="checkbox" aria-label="Choice" aria-readonly=true"#,
        r#"input type="checkbox" switch aria-label="Toggle" aria-readonly=true"#,
        r#"input type="range" aria-label="Level" aria-readonly=false"#,
        r#"input type="radio" aria-label="Choice" aria-posinset=2 aria-setsize=3"#,
        r#"box role="grid" aria-readonly=none aria-rowcount=none aria-roledescription=none"#,
    ] {
        compile(line).unwrap_or_else(|e| panic!("{line}: {e}"));
    }
}

#[test]
fn omitted_widget_values_leave_the_snapshot_journal_clear() {
    let r = boot(
        r#"component App:
  state pos = 0
  view:
    row role="option" aria-label="Item" aria-posinset=pos aria-setsize=none testId="item"
"#,
    );
    let node = r.kernel().node(view_of(&r, "item")).unwrap();
    assert!(!node.props.contains(PropId::AccessibilityPosInSet));
    assert!(!node.props.contains(PropId::AccessibilitySetSize));
    assert!(
        r.journal().all(|l| !l.contains("invalid")),
        "{:?}",
        r.journal().collect::<Vec<_>>()
    );
}

#[test]
fn ios_interestfor_leaves_the_row_description_and_press_on_the_button() {
    let source = r#"component App:
  state saved = false
  action save:
    saved = true
  view:
    column:
      for label in ["Draft", "Report"] key=label:
        row:
          button label testId=label press=save interestfor="tip" aria-describedby="tip"
          text ((saved ? "Saved " : "Save ") + label) id="tip" testId="hint" role="tooltip" popover="hint"
      Help(label="File")
      Help(label="Edit")
      Help(label="View")

component Help(label: string):
  view:
    row:
      button label testId=label interestfor="tip" aria-describedby="tip"
      text ("Help " + label) id="tip" testId="hint" role="tooltip" popover="hint"
"#;
    let mut r = run(hint_plan(source, "ios").unwrap());
    for label in ["File", "Edit", "View"] {
        assert_eq!(
            prop(&r, label, PropId::AccessibilityHint),
            Some(format!("Help {label}"))
        );
    }
    for verb in ["Save", "Saved"] {
        assert!(r.kernel().find_by_test_id("hint").is_empty());
        for label in ["Draft", "Report"] {
            assert_eq!(
                prop(&r, label, PropId::AccessibilityHint),
                Some(format!("{verb} {label}"))
            );
            assert_eq!(prop(&r, label, PropId::Interestfor), None);
        }
        if verb == "Save" {
            r.dispatch(view_of(&r, "Report"), Event::Press).unwrap();
        }
    }
}

fn hint_plan(source: &str, host: &str) -> Result<exact_plan::Plan, Vec<contract::CompileError>> {
    let path = std::path::Path::new("hint.contract");
    let mut session = contract::CompileSession::new();
    session.set_contract_overlay(path, source.to_owned());
    let contract::PortCompiled::Ordinary(plan, _) =
        session.check_target(path, Some(host), &mut Default::default())?
    else {
        panic!("expected an ordinary plan");
    };
    Ok(plan)
}

#[test]
fn conditional_references_combine_titles_in_the_same_arm_and_row() {
    let source = r#"component App:
  state locked = false
  view:
    column:
      for item in ["Mail", "Calls"] key=item:
        row:
          text item id="title"
          if locked:
            text "Settings" id="action"
            text "Locked" id="reason"
          else:
            input aria-labelledby="action title" aria-describedby="reason help" testId=item
            text "Allow" id="action"
          let hint = "Receive " + item
          text hint id="help"
"#;
    for host in ["ios", "macos", "android"] {
        let r = run(hint_plan(source, host).unwrap());
        for item in ["Mail", "Calls"] {
            assert_eq!(
                prop(&r, item, PropId::AccessibilityLabel),
                Some(format!("Allow {item}")),
                "{host}"
            );
            assert_eq!(
                prop(&r, item, PropId::AccessibilityHint),
                Some(format!("Receive {item}")),
                "{host}"
            );
        }
    }
}

#[test]
fn interestfor_describes_boxes_paragraphs_and_inline_runs_in_reading_order() {
    let source = r#"component App:
  state saved = false
  action save:
    saved = true
  view:
    column:
      button "Save" testId="save" press=save interestfor="tip" aria-describedby="tip"
      box id="tip" role="tooltip" popover="hint":
        text "Save the draft"
      link "Status" href="/status" testId="status" interestfor="status" aria-describedby="status"
      row id="status" role="tooltip" popover="manual":
        text "Draft"
        text "Hidden" display="none"
        text "Invisible" opacity=0
        text:
          text (saved ? "saved" : "pending")
          strong "!"
"#;
    for host in ["ios", "android", "macos"] {
        let mut r = run(hint_plan(source, host).unwrap());
        let says = |r: &Runner<NoData>, id| prop(r, id, PropId::AccessibilityHint);
        assert_eq!(
            says(&r, "save").as_deref(),
            Some("Save the draft"),
            "{host}"
        );
        assert_eq!(
            says(&r, "status").as_deref(),
            Some("Draft pending!"),
            "{host}"
        );
        r.dispatch(view_of(&r, "save"), Event::Press).unwrap();
        assert_eq!(
            says(&r, "status").as_deref(),
            Some("Draft saved!"),
            "{host}"
        );
    }
}

#[test]
fn interestfor_sees_a_hint_across_style_and_let_in_a_row() {
    let source = r#"component App:
  view:
    column:
      for label in ["Draft", "Report"] key=label:
        row:
          button label testId=label interestfor="tip" aria-describedby="tip"
          let help = "Save " + label
          with style(color="red"):
            text help id="tip" role="tooltip" popover="hint"
"#;
    let r = run(hint_plan(source, "ios").unwrap());
    for label in ["Draft", "Report"] {
        assert_eq!(
            prop(&r, label, PropId::AccessibilityHint),
            Some(format!("Save {label}"))
        );
    }
}

#[test]
fn interestfor_reports_an_empty_or_stateful_hint_at_the_popover() {
    let source = r#"type Saved = { ok: bool }
component App:
  state on = true
  view:
    column:
      button "Save" interestfor="tip" aria-describedby="tip"
      box id="tip" role="tooltip" popover="hint":
        if on:
          Detail()
component Detail:
  state note = "Draft"
  view:
    text note
"#;
    let mutation = source
        .replace(
            "state note = \"Draft\"",
            "mutation saved as shape Saved\n  action save:\n    send saved = write()",
        )
        .replace("text note", "text \"Draft\"");
    let empty =
        source.split_once("        if on:").unwrap().0.to_owned() + "        box width=20\n";
    for (app, reason) in [(source, "note"), (&mutation, "saved"), (&empty, "text")] {
        let errors = hint_plan(app, "ios").err().expect(reason);
        assert!(
            errors.iter().any(|e| e.id == "lower-attr-value"
                && e.span.line == 7
                && e.message.contains("interestfor")
                && e.message.contains(reason)),
            "{errors:?}"
        );
    }
}

#[test]
fn interestfor_does_not_hide_a_repeated_id_in_one_instance() {
    let source = r#"component App:
  view:
    column:
      button "Save" interestfor="tip" aria-describedby="tip"
      text "Draft" id="tip" popover="hint"
      text "Other" id="tip" popover="auto"
"#;
    let (plan, warnings) = contract::compile_warned(source);
    assert_eq!(plan.err().unwrap().id, "lower-attr-value");
    let lines: Vec<_> = warnings
        .iter()
        .filter(|w| w.id == "lower-repeated-id")
        .map(|w| w.span.line)
        .collect();
    assert_eq!(lines, [5, 6]);
}

#[test]
fn an_omitted_interestfor_hint_leaves_the_header_first() {
    let source = r#"routes nav:
  home "/"
component App:
  state saved = false
  action save:
    saved = true
  view:
    main navigationKey=`${top(nav).id}`:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          text "Save the draft" id="tip" popover="hint"
          header requires="navigation-bar":
            h1 "Editor"
            button "Save" press=save -exact-return-presses="default" interestfor="tip" aria-describedby="tip"
"#;
    hint_plan(source, "ios").unwrap();
    let nested = source.replace(
        r#"text "Save the draft" id="tip" popover="hint""#,
        "box id=\"tip\" popover=\"hint\":\n            header:\n              h1 \"Save the draft\"",
    );
    let report = contract::CompileSession::new().check_path_source_for_target(
        std::path::Path::new("app.contract"),
        &nested,
        Some("ios"),
    );
    assert!(
        report.ok
            && !report
                .diagnostics
                .iter()
                .any(|d| d.error.id == "lower-header-nested"),
        "{:?}",
        report.diagnostics
    );
    let earlier = source.replace(
        "          text",
        "          text \"Before\"\n          text",
    );
    assert!(hint_plan(&earlier, "ios").is_err());
}

#[test]
fn a_range_keeps_its_own_name_when_the_hidden_readout_changes() {
    let source = r#"component App:
  state level = 50
  action raise:
    level = 75
  view:
    column:
      label:
        row aria-hidden=true:
          text "Current level"
          text `${level}%` testId="readout"
        input type="range" value=level aria-label="Volume" testId="level"
      button "Raise" press=raise testId="raise"
"#;
    for host in ["ios", "macos", "android", "web"] {
        let mut r = run(hint_plan(source, host).unwrap());
        let check = |r: &Runner<NoData>, shown: &str| {
            assert_eq!(
                prop(r, "readout", PropId::Text).as_deref(),
                Some(shown),
                "{host}"
            );
            assert_eq!(
                prop(r, "level", PropId::AccessibilityLabel).as_deref(),
                Some("Volume"),
                "{host}"
            );
        };
        check(&r, "50%");
        r.dispatch(view_of(&r, "raise"), Event::Press).unwrap();
        check(&r, "75%");
    }
}

#[test]
fn an_empty_hint_label_falls_back_to_the_visible_text() {
    let source = r#"component App:
  state label = ""
  action save:
    label = "Saved"
  view:
    column:
      button "Save" testId="save" press=save aria-describedby="tip"
      text "Save draft" aria-label=label id="tip" role="tooltip" popover="hint"
"#;
    for host in ["ios", "macos", "android"] {
        let mut r = run(hint_plan(source, host).unwrap());
        let description = |r: &Runner<NoData>| prop(r, "save", PropId::AccessibilityHint);
        assert_eq!(description(&r).as_deref(), Some("Save draft"), "{host}");
        r.dispatch(view_of(&r, "save"), Event::Press).unwrap();
        assert_eq!(description(&r).as_deref(), Some("Saved"), "{host}");
    }
}

#[test]
fn macos_interestfor_can_show_a_picture_or_a_list_without_a_description() {
    let source = r#"component App:
  view:
    column:
      button "Save" interestfor="tip"
      box id="tip" popover="hint":
        for word in ["Save", "Draft"] key=word:
          text word
"#;
    hint_plan(source, "macos").unwrap();
    let picture = source.split_once("        for").unwrap().0.to_owned()
        + "        image \"sf:star\" alt=\"\"\n";
    hint_plan(&picture, "macos").unwrap();
    let described = source.replace("button", "button aria-describedby=\"tip\"");
    let errors = hint_plan(&described, "macos").err().unwrap();
    assert!(errors
        .iter()
        .any(|e| e.message.contains("`for`") && e.message.contains("aria-label")));
}

#[test]
fn ios_names_the_hint_that_hide_popover_cannot_close() {
    let source = r#"component App:
  action closeIt:
    hidePopover("tip")
  view:
    column:
      button "Save" interestfor="tip" press=closeIt
      text "Draft" id="tip" popover="hint"
"#;
    let errors = hint_plan(source, "ios").err().unwrap();
    assert!(errors.iter().any(|e| e.span.line == 7
        && e.message.contains("hidePopover")
        && e.message.contains("tip")));
}

#[test]
fn required_segments_follow_components_and_name_the_conflicting_declaration() {
    let app = r#"style Compact:
  -exact-control-size="small"
style Other:
  -exact-control-size="large"
component App:
  state grid = false
  action choose(value: bool):
    grid = value
  view:
    row role="radiogroup" aria-label="View" requires="segmented-control" class=Compact:
      Choice(title="List", chosen=(!grid), pick=choose(false))
      Choice(title="Grid", chosen=grid, pick=choose(true))

component Choice(title: string, chosen: bool, pick: action):
  view:
    button title role="radio" aria-checked=chosen press=pick
"#;
    let inline = app.split_once("      Choice(").unwrap().0.to_string()
        + "      button \"List\" role=\"radio\" aria-checked=(!grid) press=choose(false)\n"
        + "      button \"Grid\" role=\"radio\" aria-checked=grid press=choose(true)\n";
    let custom = |source: &str| source.replace(" requires=\"segmented-control\"", "");
    for host in ["ios", "macos"] {
        hint_plan(app, host).unwrap();
        hint_plan(&inline, host).unwrap();
        let heights = inline
            .replace("press=choose(false)", "height=36 press=choose(false)")
            .replace("press=choose(true)", "height=48 press=choose(true)");
        let errors = hint_plan(&heights, host).err().expect("different heights");
        assert_eq!(errors[0].span.line, 12);
        assert!(errors[0].message.contains("same height"));
        let labelled = inline.replace(
            "press=choose(true)",
            "aria-label=\"Table\" press=choose(true)",
        );
        if host == "macos" {
            let errors = hint_plan(&labelled, host)
                .err()
                .expect("different accessible name");
            assert!(errors[0].message.contains("aria-label"));
        } else {
            hint_plan(&labelled, host).unwrap();
        }
        for (from, to, at, why) in [
            (
                "press=choose(true)",
                "press=choose(true) class=Other",
                4,
                "-exact-control-size",
            ),
            (
                "press=choose(true)",
                "press=choose(true) -exact-control-size=\"regular\"",
                12,
                "-exact-control-size",
            ),
            (
                "press=choose(false)",
                "press=choose(false) appearance=\"none\"",
                11,
                "appearance",
            ),
            (
                "press=choose(true)",
                "press=choose(true) background-color=\"red\"",
                12,
                "background",
            ),
            ("class=Compact", "gap=4", 10, "gap"),
            ("role=\"radio\"", "role=\"tab\"", 11, "radio"),
            ("aria-checked=grid", "aria-checked=true", 12, "selection"),
        ] {
            let mut changed = inline.replace(from, to);
            if why == "selection" {
                changed = changed.replace("(!grid)", "true");
            }
            let errors = hint_plan(&changed, host).err().expect(to);
            let e = &errors[0];
            assert_eq!(e.span.line, at, "{host}: {changed} {e}");
            assert!(
                e.message.contains("segmented-control") && e.message.contains(why),
                "{host}: {e}"
            );
            if why == "-exact-control-size" {
                hint_plan(&custom(&changed), host).unwrap();
            }
        }
    }
    for host in ["web", "linux", "windows", "android"] {
        let errors = hint_plan(&inline, host).err().expect(host);
        assert!(
            errors[0].message.contains("segmented-control") && errors[0].message.contains(host),
            "{}",
            errors[0]
        );
    }
}

const PICKER: &str = r#"component App:
  state grid = false
  action choose(value: bool):
    grid = value
  view:
    row role="radiogroup" aria-label="View" requires="segmented-control":
      button "List" role="radio" aria-checked=(!grid) press=choose(false)
      button "Grid" role="radio" aria-checked=grid press=choose(true)
"#;

#[test]
fn required_segments_leave_the_plan_unchanged() {
    let plain = PICKER.replace(" requires=\"segmented-control\"", "");
    for host in ["ios", "macos"] {
        let marked = hint_plan(PICKER, host).unwrap().encode();
        let unmarked = hint_plan(&plain, host).unwrap().encode();
        assert!(
            marked == unmarked,
            "{host}: {} vs {} bytes",
            marked.len(),
            unmarked.len()
        );
    }
}

#[test]
fn required_segments_use_the_winning_style() {
    let styles = "style Dim:\n  opacity=0.5\nstyle Apart:\n  gap=8\n";
    for host in ["ios", "macos"] {
        for class in ["Dim", "(grid ? Dim : none)"] {
            let app = PICKER
                .replace("row role", "row class=Apart gap=0 role")
                .replace(
                    "button \"Grid\"",
                    &format!("button \"Grid\" class={class} opacity=1"),
                );
            hint_plan(&format!("{styles}{app}"), host).unwrap();
        }
    }
}

#[test]
fn required_segments_compare_literal_size_choices() {
    let app = PICKER
        .replace(
            "press=choose(false)",
            "-exact-control-size=\"large\" press=choose(false)",
        )
        .replace(
            "press=choose(true)",
            "-exact-control-size=(grid ? \"small\" : \"mini\") press=choose(true)",
        );
    for host in ["ios", "macos"] {
        hint_plan(&app.replace("\"mini\"", "\"large\""), host).unwrap();
        let e = hint_plan(&app, host).err().expect("no common size");
        assert!(e[0].message.contains("different sizes"), "{}", e[0]);
    }
}

#[test]
fn required_segments_check_every_call_of_a_shared_row() {
    let app = r#"component App:
  state grid = false
  action toggle:
    grid = !grid
  view:
    column:
      Picker(size="regular", grid=grid, pick=toggle)
      Picker(size="small", grid=grid, pick=toggle)

component Picker(size: string, grid: bool, pick: action):
  view:
    row role="radiogroup" aria-label="View" requires="segmented-control":
      button "List" role="radio" aria-checked=(!grid) press=pick
      button "Grid" role="radio" aria-checked=grid press=pick -exact-control-size=size
"#;
    for host in ["ios", "macos"] {
        hint_plan(&app.replace("\"small\"", "\"regular\""), host).unwrap();
        let e = hint_plan(app, host)
            .err()
            .expect("second call has conflicting sizes");
        assert!(e[0].message.contains("different sizes"), "{}", e[0]);
    }
}

#[test]
fn required_segments_need_an_appkit_action() {
    let app = PICKER.replace(" press=choose(true)", "");
    let e = hint_plan(&app, "macos").err().expect("missing press");
    assert!(e[0].message.contains("press"), "{}", e[0]);
}

#[test]
fn required_segments_allow_named_template_symbols_on_mac() {
    let app = PICKER
        .replace("button \"List\"", "button aria-label=\"List\"")
        .replace(
            "press=choose(false)",
            "press=choose(false):\n        image \"symbol:sf/list.bullet\"",
        );
    hint_plan(&app, "macos").unwrap();
    assert!(hint_plan(&app, "ios").is_err());
    assert!(hint_plan(
        &app.replace("list.bullet\"", "list.bullet\" -exact-tint-color=\"red\""),
        "macos"
    )
    .is_err());
}

#[test]
fn required_segments_skip_decorative_dividers_only_on_ios() {
    let app = PICKER.replace("      button \"Grid\"", "      box position=\"absolute\" pointer-events=\"none\" width=1 height=20\n      button \"Grid\"");
    hint_plan(&app, "ios").unwrap();
    assert!(hint_plan(&app, "macos").is_err());
    assert!(hint_plan(&app.replace("box ", "box role=\"radio\" "), "ios").is_err());
}

#[test]
fn required_segments_check_static_bounds() {
    for host in ["ios", "macos"] {
        for (first, second) in [
            ("", "height=48"),
            ("min-height=48", "max-height=30"),
            ("", "max-width=0"),
            ("", "max-height=0"),
        ] {
            let app = PICKER
                .replace(
                    "press=choose(false)",
                    &format!("{first} press=choose(false)"),
                )
                .replace(
                    "press=choose(true)",
                    &format!("{second} press=choose(true)"),
                );
            let e = hint_plan(&app, host)
                .err()
                .unwrap_or_else(|| panic!("{host} accepted {first} {second}"));
            assert!(e[0].message.contains("segmented-control"), "{}", e[0]);
        }
    }
}

#[test]
fn required_segments_record_the_declaration_only_in_development() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let path = root.join("app.contract");
    let (plan, map) = contract::compile_path_source_mapped(&path, PICKER).unwrap();
    assert!(map.requires_segments());
    let plain = PICKER.replace(" requires=\"segmented-control\"", "");
    let (_, custom) = contract::compile_path_source_mapped(&path, &plain).unwrap();
    assert!(!custom.requires_segments());
    let plan = plan.encode();
    for (bytes, expected) in [
        (map.development_table(&plan, root).unwrap(), Some(6)),
        (map.verification_table(&plan).unwrap(), None),
    ] {
        let table = contract::SourceMap::read_development_table(&bytes, &plan).unwrap();
        assert_eq!(table.get(10, 0).map(|site| site.position[0]), expected);
    }
}

#[test]
fn required_segments_compare_only_buttons_in_the_same_arm() {
    let (row, buttons) = PICKER.split_once("      button").unwrap();
    let arm = |size: &str| {
        format!("      button{buttons}").replace(" press=", &format!(" {size} press="))
    };
    for (small, large) in [
        ("height=32", "height=44"),
        (
            r#"-exact-control-size="small""#,
            r#"-exact-control-size="large""#,
        ),
    ] {
        let compact = arm(small);
        let wide = arm(large);
        let when = format!("{row}      if grid:\n{compact}      else:\n{wide}")
            .replace("      button", "        button");
        let matched = when
            .replace("if grid:", "match some(grid):\n        some(on):")
            .replace("      else:", "        none:")
            .replace("        button", "          button");
        for host in ["ios", "macos"] {
            for app in [&when, &matched] {
                hint_plan(app, host).unwrap();
                let mismatch = app.replacen(large, small, 1);
                let e = hint_plan(&mismatch, host).err().expect("mixed second arm");
                assert!(e[0].message.contains("segmented-control"), "{}", e[0]);
            }
            let after = format!("{when}{}\n", compact.lines().next().unwrap());
            assert!(hint_plan(&after, host).is_err(), "conflict after a choice");
        }
    }
}

#[test]
fn required_segments_resolve_overflow_on_both_axes() {
    let style = "style Clip:\n  overflow=\"hidden\"\n";
    for class in ["Clip", "(grid ? Clip : none)"] {
        let row = format!(r#"row class={class} overflow-x="visible" overflow-y="visible" role"#);
        let app = format!("{style}{}", PICKER.replace("row role", &row));
        for host in ["ios", "macos"] {
            hint_plan(&app, host).unwrap();
            let e = hint_plan(&app.replace(" overflow-y=\"visible\"", ""), host)
                .err()
                .expect("clipped y");
            assert!(e[0].message.contains("overflow"), "{}", e[0]);
        }
    }
}
