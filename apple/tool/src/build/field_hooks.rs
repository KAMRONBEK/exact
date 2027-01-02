//! What fields and selectable paragraphs link.
use super::super::{captured_inputs, core_archive::CoreArchivePlan, SwiftFiles};
use super::SwiftHooks;
use crate::selection;
use exact_core_plan::AdmissionHost;
use exact_plan::{EventKind, Plan};
use std::path::PathBuf;

/// The app and the host whose fields are selected.
pub(in super::super) struct FieldScope<'a> {
    pub plan: &'a Plan,
    pub app: &'a str,
    /// An edit can add any field to the running app.
    pub reloadable: bool,
    pub canvas: bool,
    pub origin: bool,
    pub account: bool,
    pub simulator: bool,
}

impl SwiftHooks {
    pub(super) fn select_paragraph_reports(
        &mut self,
        plan: &Plan,
        reloadable: bool,
        sources: &mut Vec<PathBuf>,
    ) {
        self.paragraph_selection = reloadable
            || exact_core_plan::paragraph_readers::<{ u32::MAX }>(plan, AdmissionHost::UIKit).any(
                |id| exact_core_plan::handles(plan, &plan.node(id), EventKind::Selectionchange),
            );
        sources.swift(self.paragraph_selection, "selection/ParagraphRange");
        sources.swift(self.paragraph_selection, "selection/ParagraphSelection");
        sources.swift(
            self.paragraph_selection && (reloadable || selection::selection_actions(plan)),
            "selection/ParagraphMenu",
        );
    }

    pub(in super::super) fn emit_field_strings(
        &self,
        companion: bool,
        header: &mut String,
        registry: &mut String,
    ) {
        let prefix = if companion { "exact_images_" } else { "exact_" };
        if self.route_motion {
            let changed = format!("{prefix}revision_route_motion_changed");
            *header += &format!("_Bool {changed}(const void *);\n");
            *registry += &format!("func routeMotionChanged(_ revision: Revision) -> Bool {{ {changed}(revision.raw) }}\n");
        }
        if self.list_rotors {
            CoreArchivePlan::emit_list_rotor(companion, header, registry);
        }
        if self.glass_unions {
            CoreArchivePlan::emit_glass_union(companion, header, registry);
        }
        for (selected, symbol, function) in [
            (self.route_motion, "route_motion", "routeMotionWire"),
            (self.keyboard_context, "keyboard_context", "keyboardContext"),
            (self.suggestions, "suggestion", "suggestion"),
            (self.combobox, "combo_reference", "comboReference"),
        ] {
            if selected {
                emit_string(prefix, symbol, function, header, registry);
            }
        }
    }

