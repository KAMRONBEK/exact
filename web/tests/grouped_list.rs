use std::fmt::Write;
use std::path::Path;

const SECTION_ROWS: [usize; 3] = [1, 2, 9];
const KEYED_ROWS: [&str; 2] = ["first", "last"];

fn matrix_shape() -> Vec<[usize; 4]> {
    let mut sections = Vec::new();
    for header in 0..=1 {
        for footer in 0..=1 {
            for rows in SECTION_ROWS {
                sections.push([header, footer, rows.div_ceil(3), rows]);
            }
        }
    }
    sections.push([0, 0, 0, KEYED_ROWS.len()]);
    sections
}

fn source(style: &str, cardless: bool) -> String {
    let entries = serde_json::to_string(&KEYED_ROWS).unwrap();
    let mut source = format!(
        "component App:\n  derive entries = {entries}\n  state presses = 0\n  action record:\n    presses = presses + 1\n  view:\n    column:\n      scroll height=420:\n",
    );
    writeln!(
        source,
        "        list testId=\"grouped\" listStyle=\"{style}\":"
    )
    .unwrap();
    let surface = if cardless {
        " background-color=\"transparent\""
    } else {
        ""
    };
    for header in [false, true] {
        for footer in [false, true] {
            for count in SECTION_ROWS {
                writeln!(source, "          section{surface}:").unwrap();
                if header {
                    source.push_str("            header:\n              text \"Header\"\n");
                }
                for index in 0..count {
                    let tag = ["button press=record", "link href=\"#end\"", "row"][index % 3];
                    writeln!(source, "            {tag} testId=\"row-{index}\":\n              text \"Row {index}\"").unwrap();
                }
                if footer {
                    source.push_str("            footer:\n              text \"Footer\"\n");
                }
            }
        }
    }
    writeln!(source, "          section{surface}:").unwrap();
    source.push_str(
        "            for entry in entries key=entry:\n              row testId=`entry-${entry}`:\n                text entry\n",
    );
    source
}

/// Rows with artwork before the title, and rows that hide one line, in both directions.
fn titles() -> String {
    let mut source = String::from(
        r#"component App:
  state wide = false
  state open = false
  action widen:
    wide = !wide
  action edit:
    open = !open
  view:
    column:
      button "Widen" press=widen testId="widen"
      button "Edit" press=edit testId="edit"
"#,
    );
    for dir in ["ltr", "rtl"] {
        writeln!(
            source,
            r#"      list listStyle="inset-grouped" direction="{dir}" testId="{dir}":"#
        )
        .unwrap();
        source.push_str(
            r#"        section:
          row testId="deck" border-bottom-width=(open ? 0 : none):
            view width=(wide ? 40 : 24) height=36 background-color="AccentColor"
            text "Vocabulary"
          if open:
            row testId="editor":
              text "Name"
          row testId="lines":
            view width=(wide ? 40 : 24) height=36:
              image "/cover.png" alt="" width=20 height=20
            column:
              text "Grammar"
              text "12 cards"
          button press=edit testId="valued":
            view width=(wide ? 40 : 24) height=36 border-radius=18:
              text "A"
            text "Verbs" white-space="nowrap" overflow="hidden"
            text "8"
          row testId="padded" border-bottom-width=none:
            view width=(wide ? 40 : 24) height=36 background-color="AccentColor"
            column padding-left=20 align-items="center" flex=1 min-width=0:
              text "Adverbs"
          row testId="wrapped":
            view width=(wide ? 40 : 24) height=36 background-color="AccentColor"
            text "Adjectives that stand after their noun and need more than one line in this row, whatever the width of the page around the list" padding=12 text-align="center" overflow="hidden" flex=1 min-width=0
          row testId="placed" position="relative":
            view width=(wide ? 40 : 24) height=36 background-color="AccentColor"
            text "Pronouns"
          row testId="badged":
            view width=(wide ? 40 : 24) height=36 position="relative" background-color="AccentColor":
              text "1" position="absolute" top=0 right=0
            text "Prefixes"
          row testId="hung":
            view width=(wide ? 40 : 24) height=36 background-color="AccentColor"
            text "Particles"
            text "3" position="absolute" top=0 right=0
          row testId="above":
            view width=36 height=36 background-color="AccentColor"
            text "Above"
          row testId="below" border-top-width=0:
            text "Below"
"#,
        );
    }
    source
}

fn edges(hidden: usize) -> String {
    let mut source = String::from(
        r#"component App:
  view:
    list listStyle="inset-grouped" testId="grouped":
      section margin-top=7 margin-bottom=9:
        row testId="before" padding-left=23 border-bottom-color="tomato":
          text "Before"
"#,
    );
    for i in 0..hidden {
        writeln!(source, "        row display=\"none\" testId=\"hide-{i}\":").unwrap();
        source.push_str("          text \"Hidden\"\n");
    }
    source.push_str(
        r#"        row testId="top" border-top-style="none" padding-left=23 border-bottom-color="tomato":
          text "Authored top"
        row testId="bottom" border-bottom-style="none":
          text "Authored bottom"
        row testId="last":
          text "[data-exact-grouped-row]"
"#,
    );
    source
}

