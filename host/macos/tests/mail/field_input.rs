use std::process::{Command, Output};

pub(super) fn text_comparison() -> &'static str {
    let text = include_str!("../../swift/Text.swift");
    &text[text.find("func macSameUTF8(").unwrap()..text.find("struct MacLabel:").unwrap()]
}

#[test]
fn accessibility_edits_and_composition_reach_the_field_once() {
    let contract =
        include_str!("fields.contract").replacen("input(", "input(-exact-writing-tools=false, ", 1);
    run(&contract, include_str!("FieldInput.swift"));
}

#[test]
fn a_limit_cuts_every_edit_and_a_committed_composition() {
    let source = include_str!("fields.contract").replacen(
        "input(",
        r#"input(maxlength=4, -exact-maxlength-boundary="grapheme", "#,
        1,
    );
    run(&source, include_str!("FieldLength.swift"));
}

#[test]
fn fitting_hints_keep_the_active_editor() {
    let contract = include_str!("fields.contract").replace(
        r#"placeholder="Subject""#,
        r#"placeholder=["Search orders", "Search"]"#,
    );
    let common = include_str!("FieldInput.swift")
        .split("NSApplication.shared")
        .next()
        .unwrap();
    let script = [
        common,
        include_str!("../../swift/HintSize.swift"),
        include_str!("HintChoices.swift"),
    ]
    .join("\n");
    run(&contract, &script);
}

#[test]
fn hint_sizes_keep_the_editor_baseline() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("app.contract");
    let config = exact_macos::MacosAppConfig::defaults_for("fields");
    for sized in [false, true] {
        let part = if sized {
            ":\n      ::placeholder:\n        font-size=16"
        } else {
            ""
        };
        std::fs::write(&path, format!("component App:\n  view:\n    input placeholder=\"Find\" aria-label=\"Search\"{part}\n")).unwrap();
        let contract::PortCompiled::Ordinary(plan, _) =
            contract::compile_path_ported_for_target(&path, "macos").unwrap()
        else {
            unreachable!()
        };
        let selected = exact_macos::build::select_for_plan(&plan, &config, true);
        let (_, links) = exact_macos::build::emit_links(&selected);
        assert!(!links.contains("installMacHints"));
        assert_eq!(selected.archive_plan.hint_size, sized);
        assert_eq!(links.contains("func alignHint("), sized);
        assert_eq!(links.contains("size: hints?.hintSize"), sized);
    }

    let script = [
        include_str!("FieldInput.swift")
            .split("NSApplication.shared")
            .next()
            .unwrap(),
        include_str!("FieldGlyphs.swift")
            .split("@MainActor func checkGlyphs")
            .next()
            .unwrap(),
        include_str!("../../swift/HintSize.swift"),
        include_str!("HintSize.swift"),
    ]
    .join("\n");
    run(include_str!("fields.contract"), &script);
}

#[test]
fn a_field_shows_the_whole_glyphs_of_taller_scripts() {
    let common = include_str!("FieldInput.swift")
        .split("NSApplication.shared")
        .next()
        .unwrap();
    let script = [common, include_str!("FieldGlyphs.swift")].join("\n");
    let contract = include_str!("fields.contract");
    let ordinary = contract.replace("outline=\"none\", ", "");
    run(&ordinary, &format!("{script}\ncheckBorderedFields()"));
    let script = format!("{script}\ncheckBareFields()\ncheckBorderedFields()");
    run(contract, &script);
    for (find, replace, expected) in [
        (
            "layout.delegate = controlView as? SceneTextField",
            "layout.delegate = nil",
            "in an edit",
        ),
        (
            "let rect = line.insetBy(dx: 0, dy: -room)",
            "let rect = line",
            "in an edit",
        ),
        ("fitTallGlyphs()\n    guard", "guard", "Latin text kept"),
        (
            "field.cell is NSSecureTextFieldCell && editor.textStorage?.length != 0",
            "false",
            "hidden password",
        ),
        (
            "placeholderString = text\n      alignMacEditor()",
            "placeholderString = text",
            "new plain placeholder",
        ),
        (
            "placeholderAttributedString = next\n      alignMacEditor()",
            "placeholderAttributedString = next",
            "new styled placeholder",
        ),
        (
            "font = face\n    alignMacEditor()",
            "font = face",
            "larger font",
        ),
        (
            "restoreSelection(selection, in: old)\n      fitTallGlyphs()",
            "restoreSelection(selection, in: old)",
            "written by the app",
        ),
        (
            "editor.textContainerInset.height = 0",
            "",
            "left room in the shared editor",
        ),
        (
            "NSGraphicsContext.current == nil && super.usesSingleLineMode",
            "super.usesSingleLineMode",
            "at rest",
        ),
        (
            "NSGraphicsContext.current == nil && super.usesSingleLineMode",
            "false",
            "\\n",
        ),
        (
            "if text?.length == 0 {",
            "if false {",
            "as a placeholder in an edit",
        ),
    ] {
        let output = output(contract, &script, &|source| {
            let seed = source.replace(find, replace);
            assert_ne!(seed, source, "{find}");
            seed
        });
        let errors = String::from_utf8_lossy(&output.stderr);
        assert!(
            !output.status.success() && errors.contains(expected),
            "{find}: {errors}"
        );
    }
}

/// Run `script` with the field classes and the links of `contract`. The window stays off screen.
fn run(contract: &str, script: &str) {
    let output = output(contract, script, &|source| source);
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{errors}");
}

