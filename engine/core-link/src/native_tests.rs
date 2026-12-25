use super::*;

#[test]
fn plain_dialog_header_selects_the_row_solver_only_on_uikit() {
    let src = r#"component App:
  view:
    main:
      dialog id="sheet":
        header:
          text "Title" role="heading"
"#;
    let plan = contract::compile(src).unwrap();
    let links = emit_uikit(&plan, false, false, true, false).unwrap();
    assert!(links.contains(".with_sheet_headers()"));
    assert!(links.contains("driver_rows_without_inline"));
    assert!(links.contains("styles: Some("));
    let mut missing = crate::dynamic(StyleColumn::Ios);
    missing.product = Some(&exact_core_plan::Product {
        flex: false,
        grid: false,
        buttons: false,
        bound_edges: &[],
    });
    let flex = |host| {
        let report = missing.admit_on(host, &plan, |_, _| {}).unwrap();
        report.missing.get("layout.solver.flex").copied()
    };
    assert_eq!(flex(AdmissionHost::UIKit), Some(1));
    assert_eq!(flex(AdmissionHost::Portable), Some(1));
    assert_eq!(flex(AdmissionHost::AndroidCanvas), None);
    let current = missing.admit(&plan).unwrap();
    assert_eq!(
        current.missing.get("layout.solver.flex").copied(),
        flex(AdmissionHost::CURRENT)
    );
    let appkit = emit_appkit(&plan, false, false, true, false).unwrap();
    assert!(!appkit.contains(".with_sheet_headers()"));
    assert!(appkit.contains("driver_block_without_inline"));
    for custom in [
        src.replace("header:", "header padding=0:"),
        src.replace(" role=", " font-size=20 role="),
        src.replace("heading", "note"),
        src.replace("header:", "text \"First\"\n        header:"),
        format!("{src}          if true:\n            text \"More\"\n"),
    ] {
        let plan = contract::compile(&custom).unwrap();
        let links = emit_uikit(&plan, false, false, true, false).unwrap();
        assert!(!links.contains(".with_sheet_headers()"), "{custom}");
        assert!(links.contains("driver_block_without_inline"), "{custom}");
    }
}

#[test]
fn wide_gamut_paint_bakes_both_appearances_on_apple_hosts() {
    let src = r#"component App:
  state on = false
  action toggle:
    on = !on
  view:
    button(
      press=toggle, appearance="none", aria-label="Toggle", width=80, height=80,
      background-color="light-dark(color(display-p3 0 1 0), oklch(0.7 0.1 200 / 50%))",
      border="1px solid color(display-p3 1 0 0)"
    ):
      :active:
        background-color="color(display-p3 0 0 1)"
"#;
    let plan = contract::compile(src).unwrap();
    admit_ios(&plan, false).unwrap();
    assert!(!crate::plan_uses_colour_roles(&plan));
    let background = [0x00ff_00ff_u32, 0x40b1_b780];
    let pressed = [0x0000_ffff_u32; 2];
    let border = [0xff00_00ff_u32; 2];
    for emit in [emit_uikit, emit_appkit] {
        let links = emit(&plan, false, false, true, false).unwrap();
        assert!(!links.contains("parse_scalar_open"));
        assert!(links.contains(&format!("PaintOp::background({background:?})")));
        assert!(links.contains(&format!("PaintOp::press_background_color({pressed:?})")));
        for side in 0..4 {
            assert!(links.contains(&format!("PaintOp::border({side}, {border:?})")));
        }
    }
}

#[test]
fn capped_bodies_check_jump_targets_after_selecting_the_handlers() {
    let mut code = exact_plan::asm::Asm::new();
    let start = code.label();
    code.place(start).jump(start);
    let wire = code.finish();
    let bodies = BTreeSet::from([exact_plan::CodeSlice::borrowed(&wire)]);
    let plan = exact_plan::builder::PlanBuilder::new(0, 0)
        .finish()
        .unwrap();
    let err = capped_bodies(&plan, &mut String::new(), bodies, false).unwrap_err();
    assert!(err.contains("backward jump"), "{err}");
}

