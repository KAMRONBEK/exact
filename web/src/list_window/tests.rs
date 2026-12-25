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
        false,
        (false, false, false),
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
        (r#"scroll-snap-type="y mandatory""#, "row height=36", none),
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
            plan.facts.route_arms = Some(BTreeMap::from([(region.0, other)]));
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