/// What `script` prints and how it ends, after `seed` has changed the classes and the links.
fn output(contract: &str, script: &str, seed: &dyn Fn(String) -> String) -> Output {
    let fields = include_str!("../../swift/Field.swift");
    let part = |from: &str, to: &str| &fields[fields.find(from).unwrap()..fields.find(to).unwrap()];
    let plan = contract::compile(contract).unwrap();
    let config = exact_macos::MacosAppConfig::defaults_for("fields");
    let selected = exact_macos::build::select_for_plan(&plan, &config, true);
    let (_, links) = exact_macos::build::emit_links(&selected);
    if contract.contains("placeholder=[") {
        assert!(links.contains("hintChoices: row.editor_events & (1 << 17) != 0"));
        assert!(links.contains("installMacHints(field, hints.placeholder, colour: phColor"));
    }
    let suggestions = links.contains("class MacSuggestions");
    assert_eq!(suggestions, contract.contains("list="));
    let cells = &links[links.find("final class SceneTextFieldCell:").unwrap()..];
    let recipient = cells.find("final class SceneRecipientCell:").unwrap();
    // A plan without `maxlength` links stubs.
    let limit = match contract.contains("maxlength") {
        true => "@MainActor private enum MarkedEnds",
        false => "@inline(__always) func fittingText(",
    };
    let limit = links.find(limit).unwrap();
    let limit = &links[limit..links.find("typealias MacAreaView").unwrap()];
    let replacement = include_str!("../../swift/ReplaceText.swift");
    let replacement = &replacement[replacement.find("extension TextReplacement {").unwrap()..];
    let source = [
        part("import AppKit", "@MainActor func applyMacFieldBox"),
        part(
            "private let macAreaInset",
            "/// The height that the system's own field asks for",
        ),
        part(
            "private let macBareLight",
            "@MainActor final class MacFieldViews",
        ),
        "typealias MacLineCell = SceneTextFieldCell",
        part(
            "class SceneTextAreaView: NSTextView {",
            "final class SceneTextAreaScroll:",
        ),
        "final class SceneTextAreaScroll: NSScrollView {}",
        "@MainActor func paintMacLine(_: NSTextField, owner _: SessionView? = nil, clear _: Bool = false) {}",
        "@MainActor func dispatchAppMenuKeyEquivalent(_: SessionView, _: NSEvent) -> Bool { false }",
        part(
            "final class SceneSecureTextField:",
            "extension SessionView {\n  // AppKit tests nextValidKeyView",
        ),
        &cells[..recipient + cells[recipient..].find("\n}\n").unwrap() + 3],
        text_comparison(),
        include_str!("../../swift/ActualSize.swift"),
        include_str!("../FieldSelectionStub.swift"),
        if selected.archive_plan.writing_suggestions {
            include_str!("../../swift/WritingSuggestions.swift")
        } else {
            include_str!("../../swift/WritingSuggestionsStub.swift")
        },
        include_str!("../../swift/CompositionStartStub.swift"),
        include_str!("../../swift/Composition.swift")
            .split("extension SessionView")
            .next()
            .unwrap(),
        "typealias MacLimitedBase = SceneTextAreaView",
        limit,
        if contract.contains("maxlength") && !suggestions {
            concat!(
                include_str!("../../swift/Recipients.swift"),
                include_str!("../../swift/RecipientLength.swift")
            )
        } else {
            ""
        },
        include_str!("../../../../apple/selection/TextReplacement.swift"),
        replacement,
        if suggestions {
            include_str!("../../../../apple/scene/Suggestions.swift")
        } else {
            ""
        },
    ]
    .join("\n");
    let source = seed(source);
    if suggestions {
        // Field.swift also declares fallback overloads. Resolve them across files as in an app.
        let dir = tempfile::tempdir().unwrap();
        let main = dir.path().join("main.swift");
        let binary = dir.path().join("fields");
        let field = dir.path().join("Field.swift");
        std::fs::write(&field, source).unwrap();
        std::fs::write(&main, format!("import AppKit\n{script}")).unwrap();
        let build = Command::new("swiftc")
            .args(["-swift-version", "6", "swift/MacSuggestions.swift"])
            .arg(field)
            .arg(main)
            .arg("-o")
            .arg(&binary)
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        Command::new(binary).output().unwrap()
    } else {
        Command::new("swift")
            .args(["-swift-version", "6", "-e", &format!("{source}\n{script}")])
            .output()
            .unwrap()
    }
}

#[test]
fn suggestions_keep_the_editor_and_complete_once() {
    let contract = include_str!("fields.contract").replacen(
        "input(",
        "datalist id=\"tags\":\n              option \"JLPT N2\" value=\"N2\"\n            input(maxlength=1, list=\"tags\", ",
        1,
    );
    let toolbar = include_str!("../../swift/ToolbarSearch.swift");
    let common = include_str!("FieldInput.swift")
        .split("NSApplication.shared")
        .next()
        .unwrap();
    let script = [
        &common.replace(
            "final class SessionView {",
            "final class SessionView {\n  let snapshot: Snapshot? = Snapshot()
  var search: NSTextField?
  var fieldFocus: Visit?
  let testIds = [UInt32:String]()",
        ),
        &toolbar[toolbar.find("class MacHeaderSearchCell").unwrap()..],
        include_str!("Suggestions.swift"),
    ]
    .join("\n");
    run(&contract, &script);
}
