use super::{swift as link_or, SwiftFiles};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug)]
pub struct CapturedInputs {
    pub clock: bool,
    pub shown: bool,
}

#[derive(Default)]
pub struct LinkSelection {
    pub motion: bool,
    pub native: bool,
    pub image_events: bool,
    pub reports: bool,
    pub development: bool,
    pub inspect: bool,
    pub companion: bool,
    pub accessible: bool,
    pub navigation: bool,
    pub restoration_lookup: bool,
    pub back_history: bool,
    pub live_routes: bool,
    pub dialog_owner: bool,
    pub slot_owner: bool,
    pub core_in_app: bool,
    pub styled: bool,
    pub worker: bool,
}

impl CapturedInputs {
    pub(super) const CLOCK_SHOWN: Self = Self {
        clock: true,
        shown: true,
    };

    pub fn for_plan(
        plan: &exact_plan::Plan,
        clock: bool,
        scroll: bool,
        companion: bool,
        host_shown: bool,
    ) -> Option<Self> {
        use exact_plan::EventKind::*;
        let shown = host_shown
            || exact_core_plan::snap_changes(plan)
            || exact_core_plan::presentation::has_swipe_toggles(plan)
            || super::sharing::uses_share(plan)
            || exact_core_plan::show_file_required(plan)
            || crate::selection::alerts(plan)
            || crate::selection::hrefs(plan)
            || ["Checkbox", "Color", "Field", "Range", "Stepper", "Switch"]
                .iter()
                .any(|kind| crate::selection::native(plan, kind))
            || crate::selection::date_picker(plan, false, false)
            || exact_core_link::plan_uses_native_views(plan)
            || exact_core_link::plan_uses_refresh(plan)
            || plan.handlers.iter().any(|h| match h.event {
                Press | Input | Change | Key | Keyup | Keycapture | Hover | Submit => true,
                Focus | Blur | Focusin | Focusout => true,
                Accessibilityfocuschange | ExactDetentChange | Selectionchange => true,
                Intersect | Resize | Truncationchange | Scrolldragstart | Scrolldragend
                | Zoomend | Load | Error | Message | Atompress => true,
                event => super::swift_hooks::is_gesture_commit(event),
            });
        (clock || shown || scroll || companion).then_some(Self { clock, shown })
    }

    pub fn emit_worlds(self, surfaces: bool, header: &mut String, swift: &mut String) {
        let prefix = self.prefix();
        if surfaces {
            *header += &super::surface_args_header(prefix);
            *swift += &format!("let exact_session_surface_args = {prefix}surface_args\n");
        }
        *header += &super::world::world_session_header(prefix);
        *swift += &format!(
            "let exact_session_motion_target = {prefix}motion_target\nlet exact_session_answer_motion = {prefix}answer_motion\n"
        );
        *swift += &format!(
            "let exact_session_set_surface_record = {prefix}set_surface_record\n             let exact_session_take_surface_message = {prefix}take_surface_message\n"
        );
    }

