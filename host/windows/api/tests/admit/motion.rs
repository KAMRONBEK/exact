//! Transforms, transitions and keyframes that a window shows (LLP 1271.005 D5).
use super::{admit, plan, refused, view, App, Runner};

#[test]
fn motion_brings_the_player_that_none_does_not_need() {
    let runner = |body: &str| admit(&view(body), &App::default()).unwrap();
    for body in [
        "column -exact-animation-start-time=500",
        r#"column animation="none" -exact-animation-start-time=500"#,
        "column transition=\"none\"",
        "button \"a\" transition=\"none\"",
    ] {
        assert_eq!(runner(body), Runner::Plain, "{body}");
    }
    for body in [
        "column transition=\"opacity 1s\"",
        "button \"a\" transition=\"transform 200ms ease, background-color 1s\"",
    ] {
        assert_eq!(runner(body), Runner::Standard, "{body}");
    }
    let page = plan(
        r#"keyframes blink:
  to opacity=0
component App:
  state on = true
  action end:
    on = false
  action start:
    motion("a", then=end)
  view:
    column id="a" transition=(on ? "none" : "opacity 1s") animation=(on ? "none" : "blink 1s"):
      button "a" press=start
"#,
    );
    for uniform in [false, true] {
        let app = App {
            uniform,
            ..App::default()
        };
        assert_eq!(admit(&page, &app).unwrap(), Runner::Standard);
    }
}

#[test]
fn a_state_scales_a_box() {
    let page = |inside: &str| {
        plan(&format!(
            r#"component App:
  action go:
    focus("a")
  view:
    column:
      :hover:
        scale=1.1
      button "a" id="a" press=go appearance="none" transition="scale 1s, opacity 1s":
        :active:
          background-color="gray"
          opacity=0.5
          scale=0.9
      {inside}
"#
        ))
    };
    let uniform = App {
        uniform: true,
        ..App::default()
    };
    let shown = page("text \"b\"");
    assert_eq!(admit(&shown, &uniform).unwrap(), Runner::Standard);
    // The default renderer draws the opacity and the scale.
    let refused = admit(&shown, &App::default()).unwrap_err();
    assert_eq!(refused.len(), 1);
    assert!(refused[0]
        .message
        .contains("`background-color` in `:active`"));
    let pressed =
        "button \"b\" press=go:\n        :active:\n          scale=0.9\n        scroll height=40";
    for app in [uniform, App::default()] {
        let around = admit(&page(pressed), &app).unwrap_err();
        assert!(
            around.iter().any(|e| e.message.contains("a `scroll`")),
            "{around:?}"
        );
    }
}

/// The plain program has no motion engine, so it would show the button unchanged.
#[test]
fn a_pressed_look_needs_the_standard_program() {
    let page = |style: &str| {
        plan(&format!(
            "component App:\n  action go:\n    focus(\"b\")\n  view:\n    button \"b\" id=\"b\" press=go:\n      :active:\n        {style}\n"
        ))
    };
    for style in ["opacity=0.5", "opacity=(1 > 0 ? 0.5 : 1)", "scale=0.5"] {
        let runner = admit(&page(style), &App::default()).unwrap();
        assert_eq!(runner, Runner::Standard, "{style}");
    }
}

