#[path = "activation.rs"]
mod activation;
use super::{swift, SwiftFiles, SwiftHooks, SwiftSource};
use std::fmt::Write;

/// `UIKit` has no trait for `-exact-text-replacement`.
const SMART_TYPING: &str = r"  private func applySmartTyping(_ input: TextInputView, _ off: UInt32) -> Bool {
    let quotes: UITextSmartQuotesType = off & 1 == 0 ? .default : .no
    let dashes: UITextSmartDashesType = off & 2 == 0 ? .default : .no
    let spacing: UITextSmartInsertDeleteType = off & 16 == 0 ? .default : .no
    guard input.smartQuotesType != quotes || input.smartDashesType != dashes
      || input.smartInsertDeleteType != spacing
    else { return false }
    if let field = input as? UITextField {
      (field.smartQuotesType, field.smartDashesType) = (quotes, dashes)
      field.smartInsertDeleteType = spacing
    } else if let area = input as? UITextView {
      (area.smartQuotesType, area.smartDashesType) = (quotes, dashes)
      area.smartInsertDeleteType = spacing
    }
    return input.isFirstResponder
  }
";

/// Neither setting reaches spelling, correction or the suggestions above the keyboard.
const WRITING_SUGGESTIONS: &str = r"  private func applyWritingSuggestions(_ input: TextInputView, _ disabled: UInt32) -> Bool {
    guard #available(iOS 17.0, *) else { return false }
    let off = disabled & 8 != 0
    let toolsOff = disabled & 32 != 0
    var changed = false
    if #available(iOS 18.0, *), (input.writingToolsBehavior == UIWritingToolsBehavior.none) != toolsOff {
      let tools: UIWritingToolsBehavior = toolsOff ? .none : .default
      if let field = input as? UITextField { field.writingToolsBehavior = tools }
      if let area = input as? UITextView { area.writingToolsBehavior = tools }
      changed = true
    }
    guard (input.inlinePredictionType == .no) != off else { return changed && input.isFirstResponder }
    let predictions: UITextInlinePredictionType = off ? .no : .default
    if let field = input as? UITextField {
      field.inlinePredictionType = predictions
    } else if let area = input as? UITextView {
      area.inlinePredictionType = predictions
    }
    return input.isFirstResponder
  }
";

pub fn text_input_hints(selection: bool, smart_typing: bool, writing: bool) -> String {
    let mut out = r#"  func applyTextInputHints(_ id: UInt32, _ input: TextInputView) -> Bool {
    guard let snapshot, let r: ExactSceneFieldHints = snapshot.row(id, .fieldhints) else { return false }
"#.to_owned();
    out.when(selection, r"    if let field = input as? UITextField {
      let observer = r.editor_events & 1 == 0 ? nil : textAreaSelections
      objc_setAssociatedObject(field, TextAreaSelections.key, observer, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }
");
    out += r"    let value = stringBytes { count in exact_snapshot_side_text(snapshot.raw, SceneTable.fieldhints.rawValue, UInt64(id), count) }
    let colour = r.coloured != 0 ? packedControlColour(r.light, r.dark) : nil
    input.textInputSetPlaceholder(value, colour: colour)
    var keyboard = field_keyboard(r.keyboard)
    var correction: UITextAutocorrectionType = r.correction_off != 0 ? .no : .default
    if let field = input as? UITextField { searchKeyboardDefaults(field, &keyboard, &correction) }
    let oldView = input.inputView
    let inputView = r.keyboard == 1 ? oldView ?? UIView(frame: .zero) : nil
";
    // UIKit turns these off when a secure field takes focus.
    out += swift(
        smart_typing,
        "    let typing = applySmartTyping(input, r.secure != 0 ? 19 : r.substitutions_off)\n",
        "",
    );
    out.when(
        writing,
        "    let writing = applyWritingSuggestions(input, r.secure != 0 ? 40 : r.substitutions_off)\n",
    );
    out += "    return ";
    out += r"input.textInputApplyTraits(
      field_capitalization(r.capitalization),
      inputView, keyboard,
      field_returnkey(r.returnkey), fieldContent(r.content),
      correction, r.spelling_off != 0 ? .no : .default,
      r.secure != 0) || (oldView !== inputView && input.isFirstResponder)";
    out.when(smart_typing, " || typing");
    out.when(writing, " || writing");
    out += "\n  }\n";
    out.when(smart_typing, SMART_TYPING);
    out.when(writing, WRITING_SUGGESTIONS);
    out
}