#[test]
fn grouped_list_refuses_an_unexpressed_next_shown_edge() {
    let temp = tempfile::tempdir().unwrap();
    let app = app(temp.path());
    for development in [false, true] {
        let out = temp.path().join(format!("refused-{development}"));
        let result = publish(&app, &out, &edges(3), development);
        assert_eq!(result.exit_code, 1, "{:?}", result.findings);
        assert_eq!(result.findings.len(), 1, "{:?}", result.findings);
        assert!(result.findings[0]
            .message
            .contains("groupedListNextShownEdge"));
        assert!(result.findings[0].range.is_some());
        assert!(!out.exists());
    }
}

fn publish(app: &Path, out: &Path, source: &str, development: bool) -> exact_op::Envelope {
    std::fs::write(app.join("app.contract"), source).unwrap();
    exact_static_web::build(&exact_static_web::Build {
        app: app.into(),
        out: out.into(),
        development,
        fragment: None,
    })
}

fn app(path: &Path) -> std::path::PathBuf {
    let app = path.join("app");
    std::fs::create_dir(&app).unwrap();
    std::fs::write(
        app.join("app.json"),
        include_str!("../../apps/hello/app.json"),
    )
    .unwrap();
    app
}

#[test]
fn grouped_header_title_inherits_the_section_font_on_the_web() {
    let temp = tempfile::tempdir().unwrap();
    let out = temp.path().join("site");
    let source = r#"component App:
  view:
    list listStyle="inset-grouped":
      section:
        header:
          row:
            text "Books"
            box flex=1
            text "3 of 8"
        row:
          text "One"
"#;
    let result = publish(&app(temp.path()), &out, source, false);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let html = std::fs::read_to_string(out.join("index.html")).unwrap();
    assert!(html.contains(">Books</h2>"));
    assert!(html.contains("header>div>:is(h1,h2,h3,h4,h5,h6):first-child){font:inherit}"));
}

#[test]
fn grouped_list_publishes_generated_shapes() {
    let temp = tempfile::tempdir().unwrap();
    let app = app(temp.path());
    let mut failures = Vec::new();
    let mut published = 0;
    for development in [false, true] {
        for style in ["inset-grouped", "grouped", "plain"] {
            for cardless in [false, true] {
                let case = format!("{style}-{cardless}-{development}");
                let out = temp.path().join(&case);
                let grouped =
                    source(style, cardless).replacen("text \"Header\"", "strong \"Header\"", 1);
                let result = publish(&app, &out, &grouped, development);
                if result.exit_code == 0 && out.join("index.html").is_file() {
                    let html = std::fs::read_to_string(out.join("index.html")).unwrap();
                    assert_eq!(
                        html.contains("section>header>strong"),
                        style != "plain",
                        "{case}"
                    );
                    let sections = matrix_shape();
                    let rows = sections.iter().map(|s| s[3]).sum::<usize>();
                    assert_eq!(html.matches(" role=\"listitem\"").count(), rows, "{case}");
                    assert_eq!(
                        html.matches(" role=\"list\"").count(),
                        sections.len(),
                        "{case}"
                    );
                    published += 1;
                } else {
                    let distinct = result
                        .findings
                        .iter()
                        .map(|d| d.message.as_str())
                        .collect::<std::collections::BTreeSet<_>>();
                    failures.push(format!("{case}: exit {}, {distinct:?}", result.exit_code));
                }
            }
        }
    }
    assert_eq!(published, 12, "{}", failures.join("\n"));
}

