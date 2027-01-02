use super::*;

const HOLDER: &str = "const windowHeights=new Map();";

fn release(routed: bool, selection: Selection) -> String {
    runtime(
        false,
        (routed, routed),
        routed,
        selection,
        false,
        Default::default(),
        false,
        (false, false),
        (false, false, false, false),
    )
    .unwrap()
}

fn selection(measured: bool) -> Selection {
    Selection {
        element: true,
        estimated: measured,
        proven: !measured,
        ..Selection::default()
    }
}

fn has_holder(source: &str, selected: bool) -> bool {
    source.contains(HOLDER) == selected
}

#[test]
fn seeded_row_geometry_selects_a_fixed_measured_or_ordinary_list() {
    let (fixed, measured, none) = (Some(false), Some(true), None);
    for (list, row, window) in [
        ("", "row height=36", fixed),
        ("border-width=1", "row height=36", fixed),
        ("", "row height=36 padding=4", measured),
        ("", "row height=36 margin-bottom=4", measured),
        ("", "row max-height=36", none),
        ("", r#"row max-height=36 overflow="hidden""#, measured),
        ("", r#"image "/a.png" alt="A" max-height=36"#, measured),
        ("", r#"image "symbol:star" alt="A" max-height=36"#, measured),
        ("", "row min-height=36", measured),
        ("", r#"image "/a.png" alt="A" width=36 height=36"#, fixed),
        ("", r#"link href="https://a.example" height=36"#, measured),
        ("", "button press=select(i) height=36", measured),
        (
            "",
            r#"button press=select(i) appearance="auto" height=36"#,
            measured,
        ),
        (
            "",
            r#"text "[A](https://a.example)" markup="markdown" min-height=36 user-select="none""#,
            measured,
        ),
        ("", r#"input type="checkbox" aria-label="A""#, none),
        (
            "",
            r#"button press=select(i) appearance="none" height=36"#,
            fixed,
        ),
        (
            "",
            r#"button press=select(i) appearance="none" display="block" height=36"#,
            fixed,
        ),
        (
            "",
            r#"button press=select(i) appearance="none" height=36 padding=4"#,
            measured,
        ),
        ("", r#"button press=select(i) appearance="none""#, measured),
        ("", "row height=(i > 5 ? 36 : 24)", measured),
        ("", "row min-height=0", measured),
        ("", r#"row min-height="24px""#, measured),
        ("", r#"row max-height="50%" overflow="hidden""#, none),
        ("", r#"row max-height="none""#, none),
        ("", r#"row height="50%""#, none),
        ("", "row min-height=(i > 5 ? 36 : 24)", none),
        ("", r#"row max-height=size overflow="hidden""#, none),
        ("", "row height=i margin-bottom=4", none),
        ("border-width=1", "row height=i", none),
        ("", "button press=select(i) height=size", none),
        ("", r#"link href="https://a.example" height="50%""#, none),
        ("", r#"image "/a.png" alt="A" height=i"#, none),
        ("", r#"row height=36 position="relative" top=4"#, none),
        ("", "row height=36 margin-block=4", measured),
        ("", "row height=36 margin-block=-20", none),
        ("", "row height=36 margin-block=(i > 5 ? -4 : 4)", none),
        // Without a snap position it is a plain list.
        (r#"scroll-snap-type="y mandatory""#, "row height=36", fixed),
    ] {
        let source = format!(
            r#"component App
  state current = 0
  state size = 36
  action select(i: number)
    current = i
    size = 48
  view
    list virtualized=true height=360 estimated-item-height=36 {list}
      for i in range(200) key=i
        {row}
          text i.toString()
"#
        );
        let source = match row.split(' ').next() {
            Some("image" | "input" | "text") => source.replace("          text i.toString()\n", ""),
            _ => source,
        };
        let compiled = contract::compile(&source).unwrap();
        let plan = Plan::new(&compiled);
        let admitted = windows(&plan).values().next();
        assert_eq!(admitted.map(|w| w.measured), window, "{list} {row}");
        if let Some(window) = admitted {
            assert_eq!(window.pitch, 36.);
            // Markdown can hold a link.
            if row.starts_with("button") || row.starts_with("link") || row.contains("markup") {
                assert!(window.pins, "{row}");
            }
            assert_eq!(
                window.image_rows,
                row.starts_with("image") && !row.contains("symbol:")
            );
        }
    }
}

#[test]
fn a_strip_is_windowed_where_a_slot_draws_an_item_as_the_row_would() {
    let window = |list: &str, item: &str| {
        let source = format!(
            r#"component App
  state size = 96
  action grow
    size = 120
  view
    column
      button "Grow" press=grow
      list virtualized=true display="flex" {list}
        for i in range(200) key=i
          view {item}
            text i.toString()
"#
        );
        let compiled = contract::compile(&source).unwrap();
        let plan = Plan::new(&compiled);
        let window = windows(&plan).values().next().copied();
        window.map(|w| {
            assert!(w.across && w.measured && !w.document);
            w.pitch
        })
    };
    for (list, item, pitch) in [
        ("height=96 gap=8", "width=96", Some(96.)),
        (
            "height=size estimated-item-width=60",
            "width=size",
            Some(60.),
        ),
        ("height=96 estimated-item-width=(size / 2)", "", Some(32.)),
        (r#"height=96 align-items="center""#, "", Some(32.)),
        // The page reads the width of its list. An item can share it with no margin of its own.
        ("height=96", r#"width="100%""#, Some(960.)),
        ("height=96", r#"width="100%" margin-left=8"#, None),
        ("height=96", r#"width="50%""#, None),
        (r#"height=96 align-items="baseline""#, "width=96", None),
        ("height=96", r#"width=96 padding-inline-start="5%""#, None),
        ("height=96", r#"width=96 margin-inline-end="5%""#, None),
        ("height=96", "width=96 flex-grow=1", None),
        // Each of these moves the siblings of an item.
        ("height=96", "width=96 order=(i == size ? -1 : 0)", None),
        ("height=96", "width=96 flex-basis=40", None),
        ("height=96", r#"width=96 margin-left="auto""#, None),
        ("height=96", r#"width=96 margin-inline-end="auto""#, None),
    ] {
        assert_eq!(window(list, item), pitch, "{list} {item}");
    }
    // The script measures an item of a strip that snaps unless its width is known.
    let start = r#"scroll-snap-align="start""#;
    for (list, item, pitch) in [
        (
            "",
            format!("width=96 {start} scroll-margin-left=4"),
            Some(96.),
        ),
        ("", format!(r#"width="100%" {start}"#), Some(960.)),
        (
            "estimated-item-width=size",
            format!("width=size {start}"),
            Some(32.),
        ),
        (
            "estimated-item-width=60",
            format!("width=size {start}"),
            Some(60.),
        ),
        ("estimated-item-width=60", start.into(), Some(60.)),
        ("", format!("width=96 min-width=size {start}"), Some(96.)),
        ("", format!("width=96 margin-right=8 {start}"), Some(96.)),
        // Padding and borders add to the width of a content box.
        ("", format!("width=96 padding=8 {start}"), Some(96.)),
        (
            "",
            format!(r#"width="100%" border-left-width=1 {start}"#),
            None,
        ),
        // A border without a width is of medium width.
        (
            "",
            format!(r#"width=96 border-style="solid" {start}"#),
            Some(96.),
        ),
        (
            "",
            format!(r#"width=96 padding=8 box-sizing="border-box" {start}"#),
            Some(96.),
        ),
        // The empty elements have no theme to read a margin from.
        (
            "",
            format!(r#"width=96 {start} scroll-margin-left="space.md""#),
            None,
        ),
        (
            "",
            r#"width=96 scroll-snap-align=(i == size ? "start" : "center")"#.into(),
            None,
        ),
    ] {
        let list = format!(r#"height=96 scroll-snap-type="x mandatory" {list}"#);
        assert_eq!(window(&list, &item), pitch, "{list} {item}");
    }
    // Without a snap position it is a plain strip, whose items can differ in width.
    for item in ["", r#"scroll-snap-align="none""#] {
        let list = r#"height=96 scroll-snap-type="x mandatory""#;
        assert_eq!(window(list, item), Some(32.), "{item}");
    }
    let none = window(
        r#"height=96 scroll-snap-type="none""#,
        r#"scroll-snap-align="start""#,
    );
    assert_eq!(none, Some(32.));
}

#[test]
fn a_snapping_strip_of_mixed_widths_is_windowed_where_the_app_sets_its_direction() {
    let window = |hosted, turned: &str, item: &str| {
        let source = format!(
            r#"component App
  view
    column {turned}
      list virtualized=true display="flex" height=96 estimated-item-width=120 scroll-snap-type="x mandatory"
        for i in range(200) key=i
          view {item} scroll-snap-align="start"
            text i.toString()
"#
        );
        let compiled = contract::compile(&source).unwrap();
        let mut plan = Plan::new(&compiled);
        plan.facts.route_options.hosted = hosted;
        let leftward = windows(&plan).values().next().map(|window| window.leftward);
        leftward
    };
    let (mixed, equal) = ("width=(90 + i % 5 * 30)", "width=120");
    assert_eq!(window(false, "", mixed), Some(false));
    assert_eq!(window(false, r#"direction="rtl""#, mixed), None);
    // The page around an embedded app sets the direction that the app does not write.
    assert_eq!(window(true, "", mixed), None);
    assert_eq!(window(true, "", equal), Some(true));
    for item in [mixed, equal] {
        assert_eq!(window(true, r#"direction="ltr""#, item), Some(false));
    }
}

#[test]
fn a_vertical_list_that_snaps_is_windowed_where_its_marks_can_stand_for_its_items() {
    let window = |list: &str, item: &str| {
        let source = format!(
            r#"component App
  state size = 96
  action grow
    size = 120
  view
    column height=600
      button "Grow" press=grow
      list virtualized=true scroll-snap-type="y mandatory" {list}
        for i in range(200) key=i
          view {item}
            text i.toString()
"#
        );
        let compiled = contract::compile(&source).unwrap();
        let plan = Plan::new(&compiled);
        let window = windows(&plan).values().next().copied();
        window.map(|w| {
            assert!(!w.across && w.measured && !w.document && w.snap.is_some());
            let styles = snap_styles(&plan, w.snap.unwrap(), false).unwrap();
            (w.exact, w.share, w.pitch, styles)
        })
    };
    let start = r#"scroll-snap-align="start""#;
    let style = "scroll-snap-align:start;";
    let (exact, page, loose) = ((true, false), (true, true), (false, false));
    for (list, item, admitted) in [
        ("height=400", r#"height="100%""#, Some((page, 400., ""))),
        (
            "flex-grow=1 min-height=0",
            r#"height="100%""#,
            Some((page, 960., "")),
        ),
        ("height=400", "height=400", Some((exact, 400., ""))),
        (
            "height=400 estimated-item-height=size",
            "height=size",
            Some((exact, 32., "")),
        ),
        (
            "height=400 estimated-item-height=60",
            "height=size",
            Some((loose, 60., "")),
        ),
        (
            "height=400 estimated-item-height=60",
            "",
            Some((loose, 60., "")),
        ),
        (
            "height=400 estimated-item-height=60",
            "height=48 scroll-margin-top=4 margin-top=8 margin-bottom=0",
            Some((
                loose,
                60.,
                "scroll-margin-top:calc(4px - 8px);scroll-margin-bottom:calc(0px - 0px);",
            )),
        ),
        // Only a block layout overlaps the margins of two rows.
        (
            "height=400",
            "height=48 margin-top=8 margin-bottom=12",
            None,
        ),
        ("height=400", "height=48 margin=8", None),
        // A percentage of an indefinite height is no height.
        ("max-height=400", r#"height="100%""#, None),
        ("height=400", r#"height="50%""#, None),
        ("height=400", r#"height="100%" margin-bottom=8"#, None),
        ("height=400", r#"height=96 margin-bottom="space.md""#, None),
    ] {
        let expected = admitted.map(|((exact, share), pitch, margins)| {
            (exact, share, pitch, format!("{style}{margins}"))
        });
        assert_eq!(
            window(list, &format!("{start} {item}")),
            expected,
            "{list} {item}"
        );
    }
}

#[test]
fn a_margin_that_leaves_the_block_of_a_snapping_item_keeps_every_item() {
    let windowed = |item: &str, inside: &str| {
        let source = format!(
            r#"component App
  state n = 0
  action hit
    n = 1
  view
    list virtualized=true height=400 scroll-snap-type="y mandatory"
      for i in range(200) key=i
        {item} height=96 scroll-snap-align="start"
          {inside}
"#
        );
        let compiled = contract::compile(&source).unwrap();
        !windows(&Plan::new(&compiled)).is_empty()
    };
    let text = "text i.toString() margin-top=4";
    let nested = "view\n            text i.toString() margin-bottom=4";
    let column = "column\n            text i.toString() margin-top=4";
    for (item, inside, holds) in [
        ("view", text, false),
        (r#"view display="block""#, text, false),
        ("view padding-top=8", text, false),
        ("view", nested, false),
        ("view", "text i.toString()", true),
        ("view", column, true),
        ("column", text, true),
        ("view padding=8", text, true),
        (r#"view overflow="hidden""#, text, true),
        (r#"button press=hit appearance="none""#, text, true),
    ] {
        assert_eq!(windowed(item, inside), holds, "{item}: {inside}");
    }
}

#[test]
fn the_script_of_a_strip_replaces_every_vertical_word() {
    let across = Selection {
        element: true,
        document: true,
        proven: true,
        estimated: true,
        measured_element: true,
        end_keys: true,
        across: true,
        padded: true,
        resize_pitch: true,
        glides: true,
        scroll: true,
        holds_end: true,
        images: true,
        lazy: true,
        sections: true,
        section_gaps: true,
        snaps: true,
        loose: true,
        ..Selection::default()
    };
    let upright = Selection {
        across: false,
        ..across
    };
    let source = release(true, upright);
    for (from, _) in ACROSS {
        assert!(source.contains(from), "{from}");
    }
    let turned = release(true, across);
    for leftward in [false, true] {
        let script = release(true, Selection { leftward, ..across });
        assert_eq!(script.contains("windowTurn"), leftward);
        assert_eq!(script == turned, !leftward);
    }
    for word in [
        "port.scrollTop",
        "port.clientHeight",
        "scrollTo({top:",
        "rail.style.height",
    ] {
        assert!(!turned.contains(word), "{word}");
    }
}

#[test]
fn a_page_whose_measured_lists_are_strips_carries_no_code_for_end_and_home() {
    let strip = r#"height=90 display="flex" overflow-x="scroll" overflow-y="hidden" estimated-item-width=90"#;
    for (list, item, keys) in [
        ("height=400 estimated-item-height=40", "min-height=40", true),
        (strip, "width=(90 + i % 5 * 30) flex-shrink=0", false),
    ] {
        let source = format!(
            "component App:\n  view:\n    list virtualized=true {list}:\n      for i in range(99) key=i:\n        view {item}:\n          text `${{i}}`\n"
        );
        let compiled = contract::compile(&source).unwrap();
        let plan = Plan::new(&compiled);
        let window = *windows(&plan).values().next().unwrap();
        assert!(window.measured, "{list}");
        let mut selection = Selection::default();
        selection.include_flags(window);
        assert_eq!(
            release(true, selection).contains("'keydown'"),
            keys,
            "{list}"
        );
    }
}

#[test]
fn a_list_that_opens_at_its_end_carries_no_code_of_a_snapping_one() {
    let plain = Selection {
        element: true,
        proven: true,
        holds_end: true,
        ..Selection::default()
    };
    let write = "state.edited)port.scrollTo({top:end,behavior:'instant'});\n}";
    assert!(release(true, plain).contains(write));
    let snaps = Selection {
        snaps: true,
        ..plain
    };
    assert!(!release(true, snaps).contains(write));
}

#[test]
fn each_word_that_a_strip_from_the_right_changes_is_in_a_script() {
    let strip = Selection {
        element: true,
        proven: true,
        estimated: true,
        across: true,
        padded: true,
        scroll: true,
        holds_end: true,
        ..Selection::default()
    };
    let mut scripts = turned(include_str!("../reveal-row.js").into(), true);
    for (snaps, glides, document) in [
        (false, false, true),
        (false, true, false),
        (true, false, false),
    ] {
        let page = Selection {
            snaps,
            glides,
            document,
            ..strip
        };
        scripts += &release(true, page);
    }
    for (from, _) in LEFTWARD {
        assert!(scripts.contains(from), "{from}");
    }
}

#[test]
fn a_list_with_a_computed_or_relative_height_is_windowed() {
    for (height, windowed) in [
        ("height=360", true),
        ("height=max(180, size - 200)", true),
        ("height=`${size}px`", true),
        (r#"height="50%""#, true),
        (r#"height="calc(100vh - 56px)""#, true),
        ("max-height=360", true),
        ("max-height=(size / 2)", true),
        (r#"height="fit-content" flex-grow=1"#, false),
    ] {
        let source = format!(
            r#"component App
  state size = 600
  action grow
    size = 800
  view
    column height=700
      button "Grow" press=grow
      list virtualized=true {height} estimated-item-height=36
        for i in range(200) key=i
          row height=36
            text i.toString()
"#
        );
        let compiled = contract::compile(&source).unwrap();
        assert_eq!(
            !windows(&Plan::new(&compiled)).is_empty(),
            windowed,
            "{height}"
        );
    }
}

#[test]
fn a_list_that_scrolls_with_the_page_is_windowed_under_content_sized_ancestors() {
    for (wrapper, windowed) in [
        ("", true),
        (r#"max-height="max-content""#, true),
        (r#"max-height="min-content""#, true),
        (r#"height="fit-content""#, true),
        (r#"max-height=" None ""#, true),
        ("max-height=400", false),
        ("height=400", false),
    ] {
        let source = format!(
            r#"component App
  view
    column {wrapper}
      list virtualized=true estimated-item-height=36 display="block" max-height="none"
        for i in range(200) key=i
          row height=36
            text i.toString()
"#
        );
        let compiled = contract::compile(&source).unwrap();
        let plan = Plan::new(&compiled);
        let document = windows(&plan).values().any(|window| window.document);
        assert_eq!(document, windowed, "{wrapper}");
    }
}

#[test]
fn a_short_list_written_out_in_the_source_is_not_windowed() {
    let written = |count: usize| {
        let items: Vec<_> = (0..count).map(|i| i.to_string()).collect();
        format!("[{}]", items.join(", "))
    };
    // 27 rows of 36 pixels cover the 960 that the HTML allows for, and it holds one row more.
    for (height, items, windowed) in [
        ("max-height=360", written(28), false),
        ("max-height=360", written(29), true),
        ("max-height=360", "items".to_owned(), true),
        ("height=360", written(3), true),
    ] {
        let source = format!(
            r#"component App
  state items = [1, 2, 3]
  action add
    items = items.concat([items.length])
  view
    column
      button "Add" press=add
      list virtualized=true {height} estimated-item-height=36
        for i in {items} key=i
          row height=36
            text i.toString()
"#
        );
        let compiled = contract::compile(&source).unwrap();
        assert_eq!(
            !windows(&Plan::new(&compiled)).is_empty(),
            windowed,
            "{height} {items}"
        );
    }
}

#[test]
fn a_shared_component_brings_its_image_and_its_button_to_the_row() {
    for (body, found) in [
        (r#"image "/a.png" alt=label"#, (true, false)),
        (r#"image "symbol:star" alt=label"#, (false, false)),
        (
            "button press=pick(label) appearance=\"none\"\n        text label user-select=\"none\"",
            (false, true),
        ),
        (r#"text label user-select="none""#, (false, false)),
    ] {
        let source = format!(
            r#"component App
  state picked = ""
  action pick(label: string)
    picked = label
  view
    column
      list virtualized=true height=360 estimated-item-height=36 listStyle="none"
        for i in range(200) key=i
          row
            Card(label=i.toString(), pick=pick)
      Card(label="a", pick=pick)
      Card(label="b", pick=pick)

component Card(label: string, pick: action(string))
  view
    row
      {body}
"#
        );
        let compiled = contract::compile(&source).unwrap();
        assert_eq!(compiled.component_defs.len(), 1, "{body}");
        let plan = Plan::new(&compiled);
        let window = windows(&plan).values().next().unwrap();
        assert_eq!((window.image_rows, window.pins), found, "{body}");
    }
}

#[test]
fn kept_ports_follows_the_published_measured_lists() {
    let fixture = include_str!("../../../apps/web-fixture/list-window/app.contract");
    let measured = fixture.replace("row height=96", "row height=(position == 0 ? 100 : 96)");
    let element = measured.replace("max-height=\"none\"", "height=480 overflow-y=\"auto\"");
    let list = element.find("          list virtualized=").unwrap();
    let pruned = format!(
        "{}          if false\n{}          else\n            view\n",
        &element[..list],
        element[list..]
            .lines()
            .map(|line| format!("  {line}\n"))
            .collect::<String>()
    );
    for (name, source, ports) in [
        ("fixed", fixture, (false, false)),
        ("pruned", &pruned, (false, false)),
        ("element", &element, (true, false)),
        ("document", &measured, (true, true)),
    ] {
        let compiled = contract::compile(source).unwrap();
        let mut plan = Plan::new(&compiled);
        if name == "pruned" {
            let (&site, _) = windows(&plan).first_key_value().unwrap();
            let arm = plan.node(NodesId(site as u32)).arm.unwrap();
            let region = plan.arm(arm).region;
            let other = plan
                .region(region)
                .arms
                .iter()
                .position(|id| id != arm)
                .unwrap();
            plan.facts.route_arms = Some(BTreeMap::from([(region.0, other)])).into();
        }
        assert_eq!(kept_ports(&plan, false), Some(ports), "{name}");
    }
}

#[test]
fn seeded_short_enclosing_repeat_excludes_measured_window() {
    let compiled = contract::compile(include_str!(
        "../../tests/fixtures/list-window/nested.contract"
    ))
    .unwrap();
    let plan = Plan::new(&compiled);
    assert_eq!(windows(&plan).len(), 1);
    let qualified =
        |instances| crate::resource::repeat_keys_qualified(&plan, instances, &Default::default());
    assert!(qualified(true));
    assert!(!qualified(false));
    assert_eq!(kept_ports(&plan, qualified(true)), Some((true, false)));
    assert_eq!(
        kept_ports(&plan, qualified(false)),
        None,
        "a measured window under a short repeat cannot use the holder"
    );
}

#[test]
fn kept_height_selection_follows_routing_and_estimates() {
    for (routed, list, expected) in [
        (true, selection(true), true),
        (true, selection(false), false),
        (true, Selection::default(), false),
        (false, selection(true), false),
    ] {
        assert!(
            has_holder(&release(routed, list), expected),
            "routed={routed}, measured={}: expected holder={expected}",
            list.estimated
        );
    }
}

#[test]
fn seeded_kept_height_selection_refuses_missing_and_extra_holders() {
    let measured = selection(true);
    assert!(!has_holder(&release(false, measured), true));
    assert!(!has_holder(&release(true, measured), false));
}

#[test]
fn only_a_listbox_with_supplied_keys_carries_the_search_of_its_options() {
    for (list, carries) in [
        ("id=\"other\"", true),
        ("id=\"other\" keydown=hear", false),
        ("id=\"popup\"", false),
        ("id=\"other\" aria-activedescendant=\"field\"", false),
    ] {
        let controls = if list == "id=\"popup\"" {
            "aria-controls=\"popup\""
        } else {
            ""
        };
        let source = format!(
            r#"component App:
  state last = ""
  action hear(key: string):
    last = key
  view:
    column:
      input id="field" aria-label=last {controls}
      list virtualized=true role="listbox" height=96 estimated-item-height=24 {list}:
        for i in range(200) key=i:
          text i.toString() height=24 user-select="none" role="option"
"#
        );
        let html = crate::expr_tests::build(&source).unwrap();
        for code in ["_options=", "selectionchange"] {
            assert_eq!(html.contains(code), carries, "{list} {code}");
        }
    }
}

#[test]
fn plain_windows_keep_their_markup_and_widget_positions_respect_the_author() {
    let source = r#"component App:
  state count = 200
  action add:
    count = count + 1
  view:
    column:
      button "Add" press=add
      list virtualized=true height=48 estimated-item-height=24:
        for i in range(count) key=i:
          text i.toString() height=24
"#;
    let build = crate::expr_tests::build;
    for role in ["", r#"role="list""#] {
        let html = build(&source.replace("list virtualized", &format!("list {role} virtualized")))
            .unwrap();
        assert!(!html.contains("windowPlaced"));
        let rows = (0..3).map(|i| format!(
            r#"<div role="listitem" aria-posinset="{}" aria-setsize="200" data-window-item="{i}:0" style="position:absolute;inset-inline:0;top:{}px"><div data-k="n4" style="height:24px;">{i}</div></div>"#,
            i + 1, i * 24
        )).collect::<String>();
        assert!(html.contains(&format!(
            r#"<div data-k="window-rail" style="position:relative;overflow-anchor:none;flex:none;height:4800px">{rows}</div>"#
        )));
    }
    let changing = source.replace(
        "list virtualized",
        r#"list role=(count == 200 ? "listbox" : "list") virtualized"#,
    );
    assert!(build(&changing).unwrap_err().contains("fixed role"));
    for (role, child) in [
        ("listbox", "option"),
        ("tree", "treeitem"),
        ("menu", "menuitem"),
        ("tablist", "tab"),
        ("radiogroup", "radio"),
        ("feed", "article"),
        ("grid", "row"),
        ("treegrid", "row"),
    ] {
        let (list, row) = if child == "row" {
            (" aria-rowcount=300", "aria-rowindex=20")
        } else {
            ("", "aria-posinset=20 aria-setsize=300")
        };
        let app = source
            .replace(
                "list virtualized",
                &format!(r#"list role="{role}"{list} virtualized"#),
            )
            .replace(
                "height=24\n",
                &format!("height=24 role=\"{child}\" {row}\n"),
            );
        let html = build(&app).unwrap();
        let markup = html.rsplit_once("<script").unwrap().0;
        assert_eq!(markup.matches(r#"role="none""#).count(), 3, "{role}");
        let count = |attr: &str| markup.matches(attr).count();
        if child == "row" {
            assert_eq!(count(" aria-"), 4);
            assert_eq!(count(r#"aria-rowcount="300""#), 1);
            assert_eq!(count(r#"aria-rowindex="20""#), 3);
        } else {
            assert_eq!(count(" aria-"), 6);
            assert_eq!(count(r#"aria-posinset="20""#), 3);
            assert_eq!(count(r#"aria-setsize="300""#), 3);
        }
    }
}

#[test]
fn a_window_of_sections_keeps_its_section_positions_under_a_widget_role() {
    for role in ["listbox", "grid"] {
        let html = crate::expr_tests::build(&format!(
            r#"component App:
  state groups = [0, 1, 2, 3, 4, 5]
  action swap:
    groups = [5, 4]
  view:
    column:
      button "Swap" press=swap
      list listStyle="inset-grouped" role="{role}" virtualized=true height=400 estimated-item-height=160:
        for s in groups key=s:
          section:
            for i in range(2) key=i:
              row min-height=60:
                text `Item ${{s}}.${{i}}`
"#
        ))
        .unwrap();
        assert!(html.contains(r#"<div data-section-pos="1""#), "{role}");
        for absent in ["data-window-pos", "windowPlaced", "<section aria-"] {
            assert!(!html.contains(absent), "{role}: {absent}");
        }
    }
}

#[test]
fn a_constant_role_can_come_from_a_derive_or_a_component() {
    let manifest = include_str!("../../../apps/web-fixture/expr/app.json");
    let list = |role: &str, count: &str| {
        format!(
            r#"list role={role} virtualized=true height=48 estimated-item-height=24:
        for i in range({count}) key=i:
          text i.toString() role="option" height=24
"#
        )
    };
    let live = format!(
        r#"component App:
  state count = 20
  derive kind = "listbox"
  action add:
    count = count + 1
  view:
    column:
      button "Add" press=add
      {}"#,
        list("kind", "count")
    );
    let shared = format!(
        r#"component App:
  view:
    column:
      Options(kind="listbox")
component Options(kind: string):
  view:
    column:
      {}"#,
        list("kind", "20")
    );
    for (name, source) in [("derive", live), ("component", shared)] {
        for development in [false, true] {
            let (dir, result) = crate::tests::build_app(manifest, &source, development);
            assert_eq!(
                result.exit_code, 0,
                "{name} {development}: {:?}",
                result.findings
            );
            let html = std::fs::read_to_string(dir.path().join("out/index.html")).unwrap();
            let slot = r#"<div role="none" data-window-pos="#;
            assert_eq!(html.matches(slot).count(), 3, "{name} {development}");
        }
    }
}

#[test]
fn only_a_smooth_reveal_of_a_measured_row_selects_the_glide() {
    let smooth = r#", behavior="smooth""#;
    for (command, list, height, glides) in [
        (
            format!(r#"scrollIntoView("rows", 50{smooth})"#),
            "",
            "",
            true,
        ),
        (
            r#"scrollIntoView("rows", 50)"#.into(),
            r#"scroll-behavior="smooth""#,
            "",
            true,
        ),
        (r#"scrollIntoView("rows", 50)"#.into(), "", "", false),
        (
            r#"scrollIntoView("rows", 50, behavior="instant")"#.into(),
            "",
            "",
            false,
        ),
        (
            format!(r#"scrollIntoView("rows", 50{smooth})"#),
            "",
            "height=36",
            false,
        ),
        (format!(r#"scrollIntoView("go"{smooth})"#), "", "", false),
        // The word alone, as text of the page, asks for nothing.
        (
            r#"scrollIntoView("rows", 50)"#.into(),
            r#"aria-label="smooth""#,
            "",
            false,
        ),
        (
            r#"scrollIntoView("rows", 50)"#.into(),
            r#"scroll-behavior="auto""#,
            "",
            false,
        ),
    ] {
        let source = format!(
            r#"component App
  action go
    {command}
  view
    column
      button "Go" press=go id="go"
      list id="rows" virtualized=true height=360 {list}
        for i in range(200) key=i
          row {height}
            text i.toString()
"#
        );
        let compiled = contract::compile(&source).unwrap();
        let case = format!("{command} {list} {height}");
        assert_eq!(super::glides(&Plan::new(&compiled)), glides, "{case}");
        let runtime = release(
            false,
            Selection {
                glides,
                ..selection(true)
            },
        );
        assert_eq!(runtime.contains("state.glide"), glides, "{case}");
    }
}

#[test]
fn a_list_that_holds_its_end_selects_the_code_for_it() {
    let source = |policy: &str| {
        format!(
            r#"component App:
  state count = 20
  action add:
    count = count + 1
  view:
    column:
      button "Add" press=add
      list virtualized=true {policy} height=200 estimated-item-height=40:
        for i in range(count) key=i:
          text i.toString() height=40
"#
        )
    };
    for (policy, bits) in [
        (r#"scroll-start="end" scrollFollowEnd=true"#, "windowHold:3"),
        (r#"scroll-start="end""#, "windowHold:1"),
        ("scrollFollowEnd=true", "windowHold:2"),
    ] {
        let html = crate::expr_tests::build(&source(policy)).unwrap();
        assert!(html.contains(bits), "{policy} does not emit {bits}");
        assert!(html.contains("function windowStay"), "{policy}");
    }
    // The defaults, written out, cost nothing.
    let plain = crate::expr_tests::build(&source("")).unwrap();
    assert!(!plain.contains("windowStay") && !plain.contains("windowHold"));
    let written = source(r#"scroll-start="start" scrollFollowEnd=false"#);
    assert_eq!(crate::expr_tests::build(&written).unwrap(), plain);
    // An ordinary scroll has no window. The browser leaves its reader in place.
    let scroll = source("").replace(
        "list virtualized=true  height=200 estimated-item-height=40",
        "scroll scrollFollowEnd=true height=200",
    );
    assert!(!crate::expr_tests::build(&scroll)
        .unwrap()
        .contains("windowHold"));
}

#[test]
fn row_heights_guide_a_jump_before_measurement() {
    let check = r#"
const document={fonts:r},port={scrollTop:0},rail={style:{}};
const state={port,node:port,rail,slots:new Map(),pitch:30,heightField:1,queue(){}};
measuredWindowExtent(state,r,r,{},r);
const key=item=>item[0],draw=()=>{throw Error('read a dormant view')};
function load(data){
  const rows=windowEach(data,key,draw,[''],'n1',0,true);
  state.keys=rows._same.index;
  state.next=rows;
  state.revise(rows,null,0,0);
  return rows;
}
function verify(offsets){
  for(let i=0;i<offsets.length;i++){
    if(state.offsetAt(i)!==offsets[i]||state.rowAt(offsets[i])!==i)throw Error('offset '+i+' '+state.offsetAt(i));
    if(i>0&&state.rowAt(offsets[i]-1)!==i-1)throw Error('row '+i);
  }
}
const data=[[1,10],[2,36],[3,22]];
const rows=load(data);
verify([0,10,46,68]);
const slot={parentElement:rail,firstElementChild:{dataset:{k:rows[1].key}}};
state.resize([{target:slot,contentRect:{height:40}}]);
state.revise(rows,null,0,0);
verify([0,10,50,72]);
load(data);
verify([0,10,50,72]);
load([[1,40],[2,15]]);
verify([0,40,55]);
load([[1,40],[2,0]]);
verify([0,30,60]);
load([[1,10],[2,Number.MAX_SAFE_INTEGER]]);
verify([0,30,60]);
load([]);
verify([0]);
const large=Array.from({length:65537},(_,i)=>[i,12]);
Object.defineProperty(large[0],1,{get(){throw Error('scanned oversized input')}});
load(large);
verify([0,30,60]);
"#;
    for mixed in [false, true] {
        let runtime = release(
            false,
            Selection {
                lazy: true,
                height_field: true,
                indexed: mixed,
                variable_estimate: mixed,
                resize_pitch: mixed,
                ..selection(true)
            },
        );
        let check = check.replace("key=item", if mixed { "key=([item])" } else { "key=item" });
        crate::tests::run_js(&format!(
            "const r={{addEventListener(){{}}}},addEventListener=()=>{{}};{runtime}{check}"
        ));
    }
}

#[test]
fn only_direct_item_heights_supply_window_estimates() {
    let source = r#"type Row = { id: number, h: number }
source entries() -> Row[100]:
  url "https://example.org/rows"
component App:
  resource rows = entries() as shape Row[100] else empty()
  view:
    list virtualized=true height=400 estimated-item-height=30:
      for item in rows key=item.id:
        row height=item.h padding=2 box-sizing="border-box":
          text "${item.id}"
"#;
    for (from, to, expected) in [
        ("item.h", "item.h", Some(1)),
        ("item.h", "(item.h + 1)", None),
        ("border-box", "content-box", None),
    ] {
        let compiled = contract::compile(&source.replace(from, to)).unwrap();
        let plan = Plan::new(&compiled);
        let window = *windows(&plan).values().next().expect(to);
        assert_eq!(window.height_field, expected, "{to}");
        let mut selection = Selection::default();
        selection.include_flags(window);
        assert_eq!(
            release(false, selection).contains("windowHeightField"),
            expected.is_some()
        );
    }
}
