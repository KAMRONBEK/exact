//! ARIA states the Contract carries by their web names.

use crate::source::{boxed, NoData, Source};
use exact_kernel::{Kernel, PropId};
use exact_runner::{Event, Runner, Value};

fn boot(src: &str) -> Runner<Source> {
    Runner::boot(
        contract::compile(src).unwrap_or_else(|e| panic!("{e}")),
        boxed(NoData),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap()
}

fn view_of(r: &Runner<Source>, test_id: &str) -> u32 {
    let key = r.kernel().find_by_test_id(test_id)[0];
    r.kernel().node_by_key(key).unwrap().id
}

fn prop(r: &Runner<Source>, test_id: &str, id: PropId) -> Option<String> {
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
        "component App\n  state on = false\n  action flip\n    on = not on\n  view\n    column\n      button press=flip aria-pressed=on testId=\"flash\"\n        text \"Flashlight\"\n      button press=flip aria-pressed=\"mixed\" testId=\"some\"\n        text \"Some\"\n      button press=flip aria-pressed=true testId=\"lit\"\n        text \"Lit\"\n      button press=flip testId=\"plain\"\n        text \"Plain\"\n",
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
    let disabled = |r: &Runner<Source>, id: &str| {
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
    let modal = |r: &Runner<Source>, id: &str| {
        let node = r.kernel().node(view_of(r, id)).unwrap();
        node.props.bool(PropId::AccessibilityModal)
    };
    assert_eq!(modal(&r, "sheet"), Some(true));
    assert_eq!(modal(&r, "plain"), None);
    let close = view_of(&r, "close");
    r.dispatch(close, Event::Press).unwrap();
    assert_eq!(modal(&r, "sheet"), Some(false));
}

/// A form's states (onboarding F22) and a menu button's (spreadsheet F20),
/// by their ARIA names: `aria-invalid` and `aria-haspopup` take their words
/// or a bool, `aria-required` a bool, `aria-describedby` ids.
#[test]
fn form_states_and_haspopup_lower_by_their_aria_names() {
    let mut r = boot(
        "component App\n  state bad = false\n  action check\n    bad = true\n  view\n    column\n      input aria-invalid=bad aria-required=true aria-describedby=\"email-error\" testId=\"email\"\n      text \"Enter an email\" id=\"email-error\"\n      button press=check aria-haspopup=\"menu\" aria-expanded=false testId=\"menu\"\n        text \"File\"\n      button press=check aria-haspopup=bad aria-invalid=\"spelling\" testId=\"other\"\n        text \"Other\"\n",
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

/// HTML's `tabindex` (LLP 1088 D7.3) and ARIA's `aria-labelledby` (ledger2
/// Rough 3) on any element and on a module tag's box: `tabindex` is the
/// kernel's `tabIndex`, absent when unwritten, and may follow state; its
/// DOM-property spelling is refused naming the attribute.
/// A navigation link's `aria-current` (Depot): its ARIA word, or a bool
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

/// A sortable table's `aria-sort` (the agent framework benchmark's move
/// tables): one of its four words, following state; it takes no bool.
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
/// the ones Contract carries (Depot met `aria-current` with no list).
#[test]
fn an_unknown_aria_name_lists_the_carried_ones() {
    let refused = |attr: &str| {
        contract::compile(&format!(
            "component App\n  view\n    button {attr}=\"x\"\n      text \"a\"\n"
        ))
        .unwrap_err()
        .to_string()
    };
    let count = refused("aria-rowcount");
    assert!(
        count.contains("`aria-rowcount` is ARIA's, and Contract does not carry it yet; Contract carries aria-actions, aria-activedescendant, aria-atomic, aria-busy, aria-checked, "),
        "{count}"
    );
    assert!(
        count.contains("aria-current") && count.contains("aria-sort"),
        "{count}"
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
    let index = |r: &Runner<Source>, id: &str| {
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

/// LLP 1116 D8: ARIA's range values on a drawn bar (`role="progressbar"`),
/// numbers written as HTML writes them, a bound one following its state;
/// `aria-valuetext` is the words a reader speaks instead.
#[test]
fn aria_range_values_are_carried_as_htmls_numbers() {
    let mut r = boot(
        "component App\n  state done = 30\n  action more\n    done = done + 12.5\n  view\n    column\n      box role=\"progressbar\" aria-valuenow=done aria-valuemin=0 aria-valuemax=100 aria-valuetext=`${done} of 100` aria-label=\"Download\" testId=\"bar\" width=200 height=8\n      box role=\"slider\" aria-valuenow=\"7\" testId=\"knob\"\n      button press=more testId=\"more\"\n        text \"More\"\n",
    );
    let values = |r: &Runner<Source>, t: &str| {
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

/// euxy's Note row, a `button` holding its Listen pill (FRICTION 11): the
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
    boot(include_str!(
        "../../../../host/web-js/conformance/list-items.contract"
    ));
    boot("component App\n  state dynamic = \"future-role\"\n  view\n    column\n      box role=dynamic\n      box role=(dynamic == \"future-role\" ? \"status\" : \"alert\")\n      box role=\"future\tLIST\"\n");
    let error = contract::compile("component App\n  state done = false\n  view\n    box role=(done ? \"status\" : \"tabpanle\")\n")
        .unwrap_err().to_string();
    assert!(error.contains("did you mean `tabpanel`?"), "{error}");
    boot("component App\n  state on = false\n  view\n    box role=(on ? \"status\" : \"\")\n");
    for role in exact_kernel::ARIA_ROLES {
        boot(&format!("component App\n  view\n    box role=\"{role}\"\n"));
    }
}

#[test]
fn an_active_descendant_is_carried_on_any_element_and_follows_state() {
    let mut r = boot("component App\n  state active = \"option-a\"\n  action clear\n    active = \"\"\n  view\n    column\n      input role=\"combobox\" aria-activedescendant=active testId=\"field\"\n      box aria-activedescendant=\"option-b\" testId=\"box\"\n      button \"Clear\" press=clear testId=\"clear\"\n");
    let id = PropId::AccessibilityActiveDescendant;
    assert_eq!(prop(&r, "field", id).as_deref(), Some("option-a"));
    assert_eq!(prop(&r, "box", id).as_deref(), Some("option-b"));
    let clear = view_of(&r, "clear");
    r.dispatch(clear, Event::Press).unwrap();
    assert_eq!(prop(&r, "field", id).as_deref(), Some(""));
}

#[test]
fn custom_action_ids_name_other_press_targets() {
    let missing = "component App\n  state n = 0\n  action reset\n    n = 0\n  view\n    column aria-actions=\"missing\"\n      button \"Reset\" id=`row-${n}` press=reset\n";
    assert!(contract::compile(missing)
        .unwrap_err()
        .to_string()
        .contains("lower-aria-action-target"));
    boot("component App\n  view\n    column aria-actions=\"child\"\n      Child()\ncomponent Child\n  view\n    link id=\"child\" href=\"/child\"\n      text \"Child\"\n");
    for (id, reason) in [
        ("owner", "itself"),
        ("caption", "no press"),
        ("missing", "no element"),
    ] {
        let src = format!("component App\n  state n = 0\n  action reset\n    n = 0\n  view\n    column id=\"owner\" aria-actions=\"reset {id}\"\n      text \"Quantity\" id=\"caption\"\n      button \"Reset\" press=reset id=\"reset\"\n");
        let error = contract::compile(&src).unwrap_err().to_string();
        assert!(
            error.matches("lower-aria-action-target").count() == 1 && error.contains(reason),
            "{error}"
        );
    }
}

#[test]
fn repeated_custom_action_refusals_leave_room_for_later_targets() {
    let app = crate::diagnostics::App::new("repeated-action-target");
    app.write(
        "part.contract",
        "component Part\n  view\n    box aria-actions=\"first\"\n",
    );
    app.write(
        "app.contract",
        &format!(
            "use Part from \"./part.contract\"\ncomponent App\n  view\n    column\n{}      box aria-actions=\"second\"\n",
            "      Part()\n".repeat(23)
        ),
    );
    let output = app.run(&["app.contract", "--json", "--errors-only"]);
    let errors = crate::diagnostics::diagnostics(&output, 1);
    let messages: Vec<_> = errors
        .iter()
        .map(|error| error["message"].as_str().unwrap())
        .collect();
    assert_eq!(
        messages,
        [
            "`aria-actions` id `first` names no element in this view with that literal id",
            "`aria-actions` id `second` names no element in this view with that literal id",
        ]
    );
}

#[test]
fn repeated_uses_report_the_same_refusals_at_their_authored_files() {
    let app = crate::diagnostics::App::new("repeated-part-refusals");
    let left = app
        .write(
            "left.contract",
            "component Left\n  view\n    box widht=100\n",
        )
        .canonicalize()
        .unwrap();
    let right = app
        .write(
            "right.contract",
            "component Right\n  view\n    box widht=100\n",
        )
        .canonicalize()
        .unwrap();
    let mut baseline = None;
    for uses in [1, 2, 40] {
        let root = app.write(
            "app.contract",
            &format!(
                "use Left from \"./left.contract\"\nuse Right from \"./right.contract\"\ncomponent App\n  view\n    column\n{}      Right()\n",
                "      Left()\n".repeat(uses)
            ),
        );
        let Err(errors) = contract::compile_path_all(&root, false) else {
            panic!("the copied components have unknown attributes");
        };
        let places: Vec<_> = errors
            .iter()
            .map(|error| (error.id.as_str(), error.file.as_deref()))
            .collect();
        assert_eq!(
            places,
            [
                ("lower-unknown-attr", Some(left.as_path())),
                ("lower-unknown-attr", Some(right.as_path())),
            ],
            "{uses} uses: {errors:?}",
        );
        if let Some(baseline) = &baseline {
            assert_eq!(baseline, &errors, "{uses} uses");
        } else {
            baseline = Some(errors);
        }
    }
}

#[test]
fn repeated_component_warnings_report_once_and_omit_none() {
    let app = crate::diagnostics::App::new("repeated-component-warnings");
    app.write(
        "screen.contract",
        "component Screen\n  view\n    column navigationKey=\"home\"\n      header\n        text \"Title\" role=\"heading\"\n      text \"Title\" role=\"heading\"\n",
    );
    let root = app.write(
        "app.contract",
        &format!(
            "use Screen from \"./screen.contract\"\ncomponent App\n  view\n    column navigationKey=\"root\"\n{}",
            "      Screen()\n".repeat(25)
        ),
    );
    let advised = contract::compile_path_advised(
        &root,
        false,
        contract_lower::Profile::Web,
        contract_lower::MAX_WARNINGS,
    );
    assert!(advised.compiled.0.is_ok(), "{:?}", advised.compiled.0.err());
    assert_eq!(advised.omitted, 0, "{:?}", advised.compiled.1);
    let titles: Vec<_> = advised
        .compiled
        .1
        .iter()
        .filter(|warning| warning.id == "lower-title-twice")
        .collect();
    assert_eq!(titles.len(), 1, "{:?}", advised.compiled.1);
}

#[test]
fn template_hole_repairs_name_authored_holes_for_every_diagnostic_at_one_span() {
    let app = crate::diagnostics::App::new("template-hole-repairs");
    let ids: String = (0..19)
        .map(|i| format!("a{i}"))
        .collect::<Vec<_>>()
        .join(" ");
    let capped = app.write(
        "capped.contract",
        &format!(
            "component App\n  state amount = 10\n  view\n    column\n      button \"x\" aria-actions=\"{ids}\"\n      Box(size=`${{amount}}`)\ncomponent Box\n  props\n    size: string\n  view\n    view width=size height=size\n"
        ),
    );
    let Err(errors) = contract::compile_path_all(&capped, false) else {
        panic!("expected template hole and aria-actions refusals");
    };
    assert_eq!(errors.len(), contract::MAX_DIAGNOSTICS, "{errors:?}");
    let last = &errors[contract::MAX_DIAGNOSTICS - 1];
    assert_eq!(last.id, "lower-attr-value");
    assert_eq!(
        last.message,
        "write `width=(amount)`, or give it a unit: `${amount}px`"
    );

    let both = app.write(
        "both.contract",
        "component App\n  state amount = 10\n  view\n    Box(size=`${amount}`)\ncomponent Box\n  props\n    size: string\n  view\n    view width=size height=size\n",
    );
    let Err(errors) = contract::compile_path_all(&both, false) else {
        panic!("expected both width and height template hole refusals");
    };
    let messages: Vec<_> = errors.iter().map(|e| e.message.as_str()).collect();
    assert_eq!(
        messages,
        [
            "write `width=(amount)`, or give it a unit: `${amount}px`",
            "write `height=(amount)`, or give it a unit: `${amount}px`",
        ]
    );
}

#[test]
fn refusal_and_warning_limits_deduplicate_by_displayed_param_names() {
    let app = crate::diagnostics::App::new("displayed-param-dedup");
    let token = contract_lower::params::token_name("part.contract#App", "radius");
    let tail: String = (0..19)
        .map(|i| format!("z{i}"))
        .collect::<Vec<_>>()
        .join(" ");
    let part = app.write(
        "part.contract",
        &format!(
            "component App\n  params\n    radius: length = \"8px\"\n  view\n    column border-radius=\"param.radius\"\n      button \"x\" aria-actions=\"x-{token} x-part.contract#App.radius {tail}\"\n"
        ),
    );
    let Err(errors) = contract::compile_path_all(&part, false) else {
        panic!("expected aria-actions refusals");
    };
    assert_eq!(errors.len(), contract::MAX_DIAGNOSTICS, "{errors:?}");
    assert_eq!(
        errors[0].message,
        "`aria-actions` id `x-part.contract#App.radius` names no element in this view with that literal id"
    );
    assert_eq!(
        errors[contract::MAX_DIAGNOSTICS - 1].message,
        "`aria-actions` id `z18` names no element in this view with that literal id"
    );

    let warns = app.write(
        "warn.contract",
        &format!(
            "component App\n  params\n    radius: length = \"8px\"\n  view\n    column navigationKey=\"root\" border-radius=\"param.radius\"\n      Screen(title=\"x-{}\")\n      Screen(title=\"x-warn.contract#App.radius\")\n{}component Screen\n  props\n    title: string\n  view\n    column navigationKey=\"home\"\n      header\n        text title role=\"heading\"\n      text title role=\"heading\"\n",
            contract_lower::params::token_name("warn.contract#App", "radius"),
            (0..19)
                .map(|i| format!("      Screen(title=\"z{i}\")\n"))
                .collect::<String>()
        ),
    );
    let advised = contract::compile_path_advised(
        &warns,
        false,
        contract_lower::Profile::Web,
        contract_lower::MAX_WARNINGS,
    );
    assert!(advised.compiled.0.is_ok(), "{:?}", advised.compiled.0.err());
    assert_eq!(advised.omitted, 0, "{:?}", advised.compiled.1);
    let titles: Vec<_> = advised
        .compiled
        .1
        .iter()
        .filter(|w| w.id == "lower-title-twice")
        .collect();
    assert_eq!(titles.len(), contract_lower::MAX_WARNINGS, "{titles:?}");
    assert!(
        titles[0].message.contains("\"x-warn.contract#App.radius\""),
        "{}",
        titles[0].message
    );
    assert!(
        titles[contract_lower::MAX_WARNINGS - 1]
            .message
            .contains("\"z18\""),
        "{}",
        titles[contract_lower::MAX_WARNINGS - 1].message
    );
}

#[test]
fn call_site_exact_accept_still_silences_forwarded_launch_identity_warning() {
    let app = crate::diagnostics::App::new("accept-forwarded-launch");
    let root = app.write(
        "app.contract",
        "shape Time\n  epochAtZero: number\nshape Library\n  ready: bool\ncomponent App\n  resource time = exactTime() as shape Time\n  state itemId = 1\n  view\n    column\n      // exact-accept lower-resource-launch-identity\n      Part(stamp=time.epochAtZero)\n      Part(stamp=itemId)\ncomponent Part\n  props\n    stamp: number\n  resource lib = loadLibrary(stamp) as shape Library\n  view\n    text \"ok\"\n",
    );
    let advised = contract::compile_path_advised(
        &root,
        false,
        contract_lower::Profile::Web,
        contract_lower::MAX_WARNINGS,
    );
    assert!(advised.compiled.0.is_ok(), "{:?}", advised.compiled.0.err());
    let launch: Vec<_> = advised
        .compiled
        .1
        .iter()
        .filter(|w| w.id == "lower-resource-launch-identity")
        .collect();
    assert!(launch.is_empty(), "{launch:?}");
}

#[test]
fn repeated_component_launch_identity_warnings_deduplicate_with_authored_names() {
    let app = crate::diagnostics::App::new("repeated-launch-identity");
    let uses = "      Part()\n".repeat(23);
    let root = app.write(
        "app.contract",
        &format!(
            "shape Time\n  epochAtZero: number\nshape Library\n  ready: bool\ncomponent App\n  view\n    column\n{uses}component Part\n  state count = 0\n  resource time = exactTime() as shape Time\n  resource lib = loadLibrary(count, time.epochAtZero) as shape Library\n  view\n    text \"ok\"\n"
        ),
    );
    let advised = contract::compile_path_advised(
        &root,
        false,
        contract_lower::Profile::Web,
        contract_lower::MAX_WARNINGS,
    );
    assert!(advised.compiled.0.is_ok(), "{:?}", advised.compiled.0.err());
    assert_eq!(advised.omitted, 0, "{:?}", advised.compiled.1);
    let launch: Vec<_> = advised
        .compiled
        .1
        .iter()
        .filter(|w| w.id == "lower-resource-launch-identity")
        .collect();
    assert_eq!(launch.len(), 1, "{launch:?}");
    let message = &launch[0].message;
    assert!(
        message
            .starts_with("`lib`'s kept answer is never shown at launch because `time.epochAtZero`")
            && message.contains("(`resource lib = loadLibrary(count) with time.epochAtZero`)")
            && !message.contains('#'),
        "{message}"
    );

    let accepted = app.write(
        "accepted.contract",
        &format!(
            "shape Time\n  epochAtZero: number\nshape Library\n  ready: bool\ncomponent App\n  view\n    column\n{uses}component Part\n  resource time = exactTime() as shape Time\n  // exact-accept lower-resource-launch-identity\n  resource lib = loadLibrary(time.epochAtZero) as shape Library\n  view\n    text \"ok\"\n"
        ),
    );
    let advised = contract::compile_path_advised(
        &accepted,
        false,
        contract_lower::Profile::Web,
        contract_lower::MAX_WARNINGS,
    );
    assert!(advised.compiled.0.is_ok(), "{:?}", advised.compiled.0.err());
    let launch: Vec<_> = advised
        .compiled
        .1
        .iter()
        .filter(|w| w.id == "lower-resource-launch-identity")
        .collect();
    assert!(launch.is_empty(), "{launch:?}");
}

#[test]
fn undeclared_data_words_lead_and_stay_outside_the_distinct_cap() {
    let app = crate::diagnostics::App::new("undeclared-data-cap");
    let words: String = (0..21)
        .map(|i| format!("data-w{i}=\"1\""))
        .collect::<Vec<_>>()
        .join(" ");
    app.write(
        "app.contract",
        &format!(
            "component App\n  view\n    column\n      box {words}\n{}      box aria-actions=\"second\"\ncomponent Part\n  view\n    box aria-actions=\"first\"\n",
            "      Part()\n".repeat(23)
        ),
    );
    let output = app.run(&["app.contract", "--json", "--errors-only"]);
    let errors = crate::diagnostics::diagnostics(&output, 1);
    assert_eq!(errors.len(), 23, "{errors:?}");
    assert!(
        errors[..21]
            .iter()
            .all(|e| e["id"].as_str() == Some("bake-undeclared-data")),
        "{errors:?}"
    );
    assert_eq!(errors[21]["id"].as_str(), Some("lower-aria-action-target"));
    assert!(
        errors[21]["message"].as_str().unwrap().contains("`first`"),
        "{:?}",
        errors[21]
    );
    assert_eq!(errors[22]["id"].as_str(), Some("lower-aria-action-target"));
    assert!(
        errors[22]["message"].as_str().unwrap().contains("`second`"),
        "{:?}",
        errors[22]
    );

    let text = app.run(&["app.contract", "--errors-only"]);
    assert_eq!(text.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&text.stderr);
    assert_eq!(
        stderr.matches("[bake-undeclared-data]").count(),
        21,
        "{stderr}"
    );
    assert_eq!(
        stderr.matches("[lower-aria-action-target]").count(),
        2,
        "{stderr}"
    );

    let many_ids: String = (0..25)
        .map(|i| format!("a{i}"))
        .collect::<Vec<_>>()
        .join(" ");
    app.write(
        "capped.contract",
        &format!(
            "component App\n  view\n    column\n      box {words}\n      box aria-actions=\"{many_ids}\"\n"
        ),
    );
    let capped = app.run(&["capped.contract", "--json", "--errors-only"]);
    let errors = crate::diagnostics::diagnostics(&capped, 1);
    assert_eq!(errors.len(), 21 + contract::MAX_DIAGNOSTICS, "{errors:?}");
    assert!(
        errors[..21]
            .iter()
            .all(|e| e["id"].as_str() == Some("bake-undeclared-data")),
        "{errors:?}"
    );
    assert!(
        errors[21..]
            .iter()
            .all(|e| e["id"].as_str() == Some("lower-aria-action-target")),
        "{errors:?}"
    );
}

#[test]
fn repeated_aria_actions_against_conditional_targets_stay_exact() {
    let app = crate::diagnostics::App::new("conditional-repeated-aria");
    let styles: String = (0..20)
        .map(|i| format!("style s{i}\n  testId=\"x{i}\"\n"))
        .collect();
    let targets = "      if on\n        text \"a\" id=\"x\"\n".repeat(40);
    let refs = vec!["x"; 200].join(" ");
    let with_styles = app.write(
        "styled.contract",
        &format!(
            "{styles}component App\n  state on = true\n  view\n    column\n{targets}      box aria-actions=\"{refs}\"\n"
        ),
    );
    let Err(errors) = contract::compile_path_all(&with_styles, false) else {
        panic!("expected style refusals");
    };
    assert_eq!(errors.len(), contract::MAX_DIAGNOSTICS, "{errors:?}");
    assert!(
        errors.iter().all(|e| e.id == "lower-style-attr"),
        "{errors:?}"
    );

    let unstyled = app.write(
        "unstyled.contract",
        &format!(
            "component App\n  state on = true\n  view\n    column\n{targets}      box aria-actions=\"{refs} y\"\n"
        ),
    );
    let Err(errors) = contract::compile_path_all(&unstyled, false) else {
        panic!("expected aria-actions refusals");
    };
    assert_eq!(
        errors
            .iter()
            .map(|e| (e.id.as_str(), e.message.as_str()))
            .collect::<Vec<_>>(),
        [
            (
                "lower-aria-action-target",
                "`aria-actions` id `x` names an element with no press",
            ),
            (
                "lower-aria-action-target",
                "`aria-actions` id `y` names no element in this view with that literal id",
            ),
        ]
    );
}

#[test]
fn many_distinct_style_refusals_cap_at_twenty_in_order() {
    let app = crate::diagnostics::App::new("many-style-refusals");
    let styles: String = (0..500)
        .map(|i| format!("style s{i}\n  testId=\"x{i}\"\n"))
        .collect();
    let root = app.write(
        "app.contract",
        &format!(
            "{styles}component App\n  view\n    column\n      button \"x\" aria-actions=\"missing\"\n      box transformDragBounds=\"contain\"\n"
        ),
    );
    let Err(errors) = contract::compile_path_all(&root, false) else {
        panic!("expected style refusals");
    };
    assert_eq!(errors.len(), contract::MAX_DIAGNOSTICS, "{errors:?}");
    for (i, error) in errors.iter().enumerate() {
        assert_eq!(error.id, "lower-style-attr", "{error:?}");
        assert!(
            error.message.contains(&format!("`style s{i}`")),
            "{i}: {}",
            error.message
        );
    }
}

#[test]
fn provisional_style_refusals_superseded_by_swipe_do_not_hide_view_checks() {
    let app = crate::diagnostics::App::new("swipe-supersede-view-checks");
    let styles: String = (0..20)
        .map(|i| format!("style S{i}\n  swipe-flick=\"left\"\n"))
        .collect();
    let boxes: String = (0..20).map(|i| format!("      box class=S{i}\n")).collect();
    let root = app.write(
        "app.contract",
        &format!("{styles}component App\n  view\n    column\n{boxes}      box aria-actions=\"missing\"\n"),
    );
    let Err(errors) = contract::compile_path_all(&root, false) else {
        panic!("expected aria-actions and swipe-flick refusals");
    };
    assert_eq!(errors.len(), contract::MAX_DIAGNOSTICS, "{errors:?}");
    assert_eq!(errors[0].id, "lower-aria-action-target", "{errors:?}");
    assert!(
        errors[0].message.contains("`missing`"),
        "{}",
        errors[0].message
    );
    assert!(
        errors[1..].iter().all(|e| e.id == "lower-swipe-direction"),
        "{errors:?}"
    );

    let repeated = app.write(
        "repeated.contract",
        &format!(
            "{styles}component App\n  view\n    column\n{boxes}{}      box aria-actions=\"second\"\n      box transformDragBounds=\"0px 100px\"\ncomponent Part\n  view\n    box aria-actions=\"first\"\n",
            "      Part()\n".repeat(23)
        ),
    );
    let Err(errors) = contract::compile_path_all(&repeated, false) else {
        panic!("expected view checks and swipe-flick refusals");
    };
    assert_eq!(errors.len(), contract::MAX_DIAGNOSTICS, "{errors:?}");
    assert_eq!(errors[0].id, "lower-aria-action-target", "{errors:?}");
    assert!(
        errors[0].message.contains("`first`"),
        "{}",
        errors[0].message
    );
    assert_eq!(errors[1].id, "lower-aria-action-target", "{errors:?}");
    assert!(
        errors[1].message.contains("`second`"),
        "{}",
        errors[1].message
    );
    assert_eq!(errors[2].id, "lower-attr-value", "{errors:?}");
    assert!(
        errors[2].message.contains("`transformDragBounds`"),
        "{}",
        errors[2].message
    );
    assert!(
        errors[3..].iter().all(|e| e.id == "lower-swipe-direction"),
        "{errors:?}"
    );
}

#[test]
fn custom_action_targets_resolve_on_the_owners_conditional_arm() {
    let src = r#"component App
  state on = true
  action reset
    on = false
  view
    column
      if on
        column aria-actions="reset"
          button "Reset" id="reset" press=reset
      else
        text "Done" id="reset"
"#;
    boot(src);
    boot(&src.replace("    column\n", "    column aria-actions=\"reset\"\n"));
    boot(&src.replace(
        "      else\n        text \"Done\" id=\"reset\"",
        "          text \"Done\" id=\"reset\"",
    ));
    for target in [
        "button \"Docs\" id=\"reset\" href=\"/docs\"",
        "text\n        text \"Docs\" id=\"reset\" href=\"/docs\"",
    ] {
        boot(&format!(
            "component App\n  view\n    column aria-actions=\"reset\"\n      {target}\n"
        ));
    }
    let other_arm = src
        .replace("button \"Reset\" id=\"reset\" press=reset", "text \"Done\"")
        .replace(
            "text \"Done\" id=\"reset\"",
            "button \"Reset\" id=\"reset\" press=reset",
        );
    assert!(contract::compile(&other_arm)
        .unwrap_err()
        .to_string()
        .contains("names no element"));
}

/// Issue #2780 (landing 1): literal `""` is accepted for string-valued ARIA
/// token attributes that omit empty on the web, while non-empty invalid words
/// and deferred `aria-invalid=""` remain refused with `lower-attr-value`.
#[test]
fn empty_literal_is_accepted_on_omitted_aria_token_attributes() {
    let r = boot(
        r#"component App
  view
    column
      link href="/" aria-current="" testId="link"
        text "Home"
      button "Toggle" aria-pressed="" aria-haspopup="" testId="btn"
      text "Status" aria-live="" testId="live"
      text "Col" role="columnheader" aria-sort="" testId="sort"
"#,
    );
    assert_eq!(
        prop(&r, "link", PropId::AccessibilityCurrent).as_deref(),
        Some("")
    );
    assert_eq!(
        prop(&r, "btn", PropId::AccessibilityPressed).as_deref(),
        Some("")
    );
    assert_eq!(
        prop(&r, "btn", PropId::AccessibilityHasPopup).as_deref(),
        Some("")
    );
    assert_eq!(
        prop(&r, "live", PropId::AccessibilityLive).as_deref(),
        Some("")
    );
    assert_eq!(
        prop(&r, "sort", PropId::AccessibilitySort).as_deref(),
        Some("")
    );

    for (attr, value) in [
        ("aria-current", "\"here\""),
        ("aria-live", "\"loud\""),
        ("aria-sort", "\"up\""),
        ("aria-pressed", "\"yes\""),
        ("aria-haspopup", "\"popup\""),
        ("aria-invalid", "\"\""),
        ("aria-invalid", "\"wrong\""),
    ] {
        let e = contract::compile(&format!(
            "component App\n  view\n    button \"X\" {attr}={value}\n"
        ))
        .unwrap_err()
        .to_string();
        assert!(e.contains("lower-attr-value"), "{attr}={value}: {e}");
    }
}