    pub fn session_prefix(captured: Option<Self>, worker: bool) -> &'static str {
        let direct = captured.map_or("exact_session_", Self::prefix);
        super::swift(worker, "exact_worker_", direct)
    }

    /// The call for a dragged divider, and for a list that the person hides or shows.
    pub fn emit_split_width(prefix: &str, header: &mut String, swift: &mut String) {
        let symbol = format!("{prefix}set_split_width");
        *header += &format!("int32_t {symbol}(void *, uint32_t, uint32_t);\n");
        *swift += &format!("let exact_session_set_split_width = {symbol}\n");
    }

    pub fn emit_identifiers(self, header: &mut String, swift: &mut String, worker: bool) {
        let symbol = format!("{}identifiers", Self::session_prefix(Some(self), worker));
        *header += &format!(
            "ExactIdentifierCursor *{symbol}(void *, ExactIdentifierCursor *, void *, ExactIdentifierReceive);\n"
        );
        *swift += &format!("let exact_session_identifiers = {symbol}\n");
    }

    pub fn emit(self, header: &mut String, swift: &mut String, links: LinkSelection) {
        self.emit_for_host(header, swift, links, false, false);
    }

    pub fn emit_appkit(self, header: &mut String, swift: &mut String, links: LinkSelection) {
        self.emit_for_host(header, swift, links, true, false);
    }

    pub(super) fn emit_for_host(
        self,
        header: &mut String,
        swift: &mut String,
        links: LinkSelection,
        appkit: bool,
        state_only_scene: bool,
    ) {
        // Each entry pairs its Swift namespace with the C prefix that implements it.
        let session = ("session", Self::session_prefix(Some(self), links.worker));
        let images = ("images", Self::publisher(true));
        let publishes_images = links.companion && !links.worker;
        let publisher = ("session", link_or(publishes_images, images.1, session.1));
        let navigation = links.navigation;
        let record = navigation || state_only_scene;
        let controller = navigation || links.dialog_owner;
        let inspect = links.inspect || links.development;
        // Workers accept posted input. Viewport and decision queries are synchronous.
        let posted = (links.native || links.image_events) && self.shown;
        let receipts = self.clock || appkit;
        let counted = self.shown && self.clock && !appkit;
        if counted {
            // Geometry reports and native views need only the publication result.
            *swift += r#"@inline(__always) func exact_session_run_shown(_ session: UnsafeMutableRawPointer, _ publish: inout Bool) -> Bool {
  var delivered = false
  return exact_session_run_shown_with_delivery(session, &publish, &delivered)
}
"#;
        }
        if counted && links.worker {
            *swift += "@inline(__always) func exact_session_has_posted_run(_: UnsafeMutableRawPointer, _: Int) -> Bool { false }\n";
        }
        let direct = links.native && !links.worker;
        let live_routes = direct && links.live_routes;
        let bytes_in = "void *, const uint8_t *, size_t";
        let length_out = "void *, size_t *";
        let ack = "void *, const ExactSceneAcknowledgement *";
        let create = super::swift_hooks::in_app_constructor(links.styled);
        let (measure, _) = super::swift_hooks::measurement(links.styled);
        let create_args = format!(
            "void *, uint64_t, bool, bool, float, float, float, {measure}, void *, const uint8_t *, \
             size_t, void *, void (*)(void *), void (*)(void *)"
        );
        for (selected, (namespace, prefix), name, result, args) in [
            (true, session, "open", "bool", bytes_in),
            (true, session, "resize", "bool", "void *, float, float, float"),
            (true, session, "back", "bool", "void *"),
            (links.back_history, publisher, "traverse", "bool", "void *, ExactSceneAcknowledgement, uint32_t, uint64_t, uint64_t"),
            (true, session, "dismiss_modal", "bool", "void *, uint64_t, uint32_t"),
            (navigation, session, "set_webpage_origin", "void", bytes_in),
            (navigation, session, "set_dual_screen", "void", "void *, bool"),
            (navigation, session, "set_fold_geometry", "void", "void *, bool, uint32_t, uint32_t"),
            (navigation && direct, session, "set_search_selection", "int32_t", "void *, uint64_t, ExactContentOwnerId, bool"),
            (navigation, session, "attach_inspector", "int32_t", "void *, uint64_t, ExactContentOwnerId, bool"),
            (navigation, session, "set_sheet_interaction", "int32_t", "void *, uint64_t, ExactContentOwnerId, bool"),
            (navigation, session, "set_modal_bounds", "int32_t", "void *, uint32_t, float, float"),
            (navigation, session, "allows_handoff", "bool", "void *"),
            (navigation, session, "target_id", "const uint8_t *", length_out),
            (navigation, session, "sync_auth_fence", "bool", "void *"),
            (navigation, session, "take_window_intent", "uint32_t", "void *, const uint8_t **, size_t *, const uint8_t **, size_t *, bool *, uint64_t *"),
            (navigation && links.restoration_lookup, session, "restoration_ticket", "uint64_t", "void *"),
            (record, session, "export_nav", "const uint8_t *", length_out),
            (record, session, "restore_nav", "bool", bytes_in),
            (links.core_in_app, session, create, "void *", &create_args),
            (true, publisher, "run", "bool", "void *"),
            (true, publisher, "take", "void *", "void *"),
            (true, publisher, "free", "void", "void *"),
            (true, session, "error", "const uint8_t *", length_out),
            (true, session, "url", "const uint8_t *", length_out),
            (true, publisher, "acknowledge", "bool", ack),
            (true, publisher, "refuse", "bool", ack),
            (inspect, session, "drive", "const uint8_t *", "void *, const uint8_t *, size_t, size_t *"),
            (inspect, session, "keep_turns", "void", "void *"),
            (true, session, "fixtures", "bool", bytes_in),
            (links.development, session, "development_sites", "bool", bytes_in),
            (links.reports, session, "scrolled", "bool", "void *, uint64_t, uint32_t, const ExactSceneTarget *, double, double, bool"),
            (links.reports, session, "scroll_quiet", "bool", "void *, uint32_t, double *, double *"),
            (links.reports, session, "scroll_interactive", "void", "void *, bool"),
            (links.reports, session, "take_renewed", "void", "void *, void *, void (*)(void *, uint32_t)"),
            (posted, publisher, "native", "bool", "void *, const ExactSceneTarget *, const ExactShownIdentity *, uint32_t, uint64_t, const uint8_t *, size_t, bool *"),
            (direct, session, "native_decision", "bool", "void *, ExactSceneNativeDecision *"),
            (live_routes, session, "inset_readers", "ExactInsetReaders", "void *"),
            (live_routes, session, "sheet_preferences", "void", "void *, void *, void (*)(void *, uint32_t, bool, double), void (*)(void *, uint32_t, bool, const bool *, const bool *, size_t), void (*)(void *, uint32_t, int32_t)"),
            (live_routes, session, "route_stops", "void", "void *, void *, void (*)(void *, uint32_t, size_t, const char *, double)"),
            (live_routes, session, "page_stops", "void", "void *, void *, void (*)(void *, uint32_t, size_t, const char *, double)"),
            (self.clock, session, "live_clock", "bool", "void *, ExactNow"),
            (self.clock, session, "present_frames", "bool", "void *, double"),
            (self.clock, session, "deadline", "bool", "void *, double, double *, double *, ExactArmedDeadline **"),
            (self.clock, publisher, "wake", "bool", "void *, const ExactArmedDeadline *, double, bool *"),
            (direct && self.shown, session, "alert_target", "bool", "void *, const ExactSceneTarget *"),
            (self.shown && links.motion && !links.worker, publisher, "pending_inputs", "size_t", "void *"),
            (counted && !links.worker, publisher, "has_posted_run", "bool", "void *, size_t"),
            (self.shown && !receipts, publisher, "run_shown", "bool", "void *, bool *"),
            (self.shown && receipts, publisher, "run_shown_with_delivery", "bool", "void *, bool *, bool *"),
            (self.shown, publisher, "shown_identity", "ExactShownIdentity *", "void *"),
            (self.shown, publisher, "press", "bool", "void *, const ExactSceneTarget *, const ExactShownIdentity *, bool *"),
            (self.shown, publisher, "text", "bool", "void *, const ExactSceneTarget *, const ExactShownIdentity *, const uint8_t *, size_t, bool *"),
            (links.companion && links.reports, images, "scrolled", "bool", "void *, uint64_t, const ExactSceneTarget *, double, double, bool"),
            (links.companion, images, "sizes", "bool", "void *, const ExactSceneNaturalImageSize *, size_t, const uint8_t *, size_t"),
        ] {
            if !selected {
                continue;
            }
            let take = publishes_images && name == "take";
            let access = link_or(take && links.accessible, "_accessible","");
            let pair = link_or(take && links.reports, "_paired","");
            let entry = if name == "native" && !links.native { "image_result" } else { name };
            let symbol = format!("{prefix}{entry}{access}{pair}");
            *header += &format!("{result} {symbol}({args});\n");
            *swift += &format!("let exact_{namespace}_{name} = {symbol}\n");
        }
        if self.shown && links.motion && !links.worker {
            *swift += "@MainActor func pendingTapInputs(_ host: SessionView, _ raw: UnsafeMutableRawPointer) -> Int? { exact_session_pending_inputs(raw) }\n";
        }
        super::measured::bind(header, swift, |kind, name| {
            use super::measured::Measured::*;
            let (selected, (_, prefix)) = match kind {
                Page => (
                    controller || links.slot_owner && name == "update_owner",
                    publisher,
                ),
                PageKeyboard => (navigation, publisher),
                PageBars => (controller && links.native, publisher),
                Window => (direct, publisher),
                View => (direct, session),
            };
            selected.then_some(prefix)
        });
    }
}