    /// Selects the hooks and adds the sources. Returns whether the host links the `textarea`.
    pub(in super::super) fn select_fields(
        &mut self,
        config: &mut CoreArchivePlan,
        scope: FieldScope<'_>,
        sources: &mut Vec<PathBuf>,
    ) -> bool {
        let FieldScope {
            plan,
            app,
            reloadable,
            canvas,
            origin,
            account,
            simulator,
        } = scope;
        let enabled = |test: fn(&Plan) -> bool| reloadable || test(plan);
        config.field_length = (!origin || account) && enabled(selection::field_length);
        config.field_graphemes = config.field_length && enabled(selection::field_graphemes);
        self.field_length = self.field && config.field_length;
        self.padded_fields = self.field && enabled(selection::field_insets);
        self.spaced_fields = self.field && enabled(selection::spaced_field);
        sources.swift(
            self.field && self.colour_scopes && enabled(selection::caret_color),
            "accent/CaretColour",
        );
        let textarea = self.field && enabled(selection::textarea);
        config.hint_size = self.field && enabled(exact_core_plan::native_tables::hint_size);
        config.hint_choices = self.field && enabled(exact_core_plan::native_tables::hint_choices);
        sources.swift(config.hint_size, "controls/HintSize");
        sources.swift(config.hint_choices, "controls/HintChoices");
        config.editor_find = textarea && enabled(exact_core_plan::native_tables::editor_find);
        if config.editor_find {
            sources.group("keyboard", &["TextAreaFind", "FindEscape"]);
            if enabled(exact_core_plan::opens_find) {
                sources.focus(true);
                sources.swift(true, "keyboard/OpenEditorFind");
            }
        }
        self.field_decorations = config.field_decorations;
        sources.swift(
            self.field_decorations && selection::text_decorations(plan),
            "controls/DecoratedLabel",
        );
        self.decoration_checks = simulator && app == "field-decorations" && self.field_decorations;
        if simulator {
            let pads_runs = enabled(exact_core_plan::pads_runs);
            self.select_text_checks(app, config, pads_runs, sources);
        }
        self.keyboard_context = self.field && enabled(selection::keyboard_context);
        config.uikit.keyboard_context = self.keyboard_context;
        config.uikit.keyboard_accessory = textarea && enabled(selection::keyboard_accessory);
        config.uikit.inline_cancel = self.field && enabled(selection::inline_cancel);
        sources.swift(config.uikit.inline_cancel, "search/InlineSearch");
        config.uikit.number_field = self.field && enabled(selection::number_field);
        sources.swift(
            config.uikit.keyboard_accessory,
            "keyboard/TextAreaAccessory",
        );
        config.vertical_input = enabled(exact_core_link::plan_uses_vertical_input);
        self.vertical_input = self.field && config.vertical_input;
        self.growing_textarea = textarea && enabled(selection::editor_lines);
        self.resize_textarea = textarea && enabled(exact_core_link::plan_uses_growing_textarea);
        sources.swift(
            textarea && enabled(selection::textarea_dismissal),
            "swift/TextAreaDismissal",
        );
        self.field_selection = self.field && enabled(selection::field_selection);
        config.selection_events = self.field_selection
            || self.field && enabled(selection::marked_input)
            || !canvas && enabled(exact_core_plan::selection_events);
        self.selection_actions = (self.field || !canvas) && enabled(selection::selection_actions);
        self.keyboard_actions = self.field && enabled(selection::keyboard_actions);
        let actions = self.selection_actions || self.keyboard_actions;
        self.scan_text = self.field && enabled(selection::scan_text);
        sources.swift(self.scan_text, "keyboard/ScanText");
        sources.swift(actions || self.scan_text, "scene/ActionButtons");
        sources.swift(actions && config.text_ranges, "selection/PressRange");
        sources.swift(self.keyboard_actions, "keyboard/KeyboardActions");
        sources.swift(
            self.selection_actions && self.field,
            "selection/SelectionActions",
        );
        config.writing_suggestions = self.select_typing(plan, reloadable);
        config.composition =
            self.field && captured_inputs::add_composition_sources(sources, plan, reloadable);
        let paste = reloadable && !canvas && !origin;
        self.textarea = textarea;
        self.select_paste(plan, paste, sources);
        config.paste = self.paste || exact_core_plan::lists::uses_paste(plan);
        config.paste_html = config.paste && (paste || exact_core_plan::paste_html_required(plan));
        config.paste_items = config.paste && (paste || exact_core_plan::paste_items_required(plan));
        textarea
    }
}

#[cfg(test)]
fn field_sources(
    plan: &Plan,
    canvas: bool,
    reloadable: bool,
) -> (CoreArchivePlan, Vec<PathBuf>, SwiftHooks) {
    let commands = super::super::sharing::select(plan, canvas, false, reloadable).unwrap();
    let mut config = CoreArchivePlan {
        text_ranges: commands.text_ranges,
        ..Default::default()
    };
    let mut sources = Vec::new();
    let mut hooks = SwiftHooks {
        field: commands.field,
        colour_scopes: reloadable || selection::colour_scopes(plan),
        ..Default::default()
    };
    hooks.select_fields(
        &mut config,
        FieldScope {
            plan,
            app: "words",
            reloadable,
            canvas,
            origin: false,
            account: false,
            simulator: false,
        },
        &mut sources,
    );
    (config, sources, hooks)
}