#[test]
#[ignore = "publishes both modes for the Chromium grouped-list check"]
fn grouped_list_browser_products() {
    let out = std::path::PathBuf::from(std::env::var_os("EXACT_GROUPED_OUT").unwrap());
    let temp = tempfile::tempdir().unwrap();
    let app = app(temp.path());
    let endpoint = std::env::var("EXACT_GROUPED_SOURCE").unwrap();
    let mut results = std::collections::BTreeMap::new();
    for development in [false, true] {
        let mut emit = |case: String, source: String| {
            let shape = ["inset-grouped-", "grouped-", "plain-"]
                .iter()
                .any(|prefix| case.starts_with(prefix))
                .then(matrix_shape);
            let product = out.join(&case);
            let result = publish(&app, &product, &source, development);
            if result.exit_code != 0 {
                assert!(
                    !product.exists(),
                    "refused publication left files for {case}"
                );
            }
            results.insert(
                case,
                serde_json::json!({
                    "status": result.exit_code,
                    "shape": shape,
                    "findings": result.findings,
                    "result": result.result,
                }),
            );
        };
        emit(
            format!("header-controls-{development}"),
            r#"component App:
  state filter = "all"
  action pick(value: string):
    filter = value
  action clear:
    filter = "all"
  view:
    list listStyle="inset-grouped" width=390 height=600:
      section:
        header:
          if filter == "all":
            row:
              text "Books" aria-level=3
              box flex=1
              button "Clear" press=clear
        row:
          text "One"
      section:
        header:
          row:
            text "Authors" font-size=21 font-weight=800
            box flex=1
            select value=filter change=pick aria-label="Filter":
              option "All" value="all"
              option "New" value="new"
        row:
          text "Two"
"#
            .into(),
        );
        let repeated = r#"component App:
  state deep = true
  action toggle:
    deep = !deep
  view:
    list listStyle="inset-grouped":
      for item in ["Books", "Authors"] key=item:
        section:
          header:
            row:
              text item id=`h-${item}` role=(deep ? "heading" : "none") aria-level=(deep ? 3 : 2)
              box flex=1
              button "Toggle" press=toggle
          row:
            text "One"
"#;
        emit(format!("header-ids-{development}"), repeated.into());
        emit(
            format!("header-literal-{development}"),
            repeated.replace("`h-${item}`", "\"title\""),
        );
        let window = r#"component App:
  state listed = true
  state groups = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19]
  action swap:
    listed = false
    groups = [12, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 0, 13, 14, 15, 16, 17, 18, 19]
  action toggle:
    listed = !listed
  view:
    column:
      button "Toggle" press=toggle
      button "Swap" press=swap testId="swap"
      list listStyle="inset-grouped" virtualized=true height=400 estimated-item-height=160 role=(listed ? "list" : "group"):
        for s in groups key=s:
          section:
            for i in range(2) key=i:
              row min-height=60:
                text `Item ${s}.${i}`
"#;
        emit(format!("window-{development}"), window.into());
        let head = window.find("      list listStyle").unwrap();
        let (list, rows) = window[head..].split_once('\n').unwrap();
        let list = list.trim_start();
        let supplied = format!(
            "{}      Cards(listed=listed):\n{rows}      Cards(listed=!listed):\n{rows}component Cards(listed: bool):\n  slot\n  view:\n    {list}\n      children\n",
            &window[..head]
        );
        emit(format!("window-supplied-{development}"), supplied);
        let design = app.join("app.forma");
        std::fs::write(
            &design,
            "forma notes

axes
  density = roomy | compact

theme
  noteGap = 50px
    when density=compact: 10px
  edge = 50px
    when density=compact: 0px
",
        )
        .unwrap();
        let mut margins = String::from(
            "component App:\n  state compact = true\n  view:\n    column width=400:\n",
        );
        for footer in [
            "margin-bottom=50",
            "margin-bottom=10",
            r#"margin-bottom=50 display="none""#,
            r#"margin-bottom="noteGap" -exact-mode="density=compact""#,
            r#"margin-bottom="edge" -exact-mode=(compact ? "density=compact" : "density=roomy")"#,
            r#"margin-bottom="calc(60px - 20%)""#,
        ] {
            for window in ["", " virtualized=true estimated-item-height=120"] {
                margins.push_str(&format!(
                    r#"      list listStyle="inset-grouped"{window} height=180:
        for day in range(2) key=day:
          section:
            row min-height=98:
              text "Day"
            footer {footer}:
              text "Note"
"#
                ));
            }
        }
        emit(format!("footer-margin-{development}"), margins);
        std::fs::remove_file(design).unwrap();
        emit(
            format!("static-{development}"),
            r#"routes nav:
  home "/" render=build
  detail "/detail" render=build
  notfound render=build
component App:
  state shown = true
  action toggle:
    shown = !shown
  action follow(url: string):
    nav = replace(nav, url)
  view:
    main navigationKey=`${top(nav).id}` navigate=follow:
      link "Details" href="/detail"
      if top(nav).name == "home":
        button "Toggle" press=toggle testId="toggle"
        list listStyle="grouped" testId="static":
          section:
            header:
              if shown:
                text "Title"
            row:
              text "Unchanged"
      else:
        text "Details"
"#
            .into(),
        );
        emit(
            format!("fixed-{development}"),
            r#"component App:
  state shown = true
  action toggle:
    shown = !shown
  view:
    column:
      button "Toggle" press=toggle testId="toggle"
      list listStyle="grouped" testId="short" virtualized=true estimated-item-height=80 height=240:
        for i in range(12) key=i:
          section:
            header height=8 padding=0:
              if shown && i == 0:
                text "Title"
            row height=56:
              text "Unchanged"
"#
            .into(),
        );
        for kind in ["whole", "window"] {
            // Only a virtualized list scrolls to a row by key.
            let (window, jump) = if kind == "window" {
                (
                    " virtualized=true estimated-item-height=120",
                    r#"scrollIntoView("list", day, block="start")"#,
                )
            } else {
                ("", "selected = day")
            };
            let days = |head: &str, label: &str, component: &str| {
                format!(
                    r#"component App:
  state selected = 0
  state days = 60
  state added = 0
  action add:
    added = 3
    selected = -1
  action choose(day: number):
    selected = day
  action jump(day: number):
    {jump}
  action count(n: number):
    days = n
  view:
    column width=400:
      button "Jump" press=jump(45) testId="jump"
      button "Fewer" press=count(20) testId="fewer"
      button "More" press=count(70) testId="more"
      button "Add" press=add testId="add"
      list id="list" listStyle="inset-grouped"{window} height=500 testId="list":
        for day in range(days) key=day:
          section testId=`day-${{day}}`:
{head}            row:
              button `Day ${{day + 1}}` press=choose(day) testId=`choose-${{day}}`
            for i in range(day == 3 ? added : 0) key=i:
              row:
                text `Entry ${{i}}`
{label}            footer:
              if selected == day:
                text "Includes new cards"
{component}"#
                )
            };
            let header = days("            header:\n              if selected == day:\n                text `Week ${day}`\n", "", "");
            let (header, _) = header.split_once("            footer:").unwrap();
            emit(format!("heading-{kind}-{development}"), header.to_owned());
            emit(format!("optional-{kind}-{development}"), days("", "", ""));
            emit(
                format!("optional-headed-{kind}-{development}"),
                // A row whose component has a state is built before it comes into view.
                days(
                    "            header:\n              text `Week ${day}`\n",
                    "            row:\n              Visits()\n",
                    "component Visits:\n  state visits = 0\n  view:\n    text `${visits} visits`\n",
                ),
            );
        }
        for word in ["", " compact"] {
            let days = r#"
        section:
          header testId="heading":
            strong "This week and the weeks before it"
          row testId="card-0":
            text "One"
          footer:
            text "Note"
        section:
          row testId="card-1":
            text "Two"
        section:
          row testId="card-2":
            text "Three"
        section:
          header testId="ordinary":
            text "Data source"
          row testId="card-3":
            text "Four"
        section:
          header testId="medium" font-weight=500:
            strong "This week"
          row:
            text "Five"
"#;
            let looped = r#":
        for s in range(20) key=s:
          section:
            row min-height=60 testId=`loop-${s}`:
              text `Item ${s}`
"#;
            let name = word.trim();
            emit(
                format!("look-days{name}-{development}"),
                format!("component App:\n  view:\n    column width=260:\n      list listStyle=\"inset-grouped{word}\" testId=\"list\":{days}"),
            );
            for window in ["", " virtualized=true estimated-item-height=84"] {
                let kind = if window.is_empty() { "whole" } else { "window" };
                emit(
                    format!("look-{kind}{name}-{development}"),
                    format!("component App:\n  view:\n    column width=400:\n      list listStyle=\"inset-grouped{word}\"{window} height=400 testId=\"list\"{looped}"),
                );
            }
        }
        emit(
            format!("window-route-{development}"),
            r#"routes nav:
  home "/" render=build
  detail "/detail" render=request
  notfound render=build
component App:
  state listed = true
  action change:
    listed = !listed
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=`${top(nav).id}` navigate=follow:
      link "Details" href="/detail"
      if top(nav).name == "home":
        button "Change" press=change
        list listStyle="inset-grouped" virtualized=true height=400 estimated-item-height=160 role=(listed ? "list" : "group"):
          for i in range(20) key=i:
            section:
              row min-height=120:
                text `Item ${i}`
"#
            .into(),
        );
        emit(
            format!("counts-{development}"),
            r#"use Badge, Count from "exact:content"
routes nav:
  home "/"
  notes "/notes"
component App:
  state unread = 128
  state open = 0
  action change:
    unread = 0
    open = 1
  view:
    main navigationKey=`${top(nav).id}`:
      button "Change" press=change
      list listStyle="inset-grouped":
        section:
          link href="/notes" testId="notes":
            text "Notes about the garden and all that grows in it"
            Count(value=unread)
          link href="/notes" testId="tasks":
            text "Tasks"
            Count(value=open)
          link href="/notes" testId="badge":
            text "Drafts" flex=1 min-width=0
            Badge(label="0", tint=none)
          link href="/notes" testId="own" text-decoration-line="underline":
            text "Own"
          row:
            text "See" flex=1
            link "Guide" href="/notes" testId="guide"
          scroll swipeContent="mail" swipeTrailing=SwipeActions(ids=["read"]):
            link href="/notes" id="mail" width="100%" flex-shrink=0 testId="swiped":
              text "Mail"
              Count(value=3)
            button "Read" id="read" width=80 flex-shrink=0 press=change
          scroll swipeContent="mail" swipeLeading=SwipeActions(ids=["read"]):
            link href="/notes" id="mail" width="100%" flex-shrink=0 testId="led":
              text "Archive"
            button "Read" id="read" width=80 flex-shrink=0 press=change
"#
            .into(),
        );
        emit(
            format!("growing-values-{development}"),
            r#"component App:
  view:
    list listStyle="inset-grouped":
      section:
        for title in ["Server", "Primary database server", "The address of the primary database server"] key=title:
          row testId=title:
            text title
            text "us-west-2.internal.example.com/a/path/longer/than/any/of/the/windows/that/show/it/in/this/test/of/one/line" flex=1 min-width=0 white-space="nowrap" overflow="hidden" text-overflow="ellipsis"
"#
            .into(),
        );
        let spacing = app.join("app.forma");
        std::fs::write(&spacing, "forma gaps\n\ntheme\n  space = 40px\n").unwrap();
        emit(
            format!("window-margin-{development}"),
            window.replace(
                "section:",
                r#"section margin-top="space" margin-bottom="calc(16px + 0%)":"#,
            ),
        );
        std::fs::remove_file(spacing).unwrap();
        for (name, body) in [
            (
                "visibility",
                r#"      list listStyle="grouped":
        section:
          header:
            text "Empty"
        section:
          header:
            text "Keyed"
          for peak in (on ? ["A"].filter(p => p == "B") : ["A"]) key=peak:
            row:
              text peak
        section:
          header:
            text "Hidden"
          row role="note" aria-hidden=(!on):
            text "Map"
          row display=(on ? "flex" : "none"):
            text "Guide""#,
            ),
            (
                "roles",
                r#"      list listStyle="plain" role=(on ? "list" : "group"):
        section:
          header:
            text "Towns"
          row aria-hidden=(!on):
            text "Rome"
          row role="listitem":
            text "Oslo"
          button press=toggle:
            text "Visit"
      list listStyle="plain" role=kind:
        section:
          header:
            text "Rivers"
          row:
            text "Nile""#,
            ),
            (
                "exclusions",
                r#"      list listStyle="plain":
        section:
          header:
            text "Visibility"
          row visibility="hidden":
            text "Valley"
          row visibility=(on ? "visible" : "hidden"):
            text "Atlas"
        section:
          header:
            text "Collapse"
          row role="note" visibility="collapse":
            text "Trail"
          row role="note" visibility=(on ? "visible" : "collapse"):
            text "Map"
        section:
          header:
            text "Display"
          row display="none":
            text "Summit"
          row display=(on ? "flex" : "none"):
            text "Guide"
        section:
          header:
            text "ARIA"
          row role="note" aria-hidden=(!on):
            text "Lake"
        section:
          header:
            text "Inert"
          row role="note" inert=(!on):
            text "River""#,
            ),
            (
                "nested",
                r#"      list listStyle="plain":
        section:
          header:
            text "Places"
          list listStyle="grouped" role=(on ? "group" : "list"):
            section:
              row:
                text "Atlas""#,
            ),
            (
                "control",
                r#"      list listStyle="grouped":
        section:
          header:
            text "Places"
          button press=toggle role="listitem":
            text "Open"
          button press=toggle role=item:
            text "Close""#,
            ),
            (
                "item",
                r#"      list listStyle="grouped":
        section:
          header:
            text "Places"
          row role=item:
            text "Atlas"
          row role=(on ? "listitem" : "note"):
            text "Map"
          if on:
            row:
              text "Lake""#,
            ),
            (
                "collision",
                r#"      list listStyle="inset-grouped":
        section:
          header:
            text (on ? "Summits" : "Peaks")
          if on:
            row:
              text "Atlas"
          row:
            text "Everest""#,
            ),
        ] {
            let id = if name == "collision" {
                r#" id=(on ? "_exact_group_5" : "other")"#
            } else {
                ""
            };
            emit(
                format!("{name}-{development}"),
                format!(
                    r#"component App:
  state on = false
  derive kind = "list"
  derive item = "listitem"
  action toggle:
    on = !on
  view:
    main:
      button press=toggle{id}:
        text (on ? "Reset" : "Toggle")
{body}
"#
                ),
            );
        }
        // Two routes enable updates limited to the old and new selections.
        // A repeated header would require scoped IDs and disable that path.
        emit(
            format!("retained-{development}"),
            r#"type Window = { width: number }
routes nav:
  home "/"
  detail "/detail"
component App:
  resource viewport = exactViewport() as shape Window
  state rows = [1]
  state selected = 1
  action more:
    rows = rows.length == 1 ? [1, 2] : []
  action toggle:
    selected = selected == 1 ? 2 : 1
  view:
    column:
      text `${viewport.width}` testId="width"
      button "More" press=more testId="more"
      button "Toggle" press=toggle testId="toggle"
      list listStyle="inset-grouped" role=(selected == 1 ? "list" : "group"):
        section:
          header:
            text "Selection"
          for entry in rows key=entry:
            row:
              text (entry == selected ? "Selected" : "Other")
        for prefix in ["Row"] key=prefix:
          section:
            for entry in rows key=entry:
              row:
                text `${prefix} ${entry}`
"#
            .into(),
        );
        emit(
            format!("id-loop-{development}"),
            r#"component App:
  view:
    main:
      for item in ["_exact_group_4"] key=item:
        text "Wrong" id=item
      list listStyle="plain":
        section:
          header:
            text:
              text "High "
              text "Peaks"
          row:
            text "Atlas"
"#
            .into(),
        );
        for style in ["inset-grouped", "grouped", "plain"] {
            emit(
                format!("names-{style}-{development}"),
                format!(
                    r##"component App:
  state updated = false
  action update:
    updated = true
  view:
    main:
      list listStyle="{style}" aria-label="Destinations":
        section:
          header id="actions":
            text (updated ? "Done" : "Actions")
          button press=update:
            text "Update"
          link href="#actions":
            text "Top"
      list listStyle="{style}":
        for name in ["Peaks", "Lakes"] key=name:
          section:
            header:
              text name
            row:
              text name
            row role="note" aria-hidden=updated:
              text "Map"
            if updated:
              row role="listitem":
                text "New"
        for name in ["Islands", "Rivers"] key=name:
          section:
            header:
              if (name == "Rivers") == updated:
                text name
            row:
              text "Map"
"##
                ),
            );
            for cardless in [false, true] {
                emit(
                    format!("{style}-{cardless}-{development}"),
                    source(style, cardless),
                );
            }
        }
        emit(
            format!("fixed-inset-{development}"),
            r#"component App:
  view:
    row width=669 height=600:
      list listStyle="inset-grouped" cardInset=8 flex=1 min-width=1 margin-left=16 margin-right=16:
        section:
          header:
            text "Amount"
          row:
            text "One serving"
          row:
            text "Two servings"
          footer padding-left=7:
            text "Per person"
      column flex=1 min-width=1
"#
            .into(),
        );
        emit(
            format!("footer-role-{development}"),
            r#"component App:
  state listed = true
  state hint = false
  action toggle:
    listed = !listed
  action help:
    hint = !hint
  view:
    main:
      button "Toggle" press=toggle testId="toggle"
      button "Help" press=help testId="help"
      list listStyle="inset-grouped" role=(listed ? "list" : "group"):
        section:
          row:
            text "Name"
          footer:
            if hint:
              text "Enter a name"
"#
            .into(),
        );
        emit(
            format!("footer-{development}"),
            r#"component App:
  state name = ""
  view:
    list listStyle="inset-grouped":
      section:
        header:
          if name != "":
            text "Deck details"
        row testId="named":
          input bind=name aria-label="Deck name" testId="field"
        footer:
          if name == "":
            text "Enter a deck name"
      section:
        row testId="next":
          text "Review settings"
"#
            .into(),
        );
        emit(
            format!("symbols-{development}"),
            r#"component App:
  state presses = 0
  action record:
    presses = presses + 1
  view:
    list listStyle="inset-grouped" testId="grouped":
      section:
        button press=record testId="symbol-action":
          image "symbol:add" alt=""
          text "First" testId="symbol-title"
        button press=record gap=20 testId="spaced-action":
          image "symbol:add" alt=""
          text "Spaced" testId="spaced-title"
        row testId="sized":
          image "symbol:add" alt="" width=12 height=12
          text "Sized"
        row testId="last":
          text "Last"
"#
            .into(),
        );
        emit(format!("titles-{development}"), titles());
        emit(
            format!("bound-gap-{development}"),
            with_resource(
                &endpoint,
                r#"component App:
  state wide = true
  action change:
    wide = false
  view:
    column:
      button press=change:
        text "Change gap"
      list listStyle="inset-grouped":
        section:
          row gap=(wide ? 20 : 8) testId="bound-action":
            image "symbol:add" alt=""
            text "Bound title" testId="bound-title"
          row:
            text "Last"
"#,
            ),
        );
        let design = app.join("app.forma");
        std::fs::write(
            &design,
            "forma gaps\n\naxes\n  density = compact | roomy\n\ntheme\n  space = 8px\n    when density=roomy: 20px\n",
        )
        .unwrap();
        emit(
            format!("themed-gap-{development}"),
            r#"component App:
  view:
    list listStyle="inset-grouped" -exact-mode="density=roomy":
      section:
        row gap="space":
          image "symbol:add" alt=""
          text "Themed title"
        row:
          text "Last"
"#
            .into(),
        );
        std::fs::remove_file(design).unwrap();
        emit(format!("review-paint-{development}"), REVIEW_PAINT.into());
        emit(
            format!("replaced-{development}"),
            REVIEW_PAINT.replace("        section:\n", "        section:\n          image \"/line-fixture.svg\" alt=\"\" width=200 height=52 testId=\"replaced\"\n"),
        );
        for state in ["live", "shown", "hidden"] {
            emit(
                format!("conditional-{state}-{development}"),
                with_resource(&endpoint, &conditional(state)),
            );
        }
        emit(
            format!("metric-{development}"),
            with_resource(&endpoint, METRIC),
        );
        emit(
            format!("routes-{development}"),
            format!(
                "routes nav:\n  home \"/\" render=build:\n    detail \"/detail\" render=build\n{}",
                with_resource(&endpoint, LIVE_ARM)
            ),
        );
        for hidden in 0..=3 {
            emit(format!("edges-{hidden}-{development}"), edges(hidden));
        }
        emit(
            format!("edges-wrapped-{development}"),
            edges(2).replace("        row ", "        row role=\"note\" "),
        );
        for grouped in [false, true] {
            let style = if grouped { "inset-grouped" } else { "none" };
            emit(
                format!("one-{grouped}-{development}"),
                format!(
                    r#"component App:
  view:
    list listStyle="{style}":
      section:
        row:
          text "First"
        row:
          text "Last"
"#
                ),
            );
        }
        for size in [8, 64] {
            emit(
                format!("running-{size}-{development}"),
                live_source(&endpoint, true, None),
            );
            for (step, ids) in live_states(size).iter().enumerate() {
                emit(
                    format!("live-{size}-{step}-{development}"),
                    live_source(&endpoint, true, Some(ids)),
                );
            }
            emit(
                format!("control-{size}-{development}"),
                live_source(&endpoint, false, None),
            );
            let mut hidden = live_states(size).remove(0);
            *hidden.last_mut().unwrap() *= -1;
            emit(
                format!("hidden-{size}-{development}"),
                live_source(&endpoint, true, Some(&hidden)),
            );
            let all_hidden = live_states(size)[0]
                .iter()
                .map(|id| -*id)
                .collect::<Vec<_>>();
            emit(
                format!("all-hidden-{size}-{development}"),
                live_source(&endpoint, true, Some(&all_hidden)),
            );
        }
    }
    std::fs::write(
        out.join("findings.json"),
        serde_json::to_vec(&results).unwrap(),
    )
    .unwrap();
}

