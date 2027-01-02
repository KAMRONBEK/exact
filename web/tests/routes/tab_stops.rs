const _: &str = include_str!("../../ratchets/tab_focus.toml");
use std::{fmt::Write, path::Path};

#[test]
#[ignore = "Build tab keyboard fixtures for the Chrome suite"]
fn tab_stop_publications() {
    let output =
        std::env::var_os("EXACT_TAB_STOPS").expect("Set EXACT_TAB_STOPS to the output directory");
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path();
    let history = include_str!("history.contract");
    let dialog = history.replace(r#" role="menu""#, "").replace(
        r#"dialog aria-label="Suggestions":"#,
        r#"button "Show" commandfor="suggestions" command="show-modal" press=load(rows + 1) testId="sort"
      text rows.toString() testId="presses"
      dialog id="suggestions" aria-label="Suggestions":"#,
    );
    // With fewer documents the lazy script stays inline.
    let inline = dialog.replace("  tab search \"/search\"\n  tab cart \"/cart\"\n", "");
    let menu = history.replace(
        "      row height=56:",
        r#"      button "Sort" press=load(rows + 1) popovertarget="sort" testId="sort"
      column role="menu" id="sort" popover="auto":
        button "Name" testId="name"
        button "Date" testId="date"
      text rows.toString() testId="presses"
      row height=56:"#,
    );
    for (kind, source) in [
        ("routed", ROUTED.into()),
        (
            "routed-roving",
            ROUTED.replace("role=\"tab\"", "role=\"tab\" tabindex=0"),
        ),
        ("routed-history", history.into()),
        (
            "inline-mounted",
            inline.replace(
                r#"column popover="manual":"#,
                r#"button "Info" popovertarget="info" press=load(rows + 1) testId="info"
      column id="info" popover="manual":"#,
            ),
        ),
        ("inline-dialog", inline),
        ("routed-dialog", dialog),
        (
            "routed-mouse",
            menu.replace("press=load(rows + 1)", "press=record")
                .replace(
                    "  view:",
                    r#"  action record(e: MouseEvent):
    rows = rows + e.detail
  view:"#,
                ),
        ),
        (
            "routed-command",
            menu.replace(
                r#"popovertarget="sort""#,
                r#"commandfor="sort" command="show-popover""#,
            ),
        ),
        (
            "routed-split",
            menu.replace(
                "  notfound",
                r#"  tab sale "/sale"
  tab offers "/offers"
  tab saved "/saved"
  notfound"#,
            )
            .replace(
                "  view:",
                r#"  action cancel(key: string):
    if key == "ArrowUp":
      preventDefault()
  view:"#,
            )
            .replace(
                r#"      button "Sort" press="#,
                r#"      row keydown=edit:
        button "Sort" keydown=cancel press="#,
            ),
        ),
        ("routed-menu", menu),
        ("routed-wake", wake_popover()),
        ("local-header", header_tabs(false)),
        ("local-component", header_tabs(true)),
        ("local-live", LIVE.into()),
        ("routed-toolbar", MENU.into()),
        ("routed-mounted-toolbar", MENU.into()),
        ("local-panels", PANELS.into()),
        ("local-mounted-panels", MOUNTED_PANELS.into()),
        (
            "local-recovery",
            include_str!("focus-recovery.contract").into(),
        ),
        ("local-confirm", CONFIRM.into()),
        ("local-widgets", include_str!("widgets.contract").into()),
        ("local-keyed-widgets", KEYED_WIDGETS.into()),
        ("local-wrapped-tabs", WRAPPED_TABS.into()),
        ("local-fragment-wrapped", WRAPPED_TABS.into()),
        (
            "local-wrapped-groups",
            include_str!("wrapped-groups.contract").into(),
        ),
        (
            "local-fragment-widgets",
            KEYED_WIDGETS.replace(" keydown=hear", ""),
        ),
        ("local-late", LATE.into()),
        ("local-menus", MENUS.into()),
        ("local-kept-arrows", KEPT_ARROWS.into()),
        ("local-static", standalone(8)),
        ("local-static-large", standalone(64)),
        ("local-plain", PLAIN.into()),
        ("local-dead", dead(false)),
        ("local-dead-live", dead(true)),
        ("local-fixed-roles", FIXED_ROLES.into()),
        ("routed-tab-elsewhere", ELSEWHERE.into()),
        ("routed-tab-elsewhere-deferred", ELSEWHERE.into()),
        ("routed-menu-keys", menu_keys()),
        ("local-authored", authored(false)),
        ("local-mixed-keys", authored(true)),
        ("local-fragment", standalone(8)),
        ("local-fragment-live", LIVE.into()),
        ("local-fragment-recovery", REMOVABLE.into()),
        ("local-fragment-second", standalone(8)),
    ] {
        let manifest = if matches!(
            kind,
            "inline-mounted" | "local-mounted-panels" | "routed-mounted-toolbar"
        ) {
            r#"{"app":{"id":"dev.exact.tabs","name":"Tabs"},"web_mounted_references":true}"#
        } else {
            include_str!("history-app.json")
        };
        std::fs::write(app.join("app.json"), manifest).unwrap();
        std::fs::write(app.join("app.contract"), source).unwrap();
        for (mode, development) in [("release", false), ("dev", true)] {
            let cold_entries = match kind {
                "routed-tab-elsewhere" => exact_static_web::ColdEntries::Full,
                "routed-tab-elsewhere-deferred" => exact_static_web::ColdEntries::CompareDeferred,
                _ => exact_static_web::ColdEntries::Automatic,
            };
            let result = exact_static_web::build_with_cold_entries(
                &exact_static_web::Build {
                    app: app.into(),
                    out: Path::new(&output).join(kind).join(mode),
                    development,
                    fragment: match kind {
                        "local-fragment"
                        | "local-fragment-live"
                        | "local-fragment-recovery"
                        | "local-fragment-widgets"
                        | "local-fragment-wrapped" => Some("mount".into()),
                        "local-fragment-second" => Some("second".into()),
                        _ => None,
                    },
                },
                cold_entries,
            );
            assert_eq!(result.exit_code, 0, "{kind}/{mode}: {:?}", result.findings);
            if kind == "routed-split" && !development {
                assert_eq!(result.result["regions"]["data"], true);
            }
            println!("{kind}/{mode}: {}", result.result["files"]);
        }
    }
}