#[test]
fn only_content_sizing_joins_field_resizes() {
    for (size, grows) in [("height=24", false), (r#"field-sizing="content""#, true)] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    textarea aria-label=\"Note\" {size}\n"
        ))
        .unwrap();
        assert!(selection::native_hints(&plan), "{size}");
        let host = crate::build::native_session::Host::default()
            .field()
            .native_hints()
            .command_drain()
            .text_styles()
            .typography()
            .textarea();
        let host = if grows { host.growing_textarea() } else { host };
        let embedded = host.emit(&plan).unwrap();
        let check = |sources: &[PathBuf], swift: &str, resize| {
            assert_eq!(
                sources.iter().any(|p| p.ends_with("FieldResize.swift")),
                resize,
                "{size}"
            );
            assert_eq!(swift.contains("joinLayout(self, l,"), resize, "{size}");
        };
        check(&embedded.required_sources, &embedded.swift, grows);
        for reload in [false, true] {
            let (_, mut sources, hooks) = field_sources(&plan, false, reload);
            hooks.layout_sources(true, &mut sources);
            let mut swift = String::new();
            hooks.emit(&mut swift);
            check(&sources, &swift, grows || reload);
        }
    }
}

#[test]
fn inline_search_links_cancel_only_for_a_handler_or_reload() {
    let header = contract::compile(include_str!(
        "../../tests/navigation/header_search.contract"
    ))
    .unwrap();
    assert!(!selection::inline_cancel(&header));
    for (attribute, reloadable, expected) in [
        ("", false, false),
        ("cancel=clear", false, true),
        ("", true, true),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state query = ""
  action clear:
    query = ""
  view:
    scroll height=300:
      column:
        input type="search" bind=query {attribute} aria-label="Find a word"
        text query
"#
        ))
        .unwrap();
        let (config, sources, _) = field_sources(&plan, false, reloadable);
        assert_eq!(config.uikit.inline_cancel, expected);
        assert_eq!(
            sources
                .iter()
                .any(|path| path.ends_with("InlineSearch.swift")),
            expected
        );
    }
}

#[test]
fn only_placeholder_choices_or_reload_link_fitting() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("app.contract");
    for (value, choices) in [
        (r#""Search""#, false),
        (r#"["Search notes", "Search"]"#, true),
    ] {
        let source = format!(
            "component App:\n  view:\n    input aria-label=\"Notes\" placeholder={value}\n"
        );
        std::fs::write(&file, &source).unwrap();
        let check = contract::CompileSession::new().check_path_source_for_target(
            &file,
            &source,
            Some("ios"),
        );
        assert!(check.ok, "{:?}", check.diagnostics);
        let contract::PortCompiled::Ordinary(plan, _) =
            contract::compile_path_ported_for_target(&file, "ios").unwrap()
        else {
            unreachable!()
        };
        let linked = |files: &[PathBuf]| files.iter().any(|p| p.ends_with("HintChoices.swift"));
        for reload in [false, true] {
            let (config, files, hooks) = field_sources(&plan, false, reload);
            assert_eq!(config.hint_choices, choices || reload);
            assert_eq!(hooks.padded_fields, reload);
            assert_eq!(linked(&files), choices || reload);
        }
        let host = crate::build::native_session::Host::default()
            .field()
            .native_hints()
            .emit(&plan)
            .unwrap();
        assert_eq!(linked(&host.required_sources), choices);
        assert_eq!(
            host.required_cfgs.contains(&"exact_apple_hint_choices"),
            choices
        );
    }
}

#[test]
fn only_a_sized_hint_or_reload_links_the_placeholder_font() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("app.contract");
    for tag in ["input", "textarea"] {
        for sized in [false, true] {
            let part = if sized {
                ":\n      ::placeholder:\n        font-size=16\n"
            } else {
                ""
            };
            std::fs::write(&path, format!("component App:\n  view:\n    {tag} placeholder=\"Find\" aria-label=\"Search\"{part}\n")).unwrap();
            let contract::PortCompiled::Ordinary(plan, _) =
                contract::compile_path_ported_for_target(&path, "ios").unwrap()
            else {
                unreachable!()
            };
            let linked = |files: &[PathBuf]| files.iter().any(|p| p.ends_with("HintSize.swift"));
            for reload in [false, true] {
                let (config, files, _) = field_sources(&plan, false, reload);
                assert_eq!(config.hint_size, sized || reload);
                assert_eq!(linked(&files), sized || reload);
            }
            let host = crate::build::native_session::Host::default()
                .field()
                .textarea()
                .text_styles()
                .typography()
                .native_hints()
                .emit(&plan)
                .unwrap();
            assert_eq!(linked(&host.required_sources), sized);
            assert_eq!(host.required_cfgs.contains(&"exact_apple_hint_size"), sized);
        }
    }
}