fn live_source(endpoint: &str, grouped: bool, cold: Option<&[i32]>) -> String {
    let (list, card) = if grouped {
        (
            "list listStyle=\"inset-grouped\" testId=\"grouped\"",
            "section",
        )
    } else {
        ("column", "column")
    };
    let mut source = String::from("type Entry = {\n  id: number,\n  hidden: bool,\n}\n");
    // The padding selector uses the row's plan site. Keep live controls after the shared list.
    let controls = if let Some(ids) = cold {
        let rows = ids
            .iter()
            .map(|id| format!("Entry(id={}, hidden={})", id.abs(), *id < 0))
            .collect::<Vec<_>>()
            .join(", ");
        let rows = if ids.is_empty() {
            "[Entry(id=1, hidden=false)].filter(entry => entry.id == 0)".into()
        } else {
            format!("[{rows}]")
        };
        writeln!(source, "\ncomponent App:\n  derive feed = {rows}").unwrap();
        ""
    } else {
        write!(
            source,
            r#"
source entries() -> Entry[]:
  url "{endpoint}"

component App:
  resource feed = entries() as shape Entry[] else empty()
  action refreshRows:
    refresh feed
"#
        )
        .unwrap();
        r#"      button press=refreshRows testId="refresh":
        text "Refresh"
      text `${pending(feed)}` testId="pending"
      text `${failed(feed)}` testId="failed"
"#
    };
    format!(
        r#"{source}  view:
    column:
      {list}:
        {card} testId="card-host":
          for entry in feed key=entry.id:
            row testId=`entry-${{entry.id}}` role="listitem" aria-label=`Item ${{entry.id}}` display=(entry.hidden ? "none" : "flex"):
              text `Entry ${{entry.id}}`
{controls}"#
    )
}