fn header_tabs(shared: bool) -> String {
    let tabs = r#"row role="tablist" aria-label="Views":
  button "One" role="tab" testId="one"
  button "Two" role="tab" press=pick testId="two"
  button "Blocked" role="tab" disabled=true press=pick testId="blocked""#;
    let mut source = String::from(
        r#"component App:
  state count = 0
  action pick:
    count = count + 1
  view:
    column:
      text count.toString() testId="count"
      header:
"#,
    );
    let indent = if shared {
        source.push_str("        Tabs(pick=pick)\n      Tabs(pick=pick)\ncomponent Tabs(pick: action):\n  view:\n");
        "    "
    } else {
        source.push_str("        if count >= 0:\n");
        "          "
    };
    for line in tabs.lines() {
        writeln!(source, "{indent}{line}").unwrap();
    }
    source
}

const ROUTED: &str = r#"routes nav
  tab one "/"
  tab two "/two"
component App
  view
    main
      button testId="before"
        text "Before"
      row role="tablist" aria-label="Views" testId="tabs"
        button href="/" role="tab" aria-selected=(nav.tab == "one") testId="one"
          text "One"
        button href="/two" role="tab" aria-selected=(nav.tab == "two") testId="two"
          text "Two"
      button testId="after"
        text "After"
"#;

const PANELS: &str = r##"component App:
  state first = false
  action choose:
    first = true
  view:
    main:
      button "Before" testId="before"
      row role="tablist" aria-label="Views":
        link "One" href="#one" role="tab" aria-controls="one" aria-selected=first testId="one"
        button "Two" role="tab" aria-controls="two" aria-selected=(!first) testId="two"
      column role="tabpanel" id="one" display=(first ? "flex" : "none")
      column role="tabpanel" id="two" display=(first ? "none" : "flex")
      button "Choose one" press=choose testId="choose"
      row role="tablist" aria-label="Other":
        button "Three" role="tab" testId="three"
        button "Four" role="tab" testId="four"
      row role="tablist" aria-label="Hints":
        button "Five" role="tab" aria-controls="hint" testId="five"
        button "Six" role="tab" aria-controls="" testId="six"
      text "Help" role="tooltip" id="hint"
