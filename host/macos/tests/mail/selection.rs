#[test]
#[ignore = "builds the AppKit editor and reader on both session owners"]
fn selection_commands_on_appkit() {
    for worker in [false, true] {
        super::exercise_list_fixture(
            worker,
            "Replacement",
            include_str!("replacement.contract"),
            include_str!("ReplacementWindow.swift"),
        );
        super::exercise_list_fixture(
            worker,
            "Selection",
            include_str!("selection.contract"),
            include_str!("SelectionWindow.swift"),
        );
    }
}

#[test]
#[ignore = "compares a native clip and authored padding on both delivery paths"]
fn editor_insets_on_appkit() {
    for worker in [true, false] {
        super::exercise_list_fixture(
            worker,
            "EditorInset",
            include_str!("editor-inset.contract"),
            include_str!("EditorInsetWindow.swift"),
        );
    }
}

#[test]
#[ignore = "opens a reader window with direct and worker sessions"]
fn selectable_paragraph_menus_on_appkit() {
    for worker in [false, true] {
        super::exercise_list_fixture(
            worker,
            "ParagraphMenus",
            include_str!("paragraph-menus.contract"),
            include_str!("ParagraphMenusWindow.swift"),
        );
    }
}

#[test]
#[ignore = "checks native editor keys and selection delivery on the worker"]
fn editor_events_on_appkit() {
    super::exercise_list_fixture(
        true,
        "EditorEvents",
        r#"component App:
  state rows = range(40)
  state draft = ""
  state name = ""
  state last = ""
  state keys = ""
  state expanded = false
  action select(e: InputEvent):
    last = `${e.selectionStart}:${e.selectionEnd}:${e.value}`
  action key(k: string, e: KeyboardEvent):
    keys = keys + k
    if k == "Enter" && !e.shiftKey && !e.ctrlKey && !e.altKey && !e.metaKey:
      expanded = true
    if k == "Escape":
      expanded = false
    if k == "o":
      expanded = false
      showModal("reply")
  view:
    column:
      textarea testId="edit" aria-label="Draft" bind=draft keydown=key selectionchange=select enterkeyhint="send" aria-expanded=expanded width=220 height=60
      input testId="line" aria-label="Name" bind=name selectionchange=select width=220
      text last testId="last"
      text keys testId="keys"
      text `${expanded}` testId="open"
      dialog id="reply" aria-label="Reply":
        textarea testId="answer" aria-label="Answer" keydown=key aria-expanded=expanded width=220 height=60
      list id="messages" virtualized=true listStyle="none" width=320 height=180 estimated-item-height=40:
        for i in rows key=i:
          text `Row ${i}` height=40
"#,
        include_str!("EditorEvents.swift"),
    );
}