fn live_states(size: i32) -> Vec<Vec<i32>> {
    let base = (1..=size).collect::<Vec<_>>();
    let mut head = base.clone();
    head.insert(0, size + 1);
    let mut middle = head.clone();
    middle.insert(size as usize / 2, size + 2);
    let mut end = middle.clone();
    end.push(size + 3);
    vec![
        base,
        head,
        middle,
        end.clone(),
        end[..end.len() - 1].to_vec(),
        vec![],
    ]
}

#[test]
fn grouped_list_refuses_row_visibility_lowered_to_pointer_media() {
    let temp = tempfile::tempdir().unwrap();
    let app = app(temp.path());
    for development in [false, true] {
        for (name, variable) in [
            ("display", "        row display=(viewport.pointer == \"coarse\" ? \"none\" : \"flex\"):\n          text \"Last\"\n"),
            ("branch", "        if viewport.pointer != \"coarse\":\n          row:\n            text \"Last\"\n"),
        ] {
            let source = format!(
                r#"type Window = {{ pointer: string }}
component App:
  resource viewport = exactViewport() as shape Window
  view:
    list listStyle="inset-grouped":
      section:
        row:
          text "First"
{variable}"#
            );
            let out = temp.path().join(format!("{name}-{development}"));
            let result = publish(&app, &out, &source, development);
            assert_eq!(result.exit_code, 1, "{name}: {:?}", result.findings);
            assert_eq!(result.findings.len(), 1, "{name}: {:?}", result.findings);
            assert!(result.findings[0].message.contains("groupedListMediaVisibility"));
            assert!(result.findings[0].range.is_some());
            assert!(!out.exists());
        }
    }
}