"##;

const MOUNTED_PANELS: &str = r#"component App:
  state shown = false
  state panel = true
  action toggle:
    shown = !shown
  action change:
    panel = !panel
  view:
    main:
      button "Toggle" press=toggle testId="toggle"
      button "Change role" press=change testId="change"
      row role="tablist":
        button "One" role="tab" aria-controls="pane" testId="one"
        button "Two" role="tab" aria-selected=true testId="two"
      if shown:
        column role=(panel ? "tabpanel" : "region") id="pane"
      button "After" testId="after"
"#;

const LIVE: &str = r#"component App
  state removed = false
  state lastKey = ""
  action remove
    removed = true
  action toggle(value: bool)
    removed = value
  action keySeen(k: string)
    lastKey = k
  view
    main
      button press=remove testId="before"
        text "Remove first tab"
      row role="tablist" aria-label="Views" testId="tabs"
        column keydown=keySeen
          button role="tab" aria-selected=true testId="key-tab"
            text "Authored key"
        button role="tab" aria-selected=true display=(removed ? "none" : "block") testId="one"
          text "One"
        button role="tab" testId="two"
          text "Two"
      button testId="after"
        text "After"
      input type="checkbox" checked=removed change=toggle aria-label="Hide first tab"
      text lastKey testId="last-key"
"#;

const WRAPPED_TABS: &str = r#"component App:
  state heard = 0
  action hear(key: string):
    heard = heard + 1
  view:
    main:
      column keydown=hear:
        row role="tablist" aria-label="Views":
          button "One" role="tab" testId="tab-one"
          button "Two" role="tab" testId="tab-two"
          button "Three" role="tab" testId="tab-three"
      text heard.toString() testId="heard"
"#;

fn wake_popover() -> String {
    // Enough handlers to put the home page above the deferred activation threshold.
    let mut source = String::from(
        r#"routes nav:
  home "/" render=build
  info "/info" render=build
  notfound render=build
component App:
  state clicks = ""
  action record(e: MouseEvent):
    clicks = clicks + e.detail.toString()
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=`${top(nav).id}` navigate=follow:
      link "Info" href="/info"
      button "Show" press=record popovertarget="info" testId="sort"
      column id="info" popover="auto":
        text "Details"
      text clicks testId="presses"
      if top(nav).name == "info":
        text "Info"
      if top(nav).name == "home":
        column:
"#,
    );
    for i in 0..24 {
        writeln!(
            source,
            r#"          button "Choice {i}" press=record testId="choice-{i}""#
        )
        .unwrap();
    }
    source
}

const MENU: &str = r#"routes nav:
  home "/"
component Sort:
  state draft = ""
  state key = ""
  action edit(value: string):
    draft = value
  action save:
    key = draft
  action search:
    focus("field")
  action record(value: string):
    key = value
    if value == "ArrowUp":
      preventDefault()
  view:
    column:
      button "Sort" popovertarget="sort" testId="sort"
      column id="sort" popover="auto" role="menu" aria-label="Sort":
        button "Name" popovertarget="sort" popovertargetaction="hide" testId="name"
      button "Sort options" popovertarget="sort" keydown=record testId="options"
      row role="toolbar" aria-label="Tools" keyup=record:
        button "Sort by" popovertarget="sort" testId="tool"
        button "Hide" popovertarget="sort" popovertargetaction="hide" testId="hide"
        button "Show" commandfor="sort" command="SHOW-POPOVER" popovertargetaction="hide" testId="show"
        button "Toggle" commandfor="sort" command="toggle-popover" popovertarget="info" popovertargetaction="hide" testId="toggle"
        button "Dismiss" commandfor="sort" command="hide-popover" popovertarget="sort" testId="dismiss"
        button "Modal" commandfor="sort" command="show-modal" testId="modal"
        button "No command" commandfor="sort" popovertarget="sort" testId="none"
        button "Info" commandfor="info" command="show-popover" popovertarget="sort" testId="info"
        row role="tablist" aria-label="Views":
          button "Views" role="tab" popovertarget="sort" testId="nested"
          button "More" role="tab" testId="more"
      column id="info" popover="auto":
        text "Details"
      input id="field" value=draft input=edit aria-label="Query" testId="field"
      button "Save" press=save
      button "Search" popovertarget="sort" press=search testId="search"
      text key testId="key"
