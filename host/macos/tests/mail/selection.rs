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