#[test]
fn a_motion_that_a_window_does_not_play_names_what_it_does() {
    let moving = |rule: &str, element: &str| {
        refused(&plan(&format!(
            "keyframes k:\n  to {rule}\ncomponent App:\n  state on = true\n  state wide = 9\n  action go:\n    wide = 10\n  view:\n    column:\n      button \"a\" press=go\n      {element}\n"
        )))
    };
    let row = r#"row animation="k 1s""#;
    for (rule, element, why) in [
        ("color=\"red\"", row, "no keyframes of `color`"),
        (
            "opacity=0",
            r#"text "a" color=(on ? "red" : "blue") transition="color 1s""#,
            "no transition of `color`",
        ),
        (
            "opacity=0",
            r#"row transition=`opacity ${wide}s`"#,
            "a fixed `transition`",
        ),
        (
            "opacity=0",
            r#"input aria-label="a" transition="opacity 1s""#,
            "on a box around the field",
        ),
        (
            "opacity=0",
            r#"input aria-label="a" animation="k 1s""#,
            "on a box around the field",
        ),
        (
            "scale=2",
            "row animation=\"k 1s\":\n        input aria-label=\"a\"",
            "the `animation` that changes them",
        ),
        (
            "transform=\"skewX(5deg)\"",
            "text:\n        text \"Link\" animation=\"k 1s\"",
            "the box around the paragraph",
        ),
        (
            "opacity=0",
            r#"iframe src="https://example.com/" aria-label="a" animation="k 1s""#,
            "no keyframes of `opacity` on an `iframe`",
        ),
    ] {
        let found = moving(rule, element);
        assert!(found.contains(why), "{element}: {found}");
    }
    for (rule, element) in [
        (
            "opacity=0",
            "row animation=\"k 1s\":\n        input aria-label=\"a\"",
        ),
        ("transform=\"skewX(5deg)\" background-color=\"red\"", row),
        // `all` starts only what changes here.
        (
            "opacity=0",
            r#"row opacity=(on ? 1 : 0) transition="all 1s""#,
        ),
    ] {
        assert_eq!(moving(rule, element), "", "{element}");
    }
}

#[test]
fn a_dialog_moves_only_a_card_of_its_own() {
    let dialog = |style: &str| {
        refused(&plan(&format!(
            "keyframes k:\n  from opacity=0 background-color=\"red\"\nstyle Card:\n  background-color=\"Canvas\"\ncomponent App:\n  state on = true\n  action go:\n    on = !on\n  view:\n    column:\n      button \"a\" press=go\n      dialog id=\"d\" {style}:\n        text \"a\"\n"
        )))
    };
    for style in [
        r#"opacity=(on ? 1 : 0) transition="opacity 1s""#,
        r#"animation="k 1s""#,
        r#"animation="k 1s" background-color="transparent""#,
        r#"animation=(on ? "none" : "k 1s") background-color=(on ? "red" : "transparent")"#,
    ] {
        let why = dialog(style);
        assert!(why.contains("the card of a `dialog`"), "{style}: {why}");
    }
    for style in [
        r#"opacity=(on ? 1 : 0) transition="opacity 1s" background-color="red""#,
        r#"animation="k 1s" class=Card"#,
        r##"transition="background-color 1s" background-color=(on ? "red" : "#0000ff80")"##,
        r#"opacity=0.5 transition="none" animation="none""#,
    ] {
        assert_eq!(dialog(style), "", "{style}");
    }
}

#[test]
fn a_choice_with_no_animation_first_still_moves_its_box() {
    for style in [
        "animation=(on ? none : some(\"grow 1s\"))",
        "style=(on ? Plain : Calm)",
    ] {
        let page = plan(&format!(
            r#"keyframes grow:
  to scale=2
style Plain:
  opacity=1
style Calm:
  when env.reducedMotion:
    animation="grow 1s"
component App:
  state on = true
  action go:
    on = false
  view:
    column:
      button "a" press=go
      row {style}:
        input aria-label="a"
"#
        ));
        let why = refused(&page);
        assert!(
            why.contains("the `animation` that changes them"),
            "{style}: {why}"
        );
    }
}