pub const HEADER_SELECTION: &str = r"extension SearchClear {
  @MainActor @objc func textFieldDidChangeSelection(_ field: UITextField) {
    original?.textFieldDidChangeSelection?(field)
    selectionObserver(field)?.observe(field)
  }
}
";

pub(crate) const NO_SELECTION: &str =
    "struct TextAreaSelections { @inline(__always) func observe(_ area: TextInputView) {} }\n";

/// `UIKit` commits what fits of a composition in this editor.
pub fn length_override(editor: &str) -> String {
    format!("{editor} {{\n{UNMARK}}}\n")
}

const UNMARK: &str = "  override func unmarkText() {
    limitMark { super.setMarkedText($0, selectedRange: $1) }
    super.unmarkText()
  }
";

const CONTEXT: &str = "  override var textInputContextIdentifier: String? {
    guard let scene = textInputHost?.snapshot else { return nil }
    let role = keyboardContext(scene, UInt32(clamping: tag))
    return role.isEmpty ? nil : role
  }
";

pub fn standalone_search_hooks(padded_fields: bool) -> String {
    let hooks = SwiftHooks {
        field_length: true,
        keyboard_actions: true,
        field: true,
        search_field: true,
        padded_fields,
        alerts: true,
        ..SwiftHooks::default()
    };
    let hints = text_input_hints(true, false, false);
    let mut out = format!("import UIKit\nextension SessionView {{\n{hints}}}\n");
    hooks.emit_control_hooks(&mut out);
    out
}

impl SwiftHooks {
    /// Link the field checks, and what they name where the app does not link it itself: the
    /// selection reader and a stand-in for the native events.
    pub(crate) fn add_field_checks(
        &self,
        sources: &mut Vec<std::path::PathBuf>,
        reader: bool,
        native_input: bool,
    ) {
        if !self.fields_acceptance {
            return;
        }
        sources.swift(true, "tool/tests/fields/FieldChecks");
        if !self.field {
            sources.swift(true, "tool/tests/fields/Shaped");
            return;
        }
        sources.swift(true, "tool/tests/fields/Checks");
        sources.swift(self.window_host, "tool/tests/fields/RouteSelection");
        sources.swift(true, "tool/tests/navigation/ModalRaceSupport");
        sources.swift(!reader, "selection/SelectionResult");
        sources.swift(!native_input, "tool/tests/fields/NoNativeInput");
    }

    /// Link the typing settings that a field of the app names. Returns whether the core carries
    /// `writingsuggestions`.
    pub(crate) fn select_typing(&mut self, plan: &exact_plan::Plan, all: bool) -> bool {
        self.smart_typing = self.field && (all || crate::selection::smart_typing(plan));
        self.writing_suggestions =
            self.field && (all || crate::selection::writing_suggestions(plan));
        self.writing_suggestions
    }

    /// Link the paste report, whose event goes through `NativeInput.swift`.
    pub(crate) fn select_paste(
        &mut self,
        plan: &exact_plan::Plan,
        all: bool,
        sources: &mut Vec<std::path::PathBuf>,
    ) {
        self.paste = self.field && (all || crate::selection::paste(plan));
        self.paste_html = self.paste && (all || exact_core_plan::paste_html_required(plan));
        sources.swift(self.paste, "scene/PasteOrder");
        sources.swift(self.paste_html, "scene/PasteHTML");
        sources.swift(self.paste && !self.paste_html, "scene/PastePlain");
        sources.swift(self.paste, "paste/PasteReport");
        sources.swift(self.paste && self.textarea, "paste/AreaPaste");
    }

    /// The class of a one-line field, and the class that a paste report extends.
    pub(super) fn line_field(&self) -> (&'static str, Option<&'static str>) {
        let plain = swift(
            self.field_length || self.keyboard_context,
            "LimitedTextField",
            "LineTextField",
        );
        let base = swift(self.padded_fields, "InsetTextField", plain);
        if self.paste {
            ("PasteField", Some(base))
        } else {
            (base, None)
        }
    }