#[derive(Clone, Copy)]
pub(super) struct DialogEntries {
    pub(super) prefix: &'static str,
    pub commands: bool,
    pub guards: bool,
    /// A dialog changes which panes `exact.navigation` calls interactive.
    panes: bool,
}

pub(super) fn dialog_header(header: &mut String, prefix: &str) {
    header.push_str(&format!(
        "bool {prefix}acknowledge_dialogs(void *, const ExactSceneAcknowledgement *, void *, void (*)(void *, uint32_t, uint32_t, uint32_t, uint32_t, uint32_t, const double *));\n\
         void {prefix}set_presented_dialogs(void *, const uint32_t *, size_t, const void *);\n"
    ));
}

impl DialogEntries {
    pub fn for_plan(
        plan: &exact_plan::Plan,
        canvas: bool,
        shared: bool,
        companion: bool,
    ) -> Option<Self> {
        return_if!(canvas => None);
        let commands = shared || exact_core_plan::dialog_commands_required(plan);
        let guards = shared || exact_core_plan::back_guards_required(plan);
        (commands || guards).then_some(Self {
            prefix: CapturedInputs::publisher(companion),
            commands,
            guards,
            panes: shared || exact_core_plan::host_facts::reads_visible_visits(plan),
        })
    }

    pub fn emit(
        self,
        create: &mut String,
        header: &mut String,
        swift: &mut String,
        resident: bool,
    ) {
        let prefix = self.prefix;
        // Only the resident constructor selects its carrier from the delivered plan.
        if !resident {
            create.push_str(link_or(self.commands, "_dialogs", "_back_guards"));
        }
        if self.commands {
            dialog_header(header, prefix);
            let take = if self.panes {
                "DispatchQueue.main.async { [weak host = self.host] in host?.take() }\n"
            } else {
                ""
            };
            *swift += &format!(
                "let takeDialogCommands = {prefix}acknowledge_dialogs\n\
                 extension DialogHost {{\n\
                   func publishDialogStack(_ session: UnsafeMutableRawPointer, _ open: UnsafePointer<UInt32>?, _ count: Int) {{\n\
                     {prefix}set_presented_dialogs(session, open, count, host?.snapshot?.raw)\n{take}\
                   }}\n}}\n"
            );
        }
    }
}