#[test]
fn editor_find_links_only_for_the_opt_in_or_reload() {
    for (attribute, reloadable, expected, button) in [
        ("", false, false, false),
        ("-exact-find=false", false, false, false),
        ("-exact-find=true", false, true, false),
        ("-exact-find=true", false, true, true),
        ("", true, true, false),
    ] {
        let action = if button {
            "  action search:\n    openFind(\"body\")\n"
        } else {
            ""
        };
        let trigger = if button {
            "      button \"Find\" press=search\n"
        } else {
            ""
        };
        let plan = contract::compile(&format!(
            "component App:\n{action}  view:\n    column:\n{trigger}      textarea id=\"body\" aria-label=\"Note\" {attribute}\n"
        ))
        .unwrap();
        let (config, sources, _) = field_sources(&plan, false, reloadable);
        let linked = |files: &[PathBuf]| files.iter().any(|p| p.ends_with("TextAreaFind.swift"));
        assert_eq!(config.editor_find, expected);
        assert_eq!(linked(&sources), expected);
        let escape = |files: &[PathBuf]| files.iter().any(|p| p.ends_with("FindEscape.swift"));
        assert_eq!(escape(&sources), expected);
        let check = |files: &[PathBuf]| {
            for name in ["OpenEditorFind.swift", "TakeFocus.swift"] {
                assert_eq!(
                    files.iter().any(|p| p.ends_with(name)),
                    button || reloadable,
                    "{name} {attribute}"
                );
            }
        };
        check(&sources);
        if !reloadable {
            let host = crate::build::native_session::Host::default()
                .field()
                .textarea()
                .text_styles()
                .typography()
                .native_hints();
            let host = if button {
                host.button().heading().command_drain()
            } else {
                host
            };
            let host = host.emit(&plan).unwrap();
            assert_eq!(linked(&host.required_sources), expected);
            assert!(!escape(&host.required_sources));
            check(&host.required_sources);
            assert_eq!(
                host.required_cfgs.contains(&"exact_document_commands"),
                button
            );
            assert_eq!(host.required_cfgs.contains(&"exact_editor_find"), expected);
        }
    }
}

#[test]
fn keyboard_accessory_links_only_for_the_opt_in_or_reload() {
    for (attribute, reloadable, expected) in [
        ("", false, false),
        (r#"enterkeyhint="done""#, false, false),
        (r#"-exact-keyboard-accessory="done""#, false, true),
        ("", true, true),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    textarea aria-label=\"Words\" {attribute}\n"
        ))
        .unwrap();
        let (config, sources, _) = field_sources(&plan, false, reloadable);
        assert_eq!(config.uikit.keyboard_accessory, expected);
        assert_eq!(
            sources
                .iter()
                .any(|p| p.ends_with("TextAreaAccessory.swift")),
            expected
        );
    }
}

#[test]
fn caret_colour_links_only_with_a_field_and_a_caret_declaration() {
    for (style, child, canvas, expected) in [
        ("caret-color", r#"input aria-label="Query""#, false, true),
        ("accent-color", r#"input aria-label="Query""#, false, false),
        ("caret-color", r#"text "Caption""#, false, false),
        (
            "caret-color",
            "canvas surface=rectangle(2) width=9 height=9",
            true,
            false,
        ),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    column {style}=\"#123456\":\n      {child}\n"
        ))
        .unwrap();
        let (_, sources, _) = field_sources(&plan, canvas, false);
        assert_eq!(
            sources.iter().any(|p| p.ends_with("CaretColour.swift")),
            expected,
            "{style} on the parent of {child}"
        );
    }
}

#[test]
fn only_a_wrapping_input_links_the_axis() {
    for (field, wraps) in [
        ("input", false),
        (r#"textarea field-sizing="content""#, false),
        (
            r#"input -exact-text-axis="vertical" field-sizing="content""#,
            true,
        ),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  state address = \"\"\n  view:\n    {field} bind=address aria-label=\"Address\"\n"
        )).unwrap();
        let (config, _, _) = field_sources(&plan, false, false);
        assert_eq!(
            selection::textarea(&plan),
            field.starts_with("textarea") || wraps
        );
        assert_eq!(
            config
                .product_rustflags()
                .iter()
                .any(|flag| flag.contains("exact_vertical_input")),
            wraps,
            "{field}"
        );
    }
}