const METRIC: &str = r#"component App:
  state key = "-exact-grouped-row-inset"
  action toggle:
    key = "enabled"
  view:
    column:
      button press=toggle testId="toggle":
        text "Enable"
      list listStyle="inset-grouped":
        section:
          button press=toggle disabled=(key == "-exact-grouped-row-inset") testId="subject":
            text "Subject"
          button press=toggle disabled=true testId="disabled":
            text "Disabled"
          button press=toggle testId="enabled":
            text "Enabled"
"#;

const LIVE_ARM: &str = r#"component App:
  state shown = false
  action reveal:
    shown = true
  view:
    column:
      text "Home"
      if top(nav).name == "detail":
        button press=reveal testId="reveal":
          text "Reveal"
        if shown:
          list listStyle="inset-grouped":
            section:
              row testId="first":
                text "First"
              row testId="last":
                text "Last"
"#;

const REVIEW_PAINT: &str = r#"component App:
  view:
    column position="relative" testId="containing":
      list listStyle="inset-grouped" width=634 testId="grouped":
        section:
          row width=200 height=52 position="relative" padding-left="10%" padding-bottom=7 testId="percentage":
            text "Percentage"
          row width=200 height=52 direction="rtl" padding-right="10%" testId="right-to-left":
            text "Right to left"
          row testId="static-row":
            text "Positioned child" position="absolute" top=4 left=5 testId="positioned"
          row testId="tail":
            text "Last"