"#;

const KEYED_WIDGETS: &str = r#"component App:
  state heard = ""
  action hear(key: string):
    heard = key
  view:
    main:
      row role="toolbar" aria-label="Own" keydown=hear:
        button "One" testId="own-one"
        button "Two" testId="own-two"
      column role="grid" aria-label="Own":
        row role="row":
          button "A" role="gridcell" keydown=hear testId="own-a"
          button "B" role="gridcell" testId="own-b"
      row role="toolbar" aria-label="Supplied":
        button "Three" testId="three"
        button "Four" testId="four"
      column role="menu" aria-label="File":
        button "Open" role="menuitem" testId="open"
        button "Save" role="menuitem" testId="save"
      text heard testId="heard"
"#;

const REMOVABLE: &str = r#"component App:
  state visible = true
  action remove:
    visible = false
  view:
    main:
      row role="tablist":
        if visible:
          button "First" role="tab" press=remove testId="first"
        button "Last" role="tab" testId="last"
      column role="menu" popover="auto" aria-label="File":
        button "Open" role="menuitem" testId="open"
        button "Save" role="menuitem" testId="save"
"#;

const MENUS: &str = r#"component App:
  state seen = 0
  action remember(value: string):
    seen = seen + 1
  action left:
    seen = seen + 1
  view:
    main:
      column keydown=remember:
        Tool(name="outside")
      row role="toolbar" aria-label="Tools" keyup=remember:
        Tool(name="inside")
      column role="grid" keydown=remember:
        row role="row":
          button "Grid" role="gridcell" popovertarget="shared" testId="grid"
      column role="toolbar" aria-orientation="vertical" keydown=remember:
        Tool(name="vertical")
      row role="tablist":
        column keydown=remember:
          button "Sort" role="tab" popovertarget="shared" testId="opener"
        button "Next" role="tab" testId="next-tab"
      column role="menu" id="shared" popover="auto":
        Item(name="First")
        Item(name="Last")
      button "Custom" popovertarget="custom" testId="custom-button"
      column role="menu" id="custom" popover="auto":
        Custom(name="A", hears=remember)
        Custom(name="B", hears=remember)
      text seen.toString() testId="keys"
      row role="tablist" aria-label="Keys":
        Keyed(name="one", hears=remember)
        Keyed(name="two", hears=remember)
      button "Menu" popovertarget="menu" testId="menu-button"
      column id="menu" popover="auto" role="menu" position="absolute":
        button "Cut" testId="cut"
        button "More" popovertarget="more" testId="more-button"
        button "Find" popovertarget="find" testId="find-button"
        button "Note" popovertarget="note" testId="note-button"
      column id="more" popover="auto" role="menu" position="absolute":
        button "Paste" testId="paste"
        button "Clear" testId="clear"
      column id="find" popover="auto" position="absolute":
        button "Next" testId="next"
      column id="note" popover="manual" position="absolute":
        button "Write" testId="write"
      button "Single" popovertarget="single" testId="single-button"
      column id="single" popover="auto" role="menu" position="absolute" focusout=left:
        button "Only" testId="only"
      button "Pinned" popovertarget="pinned" testId="pinned-button"
      column id="pinned" popover="manual" role="menu" position="absolute":
        button "Kept" testId="kept"
      button "Own" popovertarget="own" testId="own-button"
      column id="own" popover="auto" role="menu" position="absolute" keyup=remember:
        button "Held" testId="held"
      button "After" testId="after"
component Tool(name: string):
  view:
    button name popovertarget="shared" testId=name
component Item(name: string):
  view:
    button name testId=name
component Custom(name: string, hears: action(value: string)):
  view:
    button name keyup=hears popovertarget="find" testId=name
component Keyed(name: string, hears: action(value: string)):
  view:
    column:
      KeyedTab(name=name, hears=hears)
component KeyedTab(name: string, hears: action(value: string)):
  view:
    button name role="tab" keyup=hears testId=name
"#;