#[cfg(test)]
mod editor_tests;

#[derive(Default)]
pub(super) struct FieldEntries {
    /// The view entries' prefix of an origin product, whose session is its origin's view.
    pub origin: Option<&'static str>,
    pub canvas: bool,
    pub selected: Option<CapturedInputs>,
    pub companion: bool,
    pub submit: bool,
    /// A number pad has no Next key, so its toolbar carries one.
    pub next: bool,
    pub number: bool,
    pub prompt_return: bool,
    pub completion: bool,
    pub commands: bool,
    pub autofocus: bool,
    pub image_queue_probe: bool,
    pub secure: bool,
    pub shown: bool,
}

pub(super) fn add_composition_sources(
    sources: &mut Vec<PathBuf>,
    plan: &exact_plan::Plan,
    reloadable: bool,
) -> bool {
    let marked = reloadable || crate::selection::marked_input(plan);
    let composition = reloadable || crate::selection::composition(plan);
    let start = reloadable || crate::selection::composition_start(plan);
    sources.swift(marked, "swift/MarkedInput");
    sources.swift(composition, "swift/CompositionEnd");
    sources.swift(start, "swift/CompositionStart");
    sources.swift(start, "scene/ComposedDraft");
    marked || composition
}

pub(super) fn add_event_sources(
    sources: &mut Vec<PathBuf>,
    plan: &exact_plan::Plan,
    fields: bool,
    all_events: bool,
    other_native: bool,
) -> bool {
    use exact_plan::EventKind::{Blur, Focus};
    let observe = fields
        && (all_events
            || crate::selection::field_handles(plan, Focus)
            || crate::selection::field_handles(plan, Blur));
    sources.swift(observe, "swift/FieldEvents");
    let native = observe
        || other_native
        || exact_core_plan::scroll_drags(plan)
        || crate::selection::listens(plan, exact_plan::EventKind::Zoomend)
        || crate::selection::listens(plan, exact_plan::EventKind::ExactDetentChange)
        || exact_core_plan::snap_changes(plan)
        || exact_core_plan::presentation::has_swipe_toggles(plan)
        || crate::selection::accessibility_focus(plan);
    sources.swift(native, "swift/NativeInput");
    native
}

impl super::swift_hooks::SwiftHooks {
    pub(super) fn needs_native_input(&self) -> bool {
        self.reads_input_rows()
            || self.gesture_commits
            || self.paste
            || self.growing_textarea
            || self.native_views
            || self.surface_events
    }

    pub(super) fn layout_sources(&self, keyboard: bool, sources: &mut Vec<PathBuf>) {
        sources.swift(
            keyboard || self.viewport || self.resize_textarea,
            "keyboard/LayoutAnimation",
        );
        sources.swift(self.resize_textarea, "keyboard/FieldResize");
    }