#[test]
fn a_scaled_box_holds_only_what_the_page_draws_itself() {
    let scaled = view("row scale=\"2 1\"");
    assert_eq!(admit(&scaled, &App::default()).unwrap(), Runner::Standard);
    let inside = |body: &str| refused(&view(&format!("row scale=2:\n        {body}")));
    for body in [
        "text \"a\"",
        "button \"a\"",
        "input type=\"checkbox\" aria-label=\"a\"",
        "column position=\"absolute\" top=4",
        "dialog id=\"d\":\n          input aria-label=\"a\"",
    ] {
        assert_eq!(inside(body), "", "{body}");
    }
    for body in [
        "input aria-label=\"a\"",
        "input type=\"range\" aria-label=\"a\" min=0 max=9 value=1",
        "column:\n          scroll height=20:\n            text \"a\"",
        "iframe src=\"https://example.com/\" title=\"a\"",
        "column position=\"sticky\" top=0",
        "column position=\"fixed\" top=0",
        "dialog id=\"d\" scale=2:\n          text \"a\"",
    ] {
        assert!(inside(body).contains("does not scale"), "{body}");
    }
    let own = refused(&view("scroll height=20 scale=2:\n        text \"a\""));
    assert!(own.contains("does not scale"), "{own}");
}

#[test]
fn a_dialog_shields_only_the_call_inside_it() {
    let dialog = "dialog id=\"d\":\n        Field()";
    let row = "row scale=2:\n        Field()";
    for (a, b) in [(dialog, row), (row, dialog)] {
        let page = plan(&format!(
            r#"component App:
  view:
    column:
      {a}
      {b}
component Field():
  view:
    column:
      input aria-label="Name"
"#
        ));
        assert_eq!(page.component_uses.len(), 2);
        assert!(refused(&page).contains("does not scale"), "{a} then {b}");
    }
}

