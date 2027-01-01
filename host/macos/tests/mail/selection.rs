use super::*;

#[test]
#[ignore = "checks multiline input records on both session owners"]
fn multiline_input_on_appkit() {
    for worker in [false, true] {
        super::exercise_list_fixture(
            worker,
            "MultilineInput",
            include_str!("multiline-input.contract"),
            include_str!("MultilineInput.swift"),
        );
    }
}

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

#[path = "../../../../apple/tool/tests/fields/formats.rs"]
mod formats;

#[test]
#[ignore = "formats a Markdown field on both session owners"]
fn seeded_format_waits_for_a_composition_and_logs_each_refusal() {
    let fixture = [
        include_str!("../../../../apple/tool/tests/fields/FormatChecks.swift"),
        include_str!("FormatsWindow.swift"),
    ]
    .concat();
    for worker in [false, true] {
        super::exercise_list_fixture(worker, "Formats", &with_list(&formats::app()), &fixture);
    }
}

#[test]
#[ignore = "opens the selection menus of AppKit editors on both session owners"]
fn app_actions_join_the_appkit_selection_menu() {
    for worker in [false, true] {
        super::exercise_list_fixture(
            worker,
            "SelectionMenu",
            &with_list(include_str!(
                "../../../../apple/tool/tests/fields/selection-menu.contract"
            )),
            include_str!("SelectionMenuWindow.swift"),
        );
    }
}

/// Only a plan with a virtual list can run its engine on the worker.
fn with_list(app: &str) -> String {
    let end = app.find("component Word").unwrap_or(app.len());
    let (app, rest) = app.split_at(end);
    format!(
        "{app}      list virtualized=true height=20 estimated-item-height=20:\n        \
         for row in [\"row\"] key=row:\n          text row\n{rest}"
    )
}

#[test]
#[ignore = "replaces text ranges in AppKit editors on both session owners"]
fn a_text_range_ends_with_the_text_it_was_taken_from() {
    let app = include_str!("../../../../apple/tool/tests/fields/text-ranges.contract");
    for worker in [false, true] {
        super::exercise_list_fixture(
            worker,
            "TextRanges",
            &with_list(app),
            include_str!("RangeWindow.swift"),
        );
    }
}

#[test]
#[ignore = "measures the text of AppKit fields on both session owners"]
fn fields_and_scrollers_answer_where_they_are() {
    let app = include_str!("../../../../apple/tool/tests/fields/measured.contract");
    for worker in [false, true] {
        super::exercise_list_fixture(
            worker,
            "Measured",
            &with_list(app),
            include_str!("MeasuredWindow.swift"),
        );
    }
}

