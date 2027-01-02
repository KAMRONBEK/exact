use super::*;

#[test]
fn ordinary_menu_action_can_repeat_until_disabled() {
    let source = r#"component App:
  state zoom = 0
  action increase:
    zoom = zoom + 1
  action reset:
    zoom = 0
  view:
    main:
      button "Zoom" popovertarget="zoom"
      column id="zoom" popover="auto" role="menu":
        button "Increase" role="menuitem" press=increase disabled=(zoom == 2)
        button "Reset" press=reset popovertarget="zoom" popovertargetaction="hide"
"#;
    let (dir, plan) = compile_ios_plan(source);
    admit_ios_plan(&plan, dir.path(), false).unwrap();
}

#[test]
fn menu_caption_column_has_one_or_two_texts_and_one_optional_image() {
    let source = r#"component App:
  state archived = false
  action archive:
    archived = true
  view:
    column:
      button "Folders" popovertarget="folders"
      column id="folders" popover="auto" role="menu":
        button role="menuitem" popovertarget="folders" popovertargetaction="hide" press=archive destructive=true display="flex" align-items="center" gap=10:
          image "symbol:archive" width=17 height=17 aria-hidden=true
          column gap=2:
            text "Archive Folder"
            text "Excludes this folder from updates." font-size=12
"#;
    let image = "          image \"symbol:archive\" width=17 height=17 aria-hidden=true\n";
    let plain = source.replace(image, "");
    for valid in [
        source.to_owned(),
        source.replace("symbol:archive", "assets/mark.png"),
        format!("{source}            text \"Hidden\" display=\"none\"\n"),
        plain.clone(),
        format!("{plain}{image}"),
        source
            .split_once("            text \"Excludes")
            .unwrap()
            .0
            .to_owned(),
    ] {
        let (dir, plan) = compile_ios_plan(&valid);
        admit_ios_plan(&plan, dir.path(), false).unwrap();
        assert!(product_menus(&plan).unwrap());
    }
    for invalid in [
        source.replace("column gap", "row gap"),
        source.replace("column gap", r#"column role="group" gap"#),
        source.replace("column gap", r#"column role="separator" gap"#),
        format!("{source}{image}"),
        format!("{source}            text \"Third\"\n"),
        format!("{source}          text \"Outside\"\n"),
        source.replace("column gap", "column pointerdown=archive gap"),
    ] {
        let (_dir, plan) = compile_ios_plan(&invalid);
        assert!(product_menus(&plan).is_err(), "{invalid}");
    }
}

#[test]
fn page_button_opens_the_menu_beside_it() {
    let source = r#"component App:
  state picked = "First"
  action pick(value: string):
    picked = value
  view:
    main:
      row:
        button popovertarget="picker" aria-haspopup="menu" testId="choose":
          text "Choose"
        column id="picker" popover="auto" role="menu":
          view role="separator"
          for a in ["First", "Second"] key=a:
            button press=pick(a) popovertarget="picker" popovertargetaction="hide" role="menuitemradio" aria-checked=(a == picked) testId=a:
              image "symbol:checkmark"
              text a
              text "Details"
      text picked
"#;
    let (dir, plan) = compile_ios_plan(source);
    admit_ios_plan(&plan, dir.path(), false).unwrap();
    assert!(product_menus(&plan).unwrap());
    let filters = source
        .replace(r#"popovertarget="picker" popovertargetaction="hide" "#, "")
        .replace("menuitemradio", "menuitemcheckbox");
    let (dir, plan) = compile_ios_plan(&filters);
    admit_ios_plan(&plan, dir.path(), false).unwrap();
    for invalid in [
        filters.replace("menuitemcheckbox", "menuitem"),
        filters.replace("aria-checked=(a == picked)", ""),
    ] {
        let (dir, plan) = compile_ios_plan(&invalid);
        assert!(admit_ios_plan(&plan, dir.path(), false).is_err());
    }
    for (from, to, legal) in [
        (
            "        button popovertarget=",
            "        button \"More\" popovertarget=\"picker\"\n        button popovertarget=",
            true,
        ),
        ("symbol:checkmark", "assets/mark.png", true),
        (
            r#""symbol:checkmark""#,
            r#"(a == picked ? "assets/on.png" : "assets/off.png")"#,
            true,
        ),
        // Every row would have a menu of the same name.
        ("      row:", "      for n in [1, 2] key=n:", false),
        ("        column id=", "      row:\n        column id=", true),
    ]
    .into_iter()
    .chain(
        [
            ("\"picker\"", "\"\""),
            ("press=pick(a) ", ""),
            ("action=\"hide\"", "action=\"show\""),
            ("aria-checked=(a == picked) ", ""),
            ("popover=\"auto\"", "popover=\"manual\""),
            (
                "button popovertarget=",
                "button press=pick(\"x\") popovertarget=",
            ),
            ("text a", "text a\n              text a"),
            ("symbol:checkmark", "app:/data/mark.png"),
            ("symbol:checkmark", "mark"),
            (r#""symbol:checkmark""#, "picked"),
            (
                r#""symbol:checkmark""#,
                r#"(a == picked ? "assets/on.png" : "https://example.org/off.png")"#,
            ),
            ("text a", "image \"symbol:star\""),
            (
                "view role=\"separator\"",
                "button \"Bad\" role=\"separator\" press=pick(\"x\")",
            ),
            (
                "      text picked",
                "      column id=\"picker\" popover=\"auto\" role=\"menu\":\n        text \"x\"",
            ),
        ]
        .map(|(from, to)| (from, to, false)),
    ) {
        let (dir, plan) = compile_ios_plan(&source.replace(from, to));
        assert_eq!(
            admit_ios_plan(&plan, dir.path(), false).is_ok(),
            legal,
            "{from} -> {to}"
        );
    }
}

#[test]
fn a_menu_row_opens_a_dialog() {
    let row = "button \"Delete\" commandfor=\"confirm\" command=\"show-modal\" destructive=true";
    let page = format!(
        r#"component App:
  state deleted = false
  action remove:
    deleted = true
  view:
    column:
      button "Options" popovertarget="item"
      column id="item" popover="auto" role="menu":
        {row}
      dialog id="confirm" role="alertdialog" aria-label="Delete this item?":
        button "Cancel" commandfor="confirm" command="close"
        button "Delete" commandfor="confirm" command="close" press=remove destructive=true
"#
    );
    let bar = format!(
        r#"routes nav:
  home "/"
component App:
  state last = ""
  action aim:
    last = "aimed"
  view:
    main:
      for e in stack(nav) key=e.id:
        column navigationKey=`${{e.id}}`:
          header:
            h1 "Items"
            button "Options" popovertarget="item"
          column id="item" popover="auto" role="menu":
            {row}
          text last
          dialog id="confirm" aria-label="Delete this item?":
            button "Cancel" commandfor="confirm" command="close"
"#
    );
    let link = bar
        .replace(
            "          text last\n",
            r#"          link href="/" contextmenu=aim contextPopover="held":
            text last
          column id="held" popover="auto" role="menu":
            ROW
            button "More" popovertarget="more"
            column id="more" popover="auto" role="menu":
              ROW
"#,
        )
        .replace("ROW", row);
    let becomes = |to: &str| page.replace(row, &format!("button \"Delete\" {to}"));
    let modal = "commandfor=\"confirm\" command=\"show-modal\"";
    let hide = "popovertarget=\"item\" popovertargetaction=\"hide\"";
    for (name, source, legal) in [
        ("on a page", page.clone(), true),
        ("in a bar", bar, true),
        ("on a link", link, true),
        (
            "in a section",
            page.replace(
                row,
                &format!("column role=\"group\" aria-label=\"Item\":\n          {row}"),
            ),
            true,
        ),
        (
            "with an action and a face",
            becomes(&format!(
                "{modal} press=remove appearance=\"none\" role=\"menuitem\""
            )),
            true,
        ),
        (
            "with a hide action",
            becomes(&format!("{modal} {hide}")),
            false,
        ),
        (
            "with a hide action that names no menu",
            becomes(&format!("{modal} popovertargetaction=\"hide\"")),
            false,
        ),
        (
            "another command",
            becomes("commandfor=\"confirm\" command=\"close\""),
            false,
        ),
        ("no command", becomes("commandfor=\"confirm\""), false),
        ("nothing to do", becomes(""), false),
    ] {
        let (dir, plan) = compile_ios_plan(&source);
        let admitted = admit_ios_plan(&plan, dir.path(), false);
        assert_eq!(admitted.is_ok(), legal, "{name}: {admitted:?}\n{source}");
    }
}

const SHARED: &str = r#"routes nav:
  home "/"
  detail "/detail"
component App:
  state aimed = "none"
  state last = ""
  action aim(item: string):
    aimed = item
  action open:
    last = `open ${aimed}`
  action move(list: string):
    last = `${aimed} to ${list}`
  view:
    main navigationKey=`${top(nav).id}`:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          for item in ["First", "Second"] key=item:
            link href="/detail" contextmenu=aim(item) contextPopover="rows" testId=item:
              text item
          row:
            button "More" popovertarget="rows" testId="open"
          text last
          column id="rows" popover="auto" role="menu":
            button "Open" press=open popovertarget="rows" popovertargetaction="hide"
            column role="group" aria-label="Move":
              button "Inbox" press=move("Inbox") popovertarget="rows" popovertargetaction="hide"
              button "Later" press=move("Later") popovertarget="rows" popovertargetaction="hide"
"#;

const KEYED: &str = r#"component App:
  state last = ""
  action open:
    last = "open"
  view:
    main:
      column navigationKey="page":
        row:
          button "More" popovertarget="rows"
        text last
      column navigationKey="aside":
        column id="rows" popover="auto" role="menu":
          button "Open" press=open popovertarget="rows" popovertargetaction="hide"
"#;

/// Move the menu out of the entries, to the end of `main`.
fn around_the_entries(source: &str) -> String {
    let (page, menu) = source.split_at(source.find("          column id=\"rows\"").unwrap());
    let menu: String = menu.lines().map(|s| format!("{}\n", &s[4..])).collect();
    format!("{page}{menu}")
}

#[test]
fn rows_and_a_button_share_a_menu_that_is_mounted_with_them() {
    let link = r#"link href="/detail" contextmenu=aim(item) contextPopover="rows" testId=item:
              text item"#;
    let row = |uses: &str| {
        SHARED.replace(link, uses)
            + r#"component Row:
  props:
    item: string
    aim: action(string)
  view:
    link href="/detail" contextmenu=aim(item) contextPopover="rows":
      text item
"#
    };
    let boxed = "background-color=\"red\" testId=\"open\"";
    let guard = |from: &str, on: &str| {
        let (before, rest) = SHARED.split_once(from).unwrap();
        let end = rest
            .find("\n          text last")
            .or(rest.find("\n          column id"))
            .unwrap_or(rest.len());
        let body = format!("{from}{}", &rest[..end]).replace('\n', "\n  ");
        format!("{before}if {on}:\n            {body}{}", &rest[end..])
    };
    let menu = "column id=\"rows\"";
    let list = "for item in";
    let in_header = |tag: &str| {
        let bar = format!(
            "{tag}:\n            h1 \"Title\"\n            link href=\"/detail\" contextmenu=aim(\"bar\") contextPopover=\"rows\":\n              text \"Detail\"\n          "
        );
        SHARED.replace(list, &format!("{bar}{list}"))
    };
    let other = "column id=\"rows\" popover=\"auto\" role=\"menu\":\n            button \"Other\" press=open popovertarget=\"rows\" popovertargetaction=\"hide\"\n          ";
    let open = other.replacen("\"rows\"", "last", 1);
    let around = around_the_entries(SHARED);
    let (page, rows) = around.split_at(around.find("      column id=\"rows\"").unwrap());
    let rows: String = rows.lines().map(|s| format!("  {s}\n")).collect();
    let beside = format!("{page}      column navigationKey=\"aside\":\n{rows}");
    for (name, source, legal) in [
        ("in the entry", SHARED.to_owned(), true),
        ("around the entries", around.clone(), true),
        (
            "a second button",
            SHARED.replace(
                "button \"More\"",
                "button \"Also\" popovertarget=\"rows\"\n            button \"More\"",
            ),
            true,
        ),
        (
            "a button with its own face",
            SHARED.replace("testId=\"open\"", boxed),
            true,
        ),
        ("rows in a component", row("Row(item=item, aim=aim)"), true),
        (
            "a menu that not every row has",
            guard(menu, "last == \"\""),
            false,
        ),
        ("rows that come and go", guard(list, "last == \"\""), true),
        (
            "two menus of the name",
            SHARED.replace(menu, &format!("{other}{menu}")),
            false,
        ),
        (
            "a menu whose name may be the same",
            SHARED.replace(menu, &format!("{open}{menu}")),
            false,
        ),
        (
            "a text of the name",
            SHARED.replace("text last", "text last id=\"rows\""),
            false,
        ),
        (
            "a text that sometimes has the name",
            SHARED.replace(
                "text last",
                "text last id=(last == \"\" ? \"rows\" : \"last\")",
            ),
            false,
        ),
        (
            "a text with a name from data",
            SHARED.replace("text item", "text item id=`${item}`"),
            true,
        ),
        ("a menu in an entry beside the rows", beside, false),
        (
            "a menu outside the keys without routes",
            KEYED.replace(" navigationKey=\"aside\"", ""),
            true,
        ),
        (
            "a menu under another key without routes",
            KEYED.to_owned(),
            false,
        ),
        (
            "a button in a title bar",
            SHARED.replace(
                list,
                &format!("header:\n            h1 \"Title\"\n            button \"Also\" popovertarget=\"rows\"\n          {list}"),
            ),
            false,
        ),
        (
            "a button in a title bar without routes",
            KEYED
                .replace(" navigationKey=\"aside\"", "")
                .replace("        row:\n", "        header:\n          h1 \"Title\"\n"),
            false,
        ),
        (
            "a menu that is an entry itself",
            around.replace(menu, "column navigationKey=\"own\" id=\"rows\""),
            false,
        ),
        (
            "a component in two entries has the name",
            KEYED
                .replace(" navigationKey=\"aside\"", "")
                .replace("        row:\n", "        Named()\n        row:\n")
                .replace("    main:\n", "    main:\n      column navigationKey=\"other\":\n        Named()\n")
                .replace("        text last\n      column:\n", "        text last\n")
                + "component Named:\n  view:\n    column:\n      text \"Name\" id=\"rows\"\n",
            false,
        ),
        (
            "a component in this entry and a later one has the name",
            KEYED
                .replace(" navigationKey=\"aside\"", "")
                .replace("        row:\n", "        Named()\n        row:\n")
                .replace("        text last\n      column:\n", "        text last\n")
                + "      column navigationKey=\"other\":\n        Named()\ncomponent Named:\n  view:\n    column:\n      text \"Name\" id=\"rows\"\n",
            false,
        ),
        ("a link in a title bar", in_header("header"), false),
        ("a link in a plain row of the page", in_header("row"), true),
        (
            "a name that nothing has",
            SHARED.replace("contextPopover=\"rows\"", "contextPopover=\"others\""),
            false,
        ),
        (
            "a button that also acts",
            SHARED.replace("button \"More\"", "button \"More\" press=open"),
            false,
        ),
        (
            "plain rows with a context action",
            SHARED.replace("link href=\"/detail\"", "column"),
            true,
        ),
    ] {
        let (dir, plan) = compile_ios_plan(&source);
        let admitted = admit_ios_plan(&plan, dir.path(), false);
        assert_eq!(admitted.is_ok(), legal, "{name}: {admitted:?}\n{source}");
        if let Err(refusals) = admitted {
            let key = "host.ios.unpresented-popover";
            assert!(
                refusals.iter().any(|r| r.key.as_deref() == Some(key)),
                "{name}: {refusals:?}"
            );
        }
    }
}

const SUBMENU: &str = r#"component App:
  state picked = ""
  action move(deck: string):
    picked = deck
  view:
    main:
      column:
        button "Actions" popovertarget="card-menu"
        column id="card-menu" popover="auto" role="menu" aria-label="Card options":
          button "Move to deck" popovertarget="deck-menu"
        column id="deck-menu" popover="auto" role="menu" aria-label="Move to deck":
          button "Core" press=move("core") popovertarget="deck-menu" popovertargetaction="hide"
          button "Level 4" press=move("four") popovertarget="deck-menu" popovertargetaction="hide"
        text picked
"#;

#[test]
fn a_page_menu_opens_one_level_of_submenus() {
    let row = "          button \"Move to deck\" popovertarget=\"deck-menu\"\n";
    let from = SUBMENU.find("        column id=\"deck-menu\"").unwrap();
    let submenu = &SUBMENU[from..SUBMENU.find("        text picked").unwrap()];
    let deeper = |text: &str| {
        let lines = text.lines().map(|line| format!("  {line}\n"));
        lines.collect::<String>()
    };
    let without = SUBMENU.replace(submenu, "");
    let inside = without.replace(row, &format!("{row}{}", deeper(submenu)));
    let section = "          column role=\"group\" aria-label=\"Decks\":\n";
    let in_section = format!("{section}{}", deeper(&format!("{row}{}", deeper(submenu))));
    let guarded = |text: &str| format!("        if picked == \"\":\n{}", deeper(text));
    let listed = SUBMENU
        .replace(
            "      column:\n",
            "      for id in [\"A\", \"B\"] key=id:\n       column:\n",
        )
        .replace("\"card-menu\"", "`card-${id}`");
    let (head, rows) = listed.split_at(listed.find("        button \"Actions\"").unwrap());
    let listed = format!("{head}{}", deeper(rows));
    let last = "          button \"Core\"";
    for (name, source, legal) in [
        ("beside the menu", SUBMENU.to_owned(), true),
        ("inside the menu", inside.clone(), true),
        ("inside a section", without.replace(row, &in_section), true),
        (
            "rows that hide the first menu",
            SUBMENU.replace("\"deck-menu\" popovertargetaction", "\"card-menu\" popovertargetaction"),
            true,
        ),
        (
            "a symbol and an arrow",
            SUBMENU.replace(
                "button \"Move to deck\" popovertarget=\"deck-menu\"",
                "button popovertarget=\"deck-menu\" role=\"menuitem\":\n            image \"symbol:bookmark\"\n            text \"Move to deck\"\n            text \"›\" aria-hidden=true",
            ),
            true,
        ),
        (
            "a row that comes and goes",
            SUBMENU.replace(row, &deeper(&guarded(row))),
            true,
        ),
        ("two rows", SUBMENU.replace(row, &row.repeat(2)), true),
        (
            "a list with an ID for each row",
            listed.replace("\"deck-menu\"", "`deck-${id}`"),
            true,
        ),
        ("a list with one ID", listed, false),
        (
            "a submenu that comes and goes",
            SUBMENU.replace(submenu, &guarded(submenu)),
            false,
        ),
        (
            "a submenu in another box",
            SUBMENU.replace(submenu, &format!("        column:\n{}", deeper(submenu))),
            false,
        ),
        (
            "two submenus of the name",
            SUBMENU.replace(submenu, &submenu.repeat(2)),
            false,
        ),
        (
            "a submenu with the name of its menu",
            inside.replace("\"deck-menu\"", "\"card-menu\""),
            false,
        ),
        (
            "a submenu that can have the name of a menu beside it",
            inside.replace(
                "        text picked\n",
                "        column id=`deck-${picked}` popover=\"auto\" role=\"menu\":\n          button \"Core\" press=move(\"menu\") popovertarget=`deck-${picked}` popovertargetaction=\"hide\"\n        text picked\n",
            ),
            false,
        ),
        ("no submenu", without, false),
        (
            "an empty submenu",
            SUBMENU.replace(submenu, &format!("{}\n", submenu.lines().next().unwrap().trim_end_matches(':'))),
            false,
        ),
        (
            "a third level",
            SUBMENU.replace(last, "          button \"More\" popovertarget=\"card-menu\"\n          button \"Core\""),
            false,
        ),
        (
            "a row that also acts",
            SUBMENU.replace("deck\" popovertarget", "deck\" press=move(\"\") popovertarget"),
            false,
        ),
        (
            "a row with a subtitle",
            SUBMENU.replace(
                "button \"Move to deck\" popovertarget=\"deck-menu\"",
                "button popovertarget=\"deck-menu\":\n            text \"Move to deck\"\n            text \"Two decks\"",
            ),
            false,
        ),
    ] {
        let (dir, plan) = compile_ios_plan(&source);
        let admitted = admit_ios_plan(&plan, dir.path(), false);
        assert_eq!(admitted.is_ok(), legal, "{name}: {admitted:?}\n{source}");
    }
}

#[test]
fn bars_links_and_page_buttons_take_a_submenu_in_the_same_places() {
    let page = |opener: &str, inside: bool, extra: &str| {
        let submenu = r#"column id="deck-menu" popover="auto" role="menu":
            button "Core" press=move("core") popovertarget="deck-menu" popovertargetaction="hide""#;
        let nested = format!("  {}", submenu.replace("\n", "\n  "));
        let (within, beside) = if inside {
            (nested.as_str(), "")
        } else {
            ("", submenu)
        };
        format!(
            r#"routes nav:
  home "/"
component App:
  state picked = ""
  action move(deck: string):
    picked = deck
  view:
    main:
      for e in stack(nav) key=e.id:
        column navigationKey=`${{e.id}}`:
          {opener}
          column id="card-menu" popover="auto" role="menu":
            {extra}
            button "Move to deck" popovertarget="deck-menu"
          {within}
          {beside}
          text picked
"#
        )
    };
    let button = r#"button "Actions" popovertarget="card-menu""#;
    let filter = r#"button "Core" press=move("core") role="menuitemcheckbox" aria-checked=true"#;
    for opener in [
        button,
        r#"button "Actions" press=move("tapped") contextPopover="card-menu""#,
        r#"header:
            h2 "Card"
            button "Actions" popovertarget="card-menu""#,
        r#"for id in ["A", "B"] key=id:
            link href="/" contextmenu=move(id) contextPopover="card-menu":
              text id"#,
    ] {
        for inside in [false, true] {
            let source = page(opener, inside, "");
            let (dir, plan) = compile_ios_plan(&source);
            let admitted = admit_ios_plan(&plan, dir.path(), false);
            assert!(admitted.is_ok(), "{admitted:?}\n{source}");
            if opener == button {
                let persistent = source.replace(
                    r#"popovertarget="deck-menu" popovertargetaction="hide""#,
                    r#"role="menuitemcheckbox" aria-checked=true"#,
                );
                let (dir, plan) = compile_ios_plan(&persistent);
                assert!(
                    admit_ios_plan(&plan, dir.path(), false).is_err(),
                    "{persistent}"
                );
            }
        }
        let source = page(opener, true, filter);
        let (dir, plan) = compile_ios_plan(&source);
        assert_eq!(
            admit_ios_plan(&plan, dir.path(), false).is_ok(),
            opener == button,
            "{source}"
        );
    }
    let tab = include_str!("../tests/navigation/tab_menu.contract").replace(
        r#"popovertarget="options" popovertargetaction="hide""#,
        r#"role="menuitemcheckbox" aria-checked=true"#,
    );
    let (dir, plan) = compile_ios_plan(&tab);
    assert!(admit_ios_plan(&plan, dir.path(), false).is_err());
}