    pub(crate) fn select_editors(
        &mut self,
        header: bool,
        keyboard: bool,
        sources: &mut Vec<PathBuf>,
    ) {
        self.header_search =
            header && self.field && self.window_host && !self.worker_engine && !self.canvas;
        let detail = self.header_search && self.owner.search_detail;
        let search_insets = self.search_field && self.padded_fields;
        let resize = self.resizable_split();
        sources.swift(
            self.window_host
                && (self.owner.inspector
                    || self.owner.split_sidebar
                    || self.owner.split_detail_bar
                    || resize
                    || self.hides_panes()),
            "panes/Inspector",
        );
        sources.swift(resize, "panes/SplitResize");
        sources.swift(self.hides_panes(), "panes/PaneChoice");
        sources.swift(self.header_search, "search/HeaderSearch");
        sources.swift(self.header_search, "search/SearchFont");
        let controls = self.owner.search_controls || self.owner.reloadable;
        let scopes = controls && self.select_control;
        sources.swift(controls && self.header_search, "controls/SearchControls");
        sources.swift(scopes, "scene/SearchOptions");
        sources.swift(scopes && self.header_search, "controls/HeaderScopes");
        sources.swift(scopes, "controls/SearchSegments");
        if scopes && (self.owner.search_tokens || self.owner.reloadable) {
            sources.swift(true, "scene/SearchFilters");
            sources.swift(self.field_suggestions, "scene/TokenSuggestions");
            sources.swift(true, "search/SearchTokens");
        }
        sources.swift(detail, "search/SearchResults");
        sources.swift(keyboard, "keyboard/KeyboardHost");
        self.layout_sources(keyboard, sources);
        sources.swift(self.textarea, "swift/TextArea");
        sources.swift(self.decoration_checks, "tool/tests/fields/DecorationChecks");
        sources.swift(self.field_decorations, "controls/FieldSpans");
        sources.swift(
            self.field_decorations && self.field,
            "controls/DecoratedField",
        );
        sources.swift(
            self.field_decorations && self.textarea,
            "controls/DecoratedTextArea",
        );
        sources.swift(self.field_atoms, "fonts/FieldAtoms");
        sources.swift(self.field_atoms, "selection/AtomTextArea");
        sources.swift(self.field_presses, "fonts/FieldPress");
        sources.swift(self.field_presses, "selection/PressTextArea");
        sources.swift(self.growing_textarea, "swift/GrowingTextArea");
        self.select_line_layout(sources, self.growing_textarea);
        sources.swift(self.field_selection, "swift/TextAreaSelection");
        sources.swift(self.padded_fields, "swift/InsetTextField");
        sources.swift(self.spaced_fields, "swift/FieldSpacing");
        sources.swift(self.search_field, "search/SearchField");
        sources.swift(search_insets, "search/InsetSearchTextField");
    }

    pub(super) fn select_line_layout(&self, sources: &mut Vec<PathBuf>, editor: bool) {
        let reader = self.font_lines
            && sources
                .iter()
                .any(|p| p.ends_with("selection/SelectableParagraph.swift"));
        sources.swift(editor && !self.font_lines, "fonts/NormalBox");
        sources.swift(editor || reader, "fonts/LayoutLines");
        sources.swift(editor, "fonts/EditorLines");
        sources.swift(reader, "fonts/ReaderLayout");
    }
}

pub(super) fn no_header_search(swift: &mut String) {
    swift.push_str(
            "@MainActor @inline(__always) func prepareHeaderSearch(_ host: SessionView, _ scene: Snapshot, _ revision: Revision, _ changed: Bool, _ touched: inout Set<UInt32>, _ gates: inout Set<UInt32>, _ geometry: inout [UInt32]) {}\n\
             @MainActor @inline(__always) func closeHeaderSearch(_ host: SessionView, _ id: UInt32) -> Bool { false }\n\
             @MainActor @inline(__always) func applySearchGate(_ view: UIView, _ scene: Snapshot, _ node: ExactSceneNode) {}\n\
             @MainActor @inline(__always) func searchToolbarItem(_ item: UINavigationItem) -> UIBarButtonItem? { nil }\n\
             @MainActor @inline(__always) func nativeSearchField(_ view: UIView?) -> Bool { false }\n\
             @MainActor @inline(__always) func preserveSearchFont(_ field: UITextField, _ scene: Snapshot, _ id: UInt32) -> Bool { false }\n\
             @MainActor @inline(__always) func searchKeyboardDefaults(_ field: UITextField, _ keyboard: inout UIKeyboardType, _ correction: inout UITextAutocorrectionType) {}\n\
             @MainActor @inline(__always) func searchFieldOwner(_ field: UITextField) -> SessionView? { nil }\n"
        );
}