#[test]
fn keyboard_context_emits_the_override_and_reader_together() {
    for (tag, attrs, reloadable) in [
        ("input", "", false),
        ("input", r#"-exact-keyboard-context="word""#, false),
        ("textarea", r#"-exact-keyboard-context="definition""#, false),
        ("input", "", true),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    {tag} aria-label=\"Word\" {attrs}\n"
        ))
        .unwrap();
        let selected = reloadable || !attrs.is_empty();
        let (config, _, hooks) = field_sources(&plan, false, reloadable);
        assert_eq!(config.uikit.keyboard_context, selected);
        let (mut header, mut swift) = (String::new(), String::new());
        hooks.emit_field_strings(false, &mut header, &mut swift);
        hooks.emit_control_hooks(&mut swift);
        assert_eq!(header.contains("exact_snapshot_keyboard_context"), selected);
        assert_eq!(swift.contains("func keyboardContext("), selected);
        assert_eq!(
            swift.contains("override var textInputContextIdentifier"),
            selected
        );
    }
}

#[test]
fn keyboard_actions_link_without_selection_or_command_menus() {
    let source = include_str!("../../tests/fields/field-actions.contract");
    for (attribute, keyboard, menu) in [
        (r#"toolbarPlacement="keyboard""#, true, false),
        (r#"-exact-menu="selection""#, false, true),
    ] {
        let plan = contract::compile(&source.replace(r#"toolbarPlacement="keyboard""#, attribute))
            .unwrap();
        let (_, sources, hooks) = field_sources(&plan, false, false);
        assert_eq!(hooks.selection_actions, menu);
        assert!(sources.iter().any(|p| p.ends_with("PressRange.swift")));
        assert_eq!(
            sources.iter().any(|p| p.ends_with("KeyboardActions.swift")),
            keyboard
        );
        assert!(!selection::menu_commands(&plan));
        assert!(selection::native_hints(&plan));
    }
}

#[test]
fn scan_text_links_only_the_camera_recipient_and_field_binding() {
    let scan = include_str!("../../tests/fields/scan-text.contract");
    let plain = scan
        .lines()
        .filter(|s| !s.contains("commandfor"))
        .collect::<Vec<_>>()
        .join("\n");
    for (source, enabled) in [(scan, true), (plain.as_str(), false)] {
        let plan = contract::compile(source).unwrap();
        let (_, mut sources, mut hooks) = field_sources(&plan, false, false);
        hooks.select_event_fields(&plan, false);
        let mut links = String::new();
        hooks.link_control_focus(&mut sources, &mut String::new(), &mut links);
        assert_eq!(links.contains("editorAction("), enabled);
        let linked = |name: &str| sources.iter().any(|p| p.ends_with(name));
        assert_eq!(linked("ScanText.swift"), enabled);
        assert_eq!(linked("ActionButtons.swift"), enabled);
        assert!(!linked("KeyboardActions.swift") && !linked("SelectionActions.swift"));
        assert!(!selection::menu_commands(&plan));
        assert!(exact_core_link::admit_ios(&plan, false).is_ok());
    }
}

#[test]
fn input_records_link_edit_offsets_without_a_selection_observer() {
    for editor in ["textarea", "input"] {
        for (handler, record) in [("edit", true), ("save", false)] {
            let plan = contract::compile(&format!(
                r#"component App:
  state draft = "AB"
  state caret = -1
  action edit(value: string, e: InputEvent):
    draft = value
    caret = e.selectionStart
  action save(value: string):
    draft = value
  view:
    column:
      {editor} value=draft input={handler} aria-label="Draft"
      text `Caret ${{caret}}`
"#
            ))
            .unwrap();
            let (config, _, hooks) = field_sources(&plan, false, false);
            assert_eq!(config.selection_events, record, "{editor} {handler}");
            assert!(!hooks.field_selection);
            let embedded = crate::build::native_session::Host::default()
                .field()
                .field_input()
                .command_drain()
                .textarea()
                .text_styles()
                .typography()
                .native_hints()
                .emit(&plan)
                .unwrap();
            for flag in ["exact_selection_events", "exact_composition"] {
                assert_eq!(embedded.required_cfgs.contains(&flag), record, "{flag}");
            }
        }
    }
}

#[test]
fn paragraphs_select_reports_without_editors() {
    let fixture = include_str!("../../tests/fields/paragraph.contract");
    for observed in [true, false] {
        let source = if observed {
            fixture.to_owned()
        } else {
            fixture
                .replace(" selectionchange=capture", "")
                .replace(" -exact-menu=\"selection\"", "")
        };
        let plan = contract::compile(&source).unwrap();
        let (config, sources, hooks) = field_sources(&plan, false, false);
        assert_eq!(config.selection_events, observed);
        assert_eq!(
            sources.iter().any(|p| p.ends_with("ActionButtons.swift")),
            observed
        );
        assert!(!sources
            .iter()
            .any(|p| p.ends_with("SelectionActions.swift")));
        assert!(!hooks.field_selection);
    }
}

impl CoreArchivePlan {
    /// Sparse table numbers vary with the linked features. Both hosts use the named reader.
    pub fn emit_list_rotor(images: bool, header: &mut String, swift: &mut String) {
        let prefix = if images { "exact_images_" } else { "exact_" };
        emit_string(prefix, "list_rotor", "listRotorName", header, swift);
    }

    pub fn emit_glass_union(images: bool, header: &mut String, swift: &mut String) {
        let prefix = if images { "exact_images_" } else { "exact_" };
        emit_string(prefix, "glass_union", "glassUnionName", header, swift);
        *header += &format!(
            "typedef struct {{ uint32_t node, name_offset, name_count; }} ExactGlassUnion;\n\
             const ExactGlassUnion *{prefix}revision_glass_unions(const void *, size_t *);\n"
        );
        *swift += &format!(
            "/// The regular scan of a revision leaves out sparse rows.\n\
             func glassUnionChanges(_ revision: Revision) -> [UInt32] {{\n  \
               var count = 0\n  \
               let rows = {prefix}revision_glass_unions(revision.raw, &count)\n  \
               return UnsafeBufferPointer(start: rows, count: count).map(\\.node)\n\
             }}\n"
        );
    }
}

fn emit_string(
    prefix: &str,
    symbol: &str,
    function: &str,
    header: &mut String,
    registry: &mut String,
) {
    let read = format!("{prefix}snapshot_{symbol}");
    *header += &format!("const uint8_t *{read}(const void *, uint32_t, size_t *);\n");
    *registry += &format!("func {function}(_ scene: Snapshot, _ id: UInt32) -> String {{ stringBytes {{ {read}(scene.raw, id, $0) }} }}\n");
}

#[test]
fn a_list_can_paste_without_an_editor_or_private_data() {
    for (value, items) in [
        ("e.text", false),
        ("e.items.map(i => i.type).join(\",\")", true),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state selected: string[] = []
  state log = ""
  action pasteCards(e: ClipboardEvent):
    log = {value}
  view:
    list virtualized=true bind=selected paste=pasteCards height=120 estimated-item-height=40:
      for key in ["A"] key=key:
        button key height=40
"#
        ))
        .unwrap();
        let (config, sources, hooks) = field_sources(&plan, false, false);
        assert!(config.paste && !config.paste_html && !hooks.paste);
        assert_eq!(config.paste_items, items);
        assert!(!sources.iter().any(|p| p.ends_with("PasteReport.swift")));
    }
}