"#;

fn conditional(state: &str) -> String {
    let (value, action) = match state {
        "live" => (
            "state shown = true",
            "
  action toggle:
    shown = shown == false",
        ),
        "shown" => ("state shown = true", ""),
        "hidden" => ("state shown = false", ""),
        _ => unreachable!(),
    };
    let press = if state == "live" { " press=toggle" } else { "" };
    format!(
        r#"component App:
  {value}{action}
  state presses = 0
  action record:
    presses = presses + 1
  view:
    column:
      button{press} testId="toggle":
        text "Toggle"
      list listStyle="inset-grouped" testId="grouped":
        section:
          button press=record testId="conditional":
            if shown:
              image "symbol:add" alt="" testId="conditional-symbol"
            text "Title" testId="conditional-title"
          row testId="last":
            text "Last"
"#
    )
}

#[test]
fn list_free_release_route_keeps_its_bytes_and_development_can_open_detail() {
    let temp = tempfile::tempdir().unwrap();
    let app = app(temp.path());
    let source = |list| {
        let (route, detail) = if list {
            (
                "    detail \"/detail\" render=build\n",
                "      if top(nav).name == \"detail\":\n        list listStyle=\"inset-grouped\":\n          section:\n            row:\n              text \"First\"\n            row:\n              text \"Last\"\n",
            )
        } else {
            ("", "")
        };
        let home = if list {
            "  home \"/\" render=build:\n"
        } else {
            "  home \"/\" render=build\n"
        };
        format!(
            "routes nav:\n{home}{route}component App:\n  view:\n    main:\n      text \"Home\"\n{detail}"
        )
    };
    for development in [false, true] {
        let control = temp.path().join(format!("home-{development}"));
        let two = temp.path().join(format!("two-{development}"));
        for (out, list) in [(&control, false), (&two, true)] {
            let result = publish(&app, out, &source(list), development);
            assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        }
        let detail = std::fs::read_to_string(two.join("detail/index.html")).unwrap();
        assert!(
            detail.contains("--exact-separator"),
            "detail omitted the grouped sheet"
        );
        let files = |dir: &Path| {
            std::fs::read_dir(dir)
                .unwrap()
                .map(Result::unwrap)
                .filter(|file| {
                    file.file_type().unwrap().is_file()
                        && !matches!(
                            file.file_name().to_str(),
                            Some("routes.json" | "provenance.json")
                        )
                })
                .map(|file| (file.file_name(), std::fs::read(file.path()).unwrap()))
                .collect::<std::collections::BTreeMap<_, _>>()
        };
        let control = files(&control);
        let two = files(&two);
        assert!(
            control.keys().eq(two.keys()),
            "list-free home has different files in development={development}"
        );
        for (file, one) in control {
            let two = &two[&file];
            if development && file == "index.html" {
                // The development surface can render detail in this document.
                let one = std::str::from_utf8(&one).unwrap();
                let two = std::str::from_utf8(two).unwrap();
                for home in [one, two] {
                    assert_eq!(home.matches("r.sessionHost=").count(), 1);
                }
                assert!(!one.contains("--exact-separator"));
                assert!(two.contains("--exact-separator"));
            } else {
                assert!(
                    one == *two,
                    "list-free home {file:?} differs by bytes in development={development} ({} vs {})",
                    one.len(),
                    two.len()
                );
            }
        }
    }
}