pub(super) fn emit_field_entries(
    sources: &mut Vec<PathBuf>,
    header: &mut String,
    swift: &mut String,
    fields: FieldEntries,
) {
    let root = crate::root();
    sources.push(root.join("apple/swift/Field.swift"));
    sources.swift(true, "keyboard/LeavingField");
    sources.swift(fields.submit, "swift/FieldSubmit");
    sources.swift(fields.submit || fields.number, "keyboard/FieldAccessory");
    sources.swift(fields.number, "keyboard/NumberSign");
    if fields.canvas && fields.commands {
        sources.swift(true, "swift/FieldFocus");
        sources.focus(true);
        super::sharing::emit_drain(None, false, sources, header, swift);
    }
    let prefix = if let Some(origin) = fields.origin {
        origin
    } else if fields.canvas {
        "exact_canvas_"
    } else {
        let inputs = fields
            .selected
            .expect("a UIKit field selects the shown-input session");
        sources.swift(fields.commands || fields.autofocus, "swift/FieldFocus");
        sources.focus(fields.commands || fields.autofocus);
        sources.swift(fields.autofocus, "swift/FieldAutofocus");
        if fields.commands {
            super::sharing::emit_drain(Some(inputs), fields.companion, sources, header, swift);
        }
        CapturedInputs::publisher(fields.companion)
    };
    *header += &format!("bool {prefix}field_edit_queued(void *, uint32_t, uint32_t);\n");
    *swift += "let exact_session_field_edit_queued = ";
    if fields.image_queue_probe {
        assert!(fields.companion && !fields.canvas);
        *header += "bool exact_clock_shown_field_edit_queued(void *, uint32_t, uint32_t);\n";
        *swift += "argument(\"--applier-seed\") == \"image-field-engine-only\" ? exact_clock_shown_field_edit_queued : ";
    }
    *swift += &format!("{prefix}field_edit_queued\n");
    let post = link_or(fields.canvas, "exact_canvas_post_", prefix);
    let capture = (fields.secure && fields.shown).then_some(post);
    emit_field_capture(header, swift, fields.shown, capture, fields.submit);
    let completion = fields.completion && !fields.canvas && !fields.companion;
    sources.swift(fields.prompt_return, "controls/PromptReturn");
    sources.swift(
        !fields.submit && (completion || fields.prompt_return),
        "controls/FieldCompletionReturn",
    );
    if completion {
        assert!(fields.shown);
        sources.push(root.join("apple/swift/FieldCompletion.swift"));
        let clock = fields.selected.is_some_and(|inputs| inputs.clock);
        emit_field_completion_entries(header, swift, clock);
    }
    *swift += "extension SessionView { @inline(__always) func discardFieldDraft<T>(_ id: T, retainingCapture: Bool) {} }\n";
    if !fields.submit {
        if fields.number {
            *swift += "let nextFieldTitle: String? = nil\n";
        }
        *swift += "extension SessionView { func returnField(_ field: TextInputView) -> Bool { fieldCompletion(field, .returnKey) } }\n";
        *swift += "extension SessionView { func rememberFieldDelivery(_ id: UInt32, _ value: String) {}; func settleFieldDelivery(_ id: UInt32, _ field: TextInputView) {}; func clearRecycledFieldSubmit(_ field: UITextField) {} }\n";
        return;
    }
    crate::swift_sources! { *swift;
        fields.next => [include_str!("../../../swift/FieldNext.swift")]
            else "let nextFieldTitle: String? = nil\n";
    }
    *header += &format!(
        "bool {post}submit(void *, const ExactSceneTarget *, const ExactShownIdentity *, bool *);\n"
    );
    *swift += &format!("let postFieldSubmit = {post}submit\n");
}

fn emit_field_completion_entries(header: &mut String, swift: &mut String, clock: bool) {
    if clock {
        *header += "bool exact_clock_shown_field_completed_with_cursor(void *, const ExactSceneTarget *, const ExactShownIdentity *, uint32_t, uint32_t, uint32_t, const uint8_t *, size_t, bool, bool *, size_t *);\n";
        *header += "bool exact_clock_shown_field_verdict(void *, uint32_t, size_t *, bool *);\n";
        *swift += "let postFieldCompletion = exact_clock_shown_field_completed_with_cursor\n";
        *swift += r#"
func readFieldCompletion(_ session: UnsafeMutableRawPointer, _ interaction: UInt32,
    _ cursor: inout Int, _ reported: Bool?) -> Bool? {
  var accepted = false
  return exact_clock_shown_field_verdict(session, interaction, &cursor, &accepted) ? accepted : nil
}
"#;
    } else {
        *header += "bool exact_clock_shown_field_completed(void *, const ExactSceneTarget *, const ExactShownIdentity *, uint32_t, uint32_t, uint32_t, const uint8_t *, size_t, bool, bool *);\n";
        *swift += r#"
func postFieldCompletion(_ session: UnsafeMutableRawPointer, _ target: UnsafePointer<ExactSceneTarget>,
    _ owner: OpaquePointer, _ generation: UInt32, _ interaction: UInt32, _ offset: UInt32,
    _ bytes: UnsafePointer<UInt8>?, _ count: Int, _ secure: Bool,
    _ queued: UnsafeMutablePointer<Bool>, _ cursor: UnsafeMutablePointer<Int>) -> Bool {
  exact_clock_shown_field_completed(session, target, owner, generation, interaction, offset,
      bytes, count, secure, queued)
}
func readFieldCompletion(_ session: UnsafeMutableRawPointer, _ interaction: UInt32,
    _ cursor: inout Int, _ reported: Bool?) -> Bool? { reported }
"#;
    }
}

