use super::super::{api, compile, providers};
use super::open;

const COLLECTION_REMINDER: &str = r#"use scheduleLocal as post from "@exact/notifications"
routes nav:
  home "/":
    note "/notes/:id"
type Note = { id: string, title: string }
collection notes: Note key id origin:
  order (id)
component Notes:
  action remind:
    post(id="one", title="Review", tapUrl=path("note", "42"))
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=`${top(nav).id}` navigate=follow:
      button "Remind" press=remind
      list virtualized=true height=200 estimated-item-height=48:
        for n in notes:
          row height=48:
            text n.title
"#;

fn reminder_app() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let manifest = serde_json::json!({
        "app":{"id":"org.example.notes","name":"Notes"},
        "packages":["@exact/notifications"],
        "grants":["notifications.deliver","clipboard.write"]
    });
    std::fs::write(root.join("app.json"), manifest.to_string()).unwrap();
    dir
}

fn collection_reminder(source: &str) -> Result<api::Provider, String> {
    let dir = reminder_app();
    let root = dir.path();
    std::fs::write(root.join("app.contract"), source).unwrap();
    let (app, plan, _) = compile(root, false, None)?;
    Ok(app.provider(&plan))
}

#[test]
fn seeded_collection_reminder_can_handle_external_navigation() {
    assert_eq!(
        collection_reminder(COLLECTION_REMINDER).unwrap(),
        api::Provider::Providers
    );
    let untargeted = COLLECTION_REMINDER.replace(", tapUrl=path(\"note\", \"42\")", "");
    let reason = collection_reminder(&untargeted).unwrap_err();
    assert!(reason.contains("Navigate"), "{reason}");
}

#[cfg(target_os = "linux")]
#[test]
fn seeded_an_app_that_hears_reminder_clicks_starts_from_the_desktop() {
    let hearing = COLLECTION_REMINDER
        .replace(
            "use scheduleLocal as post",
            "use notificationclick, NotificationEvent, scheduleLocal as post",
        )
        .replace(", tapUrl=path(\"note\", \"42\")", "")
        .replace(
            "follow(url: string):\n    nav = go(nav, url)",
            "hear(e: NotificationEvent):\n    nav = go(nav, path(\"note\", e.id))",
        )
        .replace("navigate=follow", "notificationclick=hear");
    let silent = hearing.replace(" notificationclick=hear", "");
    for (source, starts) in [(hearing, true), (silent, false)] {
        let dir = reminder_app();
        let root = dir.path();
        std::fs::write(root.join("app.contract"), source).unwrap();
        let (app, plan, _) = compile(root, false, None).unwrap();
        assert_eq!(app.provider(&plan), api::Provider::Providers);
        let depends = super::super::debian_dependencies(&app, &plan, false);
        assert_eq!(depends.contains("xdg-desktop-portal (>= 1.20)"), starts);
        for file in ["app", "app.exact"] {
            std::fs::write(root.join(file), "").unwrap();
        }
        let package = super::super::debian(root, &app, "1", &depends, &plan).unwrap();
        let list = std::process::Command::new("dpkg-deb")
            .arg("--contents")
            .arg(package)
            .output()
            .unwrap();
        let service = "/usr/share/dbus-1/services/org.example.notes.service";
        assert_eq!(
            String::from_utf8_lossy(&list.stdout).contains(service),
            starts
        );
    }
}