// `watch` takes the event, so its keys go on to the button. No action hears `keydown`,
// which would add the script's own check of the group.
const KEPT_ARROWS: &str = r#"component App:
  state heard = ""
  action hear(key: string):
    heard = key
  action watch(key: string, e: KeyboardEvent):
    heard = key
  view:
    main:
      column role="grid" aria-label="Released" keyup=hear:
        row role="row":
          button "A" role="gridcell" popovertarget="sort" testId="grid-keyup"
      column role="grid" aria-label="Captured" keycapture=watch:
        row role="row":
          Tool(name="grid-capture")
          column popover="manual" testId="panel":
            button "I" popovertarget="sort" testId="panel-button"
            Shared(name="panel-shared")
          dialog aria-label="Edit" testId="dialog":
            button "J" popovertarget="sort" testId="dialog-button"
      column role="grid" aria-label="Row":
        row role="row" keycapture=watch:
          button "C" role="gridcell" popovertarget="sort" testId="row-capture"
        row role="row" keycapture=watch:
          Shared(name="row-shared")
          row role="toolbar" aria-label="Row":
            button "K" popovertarget="sort" testId="row-toolbar"
        Keyed(name="row-inside")
        row role="row":
          button "G" role="gridcell" popovertarget="sort" testId="row-free"
        row role="row":
          button "H" role="gridcell" popovertarget="sort" keycapture=watch testId="own-capture"
      Shared(name="alone")
      Pair(name="pair-alone", watch=watch)
      column role="toolbar" aria-label="Side" aria-orientation="vertical" keycapture=watch:
        button "D" popovertarget="sort" testId="vertical-capture"
      column role="toolbar" aria-label="Tools" aria-orientation="vertical":
        Pair(name="pair-inside", watch=watch)
        button "L" popovertarget="sort" testId="pair-beside"
      row role="toolbar" aria-label="Top" keyup=hear:
        button "E" popovertarget="sort" testId="toolbar-keyup"
      row role="toolbar" aria-label="Bottom" keycapture=watch:
        button "F" popovertarget="sort" testId="toolbar-capture"
      column id="sort" role="menu" popover="auto":
        button "Name" testId="name"
        button "Date" testId="date"
      text heard testId="heard"
component Tool(name: string):
  view:
    button name popovertarget="sort" testId=name
component Shared(name: string):
  view:
    button name popovertarget="sort" testId=name
component Keyed(name: string):
  state last = ""
  action watch(key: string, e: KeyboardEvent):
    last = key
  view:
    row role="row" keycapture=watch:
      button name role="gridcell" popovertarget="sort" testId=name
      text last
component Pair(name: string, watch: action(key: string, e: KeyboardEvent)):
  view:
    row keycapture=watch:
      button name popovertarget="sort" testId=name
"#;

const PLAIN: &str = r#"component App
  view
    button role="button"
      text "[role=tablist] [role=tab] ArrowRight tabindex"
"#;

const LATE: &str = r#"component App
  state shown = false
  action show(value: bool)
    shown = value
  view
    main
      input type="checkbox" checked=shown change=show testId="show" aria-label="Show tabs"
      if shown
        row role="tablist"
          button role="tab" aria-selected=true testId="one"
            text "One"
          button role="tab" testId="two"
            text "Two"
"#;

fn standalone(count: usize) -> String {
    let mut source = String::from(
        r#"component App
  view
    main
      button testId="before"
        text "Before"
      row role="tablist" aria-label="Views" testId="tabs"
        button role="tab" aria-selected=true testId="one"
          text "One"
        column testId="wrapper"
          button role="tab" testId="two"
            text "Two"
        row role="tablist" aria-label="Nested views" testId="inner"
"#,
    );
    for i in 0..count {
        writeln!(
            source,
            "          button role=\"tab\" testId=\"inner-{i}\"\n            text \"Inner\""
        )
        .unwrap();
    }
    source.push_str(
        r#"      button testId="after"
        text "After"
      dialog aria-label="Late views" testId="dialog"
        button testId="close"
          text "Close"
        row role="tablist" aria-label="Late views"
          button role="tab" aria-selected=true testId="late-one"
            text "Late one"
          button role="tab" testId="late-two"
            text "Late two"
      row role="tablist" aria-label="Hidden selection"
        button role="tab" aria-selected=true display="none" testId="covered-one"
          text "Covered"
        button role="tab" testId="covered-two"
          text "Visible"
      row role="tablist" aria-label="Inert selection"
        button role="tab" aria-selected=true inert=true testId="inert-one"
          text "Inert"
        button role="tab" testId="inert-two"
          text "Reachable"
"#,
    );
    source
}

