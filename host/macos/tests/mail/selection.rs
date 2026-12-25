#[test]
#[ignore = "builds the AppKit editor and reader on both session owners"]
fn selection_commands_on_appkit() {
    for worker in [false, true] {
        super::exercise_list_fixture(
            worker,
            "MultilineInput",
            include_str!("multiline-input.contract"),
            include_str!("MultilineInput.swift"),
        );
        super::exercise_list_fixture(
            worker,
            "Replacement",
            include_str!("replacement.contract"),
            include_str!("ReplacementWindow.swift"),
        );
        super::exercise_list_fixture(
            worker,
            "Blocks",
            include_str!("blocks.contract"),
            include_str!("BlocksWindow.swift"),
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
#[ignore = "checks native editor keys and selection delivery on both session owners"]
fn editor_events_on_appkit() {
    for worker in [true, false] {
        super::exercise_list_fixture(
            worker,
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
    if k != "Home":
      keys = keys + k
    if k == "ArrowUp" || k == "Tab" || k == "Home":
      preventDefault()
    if k == "Enter" && !e.shiftKey && !e.ctrlKey && !e.altKey && !e.metaKey:
      expanded = true
    if k == "Escape":
      expanded = false
    if k == "o":
      expanded = false
      showModal("reply")
    if k == "p":
      expanded = true
      showPopover("picker")
  view:
    column:
      textarea testId="edit" aria-label="Draft" bind=draft keydown=key selectionchange=select enterkeyhint="send" aria-expanded=expanded width=220 height=60
      input testId="line" aria-label="Name" bind=name keydown=key selectionchange=select width=220
      input testId="plain" aria-label="Plain" value="abc" width=220
      text last testId="last"
      text keys testId="keys"
      text `${expanded}` testId="open"
      column id="picker" popover="auto" width=260 height=120:
        textarea testId="query" aria-label="Query" keydown=key aria-expanded=expanded width=220 height=60
      dialog id="reply" aria-label="Reply":
        textarea testId="answer" aria-label="Answer" keydown=key aria-expanded=expanded width=220 height=60
      list id="messages" virtualized=true listStyle="none" width=320 height=180 estimated-item-height=40:
        for i in rows key=i:
          text `Row ${i}` height=40
"#,
            include_str!("EditorEvents.swift"),
        );
    }
}

#[test]
#[ignore = "right-clicks characters in a window with direct and worker sessions"]
fn character_ranges_on_appkit() {
    // One balanced text and the engine shapes the text of the whole app.
    let shaped = include_str!("character-ranges.contract").replace(
        "testId=\"plain\"",
        "text-wrap-style=\"balance\" testId=\"plain\"",
    );
    let source = include_str!("character-ranges.contract");
    let (system, own) = ("nil", "(view as? MacGlyphTextView)?.selectedRange");
    for (worker, case, contract, selection) in [
        (false, "ShapedRanges", shaped.as_str(), own),
        (false, "CharacterRanges", source, system),
        (true, "CharacterRanges", source, system),
    ] {
        let window = format!(
            "{}\n@MainActor func shapedSelection(_ view: NSView) -> Range<Int>? {{ {selection} }}\n",
            include_str!("CharacterRangesWindow.swift")
        );
        super::exercise_list_fixture(worker, case, contract, &window);
    }
}

#[test]
#[ignore = "measures, draws and copies inline atoms on both session owners"]
fn inline_atoms_on_appkit() {
    for worker in [false, true] {
        super::exercise_list_fixture(
            worker,
            "Atoms",
            include_str!("atoms.contract"),
            include_str!("AtomsWindow.swift"),
        );
    }
}

#[test]
#[ignore = "edits the inline atoms of an AppKit Markdown field"]
fn field_atoms_on_appkit() {
    super::exercise_list_fixture(
        false,
        "FieldAtoms",
        include_str!("field-atoms.contract"),
        include_str!("FieldAtomsWindow.swift"),
    );
}

#[test]
#[ignore = "reads the pixels of paragraphs in an offscreen window"]
fn inline_pills_on_appkit() {
    for worker in [false, true] {
        super::exercise_list_fixture(
            worker,
            "Pills",
            include_str!("pills.contract"),
            include_str!("PillsWindow.swift"),
        );
    }
}
