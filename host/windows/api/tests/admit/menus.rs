//! The menus of a button, of the notification area and of the window.
use super::*;

/// A placed button opens its menu from the notification area.
#[test]
fn seeded_a_status_item_is_accepted_with_its_menu_alone() {
    const PAGE: &str = r#"component App:
  action hide:
    hideWindow()
  view:
    column -exact-menu-remove="status-quit":
      button -exact-menu="status" aria-label="Tools" title="Tools" popovertarget="tools" press=hide:
        image "symbol:star"
      column id="tools" popover="auto" role="menu":
        button press=hide popovertarget="tools" popovertargetaction="hide":
          text "Hide"
        hr
"#;
    let app = App::default();
    let accepted = plan(PAGE);
    assert_eq!(admit(&accepted, &app).unwrap(), Runner::Standard);
    // A second start has to find the hidden window.
    assert!(keeps(&app, &accepted));
    let (icon, _) = PAGE.split_once("      column id=").unwrap();
    for action in ["show", "toggle"] {
        let button =
            format!(r#"button "Page" popovertarget="tools" popovertargetaction="{action}""#);
        for (source, reason) in [(icon, "give a panel an `id`"), (PAGE, "of its own")] {
            let message = refused(&plan(&format!("{source}      {button}\n")));
            assert!(message.contains(reason), "{action}: {message}");
        }
    }
    // As in HTML, the letter case of the action does not count.
    let hide = PAGE.replace("action=\"hide\"", "action=\"Hide\"");
    assert_ne!(hide, PAGE);
    assert_eq!(admit(&plan(&hide), &app).unwrap(), Runner::Standard);
    for (from, to, reason) in [
        ("\"status\" aria", "\"file\" aria", "only for a button with"),
        ("-exact-menu=\"status\" ", "", "only for a button with"),
        (
            "popovertarget=\"tools\" press",
            "press",
            "give a panel an `id`",
        ),
        ("role=\"menu\"", "role=\"dialog\"", "give a panel an `id`"),
        (
            "popovertarget=\"tools\" popovertargetaction=\"hide\"",
            "popovertarget=\"tools\"",
            "Keep the menu of a status icon flat",
        ),
    ] {
        assert!(PAGE.contains(from), "{from}");
        let message = refused(&plan(&PAGE.replace(from, to)));
        assert!(message.contains(reason), "{to}: {message}");
    }
}

/// A button in the page opens a menu of buttons and lines at the button or at a named box.
#[test]
fn seeded_a_button_in_the_page_opens_a_menu_of_the_system() {
    const PAGE: &str = r#"component App:
  state result = "ready"
  state low = true
  action save:
    result = "saved"
  view:
    column gap=12:
      row anchor-name="--field" gap=8:
        text "Report.pdf"
        button "Actions" popovertarget="actions"
      column id="actions" popover="auto" role="menu" position-anchor="--field" position-area="block-end span-inline-end":
        button "Save" press=save popovertarget="actions" popovertargetaction="hide"
        hr
        button "Pin" role="menuitemcheckbox" press=save aria-checked=low disabled=low
      text result
"#;
    let show = PAGE.replace(
        r#"button "Actions""#,
        r#"button "Actions" popovertargetaction="show""#,
    );
    let toggle = show.replace("\"show\"", "\"ToGgLe\"");
    for page in [PAGE, &show, &toggle] {
        assert_eq!(
            admit(&plan(page), &App::default()).unwrap(),
            Runner::Standard
        );
        let panel = page.replace("role=\"menu\"", "role=\"dialog\" aria-label=\"Actions\"");
        for mode in ["auto", "manual"] {
            let panel = plan(&panel.replace("auto", mode));
            assert_eq!(admit(&panel, &App::default()).unwrap(), Runner::Standard);
        }
    }
    let missing = show.replace("popovertarget=\"actions\"\n", "popovertarget=\"other\"\n");
    assert_ne!(missing, show);
    assert!(refused(&plan(&missing)).contains("give a panel an `id`"));
    let row = "button \"Save\" press=save";
    for (from, to, reason) in [
        (
            "popover=\"auto\"",
            "popover=\"manual\"",
            "give a panel an `id`",
        ),
        (
            "hr",
            "input aria-label=\"Name\"",
            "only buttons and `hr` lines",
        ),
        ("hr", "text \"Recent\"", "only buttons and `hr` lines"),
        (
            "hr",
            "link \"Help\" href=\"https://example.test\"",
            "only buttons and `hr` lines",
        ),
        (
            row,
            "button \"Save\" press=save:\n          image \"photo.png\"\n        button \"More\"",
            "only buttons and `hr` lines",
        ),
        (
            "popovertargetaction=\"hide\"",
            "popovertargetaction=\"show\"",
            "give a panel an `id`",
        ),
        (
            "\"block-end span-inline-end\"",
            "(low ? \"top\" : \"bottom\")",
            "a literal `position-area`",
        ),
        (
            "button \"Actions\"",
            "button \"Actions\" -exact-menu=\"status\"",
            "Remove `position-anchor`",
        ),
        (
            "text result",
            "button \"Icon\" -exact-menu=\"status\" popovertarget=\"actions\"",
            "of its own",
        ),
    ] {
        assert!(PAGE.contains(from), "{from}");
        let message = refused(&plan(&PAGE.replacen(from, to, 1)));
        assert!(message.contains(reason), "{to}: {message}");
    }
}

/// A menu inside another menu needs an opener in that menu.
#[test]
fn seeded_a_menu_inside_a_menu_needs_a_row_that_opens_it() {
    let page = |icon: &str, inner: &str| {
        plan(&format!(
            r#"component App:
  view:
    column:
      button "Actions" popovertarget="outer"{icon}
      button "More" popovertarget="inner"
      column id="outer" popover="auto" role="menu":
        button "Save"
{inner}"#
        ))
    };
    let menu = "column id=\"inner\" popover=\"auto\" role=\"menu\":\n";
    let beside = format!("      {menu}        button \"Rename\"\n");
    let inside = format!("        {menu}          button \"Rename\"\n");
    for icon in ["", " -exact-menu=\"status\""] {
        let result = admit(&page(icon, &beside), &App::default());
        assert_eq!(result.unwrap(), Runner::Standard);
        let message = refused(&page(icon, &inside));
        assert!(
            message.contains("a menu inside a menu"),
            "{icon}: {message}"
        );
    }
}

/// A literal name can be the one that a menu computes.
#[test]
fn seeded_a_button_can_name_a_menu_with_a_computed_id() {
    let page = |id: &str| {
        plan(&format!(
            r#"component App:
  state name = "actions"
  view:
    column:
      button "Actions" popovertarget="actions"
      column id={id} popover="auto" role="menu":
        button "Save"
"#
        ))
    };
    let result = admit(&page("name"), &App::default());
    assert_eq!(result.unwrap(), Runner::Standard);
    assert!(refused(&page("\"other\"")).contains("give a panel an `id`"));
}

/// The plain program has no menu bar, and no program receives the Windows key.
#[test]
fn seeded_a_menu_bar_needs_the_standard_program_and_keys_that_windows_sends() {
    let app = App::default();
    let page = |attributes: &str| {
        let source = format!(
            "component App:\n  state n = 0\n  action go:\n    n = 1\n  view:\n    column -exact-menu-keys=\"close-window=none\":\n      button \"Go\" {attributes} press=go\n"
        );
        plan(&source)
    };
    for (attributes, runner) in [
        ("", Runner::Plain),
        ("-exact-menu=\"file separator\"", Runner::Standard),
        ("-exact-menu=\"menu(Tools)\"", Runner::Standard),
        ("aria-keyshortcuts=\"Meta+S Control+S\"", Runner::Standard),
        ("aria-keyshortcuts=\"Alt+ArrowLeft\"", Runner::Standard),
    ] {
        assert_eq!(admit(&page(attributes), &app).unwrap(), runner);
    }
    for keys in [
        "\"Meta+S\"",
        "\"Alt+S\"",
        "\"F10\"",
        "(n == 0 ? \"Control+S\" : \"Meta+S\")",
    ] {
        let message = refused(&page(&format!("aria-keyshortcuts={keys}")));
        assert!(message.contains("Write `Mod`"), "{message}");
    }
}

#[test]
fn a_submenu_row_opens_only_a_menu_from_the_page() {
    let source = r#"component App:
  state name = "more"
  action change:
    name = "other"
  view:
    column:
      button "File" popovertarget="file"
      button "Tools" popovertarget="more"
      column id="file" popover="auto" role="menu":
        button "More" popovertarget="more"
      column id="more" popover="auto" role="menu":
        button "Save" press=change
"#;
    assert_eq!(
        admit(&plan(source), &App::default()).unwrap(),
        Runner::Standard
    );
    for (from, to) in [
        ("button \"More\"", "button \"More\" press=change"),
        ("button \"File\"", "button \"File\" -exact-menu=\"status\""),
        (
            "id=\"more\" popover=\"auto\" role=\"menu\"",
            "id=\"more\" popover=\"auto\"",
        ),
        (
            "id=\"more\" popover=\"auto\" role=\"menu\"",
            "id=\"more\" popover=\"manual\"",
        ),
        (
            "id=\"more\" popover=\"auto\" role=\"menu\"",
            "id=name popover=\"auto\"",
        ),
    ] {
        let message = refused(&plan(&source.replace(from, to)));
        assert!(
            message.contains("a submenu needs a button"),
            "{to}: {message}"
        );
    }
}

/// `toggle` reports a dialog that only `showModal` opens.
#[test]
fn a_modal_dialog_with_popover_can_report_its_toggle() {
    let page = r#"component App:
  state shown = ""
  action show:
    showModal("info")
  action told(e: ToggleEvent):
    shown = e.newState
  view:
    column:
      button "Show" press=show
      dialog id="info" aria-label="Info" popover="auto" toggle=told:
        button shown press=show
"#;
    for role in ["", " role=\"menu\""] {
        let page = page.replace("popover=\"auto\"", &format!("popover=\"auto\"{role}"));
        let runner = admit(&plan(&page), &App::default());
        assert_eq!(runner.unwrap(), Runner::Standard, "{role}");
    }
    // Without an `id`, nothing opens it.
    let message = refused(&plan(&page.replace(" id=\"info\"", "")));
    assert!(message.contains("give a panel an `id`"), "{message}");
}

/// An action opens a panel or a menu beside a named element of the page.
#[test]
fn seeded_an_action_opens_a_popover_of_the_page() {
    const PAGE: &str = r#"component App:
  state shown = ""
  state name = "info"
  action show:
    showPopover("info", source="anchor")
  action flip:
    togglePopover("info")
  action hide:
    hidePopover("info")
  action told(e: ToggleEvent):
    shown = e.newState
  view:
    column:
      text "Report" id="anchor"
      button "Show" press=show
      button "Flip" press=flip
      column id="info" popover="auto" toggle=told:
        button "Hide" press=hide
      text shown
"#;
    for (from, to) in [
        ("", ""),
        ("popover=\"auto\"", "popover=\"manual\""),
        ("popover=\"auto\"", "popover=\"auto\" role=\"menu\""),
        // A computed name can be any popover, and a computed `id` any source.
        ("showPopover(\"info\"", "showPopover(name"),
        ("source=\"anchor\"", "source=name"),
        ("id=\"anchor\"", "id=name"),
        (
            "column id=\"info\"",
            "dialog aria-label=\"Info\" id=\"info\"",
        ),
        (
            "source=\"anchor\"",
            "source=\"anchor\", sourceRect=DOMRect(x=1, y=1, width=9, height=9)",
        ),
        (
            "togglePopover(\"info\"",
            "togglePopover(\"info\", source=\"anchor\", sourceRect=DOMRect(x=1, y=1, width=9, height=9)",
        ),
    ] {
        let page = plan(&PAGE.replacen(from, to, 1));
        let runner = admit(&page, &App::default());
        assert_eq!(runner.unwrap(), Runner::Standard, "{to}");
    }
    for (from, to, reason) in [
        (
            "hidePopover(\"info\")",
            "hidePopover(\"other\")",
            "give `showPopover`, `togglePopover` and `hidePopover` the `id`",
        ),
        ("id=\"anchor\"", "", "that `source` names"),
        (
            "showPopover(\"info\", source=\"anchor\"",
            "showPopover(\"other\", source=\"anchor\", sourceRect=DOMRect(x=1, y=1, width=9, height=9)",
            "give `showPopover`, `togglePopover` and `hidePopover` the `id`",
        ),
        (
            "source=\"anchor\"",
            "source=\"other\", sourceRect=DOMRect(x=1, y=1, width=9, height=9)",
            "that `source` names",
        ),
        (
            "source=\"anchor\"",
            "source=\"anchor\", selectionStart=1, selectionEnd=3",
            "need the `id` of a plain text `input`",
        ),
        (
            "text \"Report\"",
            "button \"Icon\" -exact-menu=\"status\" popovertarget=\"info\"\n      text \"Report\"",
            "of its own",
        ),
        (
            "text shown",
            "button \"Save\" interestfor=\"tip\"\n      text \"Saves\" id=\"tip\" popover=\"hint\" toggle=told",
            "Windows delivers `toggle` from a panel",
        ),
    ] {
        // A command with a computed name does not excuse the others.
        for computed in ["", "  action other:\n    showPopover(name, source=name)\n"] {
            let page = PAGE.replacen(from, to, 1);
            assert_ne!(page, PAGE, "{from}");
            let page = page.replace("  action told", &format!("{computed}  action told"));
            let message = refused(&plan(&page));
            assert!(message.contains(reason), "{to}: {message}");
        }
    }
    // Neither does a computed source excuse the target of the same command.
    let computed = "showPopover(\"other\", source=name)";
    let page = PAGE.replace("showPopover(\"info\", source=\"anchor\")", computed);
    let message = refused(&plan(&page));
    assert!(message.contains("give `showPopover`"), "{message}");
    // The menu of a status icon belongs to the icon.
    let icon = "button \"Icon\" -exact-menu=\"status\" popovertarget=\"tools\"\n      column id=\"tools\" popover=\"auto\" role=\"menu\":\n        button \"Hide\" press=hide\n      text shown";
    let page = PAGE.replace("text shown", icon);
    assert_eq!(
        admit(&plan(&page), &App::default()).unwrap(),
        Runner::Standard
    );
    let page = page.replace("hidePopover(\"info\")", "hidePopover(\"tools\")");
    let message = refused(&plan(&page));
    assert!(message.contains("the menu of an icon"), "{message}");
}

/// Offsets count in the text of a field that shows it as it is.
#[test]
fn seeded_a_range_needs_a_plain_field() {
    const PAGE: &str = r#"atom person prefix="@"

component App:
  state draft = "the tide"
  state name = "note"
  action point:
    showPopover("info", source="note", selectionStart=4, selectionEnd=8)
  view:
    column:
      input id="note" aria-label="Note" bind=draft
      button "Point" press=point id="other"
      column id="info" popover="manual":
        text "Tide"
"#;
    for (from, to, admitted) in [
        ("", "", true),
        ("input id", "textarea id", true),
        ("id=\"note\"", "id=name", true),
        (
            "input id=\"note\"",
            "input type=\"password\" id=\"note\"",
            false,
        ),
        (
            "input id=\"note\"",
            "input type=\"search\" id=\"note\"",
            false,
        ),
        (
            "input id=\"note\"",
            "textarea markup=\"markdown\" id=\"note\"",
            false,
        ),
        (
            "input id=\"note\" aria-label=\"Note\" bind=draft",
            "input type=\"color\" id=\"note\" aria-label=\"Note\" value=\"#102030\"",
            false,
        ),
        (
            "input id=\"note\"",
            "textarea atoms=\"person\" atomFaces=[] id=\"note\"",
            false,
        ),
        // A search field whose name is computed can be the source too.
        (
            "input id=\"note\"",
            "input type=\"search\" id=name aria-label=\"Find\" bind=draft\n      input id=\"note\"",
            false,
        ),
        ("source=\"note\"", "source=\"other\"", false),
        // A computed name does not excuse a page that has no such field.
        (
            "input id=\"note\" aria-label=\"Note\" bind=draft",
            "text draft id=name",
            false,
        ),
    ] {
        let page = plan(&PAGE.replacen(from, to, 1));
        let result = admit(&page, &App::default());
        match admitted {
            true => assert_eq!(result.unwrap(), Runner::Standard, "{to}"),
            false => assert!(
                refused(&page).contains("need the `id` of a plain text"),
                "{to}"
            ),
        }
    }
}

#[test]
fn desktop_styles_and_a_checked_symbol_row() {
    let source = r#"component App:
  state note = ""
  action add:
    note = "added"
  view:
    main:
      header appearance="none":
        button "Filled" buttonStyle="filled" press=add
        button "Bordered" buttonStyle="bordered" press=add
        button "Plain" buttonStyle="plain" press=add
        button "Menu" popovertarget="actions"
      column id="actions" popover="auto" role="menu":
        button role="menuitemcheckbox" aria-checked=true press=add:
          image "symbol:add" alt="" aria-hidden=true
          text "Add Item"
      text "Select me" user-select="text"
      input aria-label="Note" bind=note caret-color="transparent"
"#;
    assert_eq!(refused(&plan(source)), "");
    let dynamic = source.replace(
        r#""symbol:add""#,
        r#"(note == "" ? "symbol:add" : "symbol:star")"#,
    );
    assert_eq!(refused(&plan(&dynamic)), "");
    assert!(!refused(&plan(&dynamic.replace("symbol:star", "star.png"))).is_empty());
}
#[test]
fn styled_buttons_use_the_system_palette() {
    let button = view(r#"button "Pin" buttonStyle="plain""#);
    assert_eq!(admit(&button, &App::default()).unwrap(), Runner::Standard);
}

#[test]
fn selection_requires_a_literal_on_text() {
    let mut app = App::default();
    app.uniform = true;
    let label = view(r#"text "Select" user-select="text""#);
    assert!(admit(&label, &app)
        .unwrap_err()
        .iter()
        .any(|r| r.message.contains("user-select")));
    assert!(refused(&view(r#"column user-select="text""#)).contains("user-select"));
    let computed = plan(
        r#"component App:
  state active = true
  view:
    text "Note" user-select=(active ? "text" : "none")
"#,
    );
    assert!(refused(&computed).contains("user-select"));
}

#[test]
fn a_grading_button_keeps_its_two_captions() {
    let p = plan(
        r#"component App:
  state next = "4 days"
  action grade:
    next = "9 days"
  view:
    button press=grade buttonStyle="bordered-prominent" flex-direction="column":
      text "Good"
      text next
"#,
    );
    assert_eq!(refused(&p), "");
}

/// A secondary click opens a menu of the system, from any element but a field.
#[test]
fn seeded_a_secondary_click_opens_a_menu_of_the_page() {
    const PAGE: &str = r#"component App:
  state name = "actions"
  action save:
    name = "other"
  view:
    column:
      row id="row" contextPopover="actions":
        box contextPopover=""
        text "Report"
      column id="actions" popover="auto" role="menu":
        button "Save" press=save
"#;
    for (from, to) in [
        ("", ""),
        ("contextPopover=\"actions\"", "contextPopover=name"),
        ("id=\"actions\"", "id=name"),
        ("row id", "row contextmenu=save id"),
    ] {
        let page = plan(&PAGE.replacen(from, to, 1));
        let runner = admit(&page, &App::default());
        assert_eq!(runner.unwrap(), Runner::Standard, "{to}");
    }
    let menu = "on a text field, which has a menu of its own";
    for (from, to, reason) in [
        (
            "contextPopover=\"actions\"",
            "contextPopover=\"row\"",
            "give `contextPopover` the `id`",
        ),
        (" role=\"menu\"", "", "give `contextPopover` the `id`"),
        (
            "text \"Report\"",
            "input aria-label=\"Name\" contextPopover=\"actions\"",
            menu,
        ),
        (
            "text \"Report\"",
            "text:\n          text \"Report\" contextPopover=\"actions\"",
            menu,
        ),
        (
            "button \"Save\"",
            "button \"Save\" contextPopover=\"actions\"",
            menu,
        ),
        (
            "role=\"menu\"",
            "role=\"menu\" contextPopover=\"actions\"",
            menu,
        ),
        (
            "text \"Report\"",
            "button \"Icon\" -exact-menu=\"status\" popovertarget=\"actions\"",
            "of its own",
        ),
    ] {
        let page = PAGE.replacen(from, to, 1);
        assert_ne!(page, PAGE, "{from}");
        let message = refused(&plan(&page));
        assert!(message.contains(reason), "{to}: {message}");
    }
    // No click arrives on a hint, on an icon in the notification area or in the menu of one.
    for rest in [
        "button \"Save\" interestfor=\"tip\"\n        column id=\"tip\" popover=\"hint\" HERE:\n          text \"Saves\"",
        "button \"Save\" interestfor=\"tip\"\n        column id=\"tip\" popover=\"hint\":\n          text \"Saves\" HERE",
        "button \"Save\" interestfor=\"tip\"\n        column id=\"tip\" popover=\"manual\" role=\"tooltip\":\n          text \"Saves\" HERE",
        "button \"Icon\" -exact-menu=\"status\" popovertarget=\"tray\" HERE\n        column id=\"tray\" popover=\"auto\" role=\"menu\":\n          button \"Hide\"",
        "button \"Icon\" -exact-menu=\"status\" popovertarget=\"tray\"\n        column id=\"tray\" popover=\"auto\" role=\"menu\":\n          button \"Hide\" HERE",
    ] {
        let page = PAGE.replacen("text \"Report\"", rest, 1);
        let runner = admit(&plan(&page.replace(" HERE", "")), &App::default());
        assert_eq!(runner.unwrap(), Runner::Standard, "{rest}");
        let page = page.replace("HERE", "contextPopover=\"actions\"");
        let message = refused(&plan(&page));
        assert!(message.contains(menu), "{rest}: {message}");
    }
    // An empty name opens nothing, so it is no opener of a menu with a computed `id`.
    let page = PAGE.replace("\"actions\":", "\"\":");
    let page = page.replace("id=\"actions\"", "id=name");
    let message = refused(&plan(&page));
    assert!(message.contains("name it in a button's"), "{message}");
}