#[test]
fn only_an_item_count_over_a_list_links_the_membership_index() {
    for (expr, needed) in [
        ("visible.filter(id => selected.includes(id)).length", true),
        (
            "visible.filter((id, i) => selected.includes(i)).length",
            false,
        ),
        (r#"["a"].filter(id => query.includes(id)).length"#, false),
    ] {
        let program = format!(
            r#"component App:
  state visible = [1, 2]
  state selected = [2]
  state query = "abc"
  derive count = {expr}
  view:
    text count.toString()
"#
        );
        let plan = contract::compile(&program).unwrap();
        let links = emit(&plan).unwrap();
        let mut capped = String::new();
        let body = plan.code_at(plan.derives[0].body);
        capped_bodies(&plan, &mut capped, BTreeSet::from([body]), false).unwrap();
        for output in [links, capped] {
            assert_eq!(output.contains("op::membership_count"), needed, "{expr}");
        }
    }
}

fn android_targets() -> [NativeTarget; 2] {
    [AdmissionHost::AndroidCanvas, AdmissionHost::AndroidHybrid].map(|host| NativeTarget {
        host,
        scene_admission: None,
    })
}

#[test]
fn android_links_both_colours_of_a_grouped_button_with_bound_disabled() {
    let plan = contract::compile(
        r#"component App
  state busy = false
  state shown = true
  action go:
    busy = !busy
  view:
    column:
      list(listStyle="inset-grouped"):
        section:
          button((busy ? "Saving…" : "Save"), press=go, disabled=busy)
      if shown:
        list(listStyle="inset-grouped"):
          section:
            button("Delete", press=go, destructive=true, disabled=(busy == true))
"#,
    )
    .unwrap();
    let colour = plan
        .bindings
        .iter()
        .find(|b| {
            b.kind == exact_plan::BindingKind::Style
                && b.id == exact_kernel_style::StyleId::TextColor as u16
        })
        .unwrap();
    for target in android_targets() {
        let (links, _) = emit_for(&plan, false, false, false, Some(target), false, false).unwrap();
        for (name, role) in [
            ("-exact-tertiary-label", "-exact-tertiary-label"),
            ("-exact-grouped-action-color", "AccentColor"),
            ("-exact-grouped-destructive-color", "-exact-system-red"),
        ] {
            let expected =
                crate::parse_style(&plan, &colour, &exact_plan::Value::str(role)).unwrap();
            let arm = format!("Some({name:?}) => Some({expected:?})");
            assert!(links.contains(&arm), "{arm}");
        }
        assert!(!links.contains("parse_scalar_open"));
    }
}

#[test]
fn android_links_the_reader_for_open_vector_paint_and_colour_scheme() {
    let app = |scheme: &str, paint: &str| {
        let src = format!(
            r##"component App:
  state tint = "#16a34a"
  state mode = "dark"
  state on = false
  action set(colour: string, scheme: string):
    tint = colour
    mode = scheme
    on = !on
  view:
    column color-scheme={scheme}:
      button "Red" press=set("#dc2626", "light")
      svg viewBox="0 0 24 24" width=48 height=48:
        path d="M4 12 L20 12" {paint}
"##
        );
        contract::compile(&src).unwrap()
    };
    let closed_fill = r##"fill=(on ? "#dc2626" : "#16a34a")"##;
    let closed_stroke = r##"stroke=(on ? "#dc2626" : "#16a34a")"##;
    let closed_scheme = r#"(on ? "light" : "dark")"#;
    for (scheme, paint, open) in [
        (r#""dark""#, "fill=tint", Some(true)),
        (r#""dark""#, "stroke=tint", Some(true)),
        ("mode", closed_fill, Some(false)),
        (closed_scheme, closed_fill, None),
        (closed_scheme, closed_stroke, None),
    ] {
        let plan = app(scheme, paint);
        for target in android_targets() {
            let (links, _) =
                emit_for(&plan, false, false, false, Some(target), false, false).unwrap();
            assert_eq!(
                links.contains("dynamic_bound_with"),
                open.is_some(),
                "{scheme} {paint}"
            );
            for srgb in [false, true] {
                let reader = format!("parse_scalar_open_with::<{srgb}>");
                let linked = open == Some(srgb);
                assert_eq!(
                    links.contains(&reader),
                    linked,
                    "{scheme} {paint}: {reader}"
                );
            }
        }
    }
    for (paint, id) in [
        ("fill=tint", StyleId::Fill),
        ("stroke=tint", StyleId::Stroke),
    ] {
        let plan = app(r#""dark""#, paint);
        let binding = plan.bindings.iter().find(|b| b.is_style(id)).unwrap();
        for colour in [
            "blue",
            "#abc",
            "rgb(255 0 0 / 50%)",
            "light-dark(blue, #16a34a)",
            "none",
            "currentcolor",
        ] {
            let value = exact_plan::Value::str(colour);
            let expected = crate::parse_style(&plan, &binding, &value);
            assert!(expected.is_some(), "{paint}: {colour}");
            let open = exact_core_plan::parse_scalar_open(&plan, &binding, &value);
            assert_eq!(open, expected, "{paint}: {colour}");
        }
    }
}

#[test]
fn bundled_page_refuses_navigation_without_changing_its_sandbox() {
    let source = r#"component App
  state note = ""
  action receive(data: string)
    note = data
  action went(e: FrameNavigation)
    note = e.destination
  view
    iframe "/deck/index.html" sandbox="allow-scripts allow-same-origin" message=receive navigate=went
"#;
    let check =
        |src: &str| crate::reader::bundled_entry(&contract::compile(src).unwrap()).map(|_| ());
    let error = check(source).unwrap_err();
    assert!(
        error.contains("does not support the `navigate=` handler") && !error.contains("sandbox"),
        "{error}"
    );
    check(&source.replace(" navigate=went", "")).unwrap();
}

#[test]
fn android_frames_report_navigation_and_refuse_a_veto() {
    let source = r#"component App
  state last = ""
  action went(e: FrameNavigation)
    last = e.destination
  action moved(e: FrameNavigation)
    last = e.url
  view
    iframe "data:text/html,Hello" sandbox="allow-scripts" navigate=went currententrychange=moved navigatesuccess=moved navigateerror=moved
"#;
    let vetoed = source.replace("    last = e.destination", "    preventDefault()");
    let [plan, vetoed] = [source, &vetoed].map(|src| contract::compile(src).unwrap());
    for target in android_targets() {
        require_presenters(&plan, Some(target)).unwrap();
        let error = require_presenters(&vetoed, Some(target)).unwrap_err();
        assert!(
            error.contains("`preventDefault()`") && error.contains("iframe"),
            "{error}"
        );
    }
}

#[test]
fn android_refuses_a_frame_command_in_an_app_without_an_iframe() {
    // A computed id and a shared component keep the compiler from naming the iframe.
    let plan = |command: &str, frame: &str| {
        contract::compile(&format!(
            r#"component App
  state tab = "tab"
  action go
    {command}
  action pick
    tab = "other"
  view
    column
      button "Go" press=go
      button "Pick" press=pick
      Row(label="a")
      Row(label="b")
{frame}
component Row
  props
    label: string
  view
    row
      text label
      text "more"
"#
        ))
        .unwrap()
    };
    let frame = "      iframe id=tab src=\"data:text/html,Hello\" height=20\n";
    for command in [
        r#"navigate(tab, "https://example.com/")"#,
        "traverseHistory(tab, -1)",
        "stopLoading(tab)",
    ] {
        let name = command.split('(').next().unwrap();
        for target in android_targets() {
            let error = require_presenters(&plan(command, ""), Some(target)).unwrap_err();
            assert!(
                error.contains(&format!("`{name}` needs an `iframe`")),
                "{error}"
            );
            require_presenters(&plan(command, frame), Some(target)).unwrap();
        }
    }
}

#[test]
fn android_links_refuse_range_and_radio_inputs() {
    for kind in ["range", "radio"] {
        let source =
            format!("component App:\n  view:\n    input type=\"{kind}\" aria-label=\"Level\"\n");
        let plan = contract::compile(&source).unwrap();
        for host in [AdmissionHost::AndroidCanvas, AdmissionHost::AndroidHybrid] {
            let target = NativeTarget {
                host,
                scene_admission: None,
            };
            let error = emit_for(&plan, false, false, false, Some(target), false, false)
                .expect_err("Android has no presenter for this control");
            assert!(error.contains(kind) && error.contains("button"), "{error}");
        }
    }
}

#[test]
fn android_links_refuse_missing_canvas_effects() {
    for (style, reason) in [
        (r#"transition="translate 1s, color 1s""#, "translate"),
        (
            r#"transform-origin="top left" scale=1.2 transition="translate 1s""#,
            "translate",
        ),
        (r#"transition="all 1s, translate 0s, rotate 0s""#, "opacity"),
        (r#"transition="all 1s, translate 0s, opacity 0s""#, "rotate"),
        (
            r#"transition=(on ? "opacity 2s steps(2)" : "none")"#,
            "opacity",
        ),
        ("transition=timing", "literal"),
        (r#"border-right-style="dashed""#, "solid"),
        (r#"-exact-hit-slop="8px 1rem""#, "in px"),
        (r#"-exact-hit-slop="calc(4px + 4px)""#, "in px"),
        (r#"-exact-hit-slop=(on ? "8px" : "0px")"#, "in px"),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state on = false
  state timing = "none"
  action update(value: string):
    timing = value
  view:
    view {style}
"#
        ))
        .unwrap();
        for target in android_targets() {
            let message = require_presenters(&plan, Some(target)).expect_err(style);
            assert!(message.contains(reason), "{style} received {message}");
        }
    }
}

#[test]
fn android_links_refuse_a_transition_on_a_dragged_photo() {
    let plan = contract::compile(
        r#"component App:
  state width = 0
  action measure(cw: number, ch: number, pw: number, ph: number):
    width = cw
  action place(x: number, y: number, scale: number, vx: number, vy: number, vs: number):
    width = x
  view:
    column overflow="hidden":
      column id="photo" transition="translate 1s":
        column transformDragFor="photo" transformgeometry=measure transformrelease=place
"#,
    )
    .unwrap();
    for target in android_targets() {
        let message = require_presenters(&plan, Some(target)).unwrap_err();
        assert!(message.contains("translate"), "{message}");
    }
}

fn feedback_plan(fixture: &str) -> Plan {
    contract::compile(&format!(
        r#"keyframes breathe:
  0%, 100% opacity=1
  50% opacity=0.4

component App:
  state count = 0
  action reload:
    count = count + 1
  view:
    column:
      {fixture}
"#
    ))
    .unwrap()
}

#[test]
fn links_without_a_refresh_presenter_refuse_either_attribute_and_suggest_a_button() {
    for owner in [
        "scroll height=120 refresh=reload",
        "list height=120 refreshing=false",
    ] {
        let plan = feedback_plan(owner);
        let [canvas, hybrid] = android_targets();
        for target in [Some(canvas), Some(hybrid), None] {
            let error =
                emit_for(&plan, false, false, false, target, false, false).expect_err(owner);
            if target.is_none() {
                assert!(error.contains("Table::Refresh"), "{error}");
            }
            assert!(
                error.contains("Remove `refresh` and `refreshing`") && error.contains("button"),
                "{error}"
            );
        }
    }
}

#[test]
fn android_link_checks_both_animation_bindings() {
    for key in ["animation", "-exact-exit-animation"] {
        let source = format!("view {key}=`breathe 1s ${{count}}ms`");
        let refusal = emit_android(&feedback_plan(&source)).unwrap_err();
        assert!(refusal.contains("complete animation string"), "{refusal}");
    }
}

#[test]
fn open_and_baked_button_families_preserve_explicit_inheritance() {
    let plan = contract::compile(
        r#"component App:
  state fam = "inherit"
  view:
    button "Go" appearance="auto" font-family=fam
"#,
    )
    .unwrap();
    let binding = plan
        .bindings
        .iter()
        .find(|b| b.is_style(StyleId::FontFamily))
        .unwrap();
    for family in ["inherit", "unset", ""] {
        let value = exact_plan::Value::str(family);
        let inherited = Some(exact_core_plan::Declaration::Set(
            exact_core_plan::StyleValue::Auto,
        ));
        assert_eq!(
            crate::parse_style(&plan, &binding, &value),
            inherited,
            "{family}"
        );
        assert_eq!(
            exact_core_plan::parse_scalar_open(&plan, &binding, &value),
            inherited,
            "{family}"
        );
    }
}

#[test]
fn android_links_press_feedback_and_omits_unplayed_keyframe_tracks() {
    for (fixture, refusal) in [
        (
            r#"button "Press" press=reload -exact-press-opacity=0.5"#,
            "Table::PressFeedback",
        ),
        (
            r#"button appearance="none" press=reload:
        :active:
          scale=0.97
        text "Press""#,
            "Table::PressFeedback",
        ),
        (
            r#"text "Pulse" animation="breathe 1s infinite""#,
            "Table::KeyframeAnim",
        ),
        (
            r#"text "Exit" -exact-exit-animation="breathe 1s""#,
            "Table::KeyframeAnim",
        ),
    ] {
        let plan = feedback_plan(fixture);
        for target in android_targets() {
            let (links, _) =
                emit_for(&plan, false, false, false, Some(target), false, false).unwrap();
            assert!(!links.contains("AnimEntry"), "{fixture}");
        }
        let refused = require_presenters(&plan, None).unwrap_err();
        assert!(refused.contains(refusal), "{fixture}: {refused}");
        if refusal == "Table::KeyframeAnim" {
            let links = emit_uikit(&plan, false, false, true, false).unwrap();
            assert!(links.contains("AnimEntry"), "{fixture}");
        }
    }
}

#[test]
fn android_placement_keeps_the_screen_and_clipboard_providers() {
    let plan = contract::compile(
        r#"component App:
  action copy:
    copyText("hi")
  view:
    column wakelock="screen"
      button "Copy" press=copy
"#,
    )
    .unwrap();
    assert_eq!(
        provider_mask(AdmissionHost::AndroidCanvas, &plan),
        exact_core_plan::WAKELOCK | exact_core_plan::CLIPBOARD_WRITER
    );
    // A build without screen support must refuse the same plan on both targets.
    let [canvas, hybrid] = android_targets()
        .map(|target| emit_for(&plan, false, false, false, Some(target), false, false));
    assert_eq!(canvas, hybrid);
}

#[test]
fn only_a_heading_beside_a_named_family_links_its_text_style_weight() {
    use exact_plan::code_links::FAMILY_HEADINGS;
    for (body, linked) in [
        (r#"h2 "Title" font-family="monospace""#, true),
        (
            r#"column font-family="monospace":
      input role="heading" aria-label="Title""#,
            true,
        ),
        (
            r#"text "Title" role=(narrow ? "heading" : "status") font-family="monospace""#,
            true,
        ),
        (
            r#"h2 "Title" font-family=(narrow ? "monospace" : "system-ui")"#,
            true,
        ),
        (r#"h2 "Title" font-weight=500"#, false),
        (r#"h2 "Title" font-family="system-ui""#, false),
        (r#"h2 "Title" font-family="inherit""#, false),
        (r#"h2 "Title" font-family="unset""#, false),
        (r#"button "Go" font-family="monospace" press=go"#, false),
        (
            r#"text "Note" font-family="monospace" font-weight=500"#,
            false,
        ),
    ] {
        let source = format!(
            "component App:\n  state narrow = true\n  action go:\n    narrow = false\n  view:\n    {body}\n"
        );
        let plan = contract::compile(&source).unwrap();
        for emit in [emit_uikit, emit_appkit] {
            let mut links = emit(&plan, false, false, true, false).unwrap();
            assert_eq!(links.contains(FAMILY_HEADINGS), linked, "{body}");
            enable_plan_updates(&mut links);
            assert_eq!(links.matches(FAMILY_HEADINGS).count(), 1, "{body}");
        }
    }
}

#[test]
fn only_an_app_that_writes_or_shows_times_links_the_chosen_hours() {
    use exact_plan::code_links::FORMAT_HOURS;
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../semantics/corpus/localized-formats/app.contract");
    let clock = "  resource clock = exactTime()\n";
    for (state, text, linked) in [
        ("", r#"formatDate("2026-12-24", 0, "weekday")"#, false),
        ("", r#"formatNumber(1, "decimal")"#, false),
        (clock, "clock.resolvedLocale", false),
        ("", r#"formatTime(0, 0, "short")"#, true),
        ("", r#"formatDay(0, 0, 0, "list")"#, true),
        (clock, "clock.formatLocale", true),
    ] {
        let source = format!("component App:\n{state}  view:\n    text {text}\n");
        let plan = contract::compile_path_source(&app, &source).unwrap();
        let mut links = emit_uikit(&plan, false, false, true, false).unwrap();
        assert_eq!(links.contains(FORMAT_HOURS), linked, "{text}");
        enable_plan_updates(&mut links);
        assert_eq!(links.matches(FORMAT_HOURS).count(), 1, "{text}");
    }
}

#[test]
fn runtime_translations_select_the_place_without_a_data_source() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for (file, localized) in [
        ("semantics/corpus/localized/texts.contract", true),
        ("apps/hello/app.contract", false),
    ] {
        let plan = contract::compile_path(&root.join(file)).unwrap();
        let links = emit_uikit(&plan, false, false, true, false).unwrap();
        assert_eq!(links.contains("calls::t,"), localized);
        assert!(links.contains("data: None,"));
        assert_eq!(exact_origin_state::time::reads_wall_clock(&plan), localized);
    }
}

#[test]
fn grouped_link_badges_resolve_default_and_supplied_fills() {
    use exact_kernel_style::style::roles;
    use AdmissionHost::{AndroidCanvas, AndroidHybrid, AppKit, UIKit};

    let source = r#"use Badge from "exact:content"

component Inbox:
  view:
    list listStyle="inset-grouped":
      section:
        link href="/inbox":
          text "Inbox" flex=1 min-width=0
          Badge(label="128", tint=none)
          image "symbol:forward-chevron"
        link href="/sent":
          text "Sent" flex=1 min-width=0
          Badge(label="0", tint=some("-exact-system-green"))
          image "symbol:forward-chevron"
"#;
    let plan = contract::compile_path_source(std::path::Path::new("app.contract"), source).unwrap();
    let mut missing = Vec::new();
    for (label, host) in [
        ("iOS", UIKit),
        ("macOS", AppKit),
        ("Android", AndroidCanvas),
        ("hybrid", AndroidHybrid),
    ] {
        let apple = matches!(host, UIKit | AppKit);
        let target = NativeTarget {
            host,
            scene_admission: apple.then_some(true),
        };
        let (links, _) = emit_for(&plan, false, true, false, Some(target), apple, false).unwrap();
        // Orange occurs only in the test for a light fill.
        assert!(!links.contains("-exact-system-orange"));
        for name in ["-exact-tertiary-fill", "-exact-system-green"] {
            let id = roles::role(name).unwrap();
            let op = if apple {
                let role = roles::role_of(id).unwrap();
                format!("background({:?})", [role.light, role.dark])
            } else {
                format!(
                    "role(exact_core_plan::paint::PaintField::Background, {})",
                    id + 1
                )
            };
            let arm =
                format!("Some({name:?}) => Some(Paint(exact_core_plan::paint::PaintOp::{op}))");
            if !links.contains(&arm) {
                missing.push((label, name));
            }
        }
    }
    assert!(missing.is_empty(), "{missing:?}");
}

#[test]
fn grouped_header_records_its_named_font_reader() {
    let plan = contract::compile(
        r#"component App:
  view:
    list listStyle="inset-grouped":
      section:
        header:
          text "Card"
        row:
          text "Amount"
"#,
    )
    .unwrap();
    let mut named = false;
    each_uikit_style(&plan, &mut |id, key| {
        if key == "named font" {
            let value = exact_core_plan::literal_value(&plan, &plan.binding(id)).unwrap();
            named |= value.as_str() == Some("-exact-grouped-header-font");
        }
    })
    .unwrap();
    assert!(named);
}

#[test]
fn android_frames_admit_only_served_pages_and_commands() {
    let source = r#"component App:
  state count = 0
  action loaded:
    count = count + 1
  action received(data: string):
    count = 0
  action again:
    reload("tab")
  view:
    column:
      iframe id="tab" src="https://example.com/" sandbox="allow-scripts" load=loaded height=200
      button "Reload" press=again
      text count.toString()
"#;
    let check = |src: &str| {
        let plan = contract::compile(src).unwrap();
        require_presenters(&plan, Some(android_targets()[0]))
    };
    check(source).unwrap();
    let canvas = source
        .replace(
            "      iframe",
            "      canvas surface=world() width=100 height=100\n      iframe",
        )
        .replace(r#"reload("tab")"#, r#"postMessage("hi", "world")"#);
    check(&canvas).unwrap();
    let url = "https://example.com/";
    check(
        &source
            .replace(url, "data:text/html,Credits")
            .replace("allow-scripts", ""),
    )
    .unwrap();
    for (from, to, key) in [
        (url, "file:///deck/index.html", "src"),
        (url, "/deck/index.html", "src"),
        (url, "javascript:run()", "src"),
        (url, "data:text/html", "src"),
        ("allow-scripts", "allow-popups", "sandbox"),
        ("load=loaded", "message=received", "message="),
        (
            r#"reload("tab")"#,
            r#"postMessage("hi", "tab")"#,
            "postMessage",
        ),
        (
            r#"reload("tab")"#,
            r#"reload("tab", ignoreCache=true)"#,
            "ignoreCache",
        ),
        (
            r#"reload("tab")"#,
            r#"reload("tab", ignoreCache=(count > 0))"#,
            "ignoreCache",
        ),
    ] {
        let error = check(&source.replace(from, to)).unwrap_err();
        assert!(error.contains(key) && error.contains("iframe"), "{error}");
    }
}

#[test]
fn ios_scroll_timeline_keeps_point_offsets_and_is_local_to_uikit() {
    let source = r#"keyframes fade
  from opacity=0
  to opacity=1
component App
  view
    column timeline-scope=" --unused, --swipe "
      scroll height=100 scroll-timeline="--swipe x"
        text "Food" animation="fade 1s linear both" animation-timeline="--swipe" animation-range="0px 16px"
      box animation="fade 1s linear(0, .8 50%, 1) both" animation-timeline="--swipe" animation-range="4px 80%"
"#;
    let plan = contract::compile(source).unwrap();
    admit_ios(&plan, false).unwrap();
    let links = emit_uikit(&plan, false, false, true, false).unwrap();
    assert!(links.contains("PiecewiseLinear"));
    use exact_core_plan::{paint::Timeline, Declaration};
    let timeline = |id| {
        let b = plan.bindings.iter().find(|b| b.is_style(id)).unwrap();
        let value = exact_core_plan::literal_value(&plan, &b).unwrap();
        crate::parse_style(&plan, &b, &value).unwrap()
    };
    let Declaration::Timeline(Timeline::Scope(names)) = timeline(StyleId::TimelineScope) else {
        panic!("missing scope")
    };
    assert_eq!(names.len(), 2);
    assert_ne!(names[0], names[1]);
    assert_eq!(
        timeline(StyleId::ScrollTimelineName),
        Declaration::Timeline(Timeline::Source(names[1]))
    );
    assert_eq!(
        timeline(StyleId::AnimationTimeline),
        Declaration::Timeline(Timeline::Consumer(names[1]))
    );
    for value in [16f32, 4., 80.] {
        assert!(
            links.contains(&value.to_bits().to_string()),
            "missing range edge {value}"
        );
    }
    let mac = emit_appkit(&plan, false, false, true, false).unwrap_err();
    assert!(
        mac.contains("animation_timeline") || mac.contains("animation-timeline"),
        "{mac}"
    );
    let view = contract::compile(&source.replace(
        "animation-timeline=\"--swipe\"",
        "animation-timeline=\"view()\"",
    ))
    .unwrap();
    assert!(admit_ios(&view, false).is_err());
}

#[test]
fn non_hex_forma_tokens_reach_native_products() {
    let src = r#"theme:
  divider="light-dark(oklch(1 0 0 / 50%), oklch(0 0 0))"
component App:
  view:
    view background-color="divider":
      text "Label" color="divider"
"#;
    let mut plan = contract::compile(src).unwrap();
    let update = |plan: &mut Plan, css: &str| {
        plan.theme[0].value = exact_plan::StrId(plan.strings.len() as u32);
        plan.strings.push(css);
    };
    let check = |plan: &Plan, pair: [u32; 2]| {
        let css = plan.str(plan.theme[0].value);
        for emit in [emit_uikit, emit_appkit] {
            let links = emit(plan, false, false, true, false).unwrap();
            assert!(links.contains(&format!("PaintOp::background({pair:?})")));
            assert!(links.contains(&format!(
                r#"theme_linked_colour(p, name, &[("divider", {css:?})])"#
            )));
            assert!(!links.contains("parse_scalar_open"));
        }
        let report = crate::dynamic(StyleColumn::Web)
            .admit_on(AdmissionHost::AndroidCanvas, plan, |_, _| {})
            .unwrap();
        assert!(report.missing.is_empty(), "{:?}", report.missing);
        assert!(!crate::plan_uses_colour_roles(plan));
    };
    check(&plan, [0xffffff80, 0x000000ff]);
    update(&mut plan, "rgba(1, 2, 3, .5)");
    check(&plan, [0x01020380; 2]);
    for bad in ["oklch(bad)", "-exact-label", "currentcolor", ""] {
        update(&mut plan, bad);
        assert!(emit_uikit(&plan, false, false, true, false)
            .unwrap_err()
            .contains("theme.contextual"));
    }
}

#[test]
fn open_colours_link_the_non_hex_palette() {
    let src = r#"theme:
  divider="light-dark(oklch(1 0 0 / 50%), oklch(0 0 0))"
component App:
  state ink = "divider"
  action change(next: string):
    ink = next
  view:
    view background-color=ink:
      text "Label" color=ink
"#;
    let plan = contract::compile(src).unwrap();
    for links in [
        emit_uikit(&plan, false, false, true, true),
        emit_appkit(&plan, false, false, true, true),
        emit_android(&plan),
    ] {
        let links = links.unwrap();
        for operand in ["PaintOp::background", "Set(ColorPair"] {
            assert!(
                links.lines().any(|line| line.contains(r#"Some("divider")"#)
                    && line.contains(&format!("{operand}([4294967168, 255]"))),
                "{links}"
            );
        }
        assert!(links.contains("parse_scalar_open"));
    }
}

#[test]
fn transparent_theme_text_mounts_in_state_and_regions() {
    let mut plan = contract::compile(
        r#"theme:
  ink="transparent"
component App:
  state visible = true
  action toggle:
    visible = !visible
  view:
    column:
      text "Always" testId="static" color="ink"
      if visible:
        text "Sometimes" testId="region" color="ink"
"#,
    )
    .unwrap();
    for css in ["transparent", "light-dark(transparent, #112233)"] {
        plan.theme[0].value = exact_plan::StrId(plan.strings.len() as u32);
        plan.strings.push(css);
        let session = crate::boot(&plan, 1, Default::default(), StyleColumn::Ios).unwrap();
        for key in ["static", "region"] {
            let id = session.target(key).unwrap();
            assert_eq!(session.reader().get(id).unwrap().layout.unwrap().color, 0);
        }
    }
}

#[test]
fn linked_colours_reject_replacements_and_contextual_rows() {
    let css = "oklch(1 0 0)";
    for (value, role, slices, expected) in [
        (css, "", &[][..], Some(css)),
        ("#ff0000", "", &[], None),
        ("rgba(1, 2, 3, .5)", "", &[], None),
        (css, "AccentColor", &[], None),
        (css, "", &["#112233"], None),
    ] {
        let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
        b.theme_token("divider", role, value, 0, slices);
        let p = b.finish().unwrap();
        let read = exact_core_plan::theme_linked_colour(&p, "divider", &[("divider", css)]);
        assert_eq!(read, expected, "{value} {role} {slices:?}");
    }
}

#[test]
fn a_product_links_shared_values_only_for_a_derive_that_can_keep_one() {
    let low = "  derive low = range(9).filter(k => k > n).at(0) ?? 0\n";
    let rows = "  view:\n    column:\n      for i in range(3) key=i:\n        text `${low + i}`\n";
    let root = format!("component App:\n  state n = 1\n{low}{rows}");
    let child = format!(
        "component App:\n  state n = 1\n  view:\n    Child(n=n)\n\ncomponent Child(n: number):\n{low}{rows}"
    );
    // A prop is an at-read row too, and a sum costs no more than finding a kept value.
    let sum = child.replace("range(9).filter(k => k > n).at(0) ?? 0", "n + 1");
    let once = "component App:\n  state n = 1\n  view:\n    let ids = range(n)\n    text `${ids.length}`\n";
    for (source, shares) in [
        (root, false),
        (child, true),
        (sum, false),
        (once.into(), false),
        (
            once.replace("ids.length", "range(2).map(i => ids.length + i).length"),
            true,
        ),
        (
            once.replace("ids.length", "range(2).map(i => i).length + ids.length"),
            false,
        ),
    ] {
        let plan = contract::compile(&source).unwrap();
        assert_eq!(exact_core_eval::shares(&plan), shares, "{source}");
        let mut bodies = BTreeSet::new();
        plan.each_step_body(&mut |row| {
            if row.len > 0 {
                bodies.insert(plan.code_at(row));
            }
        });
        let mut capped = String::new();
        capped_bodies(&plan, &mut capped, bodies, shares).unwrap();
        assert!(exact_plan::code_links::shares_derives(
            &body_links(&plan, true, true).unwrap()
        ));
        for links in [emit(&plan).unwrap(), capped] {
            assert_eq!(exact_plan::code_links::shares_derives(&links), shares);
            assert_eq!(links.contains("op::load_shared_derive"), shares, "{source}");
            assert_eq!(links.contains("op::load_derive"), !shares, "{source}");
        }
    }
}

#[test]
fn inline_sides_link_only_for_logical_edges_or_replacement_plans() {
    use exact_plan::code_links::INLINE_SIDES;
    for (attrs, linked) in [
        ("padding-left=3", false),
        ("padding-inline-start=3", true),
        ("margin-inline=4", true),
        ("position=\"relative\" inset-inline-end=8", true),
    ] {
        let plan =
            contract::compile(&format!("component App:\n  view:\n    column {attrs}\n")).unwrap();
        for emit in [emit_uikit, emit_appkit] {
            let mut links = emit(&plan, false, false, true, false).unwrap();
            assert_eq!(links.contains(INLINE_SIDES), linked, "{attrs}");
            enable_plan_updates(&mut links);
            assert_eq!(links.matches(INLINE_SIDES).count(), 1);
        }
    }
}

#[test]
fn a_plan_or_its_replacement_selects_the_row_and_order_readers_it_declares() {
    use exact_plan::code_links::{GRID_ROWS, ITEM_ORDER};
    for (attrs, declared) in [
        (r#"grid-template-rows="1fr max-content""#, Some(GRID_ROWS)),
        (r#"grid-template-columns="1fr max-content""#, None),
        ("order=-1", Some(ITEM_ORDER)),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    view display=\"grid\" {attrs}\n"
        ))
        .unwrap();
        for emit in [emit_uikit, emit_appkit] {
            let mut links = emit(&plan, false, false, true, false).unwrap();
            for marker in [GRID_ROWS, ITEM_ORDER] {
                assert_eq!(links.contains(marker), declared == Some(marker), "{attrs}");
            }
            enable_plan_updates(&mut links);
            for marker in [GRID_ROWS, ITEM_ORDER] {
                assert_eq!(links.matches(marker).count(), 1, "{attrs}");
            }
        }
    }
}

#[test]
fn only_a_shrinking_text_or_a_replaceable_plan_selects_text_fit() {
    use exact_plan::code_links::TEXT_FIT;
    for (style, measures, shrinks) in [
        ("", false, false),
        (r#"white-space="nowrap""#, true, false),
        (r#"white-space="nowrap" text-fit="shrink 90%""#, true, true),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    text \"Wednesday\" {style}\n"
        ))
        .unwrap();
        for emit in [emit_uikit, emit_appkit] {
            let mut links = emit(&plan, false, false, true, false).unwrap();
            assert_eq!(links.contains(TEXT_FIT), shrinks);
            assert_eq!(
                links.contains("exact_core_layout::with_text_fit"),
                shrinks,
                "{links}"
            );
            // An update can bring a text that shrinks. A product that measures no typography
            // refuses `white-space`, which such a text needs.
            enable_plan_updates(&mut links);
            assert_eq!(links.matches(TEXT_FIT).count(), 1);
            assert_eq!(links.contains("exact_core_layout::with_text_fit"), measures);
        }
    }
}

#[test]
fn only_http_reads_with_context_link_follow_up_reads() {
    for (call, expected) in [("load() with seq", true), ("load(seq)", false)] {
        let source = format!(
            r#"source load(seq: number) -> number:
  url "https://chat.example/state"
component App:
  state seq = 0
  resource messages = {call} as shape number
  view:
    text messages.toString()
"#
        );
        let plan = contract::compile(&source).unwrap();
        assert_eq!(crate::archive_code(&plan).rereads, expected);
        for emit in [emit_uikit, emit_appkit] {
            let mut links = emit(&plan, false, false, true, false).unwrap();
            assert_eq!(links.contains(exact_plan::code_links::REREADS), expected);
            enable_plan_updates(&mut links);
            assert!(links.contains(exact_plan::code_links::REREADS));
        }
    }
}

/// `RingProgress` is not here: no native host links its computed `stroke-dasharray`.
#[test]
fn a_summary_card_and_a_done_mark_link_for_every_native_host() {
    use AdmissionHost::{AndroidCanvas, AndroidHybrid, AppKit, Gtk, UIKit};

    let source = r#"use SummaryCard, DoneMark from "exact:content"

component Week:
  view:
    column:
      SummaryCard(label="Water", value="100,749 ml", detail="", progress=some(1), symbol=none)
      DoneMark(caption="Monday", done=true)
"#;
    let plan = contract::compile_path_source(std::path::Path::new("app.contract"), source).unwrap();
    for host in [UIKit, AppKit, AndroidCanvas, AndroidHybrid, Gtk] {
        let apple = matches!(host, UIKit | AppKit);
        let target = NativeTarget {
            host,
            scene_admission: apple.then_some(true),
        };
        let linked = emit_for(&plan, false, true, false, Some(target), apple, false);
        assert!(linked.is_ok(), "{:?}", linked.err());
    }
}