fn emit_field_capture(
    header: &mut String,
    swift: &mut String,
    shown: bool,
    secure_prefix: Option<&str>,
    submit: bool,
) {
    let secure = secure_prefix.is_some();
    let storage = link_or(secure, "  var capture = FieldCapture()\n", "");
    *swift += &format!(
        "struct FieldComposition {{\n  var candidate: String?\n  var atAssignment: String?\n{storage}  var settlementText: String? {{ atAssignment ?? candidate }}\n}}\n"
    );
    *swift += if secure {
        "struct FieldCapture {
  var isSecure = false
  @inline(__always) static func editing(_ field: UITextField, allowed: Bool, marked: Bool) -> Self {
    allowed || marked ? Self().extending(field) : Self()
  }
  @inline(__always) func extending(_ field: UITextField) -> Self {
    Self(isSecure: isSecure || field.isSecureTextEntry)
  }
}
@inline(__always) func fieldComposition(_ text: String, _ capture: FieldCapture) -> FieldComposition {
  FieldComposition(candidate: text, capture: capture)
}
extension SessionView {
  func compositionCapture(_ id: UInt32, extending capture: FieldCapture) -> FieldCapture {
    if let held = composingFields[id]?.capture, held.isSecure { return held }
    return capture
  }
  func retainCompositionCapture(_ id: UInt32, _ capture: FieldCapture) {
    if capture.isSecure && composingFields[id]?.capture.isSecure == false {
      composingFields[id]?.capture = capture
    }
  }
  func clearCompositionCapture(_ id: UInt32) {
    if composingFields[id]?.capture.isSecure == true { composingFields[id]?.capture = FieldCapture() }
  }
  @inline(__always) func consumeQueuedFieldCapture(_ id: UInt32, _ capture: FieldCapture) {
    if capture.isSecure, let field = views[id] as? UITextField,
      field.markedTextRange == nil
    {
      clearCompositionCapture(id)
    }
  }
}
"
    } else {
        "struct FieldCapture {
  @inline(__always) var isSecure: Bool { false }
  @inline(__always) init(isSecure _: Bool = false) {}
  @inline(__always) static func editing(_ field: UITextField, allowed: Bool, marked: Bool) -> Self {
    Self()
  }
  @inline(__always) func extending(_ field: UITextField) -> Self { self }
}
@inline(__always) func fieldComposition(_ text: String, _ capture: FieldCapture) -> FieldComposition {
  FieldComposition(candidate: text)
}
extension SessionView {
  @inline(__always) func compositionCapture(_ id: UInt32, extending capture: FieldCapture) -> FieldCapture {
    capture
  }
  @inline(__always) func retainCompositionCapture(_ id: UInt32, _ capture: FieldCapture) {}
  @inline(__always) func clearCompositionCapture(_ id: UInt32) {}
  @inline(__always) func consumeQueuedFieldCapture(_ id: UInt32, _ capture: FieldCapture) {}
}
"
    };
    emit_unposted_field_capture(swift, secure && submit);
    return_if!(!shown);
    *swift += "@inline(__always) func postFieldText(
  _ session: UnsafeMutableRawPointer, _ target: UnsafePointer<ExactSceneTarget>,
  _ identity: OpaquePointer, _ bytes: UnsafePointer<UInt8>?, _ count: Int,
  _ capture: FieldCapture, _ queued: UnsafeMutablePointer<Bool>
) -> Bool {
";
    if let Some(prefix) = secure_prefix {
        let symbol = format!("{prefix}text_with_capture");
        *header += &format!(
            "bool {symbol}(void *, const ExactSceneTarget *, const ExactShownIdentity *, const uint8_t *, size_t, bool, bool *);\n"
        );
        *swift += &format!(
            "  return {symbol}(session, target, identity, bytes, count, capture.isSecure, queued)\n"
        );
    } else {
        *swift += "  return exact_session_text(session, target, identity, bytes, count, queued)\n";
    }
    *swift += "}\n";
}