fn dead(live: bool) -> String {
    let control = if live {
        "      input type=\"checkbox\" checked=changed change=toggle aria-label=\"Changed\" testId=\"changed\"\n"
    } else {
        ""
    };
    format!(
        r#"component App
  state changed = false
  action toggle(value: bool)
    changed = value
  view
    main
{control}      if false
        row role="tablist"
          button role="tab"
            text "Unreachable"
"#
    )
}

const FIXED_ROLES: &str = r#"component App
  view
    main
      for item in ["group", "region"] key=item
        row role=item
          text item
"#;

const ELSEWHERE: &str = r#"routes nav
  tab home "/" render=request
  tab other "/other" render=request
component App
  action follow(url: string)
    nav = go(nav, url)
  view
    main navigationKey=`${top(nav).id}` navigate=follow
      link href="/other" testId="elsewhere-link"
        text "Other"
      if top(nav).name == "other"
        row role="tablist"
          button role="tab" testId="one"
            text "One"
          button role="tab" testId="two"
            text "Two"
      else
        text "Home"
"#;

/// One route handles its menu's keys. The other needs the roving script. The text makes a release
/// publish each route as its own template.
fn menu_keys() -> String {
    let filler: String = (0..35)
        .map(|i| {
            format!("          text \"Paragraph {i} describes one part of the page at length\"\n")
        })
        .collect();
    format!(
        r#"routes nav
  tab home "/" render=build
  tab other "/other" render=build
component App
  state seen = ""
  state large = false
  action remember(k: string)
    seen = k
  action grow
    large = true
  action follow(url: string)
    nav = go(nav, url)
  view
    main navigationKey=`${{top(nav).id}}` navigate=follow
      link "Home" href="/" testId="home-link"
      link "Other" href="/other" testId="other-link"
      if top(nav).name == "home"
        column
          button "Menu" popovertarget="menu" testId="menu-button"
          column id="menu" popover="auto" role="menu" position="absolute" keydown=remember
            button "Cut" testId="cut"
            button "Copy" testId="copy"
          button "After" testId="after"
          text seen testId="seen"
{filler}
      if top(nav).name == "other"
        column
          row role="radiogroup" aria-label="Size"
            button "Small" role="radio" aria-checked=(!large) testId="small"
            button "Large" role="radio" aria-checked=large press=grow testId="large"
{filler}
"#
    )
}

fn authored(mixed: bool) -> String {
    let mut source = String::from(
        r#"component App
  state seen = ""
  action remember(k: string)
    seen = k
  action rememberList(k: string)
    seen = `List ${k}`
  action focused
    seen = "Focused"
  view
    main
      row role="tablist" testId="tabs"
        button "One" role="tab" keyup=remember testId="one"
        button "Two" role="tab" testId="two"
      row role="tablist" keydown=rememberList
        button "List one" role="tab" testId="list-one"
        button "List two" role="tab" testId="list-two"
      text seen testId="seen"
"#,
    );
    if mixed {
        source.push_str(
            r#"      row role="tablist"
        button "Free one" role="tab" testId="free-one"
        button "Free two" role="tab" focus=focused testId="free-two"
"#,
        );
    }
    source
}

const CONFIRM: &str = r#"component App:
  state tools: string[4] = ["Bold", "Italic", "Underline", "Code"]
  state pending: string? = none
  action ask(tool: string):
    pending = some(tool)
  action drop:
    tools = tools.filter(tool => some(tool) != pending)
  action remove:
    drop()
    close("confirm")
  action finish:
    remove()
    focus("after")
  view:
    column:
      row role="toolbar" aria-label="Formatting":
        for tool in tools key=tool:
          button tool press=ask(tool) testId=tool
      column role="grid" aria-label="Tools":
        row role="row":
          for tool in tools key=tool:
            button tool role="gridcell" press=ask(tool) testId=`cell-${tool}`
      button "After" id="after" testId="after"
      dialog id="confirm" bind=pending aria-label="Remove this tool?":
        button "Remove" press=remove testId="remove"
        button "Keep" commandfor="confirm" command="close" testId="keep"
        button "Remove and stay" press=drop testId="drop"
        button "Finish" press=finish testId="finish"
"#;