#[test]
#[ignore = "asks AppKit editors for a selection on both session owners"]
fn a_selection_answers_the_action_that_asked_for_it() {
    let app = include_str!("../../../../apple/tool/tests/fields/selection-answers.contract");
    for worker in [false, true] {
        super::exercise_list_fixture(
            worker,
            "SelectionAnswers",
            &with_list(app),
            include_str!("SelectionAnswerWindow.swift"),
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
#[ignore = "presses inline atoms on both session owners"]
fn atom_presses_on_appkit() {
    for worker in [false, true] {
        super::exercise_list_fixture(
            worker,
            "PressAtoms",
            include_str!("press-atoms.contract"),
            include_str!("PressAtomsWindow.swift"),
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

#[test]
#[ignore = "composes text in AppKit editors that hear its start on both owners"]
fn a_composition_tells_appkit_its_start_once() {
    for worker in [false, true] {
        super::exercise_list_fixture(
            worker,
            "CompositionStart",
            include_str!("../../../../apple/tool/tests/fields/composition-start.contract"),
            include_str!("CompositionStartWindow.swift"),
        );
    }
}

#[test]
#[ignore = "moves the focus between AppKit controls on both owners"]
fn each_appkit_focus_event_names_the_other_element() {
    let page = include_str!("../../../../apple/tool/tests/fields/focus-pairs.contract");
    // Only an app with a virtualized list runs its engine on a worker.
    let page = page.replacen(
        "component App\n",
        "component App\n  state rows = range(80)\n",
        1,
    ) + r#"      list virtualized=true listStyle="none" height=80 estimated-item-height=40
        for i in rows key=`r${i}`
          text `Row ${i}`
      button "Panel" popovertarget="panel" testId="panelButton"
      column id="panel" popover="manual" width=260 height=180
        button "Start" id="start" testId="start" press=end
        column focusin=gained focusout=lost
          input id="destination" testId="destination" aria-label="Destination"
          button "Done" id="done" popovertarget="panel" popovertargetaction="hide" testId="done"
      button "Options" commandfor="sheet" command="show-modal" testId="options"
      dialog id="sheet" aria-label="Options" width=300 height=200:
        button "From" id="from" testId="from" press=end
        input id="to" testId="to" aria-label="To" focus=gained
"#;
    let glass = page.replace("width=300", r#"width=300 backgroundMaterial="glass""#);
    for (worker, fixture) in [(false, page), (true, glass)] {
        super::exercise_list_fixture(
            worker,
            "FocusPairs",
            &fixture,
            include_str!("FocusPairsWindow.swift"),
        );
    }
}

#[test]
#[ignore = "disables a toolbar search from the start of a composition on both owners"]
fn a_search_that_its_start_disables_tells_the_end() {
    for worker in [false, true] {
        super::exercise_list_fixture(
            worker,
            "SearchStart",
            include_str!("search-start.contract"),
            include_str!("SearchStartWindow.swift"),
        );
    }
}

#[test]
#[ignore = "draws and reads texts whose language changes in an AppKit window on both owners"]
fn a_text_is_drawn_and_spoken_in_its_language() {
    for worker in [false, true] {
        super::exercise_list_fixture(
            worker,
            "Languages",
            include_str!("../../../../apple/tool/tests/fields/languages.contract"),
            include_str!("LanguagesWindow.swift"),
        );
    }
}

#[test]
#[ignore = "draws shrunk paragraphs in an AppKit window on both session owners"]
fn a_text_that_wraps_is_drawn_at_the_largest_size_that_fits() {
    let app = include_str!("../../../../apple/tool/tests/fields/fitting.contract");
    for worker in [false, true] {
        super::exercise_list_fixture(
            worker,
            "Fitting",
            &with_list(app),
            include_str!("FittingWindow.swift"),
        );
    }
}

#[test]
#[ignore = "reads the colours of a shaped line in both appearances in an AppKit window"]
fn a_shaped_line_draws_each_run_in_its_own_light_and_dark_ink() {
    super::exercise_list_fixture(
        false,
        "Inks",
        include_str!("../../../../apple/tool/tests/appearance/glyph-inks.contract"),
        include_str!("InksWindow.swift"),
    );
}

#[test]
#[ignore = "clicks a wrapped button inside a shaped paragraph in an AppKit window"]
fn a_shaped_paragraph_keeps_the_button_among_its_words() {
    super::exercise_list_fixture(
        false,
        "ShapedLinks",
        include_str!("shaped-links.contract"),
        include_str!("ShapedLinksWindow.swift"),
    );
}

#[test]
#[ignore = "edits a grouped list while its header and footer change"]
fn marked_input_updates_the_group_footer() {
    super::exercise_list_fixture(
        true,
        "MarkedFooter",
        r#"component App:
  state name = ""
  view:
    list listStyle="inset-grouped":
      section:
        header:
          if name.length > 1:
            text "Deck details" testId="heading"
        row:
          input bind=name aria-label="Deck name" testId="deck"
        footer:
          if name == "":
            text "Enter a deck name" testId="hint"
      section:
        row:
          text "Review settings" testId="settings"
"#,
        include_str!("MarkedFooter.swift"),
    );
}

#[test]
#[ignore = "presses Markdown task boxes in a native AppKit window"]
fn markdown_task_boxes_on_appkit() {
    super::exercise_list_fixture(
        false,
        "Tasks",
        r##"component App:
  state draft = "🌊\n- [ ] Send the notes to everyone who came to the meeting\n- [X] Book **the** [rooms](who:1)\n  continuation\n> - [x] Milk\n- Bread\n* אורז\n> Tea\n> שלום\n>> text\n> > text"
  state edits = 0
  state blue = false
  action retint:
    blue = true
  action edit(value: string):
    draft = value
    edits = edits + 1
  view:
    column width="100%" height="100%" accent-color=(blue ? "#0000ff" : "#ff0000"):
      textarea testId="draft" value=draft input=edit markup="markdown" aria-label="Page" width=240 height=180
      text edits testId="edits"
      button "Blue" press=retint testId="blue"
"##,
        include_str!("TasksWindow.swift"),
    );
}

#[test]
#[ignore = "edits decorated fields in an AppKit window"]
fn field_decorations_on_appkit() {
    super::exercise_list_fixture(
        false,
        "Decorations",
        concat!(
            include_str!("../../../../apple/tool/tests/fields/decorations.contract"),
            "\n      input testId=\"plainLine\" value=plain input=editPlain aria-label=\"Plain line\"\n"
        ),
        include_str!("DecorationsWindow.swift"),
    );
}

#[test]
#[ignore = "wraps and submits a single value in an AppKit window"]
fn vertical_input() {
    let app = include_str!("../../../../apple/tool/tests/fields/vertical_input.contract");
    let mixed = format!("{app}      textarea bind=locked selectionchange=keep height=40 aria-label=\"Notes\" testId=\"notes\"\n");
    for worker in [false, true] {
        super::exercise_list_fixture(
            worker,
            "Vertical",
            &with_list(if worker { app } else { &mixed }),
            include_str!("VerticalWindow.swift"),
        );
    }
}

#[test]
#[ignore = "runs a linked direct AppKit session with a live clock"]
fn a_due_timer_can_retire_a_mac_field_or_button() {
    super::exercise_list_fixture(
        false,
        "InputReceipt",
        r#"component App:
  state draft = ""
  state step = 0
  action next:
    step = step + 1
    draft = "closed"
  action edit(value: string):
    draft = value
  action send:
    draft = "sent"
  action refuse:
    step = 1 / (step - step)
  task alarm when step < 5 key=step:
    after(60000, next)
  view:
    column:
      input value=draft input=edit disabled=(step >= 1) aria-label="Name" testId="draft"
      if step < 2:
        button "Send" press=send testId="send"
      input value=draft submit=send disabled=(step >= 3) aria-label="Subject" testId="subject"
      input value="" paste=send disabled=(step >= 4) aria-label="Body" testId="body"
      input value="" paste=refuse aria-label="Paste" testId="paste"
      text `${draft} ${step}` testId="label"
"#,
        r#"extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let host = sessionView, !macCoreOffMain, let session = host.session else {
      fatalError("missing direct session")
    }
    func id(_ name: String) -> UInt32 { host.testIds.first { $0.value == name }!.key }
    func check(_ step: Int, _ confirmed: Bool) {
      let label = host.snapshot!.text(id("label"))
      precondition(!confirmed && label == "closed \(step)", "step \(step) confirmed=\(confirmed) label=\(label)")
    }
    precondition(host.deliverFieldText(nodeId: id("draft"), value: "first"))
    precondition(host.snapshot?.text(id("label")) == "first 0")
    precondition(exact_session_live_clock(session, { macHostNowMs() + 120_000 }))
    check(1, host.deliverFieldText(nodeId: id("draft"), value: "late"))
    precondition(exact_session_live_clock(session, { macHostNowMs() + 240_000 }))
    check(2, host.performAccessiblePress(id("send")))
    precondition(exact_session_live_clock(session, { macHostNowMs() + 360_000 }))
    check(3, host.deliverFieldSubmit(nodeId: id("subject")))
    precondition(exact_session_live_clock(session, { macHostNowMs() + 480_000 }))
    let scene = host.snapshot!
    let body = scene.node(id("body"))!
    let target = ExactSceneTarget(
      revision: scene.header.revision, node: body.node, generation: body.generation)
    let delivered = postAppNativeEvent(
      session, target, SceneNativeEvent.paste.rawValue, PastedFile.payload([], "body"), scene)
    host.take()
    check(4, delivered)
    precondition(exact_session_live_clock(session, { macHostNowMs() + 600_000 }))
    check(5, host.post(paste: "text", PasteHTML(), files: [], to: host.snapshot!.node(id("paste"))!))
  }
}"#,
    );
}

#[test]
#[ignore = "moves between buttons in an AppKit window without text fields"]
fn focus_pairs_without_fields() {
    super::exercise_list_fixture(
        false,
        "ButtonFocus",
        r#"component App
  state log = ""
  action enter(e: FocusEvent)
    log = (e.relatedTarget ?? "none") + (e.within ? "+" : "")
  view
    column focusin=enter
      button "First" id="first" tabindex=0 testId="first"
      button "Last" id="last" tabindex=0 testId="last"
      text log testId="log"
"#,
        r#"extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView else { fatalError("missing window") }
    if !window.isKeyWindow { window.becomeKey() }
    func id(_ name: String) -> UInt32 { host.testIds.first { $0.value == name }!.key }
    for name in ["first", "last"] {
      let button = host.views[id(name)]!
      precondition(window.makeFirstResponder(button) && window.firstResponder === button)
    }
    precondition(host.snapshot?.text(id("log")) == "first+")
  }
}"#,
    );
}

#[test]
#[ignore = "edits italic comments in an AppKit window"]
fn comment_fonts_on_appkit() {
    super::exercise_list_fixture(
        false,
        "Comment",
        include_str!("../../../../apple/tool/tests/fields/comment.contract"),
        include_str!("CommentWindow.swift"),
    );
}

#[test]
#[ignore = "opens the AppKit Find bar in a bound editor"]
fn find_in_textarea_on_macos() {
    super::exercise_list_fixture(
        true,
        "EditorFind",
        include_str!("find.contract"),
        include_str!("EditorFind.swift"),
    );
}

#[test]
#[ignore = "deletes and restores filters in AppKit search fields"]
fn search_tokens_keep_the_query_and_marked_text() {
    let page = include_str!("search-tokens.contract");
    for worker in [false, true] {
        super::exercise_list_fixture(
            worker,
            "SearchTokens",
            page,
            include_str!("SearchTokensWindow.swift"),
        );
    }
}

#[test]
#[ignore = "sends mouse movement through an AppKit window"]
fn hover_reports_the_pointer() {
    for worker in [false, true] {
        super::exercise_list_fixture(
            worker,
            "HoverPointer",
            include_str!("hover-pointer.contract"),
            include_str!("HoverPointerWindow.swift"),
        );
    }
}

#[test]
#[ignore = "drags across native text views in an AppKit window"]
fn select_across_paragraphs_on_appkit() {
    super::exercise_list_fixture(
        false,
        "SelectionGroup",
        include_str!("selection-group.contract"),
        include_str!("SelectionGroupWindow.swift"),
    );
}

#[test]
#[ignore = "selects text in an AppKit window"]
fn a_paragraph_paints_its_selection() {
    super::exercise_list_fixture(
        false,
        "PaintedSelection",
        include_str!("painted-selection.contract"),
        include_str!("PaintedSelectionWindow.swift"),
    );
}

#[test]
#[ignore = "selects text in an AppKit window"]
fn one_selection_goes_through_the_rows_of_a_list() {
    for worker in [false, true] {
        super::exercise_list_fixture(
            worker,
            "ListText",
            include_str!("list-text.contract"),
            include_str!("ListTextWindow.swift"),
        );
    }
}

/// The rule in `Links.swift` that a fixture of this name breaks, and what it reads instead.
pub(in super::super) fn seed(name: &str) -> Option<(&'static str, &'static str)> {
    match name {
        "SelectStaleRows" => Some((
            "guard !isList || holdsRows(host), bind(mounted) else",
            "guard bind(mounted) else",
        )),
        "SelectMissingRows" => Some((
            "guard let words = rowWords(host, owner, row..<end) else { return nil }",
            "let words = [[String]](repeating: [], count: end - row)",
        )),
        "SelectLaysOutAll" => Some((
            "backgroundLayoutEnabled = false",
            "backgroundLayoutEnabled = true",
        )),
        "SelectWaits" => Some(("while quiet < 8 {", "while quiet < 400 {")),
        "SelectOldWords" => Some((
            "macSameUTF8(part.text, paragraph.view.selectionWords)",
            "true",
        )),
        "SelectNextLetter" => Some((
            "return part.range.location + view.selectionIndex(",
            "return 1 + part.range.location + view.selectionIndex(",
        )),
        "SelectAlone" => Some((
            "(scrolls || !crossed) ? current : nil",
            "false ? current : nil",
        )),
        _ => None,
    }
}

fn refuse(contract: &str, window: &str, seeds: &[(&str, &str)]) {
    let app = tempfile::tempdir().unwrap();
    fs::write(app.path().join("app.contract"), contract).unwrap();
    let manifest = r#"{"lang":"en","data":["markdown-links"],"app":{"name":"Select","id":"org.example.select"},"host":{"macos":{"workerEngine":false}}}"#;
    fs::write(app.path().join("app.json"), manifest).unwrap();
    let window = format!("private let expectsWorker = false\n{window}");
    for &(name, refusal) in seeds {
        let out = workspace_root().join(format!("target/macos-{}", name.to_lowercase()));
        let home = build_window_fixture(app.path(), &out, name, &window, WindowMode::Offscreen);
        let root = home.path().canonicalize().unwrap();
        let result = launch_window(&root, name, ["--exact-background"]);
        let stderr = String::from_utf8_lossy(&result.stderr);
        assert!(
            !result.status.success() && stderr.contains(refusal),
            "{name}: {stderr}"
        );
    }
}

#[test]
#[ignore = "selects text in AppKit windows"]
fn seeded_a_selection_in_a_list_reads_each_row_as_it_is() {
    refuse(
        include_str!("list-text.contract"),
        include_str!("ListTextWindow.swift"),
        &[
            ("SelectStaleRows", "waiting for the end of the selection"),
            ("SelectMissingRows", "a Shift-click"),
            ("SelectLaysOutAll", "words that nothing shows are laid out"),
            ("SelectWaits", "a press without a release"),
        ],
    );
}

#[test]
#[ignore = "selects text in AppKit windows"]
fn seeded_a_painted_selection_follows_the_words_and_the_pointer() {
    refuse(
        include_str!("painted-selection.contract"),
        include_str!("PaintedSelectionWindow.swift"),
        &[
            ("SelectOldWords", "a selection of replaced words"),
            ("SelectNextLetter", "a double click"),
        ],
    );
}

#[test]
#[ignore = "selects text in an AppKit window"]
fn seeded_a_selection_goes_on_in_the_next_paragraph() {
    refuse(
        include_str!("selection-group.contract"),
        include_str!("SelectionGroupWindow.swift"),
        &[("SelectAlone", "copied first paragraph., expected")],
    );
}

#[test]
#[ignore = "edits a kept row in an active AppKit window unless EXACT_MAIL_VISIBLE=0"]
fn kept_field_holds_its_marked_text() {
    for worker in [false, true] {
        super::exercise_list_fixture(
            worker,
            "KeepMounted",
            include_str!("keep-mounted.contract"),
            include_str!("KeepMountedWindow.swift"),
        );
    }
}

#[test]
#[ignore = "draws a label and a selectable paragraph in an AppKit window"]
fn text_decorations_on_appkit() {
    super::exercise_list_fixture(
        false,
        "Highlights",
        include_str!("highlights.contract"),
        include_str!("HighlightsWindow.swift"),
    );
}

#[test]
#[ignore = "checks the caret at a soft wrap in an AppKit window"]
fn caret_affinity_on_appkit() {
    let app = r#"component App:
  state side = ""
  state draft = "alpha beta gamma delta"
  state answers = ""
  action done(outcome: string, start: number, end: number):
    answers = answers + `${outcome} ${start} ${end};`
  action edit(value: string, e: InputEvent):
    draft = value
    if e.isComposing:
      check(1.2, 1.8)
  action check(a: number, b: number):
    setSelectionRange("note", a, b, affinity="upstream", then=done)
    setSelectionRange("note", a, a, affinity="downstream", then=done)
  action moved(e: InputEvent):
    side = `${e.selectionStart}:${e.selectionEnd}:${e.selectionAffinity}`
  action place(where: string):
    focus("note")
    setSelectionRange("note", 6, 6, affinity=where)
  view:
    column:
      textarea id="note" testId="note" aria-label="Note" value=draft input=edit selectionchange=moved font-size=20 width=90 height=160
      button "Up" testId="upstream" press=place("upstream")
      button "Down" testId="downstream" press=place("downstream")
      text answers testId="answers"
      text side testId="side"
"#;
    let window = r#"extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    let host = sessionView!
    func id(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func until(_ ready: () -> Bool) {
      let limit = Date().addingTimeInterval(8)
      while !ready() {
        precondition(Date() < limit, "missing caret report")
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
    }
    until { id("note") != nil }
    window!.layoutIfNeeded()
    let area = (host.views[id("note")!] as! SceneTextAreaScroll).textArea
    func place(_ side: String) -> NSRect {
      precondition(host.performAccessiblePress(id(side)!))
      until { host.snapshot?.text(id("side")!) == "6:6:\(side)" }
      precondition(area.selectedRange() == NSRange(location: 6, length: 0))
      // firstRect(forCharacterRange:) always measures the downstream position.
      let layout = area.textLayoutManager!
      let selection = layout.textSelections.first!
      var caret = NSRect.null
      layout.enumerateTextSegments(
        in: selection.textRanges.first!, type: .selection,
        options: selection.affinity == .upstream ? [.upstreamAffinity] : []
      ) { _, rect, _, _ in
        caret = rect
        return false
      }
      return caret
    }
    let upper = place("upstream")
    let lower = place("downstream")
    precondition(upper.minY < lower.minY && upper.minX > lower.minX, "\(upper) \(lower)")
    area.setMarkedText(
      "仮", selectedRange: NSRange(location: 1, length: 0),
      replacementRange: NSRange(location: 6, length: 0))
    until { host.snapshot?.text(id("answers")!) == "unavailable -1 -1;composing -1 -1;" }
    precondition(area.hasMarkedText())
  }
}"#;
    for worker in [false, true] {
        super::exercise_list_fixture(worker, "Affinity", &with_list(app), window);
    }
}

#[test]
#[ignore = "resizes four live AppKit fields with generated hint links"]
fn placeholder_choices_follow_each_cell_layout() {
    super::exercise_list_fixture(
        false,
        "Hints",
        include_str!("hints.contract"),
        include_str!("HintsWindow.swift"),
    );
}