    /// The class of a pressable row and of a label in an app without appearance styles.
    pub(super) fn plain_control(&self) -> &'static str {
        swift(self.switch_control, "SwitchHolder", "SceneControlBase")
    }

    fn emit_editor_overrides(&self, out: &mut String) {
        let editors = [
            (self.textarea, "extension SceneTextArea"),
            (self.padded_fields, "extension InsetTextField"),
            (!self.padded_fields, "class LimitedTextField: LineTextField"),
            (
                self.search_field && self.padded_fields,
                "extension InsetSearchTextField",
            ),
            (
                self.search_field && !self.padded_fields,
                "class LimitedSearchField: LineSearchField",
            ),
        ];
        for (_, editor) in editors.into_iter().filter(|(linked, _)| *linked) {
            let _ = writeln!(out, "{editor} {{");
            out.when(self.field_length, UNMARK);
            out.when(self.keyboard_context, CONTEXT);
            out.push_str("}\n");
        }
    }

    pub(super) fn emit_press_activation(&self, out: &mut String) {
        let own = self.press_activation || self.inset_clip;
        return_if!(!own && !self.button_menus);
        if self.inset_clip && self.text_controls {
            out.push_str(include_str!("../../../clip/TextClip.swift"));
        }
        let press = format!("class PressControl: {}", self.plain_control());
        let control = swift(self.appearance, "extension SceneControl", &press);
        for (declaration, menu) in [
            (own && (self.press_activation || self.appearance)).then_some((control, false)),
            self.button
                .then_some(("extension SceneButton", self.button_menus)),
            (own && self.text_controls).then_some(("extension TextControl", false)),
        ]
        .into_iter()
        .flatten()
        {
            let by = activation::Activation {
                menu,
                press_detail: self.press_activation,
                clip: self.inset_clip,
            };
            activation::emit(out, declaration, by);
        }
    }

    pub(super) fn emit_control_hooks(&self, out: &mut String) {
        out.when(self.header_search && self.field_selection, HEADER_SELECTION);
        out.when(
            self.window_tint,
            r#"@MainActor private let appAccent: UIColor? = {
  guard let value = Bundle.main.object(forInfoDictionaryKey: "ExactAccentColor") else { return nil }
  guard let pair = value as? [UInt32], pair.count == 2 else {
    preconditionFailure("Rebuild the app with a light and dark ExactAccentColor pair")
  }
  return controlColour(pair[0], pair[1])
}()
@MainActor func applyWindowAccent(_ window: UIWindow) {
  if let appAccent { window.tintColor = appAccent }
}
"#,
        );
        if self.radio_segments {
            methods! { out, "@MainActor ";
                self.window_tint, "applySegmentAccent(_ control: UISegmentedControl)" => r#"
    guard appAccent != nil else { return }
    control.selectedSegmentTintColor = .tintColor
    let ink = UIColor { UIColor.tintColor.contrastingForeground(with: $0) }
    control.setTitleTextAttributes([.foregroundColor: ink], for: .selected)
  "#;
            }
        }
        let flag =
            |name, value| format!("@inline(__always) func links{name}() -> Bool {{ {value} }}\n");
        swift_sources! { out;
            self.file_picker => [
                &flag("FileCancel", self.file_cancel),
                &flag("FileError", self.file_error)
            ];
            self.slider && !self.slider_marks => [
                "extension SessionView { @inline(__always) func refreshSliderMarks(_: UInt32) {} }\n"
            ];
            self.slider || self.stepper => [&flag("SliderText", self.slider_text)];
            self.slider => [
                &flag("SliderNeutral", self.slider_neutral),
                &flag("SliderThumbless", self.slider_thumbless)
            ];
            self.select_control => [
                if self.sized_select {
                    include_str!("../../../swift/MenuConfiguration.swift")
                } else {
                    "@MainActor @inline(__always) func menuConfiguration(_: Snapshot, _: UInt32) -> UIButton.Configuration { .plain() }\n"
                },
                &flag("LiveOptions", self.live_options),
                &flag("OptionGroups", self.option_groups),
                &flag("OptionLines", self.option_lines)
            ];
            self.radio_segments && self.scroll_touch => ["extension RadioSegments: SceneTapTarget {}\n"];
            !self.radio_segments => [r#"struct RadioGroups {
  @inline(__always) func dispose() {}
}
"#];
        }
        if self.file_picker || self.paste || self.file_drops {
            out.when(self.picked_files, "@_spi(Picker) import ExactAppModules\n");
            out.method(
                "@MainActor @discardableResult @inline(__always) ",
                "registerPickedFiles(_ view: SessionView, _ directory: URL, _ paths: [(String, String)]) -> Bool",
                swift(
                    self.picked_files,
                    r"
    let host = AppModuleHost.owned(by: view)
    let services = host.services as? ExactSDKHost ?? ExactSDKHost(anchor: view)
    host.services = services
    services.registerPickedFiles(directory, paths: paths)
    return true
",
                    "false",
                ),
            );
        }
        if self.paste || self.file_drops {
            out.method(
                "@MainActor @inline(__always) ",
                "forgetPickedFiles(_ view: SessionView, _ directory: URL)",
                swift(
                    self.picked_files,
                    r"
    (AppModuleHost.attached(to: view)?.services as? ExactSDKHost)?.forgetPickedFiles(directory)
",
                    "",
                ),
            );
        }
        let scopes = self.select_control && (self.owner.search_controls || self.owner.reloadable);
        let selects = [
            (scopes, 1 << 8, "SearchSegments"),
            (self.select_wheel, 1 << 10, "WheelSelect"),
        ];
        let variants = selects.into_iter().filter(|row| row.0);
        if self.select_control {
            let mut reset = String::new();
            for (_, _, class) in variants.clone() {
                let _ = writeln!(reset, "(child as? {class})?.removeOptions()");
            }
            let deliver = if self.captured_shown || self.canvas_field_events {
                "guard let shown = snapshot.shown(target) else { return false }; var t = shown.target; var queued = false; let ok = Array(value.utf8).withUnsafeBufferPointer { exact_session_text(session, &t, shown.authority.raw, $0.baseAddress, $0.count, &queued) }; if !ok { refuse(sessionError()) }; if queued { runPosted(shown: true, activation: true, completion: completion) }\n    return queued"
            } else {
                "var t = target; let ok = Array(value.utf8).withUnsafeBufferPointer { exact_session_text(session, &t, $0.baseAddress, $0.count) }; if !ok { refuse(sessionError()) }; runPosted(activation: true, completion: completion)\n    return true"
            };
            let _ = writeln!(
                out,
                "@MainActor @inline(__always) func resetRecycledSelectHook(_ view: SessionView, _ child: UIView) {{ (child as? SceneSelect)?.removeOptions()\n{reset} }}\n                 extension SessionView {{ @discardableResult func deliverSelectValue(_ id: UInt32, _ value: String, completion: ((Bool) -> Void)? = nil) -> Bool {{ guard let session, let snapshot, let n = snapshot.node(id), snapshot.acceptsTarget(id, generation: n.generation), n.flags & SceneFlag.disabled == 0 else {{ return false }}; let target = ExactSceneTarget(revision: snapshot.header.revision, node: n.node, generation: n.generation); {deliver}\n  }} }}"
            );
        }
        enum Face {
            View,
            Control,
            Picker,
        }
        use Face::*;
        let system = Some("type: .system");
        let controls = [
            (self.images, "image", "ImageView", None, View),
            (self.vectors, "svg", "VectorView", None, View),
            (self.button, "button", "Button", system, View),
            (self.slider, "range", "Slider", None, Control),
            (self.stepper, "stepper", "Stepper", None, Control),
            (self.select_control, "select", "Select", system, Control),
            (self.switch_control, "switch", "Switch", Some(""), Control),
            (self.checkbox, "checkbox", "Checkbox", system, Picker),
            (self.file_picker, "file", "FilePicker", None, Picker),
            (self.color_well, "color", "ColorWell", None, Picker),
            (self.date_picker.day, "date", "DatePicker", None, Picker),
            (self.date_picker.time, "time", "TimePicker", None, Picker),
            (
                self.date_picker.date_time,
                "datetimelocal",
                "DateTimePicker",
                None,
                Picker,
            ),
        ];
        let mut types = String::new();
        let mut factories = String::new();
        let mut faces = String::new();
        let mut pickers = Vec::new();
        if scopes && (self.owner.search_tokens || self.owner.reloadable) {
            types.push_str("  case SceneKind.select.rawValue where view.snapshot?.hasSearchTokens(node.node) == true: return UIButton.self\n");
            faces.push_str("  case SceneKind.select.rawValue where view.snapshot?.hasSearchTokens(id) == true: inlineSearchTokens(view, id)\n  case SceneKind.field.rawValue: inlineSearchTokens(view, id)\n");
        }
        if self.date_picker.multiple {
            pickers.push("child is SceneMultipleDates".into());
            types.push_str("  case SceneKind.date.rawValue where ((view.snapshot?.row(node.node, .formcontrol) as ExactSceneFormControl?)?.flags ?? 0) & 64 != 0: return SceneMultipleDates.self\n");
            faces.push_str("  case SceneKind.date.rawValue where view.views[id] is SceneMultipleDates: (view.views[id] as? SceneMultipleDates)?.apply(view, id)\n");
        }
        for (_, flags, class) in variants {
            let _ = writeln!(types, "  case SceneKind.select.rawValue where (view.snapshot?.row(node.node, .formcontrol) as ExactSceneFormControl?)?.flags == {flags}: return {class}.self");
            let _ = writeln!(
                factories,
                "  if type == {class}.self {{ return {class}() }}"
            );
            let _ = writeln!(faces, "  case SceneKind.select.rawValue where view.views[id] is {class}: (view.views[id] as? {class})?.apply(view, id)");
        }
        for (_, kind, class, args, face) in controls.into_iter().filter(|row| row.0) {
            let case = format!("  case SceneKind.{kind}.rawValue:");
            let _ = writeln!(types, "{case} return Scene{class}.self");
            if let Some(args) = args {
                let _ = writeln!(
                    factories,
                    "  if type == Scene{class}.self {{
    let control = Scene{class}({args})
    control.host = view
    return control
  }}"
                );
            }
            let call = match face {
                Picker => {
                    pickers.push(format!("child is Scene{class}"));
                    format_args!("(view.views[id] as? Scene{class})?.apply(view, id)")
                }
                Control => format_args!("view.sync{class}Face(id)"),
                View => continue,
            };
            let _ = writeln!(faces, "{case} {call}");
        }
        if self.reader.is_some() {
            types.push_str("  case SceneKind.webview.rawValue: return ExactWebViewReader.self\n");
            faces.push_str("  case SceneKind.webview.rawValue: syncReaderFace(view, id)\n");
        }
        if self.control_label {
            types.push_str("  case SceneKind.box.rawValue: return (view.snapshot?.row(node.node, .formcontrol) as ExactSceneFormControl?) == nil ? nil : SceneControlLabel.self\n");
        }
        if self.text_controls {
            types.push_str("  case SceneKind.text.rawValue: return node.flags & SceneFlag.pressable != 0 ? TextControl.self : nil\n");
            faces.push_str("  case SceneKind.text.rawValue: (view.views[id] as? TextControl)?.apply(view, id)\n");
        }
        if self.field {
            types.push_str("  case SceneKind.field.rawValue:\n");
            let base = swift(self.growing_textarea, "GrowingTextArea", "SceneTextArea");
            let base = if self.field_decorations && self.textarea {
                let _ = writeln!(out, "typealias DecoratedTextAreaBase = {base}");
                if self.custom_fonts && self.typography {
                    out.push_str(r#"@MainActor func decoratedFieldFont(_ host: SessionView, _ id: UInt32, _ size: CGFloat, _ weight: UInt32, _ slant: UInt32?) -> UIFont? {
  guard let row = host.textStyle(id) else { return nil }
  return host.customFontsHost.resolveUIFont(
    family: row.family, size: size, weight: weight == 0 ? row.weight : weight,
    slant: slant ?? row.slant, numeric: row.numeric & 7)
}
"#);
                } else {
                    out.push_str("@inline(__always) func decoratedFieldFont(_: SessionView, _: UInt32, _: CGFloat, _: UInt32, _: UInt32?) -> UIFont? { nil }\n");
                }
                "DecoratedTextArea"
            } else {
                base
            };
            let base = if self.field_atoms {
                let _ = writeln!(out, "typealias AtomTextAreaBase = {base}");
                swift(self.field_presses, "PressTextArea", "AtomTextArea")
            } else {
                base
            };
            let base = if self.paste && self.textarea {
                let _ = writeln!(out, "typealias PasteAreaBase = {base}");
                "PasteArea"
            } else {
                base
            };
            if let (_, Some(base)) = self.line_field() {
                let _ = writeln!(out, "typealias PasteFieldBase = {base}");
            }
            if self.textarea && self.markdown {
                use contract_types::url::{allowed_schemes, UrlSink};
                let schemes = allowed_schemes(UrlSink::Href, &[]);
                let _ = writeln!(out, "let markdownSchemes = {schemes:?}");
                let _ = writeln!(out, "typealias MarkdownTextAreaBase = {base}");
            }
            if self.vertical_input {
                let _ = writeln!(out, "typealias VerticalInputBase = {base}");
                out.push_str(include_str!("../../../controls/VerticalInput.swift"));
                types.push_str("    if node.flags & SceneFlag.fieldMultiline == 0, let hints: ExactSceneFieldHints = view.snapshot?.row(node.node, .fieldhints), hints.content_sizing == 1 { return VerticalInput.self }\n");
            }
            out.push_str("@MainActor func installEditor(_ view: SessionView, _ child: UIView) {\n  if let field = child as? UITextField { view.installField(field) }\n");
            out.when(
                self.keyboard_actions,
                "  if let field = child as? UITextField { view.watchKeyboardActions(field) }\n",
            );
            if self.textarea {
                let area = swift(self.markdown, "MarkdownTextArea", base);
                let _ = writeln!(
                    types,
                    "    if node.flags & SceneFlag.fieldMultiline != 0 {{ return {area}.self }}"
                );
                out.push_str(
                    "  if let area = child as? SceneTextArea { view.installTextArea(area) }\n",
                );
            }
            out.push_str("}\n");
            let search = self.search_field && !self.padded_fields;
            let subclass = self.field_length || self.keyboard_context;
            out.when(
                search && subclass,
                "extension SessionView { typealias PlatformSearchField = LimitedSearchField }\n",
            );
            out.when(
                search && !subclass,
                "extension SessionView { typealias PlatformSearchField = LineSearchField }\n",
            );
            if subclass {
                self.emit_editor_overrides(out);
            }
            swift_sources! { types;
                self.search_field && self.alerts => ["    if view.adoptedPromptFields.contains(node.node), let prompt = view.views[node.node] { return type(of: prompt) }\n"];
                self.search_field => ["    return singleLineFieldType(view, node)\n"]
                    else "    return (view.views[node.node] as? UITextField).map { Swift.type(of: $0) } ?? SessionView.PlatformTextField.self\n";
            }
        }
        if !types.is_empty() {
            let _ = writeln!(out, "@MainActor func selectedViewType(_ view: SessionView, _ node: ExactSceneNode) -> UIView.Type? {{
  switch node.kind {{
{types}  default: return nil
  }}
}}");
        }
        if !factories.is_empty() {
            let _ = writeln!(out, "@MainActor func makeControlView(_ view: SessionView, _ type: UIView.Type) -> UIView? {{
{factories}  return nil
}}");
        }
        if !faces.is_empty() {
            let _ = writeln!(out, "@MainActor func applyControlFace(_ view: SessionView, _ id: UInt32, _ kind: UInt32) {{
  switch kind {{
{faces}  default: break
  }}
}}");
        }
        return_if!(pickers.is_empty());
        let picker = pickers.join(" || ");
        let _ = writeln!(out, "@MainActor @inline(__always) func isSystemPicker(_ view: SessionView, _ child: UIView) -> Bool {{ {picker} }}");
    }
}