#[test]
fn visible_display_choices_publish_inside_a_card() {
    let temp = tempfile::tempdir().unwrap();
    let app = app(temp.path());
    for development in [false, true] {
        for pointer in [true, false] {
            let (declaration, condition) = if pointer {
                ("type Window = {\n  pointer: string,\n}\ncomponent App:\n  resource viewport = exactViewport() as shape Window", "viewport.pointer == \"coarse\"")
            } else {
                (
                    "component App:\n  state block = 0\n  action toggle:\n    block = 1",
                    "block == 1",
                )
            };
            let trigger = if pointer {
                ""
            } else {
                "      button press=toggle:\n        text \"Toggle\"\n"
            };
            let mut source = format!("{declaration}\n  view:\n    column:\n{trigger}      list listStyle=\"inset-grouped\":\n        section:\n          row:\n            text \"First\"\n");
            for _ in 0..3 {
                writeln!(source, "          row display=({condition} ? \"block\" : \"flex\"):\n            text \"Visible\"").unwrap();
            }
            source
                .push_str("          row border-top-style=\"solid\":\n            text \"Last\"\n");
            if !pointer {
                source = with_resource("http://127.0.0.1:8080/rows", &source);
            }
            let out = temp.path().join(format!("visible-{development}-{pointer}"));
            let result = publish(&app, &out, &source, development);
            assert_eq!(
                result.exit_code, 0,
                "always-visible rows (pointer={pointer}): {:?}",
                result.findings
            );
        }
    }
}

fn with_resource(endpoint: &str, source: &str) -> String {
    let body = source.strip_prefix("component App:\n").unwrap();
    let (declarations, view) = body.split_once("  view:\n    column:\n").unwrap();
    format!(
        r#"type GroupedEntry = {{ id: number, hidden: bool }}
source entries() -> GroupedEntry[]:
  url "{endpoint}/empty"
component App:
  resource feed = entries() as shape GroupedEntry[] else empty()
{declarations}  view:
    column:
      text `${{pending(feed)}}`
{view}"#
    )
}

#[test]
fn separator_selectors_follow_static_border_groups() {
    let temp = tempfile::tempdir().unwrap();
    let app = app(temp.path());
    let partial = edges(0).replace("inset-grouped", "plain");
    let full = partial.replace("border-top-style=\"none\"", "border-style=\"solid\"");
    for (name, source, dev) in [
        ("partial", &partial, false),
        ("full", &full, false),
        ("development", &full, true),
    ] {
        let out = temp.path().join(name);
        let result = publish(&app, &out, source, dev);
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        let page = std::fs::read_to_string(out.join("index.html")).unwrap();
        assert!(!page.contains(r#"[style*="border-width:"]"#), "{name}");
        assert_eq!(
            page.contains(r#"[style*="border-style:"]"#),
            name == "full",
            "{name}"
        );
    }
}