#[test]
fn seeded_collection_reminder_checks_menus_and_shortcuts() {
    let with = |control: &str| {
        let list = format!("{control}\n      list virtualized");
        collection_reminder(&COLLECTION_REMINDER.replace("list virtualized", &list))
    };
    let menu = r#"button "Options" popovertarget="menu"
      text "Notes" contextmenu=remind contextPopover="menu"
      column id="menu" popover="auto" role="menu" position="absolute":
        button "Remind" role="menuitem" press=remind"#;
    assert_eq!(with(menu).unwrap(), api::Provider::Providers);
    let shortcut = with(r#"button "Later" press=remind aria-keyshortcuts="Control+L""#);
    assert_eq!(shortcut.unwrap(), api::Provider::Providers);
}

#[test]
fn seeded_an_app_with_a_native_module_may_have_context_menus() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::write(root.join("app.json"), r#"{"app":{"id":"org.example.notes","name":"Notes"},"packages":["@exact/notifications"],"grants":["notifications.deliver"]}"#).unwrap();
    std::fs::write(
        root.join("app.contract"),
        r#"use cancelLocal from "@exact/notifications"
component Notes:
  action clear:
    cancelLocal(id="one")
  view:
    text "Reminder" contextmenu=clear
"#,
    )
    .unwrap();
    let (app, plan, _) = compile(root, false, None).unwrap();
    assert_eq!(app.provider(&plan), api::Provider::Providers);
}

#[test]
fn seeded_apps_with_packages_and_collections_may_have_a_status_item() {
    let item = r#"button "Notes" -exact-menu="status" title="2 due" popovertarget="tools"
      column id="tools" popover="auto" role="menu" position="absolute":
        button "Remind" role="menuitem" press=remind
      list virtualized"#;
    let collection = COLLECTION_REMINDER.replace("list virtualized", item);
    let ordinary = |source: &str| {
        let types = source.find("type Note").unwrap()..source.find("component Notes").unwrap();
        let list = source.find("      list virtualized").unwrap();
        format!("{}{}", &source[..types.start], &source[types.end..list])
    };
    for source in [collection.clone(), ordinary(&collection)] {
        let provider = collection_reminder(&source);
        assert_eq!(provider.unwrap(), api::Provider::Providers);
        // Spaces around a word change nothing.
        let spaced = source.replace("\"status\"", "\" status \"").replace(
            "column navigationKey",
            "column -exact-menu-remove=\" status-quit \" navigationKey",
        );
        let provider = collection_reminder(&spaced);
        assert_eq!(provider.unwrap(), api::Provider::Providers);
    }
}

/// The app with a coloured range, and an action that hears a selection and the pointer.
fn painted(source: &str) -> String {
    let state = "component Notes:\n  state draft = \"// note\"\n  action edit(next: string):\n    draft = next\n  action heard:\n    draft = \"\"";
    let view = r#"text "Words" user-select="text" selectionchange=heard
      text "Hold" pointerdown=heard
      textarea value=draft input=edit decorations=TextDecorations(value=draft, spans=[TextDecorationSpan(name="comment", start=0, end=2)]) aria-label="Source"
      button "Remind""#;
    let source = source.replace("component Notes:", state);
    format!("decoration comment color=\"#15803d\"\n{source}").replace("button \"Remind\"", view)
}

#[test]
fn seeded_linux_reminder_presenters_match_the_sdk() {
    use std::fs;
    let origin = "commands-origin-Provider.lock";
    let both = "script-origin-Provider.lock";
    for (collection, script, lock, with_commands) in [
        (false, false, "Provider.lock", "commands-Provider.lock"),
        (true, false, "origin-Provider.lock", origin),
        (false, true, "script-Provider.lock", "script-Provider.lock"),
        (true, true, both, both),
    ] {
        let dir = reminder_app();
        let root = dir.path();
        let mut source = COLLECTION_REMINDER.to_owned();
        if !collection {
            source.truncate(source.find("      list virtualized").unwrap());
            source.replace_range(
                source.find("type Note").unwrap()..source.find("component Notes").unwrap(),
                "",
            );
        }
        if script {
            fs::write(
                root.join("app.ts"),
                "export const heading = (s: string) => s.trim();",
            )
            .unwrap();
            source = source
                .replace(
                    "  action remind:",
                    "  resource summary = heading(\"42\") as shape string else empty()\n  action remind:",
                )
                .replace("title=\"Review\"", "title=summary");
        }
        let build = |body: &str| {
            fs::write(root.join("app.contract"), body).unwrap();
            compile(root, false, None)
        };
        let accepted = build(&source);
        if script && exact_js_ts_build::Tools::resolve().is_err() {
            assert!(accepted.err().unwrap().contains("EXACT_TS_TOOLS_DIR"));
        } else {
            let (app, plan, _) = accepted.unwrap();
            let row = api::providers::WindowServices::for_app(&app, &plan).unwrap();
            assert_eq!(row.lock, lock);
            assert_eq!(row.features.contains(&"origin"), collection);
            assert_eq!(row.features.contains(&"script"), script);
            assert!(!row.commands());
        }
        let page = "type Page = { hasFocus: bool }\ncomponent Notes:\n  resource page = exactPage() as shape Page";
        let page = source.replace("component Notes:", page);
        let network = "source fetch() -> number:\n  url \"https://example.org/count\"\ncomponent Notes:\n  resource count = fetch() as shape number";
        let button = |to: &str| source.replace("press=remind", to);
        let select = r#"select value="Oak" aria-label="Tree":
        option "Oak"
      button "Remind""#;
        let mut linked = vec![
            painted(&source),
            button("press=remind title=\"Post\""),
            source.replace("remind:", "remind:\n    removeAllRanges()"),
            source.replace("button \"Remind\"", select),
        ];
        let mut refused = vec![("network", source.replace("component Notes:", network))];
        let another = "remind:\n    openWindow(path(\"home\"))";
        let another = painted(&source).replace("remind:", another);
        let link = painted(&source).replace(
            "button \"Remind\"",
            "link \"Notes\" href=\"/\" window=\"new\"\n      button \"Remind\"",
        );
        let view = "type View = { width: number }\ncomponent Notes:\n  resource size = exactViewport() as shape View";
        let view = source
            .replace("component Notes:", view)
            .replace("\"Remind\"", "(size.width > 400 ? \"Remind\" : \"\")");
        // Beside app.ts, only a window with a collection reads its size.
        let mut unread = None;
        match (collection, script) {
            (false, true) => unread = Some(view),
            (false, false) => linked.push(view),
            (true, _) => {
                let over = "  action over(hovered: bool):\n    copyText(\"42\")\n  view:";
                linked.push(button("press=remind hover=over").replace("  view:", over));
            }
        }
        match collection {
            true => refused.push(("exactPage", page)),
            false => linked.push(page.replace("\"Remind\"", "(page.hasFocus ? \"Remind\" : \"\")")),
        }
        linked.extend([another, link]);
        for (part, variant) in refused {
            let reason = build(&variant)
                .err()
                .expect("unsupported reminder combination");
            assert!(
                reason.contains("@exact/notifications")
                    && reason.contains(part)
                    && reason.contains("omit"),
                "{lock} with {part} gave {reason:?}"
            );
        }
        if !script || exact_js_ts_build::Tools::resolve().is_ok() {
            if let Some(variant) = unread {
                let reason = build(&variant).err().expect("a size beside app.ts");
                assert!(reason.contains("app.ts requires a window"), "{reason}");
            }
            for variant in linked {
                let (app, plan, _) = build(&variant).unwrap_or_else(|e| panic!("{e}\n{variant}"));
                open(&app, &plan, root).unwrap();
                let row = api::providers::WindowServices::for_app(&app, &plan).unwrap();
                assert_eq!(
                    (row.lock, row.commands()),
                    (with_commands, true),
                    "{variant}"
                );
                // Windows of one app post through one service.
                let main = providers::main(root, &app, &plan);
                let shared = api::opens_windows(&plan);
                assert_eq!(main.contains("reminders = reminders"), shared, "{main}");
                assert_eq!(main.contains("run_provider_windows("), shared, "{main}");
                assert_eq!(main.contains("vec![reminders.package(),"), shared, "{main}");
            }
        }
        // A press copies a text and reads the clipboard beside a reminder.
        fs::write(
            root.join("app.json"),
            r#"{"app":{"id":"org.example.notes","name":"Notes"},"packages":["@exact/clipboard","@exact/notifications"],"grants":["notifications.deliver","clipboard.read","clipboard.write"]}"#,
        )
        .unwrap();
        let reading = source
            .replace("component Notes:", "component Notes:\n  mutation pasted as shape ClipboardText\n  action paste:\n    copyText(\"42\")\n    send pasted = readText()")
            .replace("button \"Remind\"", "button \"Paste\" press=paste\n      button \"Remind\"");
        let reading = format!("use readText, ClipboardText from \"@exact/clipboard\"\n{reading}");
        if !script || exact_js_ts_build::Tools::resolve().is_ok() {
            let (app, plan, _) = build(&reading).unwrap();
            open(&app, &plan, root).unwrap();
        }
    }
}