pub(crate) fn markdown_source(plan: &exact_plan::Plan, textarea: bool, reloadable: bool) -> bool {
    textarea && (reloadable || crate::selection::markdown_editor(plan))
}

pub(crate) fn link_markdown(
    markdown: bool,
    atoms: bool,
    moves: bool,
    sources: &mut Vec<std::path::PathBuf>,
    header: &mut String,
) {
    if markdown {
        sources.push(crate::root().join("apple/selection/MarkdownEdit.swift"));
        sources.push(crate::root().join("apple/selection/MarkdownStyle.swift"));
        sources.push(crate::root().join("apple/swift/MarkdownMenu.swift"));
        if moves {
            sources.push(crate::root().join("apple/selection/BlockMove.swift"));
            sources.push(crate::root().join("apple/swift/BlockMoves.swift"));
        }
    }
    if markdown || atoms {
        header.push_str(include_str!("../../../include/Markdown.h"));
    }
}

#[cfg(test)]
#[path = "control_hooks/tests.rs"]
mod tests;

/// Sparse table numbers depend on the other features of the archive.
pub fn emit_slider_limits(enabled: bool, images: bool, header: &mut String, swift: &mut String) {
    if !enabled {
        swift.push_str("@inline(__always) func sliderLimits(_: Snapshot?, _: UInt32) -> (min: Float, max: Float)? { nil }\n");
        return;
    }
    let prefix = if images { "exact_images_" } else { "exact_" };
    *header += &format!(
        "bool {prefix}snapshot_slider_limits(const void *, uint32_t, float *, float *);\n"
    );
    *swift += &format!(
        r#"
func sliderLimits(_ scene: Snapshot?, _ id: UInt32) -> (min: Float, max: Float)? {{
  var low: Float = 0
  var high: Float = 0
  guard let scene, {prefix}snapshot_slider_limits(scene.raw, id, &low, &high) else {{ return nil }}
  return (low, high)
}}
"#
    );
}