#[test]
fn resting_transforms_use_the_painted_layer() {
    for body in [
        r#"box width=200 height=80 background-color="red" transform="skewX(-3deg) scaleY(1.06)" transform-origin="50% 0""#,
        r#"text "Photo" rotate=5"#,
        r#"box translate="50% 2px""#,
    ] {
        assert_eq!(
            admit(&view(body), &App::default()).unwrap(),
            Runner::Standard
        );
    }
    for (style, child, name) in [
        ("rotate=5", r#"input aria-label="Name""#, "text field"),
        (
            r#"translate="5px""#,
            r#"iframe src="https://example.com/" title="a""#,
            "iframe",
        ),
        (
            r#"transform="skewX(5deg)""#,
            "scroll height=20:\n          text \"a\"",
            "scroll",
        ),
    ] {
        let why = refused(&view(&format!("row {style}:\n        {child}")));
        assert!(why.contains(name) && why.contains("Move"), "{why}");
    }
}

#[test]
fn a_computed_translation_cannot_hide_a_depth() {
    let check = |value: &str| {
        let page = plan(&format!(
            r#"component App:
  state shift = "0px"
  state z = 3
  action moveBox:
    shift = "1px 2px 3px"
  view:
    button "Move" translate={value} press=moveBox
"#
        ));
        refused(&page)
    };
    assert_eq!(check(r#"(z == 3 ? "12px 0" : "0 0")"#), "");
    let reasons = ["shift", "`0px 0px ${z}px`"].map(check);
    assert!(
        reasons.iter().all(|why| why.contains("third length")),
        "{reasons:?}"
    );
}

#[test]
fn a_saved_percentage_translation_also_moves_its_children() {
    use exact_core_plan::BindingKey;
    use exact_schema::StyleId;
    let mut page = plan(
        "component App:\n  view:\n    box translate=\"50%\":\n      input aria-label=\"Name\"\n",
    );
    let percent = page
        .bindings
        .iter()
        .position(|b| b.is_style(StyleId::TranslatePercent))
        .unwrap();
    let bindings = &mut page.nodes.to_mut()[0].bindings;
    bindings.start = percent as u32;
    bindings.len = 1;
    let why = refused(&page);
    assert!(why.contains("text field"), "{why}");
}

#[test]
fn windows_explains_unreadable_transform_values_at_the_binding() {
    let check = |style| {
        let page = plan(&format!(
            r#"component App:
  state angle = "x 45deg"
  state point = "50% 0"
  state degrees = 45
  view:
    box {style}
"#
        ));
        admit(&page, &App::default()).err().unwrap_or_default()
    };
    assert!(check("rotate=degrees").is_empty());
    let failures = [
        ("rotate=angle", "5deg"),
        ("rotate=`x ${degrees}deg`", "5deg"),
        ("transform-origin=point", "50% 0"),
    ]
    .map(|(style, fix)| (check(style), fix));
    assert!(
        failures.iter().all(
            |(errors, fix)| errors.iter().any(|e| e.message.contains(fix)
                && matches!(
                    e.sites.as_slice(),
                    [exact_core_plan::AdmissionSite::NodeBinding(..)]
                ))
        ),
        "{failures:?}"
    );
}

#[test]
fn move_a_dialog_transform_inside() {
    let why = refused(&view("dialog id=\"d\" rotate=5:\n        text \"a\""));
    assert!(why.contains("inside the `dialog`"), "{why}");
}

#[test]
fn a_paragraph_moves_as_a_whole() {
    for style in ["rotate=45", "scale=2", r#"translate="4px""#] {
        let why = refused(&view(&format!("text:\n        text \"Link\" {style}")));
        assert!(why.contains("box around the paragraph"), "{style}: {why}");
    }
}

#[test]
fn every_origin_in_a_saved_choice_must_parse() {
    let mut p=plan("component App:\n  state on = true\n  view:\n    box rotate=30 transform-origin=(on ? \"50% 0\" : \"10% 0\")\n");
    assert_eq!(refused(&p), "");
    let i = p.strings.iter().position(|s| s == "10% 0").unwrap();
    p.strings.set(i, "0 0 5px");
    assert!(refused(&p).contains("transform-origin"));
}

#[test]
fn a_rule_for_less_motion_brings_the_program_that_hears_it() {
    let page = |rule: &str| {
        plan(&format!(
            "style Calm:\n  opacity=1\n{rule}component App:\n  view:\n    column class=Calm:\n      text \"a\"\n"
        ))
    };
    let runner = |rule: &str| admit(&page(rule), &App::default()).unwrap();
    assert_eq!(runner(""), Runner::Plain);
    assert_eq!(
        runner("  when env.reducedMotion:\n    opacity=0.5\n"),
        Runner::Standard
    );
}

#[test]
fn visibility_requires_a_painted_subtree() {
    for (inside, repair) in [
        ("input aria-label=\"Name\"", "outside"),
        ("button \"Stay\" visibility=\"visible\"", "unset"),
        ("button \"Wait\" transition=\"visibility 1s\"", "unset"),
        ("box position=\"fixed\" width=20 height=20", "beside"),
        ("text \"Tip\" id=\"tip\" popover=\"hint\"", "popovers"),
        (
            "dialog id=\"ask\" aria-label=\"Ask\":\n        text \"Sure?\"",
            "dialogs",
        ),
        (
            "iframe src=\"https://example.com\" title=\"Page\" width=20 height=20",
            "native views",
        ),
    ] {
        let page = plan(&format!("component App:\n  state open = true\n  view:\n    column visibility=(open ? \"visible\" : \"hidden\"):\n      {inside}\n"));
        let why = refused(&page);
        assert!(why.contains("visibility") && why.contains(repair), "{why}");
    }
}

#[test]
fn visibility_belongs_to_a_whole_paragraph() {
    let page = |body: &str| {
        plan(&format!(
            "component App:\n  state open = true\n  view:\n    {body}\n"
        ))
    };
    let hidden = "visibility=(open ? \"visible\" : \"hidden\")";
    let whole = page(&format!("text \"Saved\" {hidden}"));
    for uniform in [false, true] {
        let app = App {
            uniform,
            ..App::default()
        };
        assert_eq!(admit(&whole, &app).unwrap(), Runner::Standard);
    }

    let run = page(&format!("text \"Saved\":\n      text \"now\" {hidden}"));
    let why = refused(&run);
    assert!(why.contains("put it under an if"), "{why}");
}

#[test]
fn a_refused_exit_names_the_exit_and_its_remedy() {
    let page = |element: &str| {
        plan(&format!(
        "keyframes leave:\n  to opacity=0\ncomponent App:\n  view:\n    column:\n      {element}\n"
    ))
    };
    let exit = r#"-exact-exit-animation="leave 1s""#;
    let mut invalid = page(&format!("row {exit}"));
    let at = invalid
        .strings
        .iter()
        .position(|s| s == "leave 1s")
        .unwrap();
    invalid.strings.set(at, "missing 1s");
    let good = page(&format!("row {exit}"));
    for uniform in [false, true] {
        let app = App {
            uniform,
            ..App::default()
        };
        assert_eq!(admit(&good, &app).unwrap(), Runner::Standard);
    }
    let checks = [
        (
            refused(&page(&format!("input aria-label=\"a\" {exit}"))),
            "text field",
        ),
        (
            refused(&page(&format!(
                "row {exit}:\n        input aria-label=\"a\""
            ))),
            "outside",
        ),
        (
            refused(&page(&format!("text:\n        text \"a\" {exit}"))),
            "paragraph",
        ),
        (refused(&invalid), "missing 1s"),
    ];
    assert!(
        checks.iter().all(|(why, fix)| why.contains(fix)
            && why.contains("`-exact-exit-animation`")
            && !why.contains("`animation`")),
        "{checks:#?}"
    );
}

#[test]
fn both_animations_on_an_inline_run_get_a_remedy() {
    let why = refused(&plan(
        r#"keyframes slide:
  to translate="20px 0"
component App:
  view:
    text:
      text "Link" animation="slide 1s" -exact-exit-animation="slide 1s"
"#,
    ));
    assert!(
        why.contains("`animation`") && why.contains("`-exact-exit-animation`"),
        "{why}"
    );
}

#[test]
fn a_lifted_panel_cannot_leave_in_its_parent() {
    let why = refused(&plan(
        r#"keyframes leave:
  to opacity=0
component App:
  view:
    column:
      button "Open" popovertarget="p"
      column id="p" popover="auto" -exact-exit-animation="leave 1s":
        text "Panel"
"#,
    ));
    assert!(
        why.contains("popover") && why.contains("`-exact-exit-animation`"),
        "{why:?}"
    );
}

#[test]
fn visibility_fade_plays_on_desktop() {
    let source = r#"keyframes fadeAway:
  from opacity=1 visibility="visible"
  to opacity=0 visibility="hidden"

component App:
  view:
    column:
      text "x" animation="fadeAway 600ms both"
"#;
    admit(&plan(source), &App::default()).unwrap();
}

/// Pages change at once here, so a route may say how it moves elsewhere. The rest of a dataset is
/// refused.
#[test]
fn a_route_may_say_how_it_enters_and_leaves() {
    let page = |class: &str, more: &str| {
        plan(&format!(
            r#"routes nav:
  home "/":
    more "/more"
keyframes appear:
  from opacity=0
style Fades:
  ::view-transition-new:
    animation="appear 180ms both"
  ::view-transition-old:
    animation="none"
component App:
  view:
    column navigationKey=`${{top(nav).id}}` navigationBack="back":
      for e in stack(nav) key=e.id:
        column navigationKey=`${{e.id}}` class={class}{more}:
          text e.name
"#
        ))
    };
    let chosen = r#"(e.name == "more" ? Fades : none)"#;
    for class in ["Fades", chosen] {
        assert_eq!(refused(&page(class, "")), "");
        let more = refused(&page(class, r#" data-kind="page""#));
        assert!(more.contains("`data-*`"), "{more}");
    }
}