fn emit_unposted_field_capture(swift: &mut String, selected: bool) {
    *swift += if selected {
        "private enum UnpostedFieldCapture {
  static let key = unsafeBitCast(UnpostedFieldCapture.self, to: UnsafeRawPointer.self)
}
extension SessionView {
  func holdUnpostedFieldCapture(_ id: UInt32, _ field: UITextField, _ composition: FieldComposition) {
    let readers = SceneFlag.fieldInput | SceneFlag.fieldSubmit
    guard composition.capture.isSecure, let settled = composition.settlementText,
      let node = snapshot?.node(id), node.flags & readers == readers
    else { return }
    worked(\"unposted-capture-check\", id)
    let value = field.text ?? \"\"
    guard !settled.utf8.elementsEqual(value.utf8) else { return }
    objc_setAssociatedObject(field, UnpostedFieldCapture.key, value, .OBJC_ASSOCIATION_COPY_NONATOMIC)
  }
  func unpostedFieldCapture(_ field: UITextField, matching value: String) -> FieldCapture? {
    worked(\"unposted-capture-lookup\", UInt32(clamping: field.tag))
    let held = objc_getAssociatedObject(field, UnpostedFieldCapture.key) as? String
    return held?.utf8.elementsEqual(value.utf8) == true ? FieldCapture(isSecure: true) : nil
  }
  func clearUnpostedFieldCapture(_ field: UITextField) {
    objc_setAssociatedObject(field, UnpostedFieldCapture.key, nil, .OBJC_ASSOCIATION_COPY_NONATOMIC)
  }
}
"
    } else {
        "extension SessionView {
  @inline(__always) func holdUnpostedFieldCapture(_ id: UInt32, _ field: UITextField, _ composition: FieldComposition) {}
  @inline(__always) func unpostedFieldCapture(_ field: UITextField, matching value: String) -> FieldCapture? { nil }
  @inline(__always) func clearUnpostedFieldCapture(_ field: UITextField) {}
}
"
    };
}

pub fn emit_installers(
    header: &mut String,
    swift: &mut String,
    prefix: &str,
    resident: bool,
    receivers: [bool; 5],
) {
    emit_session_installers(header, swift, prefix, resident, receivers, None);
}

pub(super) fn emit_session_installers(
    header: &mut String,
    swift: &mut String,
    prefix: &str,
    resident: bool,
    [field, submit, keys, hover, gesture]: [bool; 5],
    elapsed: Option<&str>,
) {
    let mut calls = Vec::new();
    if let Some(owner) = elapsed {
        let symbol = format!("exact_{owner}_install_elapsed_clock");
        *header += &format!("bool {symbol}(void *);\n");
        calls.push(format!("{symbol}(session)"));
    }
    for hook in super::selected([
        (field, "field_policy"),
        (submit, "field_submit"),
        (keys, "key_receiver"),
        (hover, "hover_receiver"),
        (gesture, "gesture_receiver"),
    ]) {
        let symbol = format!("{prefix}install_{hook}");
        *header += &format!("bool {symbol}(void *);\n");
        let install = format!("{symbol}(session)");
        calls.push(if resident && hook == "field_submit" {
            format!("((((try? loadBundledPlan()).map {{ $0.withUnsafeBytes {{ exact_session_plan_flags($0.bindMemory(to: UInt8.self).baseAddress, $0.count) }} }} ?? 0) & 32) == 0 || {install})")
        } else {
            install
        });
    }
    if calls.is_empty() {
        *swift += "@inline(__always) func installAppInputs(_ session: UnsafeMutableRawPointer) -> Bool { true }\n";
    } else {
        let calls = calls.join(" && ");
        *swift += &format!(
            "func installAppInputs(_ session: UnsafeMutableRawPointer) -> Bool {{ {calls} }}\n"
        );
    }
}

// Compile the same flags and select the same piece as the link. The companion cases
// still carry a clock-capable runner even when the plan selects no wake handler.
pub(super) fn check_clock(
    clock: bool,
    capture: Option<CapturedInputs>,
    archive: &str,
    args: &[String],
) -> crate::Result<()> {
    let defines = |flag| {
        args.windows(2)
            .any(|pair| pair[0] == "-D" && pair[1] == flag)
    };
    reject_if!(defines("CLOCK") != clock
        || defines("CAPTURED_CLOCK") != clock
        || capture.is_some_and(|capture| capture.clock != clock)
        || match archive {
            "image_reports" => false,
            "images" | "inputs" | "vectors" => !clock,
            _ => clock,
        } =>
        "Swift clock and {archive} archive disagree with the plan clock selection");
    Ok(())
}

#[cfg(test)]
#[path = "guard_selection_tests.rs"]
mod guard_selection;

#[cfg(test)]
#[path = "field_observation_tests.rs"]
mod field_observation_selection;

#[cfg(test)]
#[path = "captured_turn_tests.rs"]
mod turn_record_selection;

#[cfg(test)]
mod focus_tests;
