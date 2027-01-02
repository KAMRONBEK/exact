//! Build-time bindings for a UIKit host that owns a clocked, shown-input session.
//!
//! Use the product builder when Exact owns your app. Use this emitter when you
//! already link `exact_clock_shown_create_styled_inputs_dialogs`. Your bridge
//! supplies that constructor, styled measurement and dialog entries. Your app
//! supplies its launch screen (`LaunchScreen`), session view (including
//! `controlPress(_:value:)`), registry and transport.
//!
//! Declare the presenters that you link. The emitter refuses a plan that needs one you
//! did not declare, as well as `format` and route animations. Your host must exclude
//! selects, sliders, switches, checkboxes, pickers, video and element animations. It also observes
//! wall-clock changes if a plan reads the time and checks the final link.
//!
//! Compile the presenters with [Bindings::required_sources] and
//! [Bindings::required_flags]. Compile `FittingWidth.swift` once with the styled measurer,
//! even when title sizing or vertical text also selects it.
//! For a plan with drawings, embed [Bindings::vectors] as
//! `vectors.bin` and select the vector catalogue in the session archive and scene headers.
//!
//! ```
//! # fn example(plan: &exact_plan::Plan) -> exact_apple_tool::Result<()> {
//! use exact_apple_tool::build::native_session::Host;
//! let bindings = Host::default().field().native_hints().command_drain().emit(plan)?;
//! # Ok(())
//! # }
//! ```

use super::captured_inputs::{self, CapturedInputs, DialogEntries, FieldEntries, LinkSelection};
use super::core_product::Selected;
use super::sharing::{self, Commands};
use super::swift_flags::*;
use super::swift_hooks::{self, swift as link_or, SwiftHooks, GESTURE_BRIDGE_C_HEADER};
use super::swift_link::{self, SwiftFlags};
use super::{haptics, strings, SwiftFiles};
use crate::{selection, Failure, Result};
use exact_plan::{
    EventKind::{Change, Hover, Input, Keyup},
    Plan,
};
use std::path::{Path, PathBuf};

/// The session services and UIKit implementations linked by your host.
/// The default declares none and keeps Exact's fallback for each.
#[derive(Default)]
#[must_use]
pub struct Host {
    hooks: SwiftHooks,
    links: LinkSelection,
    command_drain: bool,
    title_sizing: bool,
    scene_sizing: bool,
    host_visits: bool,
    screen_orientation: bool,
}

/// Generated source for the host's build.
#[must_use]
#[non_exhaustive]
pub struct Bindings {
    /// Append these declarations to your bridging header.
    pub header: String,
    /// The baked UIKit drawings for the bundle, absent when the plan has none.
    pub vectors: Option<Vec<u8>>,
    /// Compile this file alongside your session view and registry.
    pub swift: String,
    /// Include these C declarations where the gesture bridge sees them.
    /// Empty unless the host links gestures.
    pub gesture_header: &'static str,
    /// Compile these SDK files with the presenters you declare, each once.
    pub required_sources: Vec<PathBuf>,
    /// Pass these arguments to `swiftc`. They define what the declared presenters and the
    /// plan select in the SDK files, such as `FIELD_POLICY`.
    pub required_flags: Vec<String>,
    /// Build your session archive with these `--cfg` names. They add the fields to its rows that
    /// `required_flags` adds in C, and the two sizes have to be equal.
    pub required_cfgs: Vec<&'static str>,
}

/// A capability of [Host]: whether the plan or another presenter needs it, whether the
/// host declares it, and what to link for it.
struct Need {
    needed: bool,
    declared: bool,
    method: &'static str,
    link: &'static str,
}

macro_rules! needs {
    ($need:ident, $host:ident;
     $($name:ident $(($needed:expr, $declared:expr))? => $link:literal),+ $(,)?) => {
        [$(needs!(@row $need $host $name $link $($needed, $declared)?)),+]
    };
    (@row $need:ident $host:ident $name:ident $link:literal) => {
        needs!(@row $need $host $name $link $need.$name, $host.$name)
    };
    (@row $need:ident $host:ident $name:ident $link:literal $needed:expr, $declared:expr) => {
        Need { needed: $needed, declared: $declared, method: stringify!($name), link: $link }
    };
}

macro_rules! capabilities {
    (($record:ident) $($name:ident => $description:literal),+ $(,)?) => {
        $(#[doc = $description]
        pub fn $name(mut self) -> Self {
            self.$record.$name = true;
            self
        })+
    };
}

impl Host {
    /// Link ExactHostVisits for a navigation controller owned by the app.
    pub fn host_visits(mut self) -> Self {
        self.host_visits = true;
        self
    }

    /// Opt in to screen orientation. Only a plan that reads it needs the viewport companions.
    /// The scene delegate calls `scheduleViewportUpdate()` on each mounted view
    /// when the interface orientation changes, even if the bounds stay the same.
    pub fn screen_orientation(mut self) -> Self {
        self.screen_orientation = true;
        self
    }

    /// Link ExactTitleSurface and its SwiftUI view for a single wrapping title.
    /// Publish the resolved UILabel after each applied scene, including Dynamic Type changes.
    pub fn title_sizing(mut self) -> Self {
        self.title_sizing = true;
        self
    }

    /// Link ExactSceneSurface and its SwiftUI view, which size a session by its whole content.
    /// Call `exact_session_fonts_changed` after registering fonts and `settled()` after applying each revision.
    pub fn scene_sizing(mut self) -> Self {
        self.scene_sizing = true;
        self
    }

    /// Acknowledge host commands even when the initial plan has none.
    pub fn command_drain(mut self) -> Self {
        self.command_drain = true;
        self
    }

    /// Link `LayoutPan.swift`, which sends a layout pan directly to the session.
    pub fn layout_pan(mut self) -> Self {
        self.hooks.layout_pan = Some(Default::default());
        self
    }

    capabilities! {(links)
        reports => "Report list scrolls and renewals to this session.",
        navigation => "Bind the C entries for windows, owners and navigation. Your host supplies the Swift that calls them.",
    }
    capabilities! {(hooks)
        appearance => "Use the scene's styled controls and boxes.",
        heading => "Use native headings.",
        text_styles => "Link the TEXT_STYLES implementation.",
        typography => "Use TypographyLabel for text.",
        button => "Compile Button.swift and Control.swift. [Native hints](Self::native_hints) supply authored face overrides.",
        field => "Compile Field.swift, KeyboardHost.swift and Control.swift.",
        padded_fields => "Use InsetTextField for fields with padding or borders.",
        spaced_fields => "Draw the letter spacing of one-line fields.",
        field_input => "Deliver edits from [fields](Self::field).",
        field_keys => "Link hardware keys, including capture and bubble handlers.",
        textarea => "Use native text areas.",
        growing_textarea => "Use GrowingTextArea for [text areas](Self::textarea).",
        native_hints => "Link NATIVE_HINTS and the synchronous decision entries for presenters that call nativeInput.",
        images => "Use the host's image views. Your bridge supplies the `exact_images` entries.",
        material => "Use native material effects.",
        box_shadow => "Paint box shadows.",
        transform => "Apply native transforms.",
        hover => "Install the hover receiver.",
        visual_effects => "Paint opacity and other native appearances.",
        test_identifiers => "Bind test identifiers to this session.",
        scene_content => "Mount the host's scene content.",
        accessibility => "Use native accessibility.",
        row_recycle => "Reuse native list rows.",
        scroll => "Use native scroll views.",
        scroll_touch => "Use scroll touch handling.",
        viewport => "Send viewport samples.",
        fold_env => "Use the host's fold environment.",
        clock => "Wake the view for session deadlines.",
        alerts => "Use native alerts.",
        apple_backdrop => "Draw the `::backdrop` of a dialog that [alerts](Self::alerts) presents. The rows of your session archive hold it when you build the archive with [Bindings::required_cfgs].",
        gestures => "Compile GestureBridge.swift. Boxes without paint receive touches through [appearance](Self::appearance). Custom haptic resources require the product builder.",
        gesture_commits => "Deliver commits through the [gesture bridge](Self::gestures).",
    }

    /// What the plan needs from this host, and what its presenters need from each other.
    fn needs(
        &self,
        plan: &Plan,
        typography: bool,
    ) -> Result<(impl IntoIterator<Item = Need>, Commands, SwiftFlags)> {
        super::wakelock::reject_unlinked_screen_readers(plan, self.screen_orientation)
            .map_err(Failure::check)?;
        if exact_core_plan::opens_find(plan)
            && (exact_core_link::reader::selected(plan)
                || !exact_core_plan::native_tables::editor_find(plan))
        {
            return Err(Failure::check(
                "Use `openFind` with a `textarea -exact-find=true` in an embedded view. Build a standalone UIKit app for an `iframe`.",
            ));
        }
        if exact_core_plan::page_motion::has_page_motion(plan) {
            return Err(Failure::check(
                "Use `::view-transition-new` and `::view-transition-old` in a standalone UIKit app or remove both blocks from the embedded view.",
            ));
        }
        if selection::inline_cancel(plan) {
            return Err(Failure::check(
                "Remove `cancel` from the embedded search field or use a standalone UIKit app.",
            ));
        }
        if selection::tab_presentation(plan) {
            return Err(Failure::check("Read `tabBarPlacement` and `isTabBarShowingSections` in a standalone app or always show the page shortcuts."));
        }
        if selection::accessory_environment(plan) {
            return Err(Failure::check(
                "Read `tabAccessoryEnvironment` in a standalone UIKit app or omit the field and use an accessory layout that fits both placements.",
            ));
        }
        if exact_core_plan::snap_changes(plan) {
            return Err(Failure::check(sharing::SNAP_CHANGE_REFUSAL));
        }
        if let Some(row) = exact_core_link::uikit_vertical_refusals(plan).next() {
            return Err(Failure::check(format!("{}. {}", row.message, row.repair)));
        }
        if let Some(row) = crate::admit::keyboard_context_refusal(plan) {
            return Err(Failure::check(row.message));
        }
        if selection::scroll_drag_end(plan) {
            return Err(Failure::check(sharing::SCROLL_DRAG_END_REFUSAL));
        }
        if selection::accessibility_focus(plan) {
            return Err(Failure::check(
                "accessibilityfocuschange requires the iOS product builder to link the observer and receiver",
            ));
        }
        let mut own = Selected::default();
        own.config.box_transforms = self.hooks.box_transforms;
        own.config.list_transitions = self.hooks.list_transitions;
        if own.config.box_transforms && exact_core_link::plan_uses_animations(plan) {
            return Err(Failure::check(
                "The embedded UIKit host can draw a `transform` list at rest. Remove element animations or use a standalone UIKit app.",
            ));
        }
        own.config.apple_backdrop = super::scene_headers::holds_backdrops(plan, false);
        let host = &self.hooks;
        let mut sources = Vec::new();
        let mut need = swift_link::select_opt_in_hosts(
            plan,
            Path::new(""),
            false,
            false,
            false,
            &mut sources,
            &own,
        )?;
        if need.checkbox {
            return Err(Failure::check(
                "Use the standalone UIKit app builder for an input of type `checkbox`. The embedded host has no checkbox presenter.",
            ));
        }
        need.select_gestures(plan, &own, None);
        need.gesture_commits = plan
            .nodes
            .iter()
            .any(|node| super::bridge_events(plan, &node).next().is_some());
        let commands = sharing::select(plan, false, false, false)
            .map_err(|(_, reason)| Failure::check(reason))?;
        if exact_core_plan::confirms_leave(plan) {
            return Err(Failure::check(
                "Use the standalone UIKit app builder to present `-exact-confirm-leave`.",
            ));
        }
        if commands.show_picker {
            return Err(Failure::check(
                "command.showPicker requires the iOS product builder to link the native picker controls",
            ));
        }
        if commands.canvas_capture {
            return Err(Failure::check(
                "command.captureScreenshot requires the iOS product builder to link the surface and PNG writer",
            ));
        }
        if commands.restart {
            return Err(Failure::check("command.restartSession requires the iOS product builder to replace the window session"));
        }
        if commands.motion_results {
            return Err(Failure::check(
                "command.motion.then requires the iOS product builder to link motion completion",
            ));
        }
        if exact_core_plan::any_command(plan, |name, _| name == "format") {
            return Err(Failure::check(
                "command.format requires the product builder, which links the Markdown editor",
            ));
        }
        let mut owner = swift_hooks::owner_policy(plan);
        need.fold_env = owner.select_geometry(plan, false, false, false);
        let dialogs = DialogEntries::for_plan(plan, false, false, false);
        let (dialog_commands, back_guards) =
            dialogs.map_or((false, false), |d| (d.commands, d.guards));
        let composition = captured_inputs::add_composition_sources(&mut sources, plan, false);
        let scheme = exact_core_link::plan_uses_set_scheme(plan);
        let length = selection::field_length(plan);
        let landmarks = selection::landmarks(plan);
        let mut flags = SwiftFlags {
            scene_admission: landmarks || scheme,
            landmarks,
            dialog_commands,
            back_guards,
            field_policy: length || selection::field_policy(plan),
            field_change: selection::field_handles(plan, Change),
            accessibility_hidden: selection::accessibility_hidden(plan),
            status_announcements: selection::status_announcements(plan),
            authored_inert: super::prebuilt::authored_inert(plan),
            box_paint: selection::emits_paint(plan),
            ..Default::default()
        };

        need.images = selection::native(plan, "Image") || exact_core_plan::atom_faces(plan);
        need.hover = exact_core_plan::hover_looks(plan) || selection::listens(plan, Hover);
        need.clock = selection::clock(plan);
        need.viewport = exact_core_plan::uses_display_corner(plan)
            || selection::viewport(plan)
            || need.fold_env
            || owner.scroll_geometry;
        need.visual_effects = selection::visual_effects(plan);
        need.test_identifiers = selection::test_identifiers(plan);
        need.row_recycle = selection::reports(plan);
        need.alerts = dialog_commands || selection::alerts(plan) || host.apple_backdrop;
        need.field_keys = selection::window_keys(plan);
        need.padded_fields = selection::field_insets(plan);
        need.spaced_fields = selection::spaced_field(plan);
        need.growing_textarea = selection::growing_textarea(plan);
        need.field_input =
            length || flags.field_change || composition || selection::field_handles(plan, Input);
        need.typography = typography;

        // A declared presenter brings its companions even when the plan does not use it.
        let need_or_host = |need: &SwiftHooks, has: fn(&SwiftHooks) -> bool| has(need) || has(host);
        let router = plan.router.is_some();
        need.textarea = selection::textarea(plan) || need_or_host(&need, |h| h.growing_textarea);
        need.field = commands.field
            || need_or_host(&need, |h| {
                h.textarea || h.padded_fields || h.spaced_fields || h.field_input
            });
        need.transform |= need_or_host(&need, |h| h.layout_pan.is_some());
        need.gestures |= need_or_host(&need, |h| h.gesture_commits);
        need.text_styles = selection::text_styles(plan) || need_or_host(&need, |h| h.typography);
        need.heading = router || selection::heading(plan);
        need.scene_content = router || need_or_host(&need, |h| h.alerts);
        need.accessibility = selection::accessibility(plan)
            || exact_core_plan::atom_press(plan)
            || need_or_host(&need, |h| h.alerts);
        need.appearance = need.select_appearance(plan, false, &mut sources)
            || host.select_appearance(plan, false, &mut sources)
            || exact_core_plan::uses_text_selection(plan);
        let presses = need.button
            || need.control_label
            || host.inline_controls
            || host.text_controls
            || host.hrefs
            || selection::native(plan, "Pressable");
        let scrolls = selection::native(plan, "Scroll");
        need.scroll_touch = scrolls && presses;
        need.scroll = scrolls || host.scroll_touch;
        need.native_hints = selection::native_hints(plan)
            || need.needs_native_hints(plan)
            || host.needs_native_hints(plan)
            || flags.field_policy
            || selection::separator_keys(plan)
            || host.field_keys;
        flags.field_input = host.field_input;
        flags.prompt_fields = need.alerts && need.field && selection::prompt_fields(plan);
        flags.image_control_hit = need.images && selection::image_control_hit(plan);
        let drains = commands.field_drain
            || commands.clear_selection
            || commands.documents
            || commands.share
            || commands.show_file
            || commands.open_url
            || commands.flash
            || commands.player
            || commands.key_surface
            || owner.element_scroll
            || scheme;

        let needs = needs! { need, host;
            appearance => "apple/swift/Style.swift with APPEARANCE",
            heading => "apple/swift/Heading.swift with HEADING",
            text_styles => "apple/swift/TextStyle.swift with TEXT_STYLES",
            typography => "apple/swift/Typography.swift with TYPOGRAPHY",
            button => "apple/swift/Button.swift with BUTTON",
            field => "apple/swift/Field.swift with FIELD",
            padded_fields => "apple/swift/InsetTextField.swift",
            spaced_fields => "apple/swift/FieldSpacing.swift",
            field_input => "FIELD_INPUT",
            field_keys => "apple/keyboard/FieldKeys.swift with FIELD_KEYS",
            textarea => "apple/swift/TextArea.swift",
            growing_textarea => "apple/swift/GrowingTextArea.swift",
            native_hints => "NATIVE_HINTS in Swift and C",
            images => "apple/swift/ImageHost.swift with IMAGES in Swift and C",
            material => "apple/glass/GlassHost.swift",
            box_shadow => "apple/shadow/BoxShadowHost.swift",
            transform => "apple/transform/TransformHost.swift",
            hover => "apple/hover/Hover.swift with HOVER",
            visual_effects => "apple/swift/NativeAppearance.swift with VISUAL_STYLE",
            test_identifiers => "apple/accessibility/TestIdentifiers.swift with TEST_IDENTIFIERS",
            scene_content => "the SceneContent view of apple/swift/App.swift",
            accessibility => "apple/accessibility/Accessibility.swift with ACCESSIBILITY",
            row_recycle => "apple/swift/RowRecycle.swift with REPORTS",
            scroll => "SCROLL",
            scroll_touch => "apple/swift/ScrollTouch.swift",
            viewport => "apple/swift/Viewport.swift with VIEWPORT",
            fold_env => "apple/fold/FoldHost.swift",
            clock => "apple/swift/Wake.swift with CLOCK",
            alerts => "apple/swift/Dialogs.swift with ALERTS",
            apple_backdrop => "--cfg exact_apple_backdrop to the build of your session archive",
            gestures => "apple/swift/GestureBridge.swift",
            gesture_commits => "the commit dispatcher of the gesture bridge",
            layout_pan(need.layout_pan.is_some(), host.layout_pan.is_some()) => "apple/transform/LayoutPan.swift",
            command_drain(drains, self.command_drain) => "apple/swift/FieldCommands.swift",
            reports(need.row_recycle, self.links.reports) => "apple/swift/Reports.swift with REPORTS",
            navigation(router, self.links.navigation) => "your own navigation host",
        };
        let commands = Commands {
            reveal: owner.element_scroll,
            scheme,
            ..commands
        };
        Ok((needs, commands, flags))
    }

    /// Generate the C and Swift sides of the same session.
    ///
    /// # Errors
    ///
    /// Refuses a plan that needs a capability of this builder that the host does not
    /// declare, and a presenter declared without its companions. The message names each
    /// method to call and what to link with it.
    pub fn emit(mut self, plan: &Plan) -> Result<Bindings> {
        self.hooks.select_event_fields(plan, false);
        self.hooks.box_transforms = exact_core_link::plan_uses_box_lists(plan);
        self.hooks.box_tilts = exact_core_link::plan_uses_box_tilts(plan);
        self.hooks.list_transitions =
            self.hooks.box_transforms && exact_core_plan::presentation::uses_list_transition(plan);
        let mut sources = Vec::new();
        let editor = selection::editor_lines(plan);
        let typography =
            editor || selection::inline_paragraphs(plan) || selection::typography(plan);
        (self.hooks.inline_controls, self.hooks.text_controls) =
            swift_link::text_companions(&mut sources, typography, plan, None);
        self.hooks.hrefs = selection::hrefs(plan);
        sources.swift(self.hooks.hrefs, "controls/LinkFeedbackControl");
        sources.swift(self.hooks.hrefs, "swift/Href");
        sources.swift(
            self.hooks.hrefs && !self.hooks.button && !self.hooks.field,
            "swift/Control",
        );
        let (needs, commands, flags) = self.needs(plan, typography)?;
        let missing: Vec<_> = needs
            .into_iter()
            .filter(|need| need.needed && !need.declared)
            .map(|need| format!("Declare {}() and add {}.", need.method, need.link))
            .collect();
        if !missing.is_empty() {
            return Err(Failure::check(missing.join("\n")));
        }

        let hooks = &mut self.hooks;
        hooks.backdrop_colour =
            hooks.apple_backdrop && exact_core_plan::backdrops::names_colour(plan, "ios");
        hooks.platform_paint = exact_core_plan::uses_platform_paint(plan, "ios");
        hooks.background_layers = selection::background_layers(plan);
        swift_hooks::window_hooks::attach_gradients(hooks, plan, false, &mut sources);
        hooks.layout_pan = swift_hooks::layout_pan(plan).or(hooks.layout_pan);
        hooks.tap_positions = plan.uses_tap_positions();
        // An embedded host can receive its first swipe after the seed plan.
        hooks.gesture_cues = hooks.gestures;
        hooks.changes_swipes = hooks.gestures;
        hooks.percent_knees = exact_core_plan::presentation::percent_knees(plan);
        hooks.destructive_button = exact_core_link::plan_uses_destructive_button(plan);
        hooks.field_length = selection::field_length(plan);
        hooks.vertical_input = exact_core_link::plan_uses_vertical_input(plan);
        hooks.list_rotors = exact_core_plan::list_rotors(plan);
        hooks.combobox = selection::combobox(plan);
        hooks.glass_unions = exact_core_plan::glass_unions(plan);
        hooks.window_rotors = exact_core_plan::window_rotors(plan);
        hooks.keyboard_context = selection::keyboard_context(plan);
        hooks.select_typing(plan, false);
        hooks.middle_ellipsis = selection::middle_ellipsis(plan);
        hooks.line_room = selection::line_room(plan);
        hooks.font_leading = exact_core_plan::font_leading(plan);
        hooks.numerals = selection::numerals(plan);
        hooks.face_options = selection::face_options(plan);
        hooks.scroll_zoom = exact_core_plan::max_zoom(plan);
        hooks.image_fade = exact_core_plan::image_fade(plan);
        let scroll_clip = exact_core_plan::scroll_clip_margin(plan);
        hooks.inset_clip = exact_core_plan::inset::inset_clip(plan);
        hooks.select_system_actions(plan, false);
        hooks.text_size_limit = exact_core_plan::text_size_limit(plan);
        hooks.text_line_ink = exact_core_plan::decoration_ink(plan);
        hooks.underline_offset = super::text_language::underline_offset(plan);
        hooks.symbol_variants = selection::symbol_variants(plan);
        // A later plan can move a sibling image onto a button in an embedded host.
        hooks.button_symbols = hooks.images && hooks.button;
        hooks.symbol_value = hooks.images && selection::symbol_value(plan);
        hooks.symbol_modes = hooks.images && selection::symbol_modes(plan);
        hooks.symbol_paint |= hooks.symbol_modes;
        hooks.symbol_scale = hooks.images && selection::symbol_scale(plan);
        hooks.symbol_replace = hooks.images && selection::symbol_replace(plan);
        hooks.owner.insets.opening_display = selection::screen_turn(plan);
        sources.swift(
            hooks.owner.insets.opening_display,
            "screen-turn/ScreenOrientation",
        );
        hooks.owner.scroll_geometry = selection::geometry_scroll(plan);
        hooks.owner.scroll_phase = exact_core_plan::geometry_scroll_phase(plan);
        hooks.owner.status_bar_ports = swift_hooks::multiple_ports(plan);
        hooks.owner.sibling_scrolls = swift_hooks::sibling_scrolls(plan);
        hooks.scrolls_left = exact_core_plan::lists::scrolls_left(plan);
        hooks.key_releases = hooks.field_keys && selection::listens(plan, Keyup);
        let carrier = CapturedInputs::CLOCK_SHOWN;
        hooks.captured_shown = carrier.shown;
        hooks.captured_clock = hooks.clock;
        hooks.frame_timers = selection::frame_timers(plan);
        hooks.popover_toggle = selection::popover_toggles(plan).0;
        hooks.popover_rect = selection::popover_rect(plan);
        hooks.popover_side = hooks.popover_rect;
        hooks.popover_range = exact_core_plan::native_tables::popover_range(plan);
        if exact_core_plan::uses_text_selection(plan) {
            hooks.selection_actions = selection::selection_actions(plan);
            sources.swift(hooks.selection_actions, "scene/ActionButtons");
            swift_hooks::window_hooks::attach_text_selection(hooks, plan, false, &mut sources);
        }
        if editor {
            // A fixed text area uses the growing editor's line layout. The host
            // may already supply that presenter for another plan.
            sources.swift(!hooks.growing_textarea, "swift/GrowingTextArea");
            hooks.growing_textarea = true;
            hooks.resize_textarea = exact_core_link::plan_uses_growing_textarea(plan);
        }
        hooks.font_lines = exact_core_link::plan_uses_custom_fonts(plan);
        sources.swift(hooks.font_lines, "fonts/NormalBox");
        sources.swift(hooks.font_lines, "fonts/NormalLine");
        hooks.select_line_layout(&mut sources, editor);
        super::system_colours::attach_colours(hooks, plan, false, false, &mut sources);
        let mut selected = Selected::default();
        let vectors = selected
            .vector_data(plan, false, false)
            .map_err(Failure::check)?;
        hooks.vectors = vectors.is_some();
        if commands.show_file || commands.share_files {
            sources.push(crate::root().join("apple/image-pipeline/ExactAppFiles.swift"));
        }
        let number = hooks.field && selection::number_field(plan);
        let hint_size = hooks.field && exact_core_plan::native_tables::hint_size(plan);
        let hint_choices = hooks.field && exact_core_plan::native_tables::hint_choices(plan);
        let editor_find = hooks.textarea && exact_core_plan::native_tables::editor_find(plan);
        let open_editor_find = editor_find && exact_core_plan::opens_find(plan);
        let language = exact_core_plan::text_language(plan);
        let input_record = selection::marked_input(plan);
        let mut bindings = Bindings {
            vectors,
            header: String::new(),
            swift: String::from("import UIKit\n"),
            required_sources: sources,
            required_flags: swift_defines(swift_link::host_defines(hooks, &flags))
                .chain(swift_defines([
                    (hooks.field && flags.field_change, "FIELD_CHANGE"),
                    (true, "CAPTURED_SESSION"),
                    (hooks.captured_clock, "CAPTURED_CLOCK"),
                    (hooks.captured_shown, "CAPTURED_SHOWN"),
                ]))
                .collect(),
            required_cfgs: [
                (
                    exact_core_plan::lists::uses_tile_reorder(plan),
                    "exact_tile_reorder",
                ),
                (hooks.owner.insets.opening_display, "exact_screen_turn"),
                (
                    hooks.paragraph_selection || input_record,
                    "exact_selection_events",
                ),
                (
                    input_record || selection::composition(plan),
                    "exact_composition",
                ),
                (commands.share_results, "exact_share_results"),
                (commands.show_file, "exact_show_file"),
                (commands.url_results, "exact_url_results"),
                (commands.share_html, "exact_share_html"),
                (commands.share_files, "exact_share_files"),
                (hooks.destructive_button, "exact_destructive_button"),
                (hooks.apple_backdrop, "exact_apple_backdrop"),
                (hooks.backdrop_colour, "exact_backdrop_colour"),
                (hooks.platform_paint, "exact_platform_paint"),
                (hooks.background_layers, "exact_background_layers"),
                (hooks.box_transforms, "exact_box_transforms"),
                (hooks.list_transitions, "exact_list_transitions"),
                (hooks.popover_side, "exact_popover_side"),
                (hooks.popover_rect, "exact_popover_rect"),
                (scroll_clip, "exact_scroll_clip"),
                (exact_core_plan::hover_looks(plan), "exact_hover_look"),
                (super::hover_look::pointer(plan), "exact_hover_pointer"),
                (selection::focus_look(plan), "exact_focus_look"),
                (hooks.scroll_zoom, "exact_scroll_zoom"),
                (hooks.image_fade, "exact_image_fade"),
                (hooks.inset_clip, "exact_inset_clip"),
                (hooks.accessibility_actions, "exact_accessibility_actions"),
                (selection::access_disabled(plan), "exact_access_disabled"),
                (hooks.text_size_limit, "exact_text_size_limit"),
                (selection::grouped_labels(plan), "exact_grouped_labels"),
                (language, "exact_text_language"),
                (selection::markdown_labels(plan), "exact_apple_markdown"),
                (exact_core_plan::atom_faces(plan), "exact_inline_atoms"),
                (exact_core_plan::atom_press(plan), "exact_atom_press"),
                (hooks.text_line_ink, "exact_text_line_ink"),
                (hooks.vertical_input, "exact_vertical_input"),
                (hooks.list_rotors, "exact_list_rotors"),
                (hooks.combobox, "exact_mac_combobox"),
                (hooks.glass_unions, "exact_glass_unions"),
                (hooks.window_rotors, "exact_window_rotors"),
                (hooks.keyboard_context, "exact_keyboard_context"),
                (hooks.focus_pairs, "exact_focus_pairs"),
                (hooks.control_focus, "exact_control_focus"),
                (hooks.field_keys, "exact_key_routes"),
                (hooks.control_events, "exact_control_events"),
                (hooks.choice_keys, "exact_choice_keys"),
                (number, "exact_number_field"),
                (editor_find, "exact_editor_find"),
                (hint_size, "exact_apple_hint_size"),
                (hint_choices, "exact_apple_hint_choices"),
                (open_editor_find, "exact_document_commands"),
                (exact_core_plan::pinches(plan), "exact_pinch"),
                (
                    exact_core_plan::presentation::conditional_pan(plan),
                    "exact_layout_pan",
                ),
            ]
            .into_iter()
            .filter_map(|(selected, cfg)| selected.then_some(cfg))
            .collect(),
            gesture_header: link_or(hooks.gestures, GESTURE_BRIDGE_C_HEADER, ""),
        };
        for (selected, flag) in [
            (hooks.vectors, SWIFT_VECTORS),
            (hooks.images, SWIFT_IMAGES),
            (hooks.native_hints, SWIFT_NATIVE_HINTS),
            (
                hooks.background_layers,
                &["-Xcc", "-DEXACT_BACKGROUND_LAYERS"],
            ),
            (flags.scene_admission, SWIFT_SCENE_ADMISSION),
            (hooks.apple_backdrop, SWIFT_APPLE_BACKDROP),
            (hooks.box_transforms, &["-Xcc", "-DEXACT_BOX_TRANSFORMS"]),
            (
                hooks.list_transitions,
                &["-Xcc", "-DEXACT_LIST_TRANSITIONS"],
            ),
            (hooks.popover_side, &["-Xcc", "-DEXACT_POPOVER_SIDE"]),
        ] {
            if selected {
                bindings.required_flags.extend(strings(flag));
            }
        }
        let header = &mut bindings.header;
        let swift = &mut bindings.swift;
        let files = &mut bindings.required_sources;
        let vertical = selection::vertical_text(plan);
        if hooks.box_transforms {
            files.group("transform", &["BoxList", "ListHit"]);
            files.swift(hooks.box_tilts, "tilt/BoxTilt");
            files.swift(hooks.list_transitions, "transform/ListTransition");
        }
        let display_corner = exact_core_plan::uses_display_corner(plan);
        files.swift(display_corner, "display-corner/DisplayCorner");
        files.swift(
            hooks.viewport && selection::window_corners(plan),
            "display-corner/WindowCorners",
        );
        if hooks.vectors {
            selected.select_vector_features(plan);
            files.swift(true, "vectors/Host");
            files.swift(hooks.vector_motion, "vectors/Timing");
            files.swift(hooks.vector_motion, "transform/TransitionTiming");
            bindings
                .required_flags
                .extend(swift_defines(super::vectors::reader(
                    &selected.config.uikit,
                    hooks,
                    false,
                    files,
                    swift,
                )));
        }
        files.swift(self.host_visits, "embedding/HostVisits");
        files.swift(self.title_sizing, "embedding/TitleSurface");
        files.swift(self.title_sizing, "embedding/TitleFit");
        files.swift(self.title_sizing || vertical, "swift/FittingWidth");
        files.swift(self.scene_sizing, "embedding/SceneSurface");
        hooks.layout_sources(hooks.field, files);
        files.swift(hooks.background_layers, "gradient/BackgroundLayers");
        files.swift(hooks.button, "glass/ButtonConfiguration");
        files.swift(
            hooks.button && exact_core_plan::shrinking_titles(plan),
            "glass/ButtonFit",
        );
        let prominent_glass = hooks.button && exact_core_link::plan_uses_prominent_glass(plan);
        files.swift(prominent_glass, "glass/ButtonInk");
        files.swift(hooks.button, "swift/BoxlessControl");
        files.applier_sources(hooks, false);
        files.swift(hooks.alerts, "swift/AlertUpdate");
        hooks.link_popover_sources(files);
        files.swift(selection::modal_panels(plan), "controls/ModalPanels");
        files.swift(selection::rounded_clips(plan), "clip/RoundedClip");
        files.swift(hooks.inset_clip, "clip/InsetClip");
        files.swift(hooks.inset_clip && hooks.button, "clip/ButtonClip");
        files.swift(
            hooks.text_size_limit || hooks.font_leading || selection::grouped_labels(plan),
            "text-size/TextSizeCategory",
        );
        files.swift(hooks.text_size_limit, "text-size/TextSizeLimit");
        super::text_language::link_ink(hooks, files);
        files.swift(hooks.key_releases, "keyboard/KeyRelease");
        if let Some(pan) = hooks.layout_pan {
            pan.companions(files);
        }
        hooks.gesture_companions(plan, false, files);
        files.element_actions();
        files.swift(hooks.list_rotors, "accessibility/ListRotors");
        files.swift(hooks.combobox, "accessibility/Combobox");
        files.swift(hooks.glass_unions, "glass/GlassUnions");
        files.swift(hooks.window_rotors, "accessibility/RotorWindow");
        files.swift(hooks.window_rotors, "accessibility/WindowRotors");
        // A later plan can restrict scrolling above a nested scroll view.
        let scroll = flags.back_guards || (hooks.transform && hooks.scroll);
        hooks.scroll_policy(plan, scroll, files, swift);
        self.links.native = hooks.native_hints;
        carrier.emit(header, swift, self.links);
        if self.scene_sizing {
            let fonts = format!("{}fonts_changed", carrier.prefix());
            *header += &format!("bool {fonts}(void *);\n");
            *swift += &format!("let exact_session_fonts_changed = {fonts}\n");
            let measure = format!("{}measure", carrier.prefix());
            *header += &format!("float {measure}(void *, float);\n");
            *swift += &format!("let exact_session_measure = {measure}\n");
        }
        if hooks.image_fade {
            super::images::emit_image_fade(false, header, swift);
        }
        if hooks.scroll_zoom {
            super::scroll_zoom::emit_ios(plan, false, false, header, swift);
            files.swift(true, "scroll/ScrollZoom");
        }
        if hooks.hover {
            super::hover_look::link_records(plan, false, files);
            if super::hover_look::pointer(plan) && plan.names_character() {
                files.swift(true, "selection/CharacterRange");
                super::swift_link::link_label_layout(files);
            }
        }
        super::hover_look::emit_uikit(
            exact_core_plan::hover_looks(plan),
            selection::focus_look(plan),
            false,
            hooks,
            files,
            header,
            swift,
        );
        if scroll_clip {
            super::scroll_clip::emit(false, header, swift);
            files.swift(true, "clip/ScrollPaint");
        }
        if selection::spoken_ranges(plan) {
            files.group("", &["accessibility/SpokenText", "scene/SceneSpeech"]);
        }
        if language {
            super::text_language::emit(false, header, swift);
        }
        super::text_size_limit::emit(hooks, false, header, swift);

        let submit = selection::field_submit(plan);
        let separator = selection::separator_keys(plan);
        files.swift(separator, "accessibility/Separator");
        let key_surface = selection::key_box(plan);
        files.swift(key_surface, "keyboard/KeySurface");
        files.focus(key_surface);
        hooks.link_control_focus(files, header, swift);
        if separator {
            *swift += selection::separator_base(key_surface);
        }
        let disclosures = selection::disclosures(plan);
        files.disclosure(disclosures, hooks.field || key_surface);
        files.swift(
            disclosures && exact_core_plan::presentation::has_section_disclosures(plan),
            "panes/SectionDisclosure",
        );
        let keys = selection::window_keys(plan) || separator;
        let receiver = hooks.gesture_commits || hooks.layout_pan.is_some();
        let receivers = [
            flags.field_policy,
            submit,
            keys,
            selection::listens(plan, Hover),
            receiver,
        ];
        let elapsed = !hooks.clock && exact_engine_origin::reads_elapsed_clock(plan);
        captured_inputs::emit_session_installers(
            header,
            swift,
            carrier.prefix(),
            false,
            receivers,
            elapsed.then_some("session"),
        );
        if hooks.test_identifiers {
            carrier.emit_identifiers(header, swift, false);
        }
        *swift += &swift_hooks::create_app_session(
            "exact_clock_shown_create_styled_inputs_dialogs",
            swift_hooks::measurement(true).1,
            false,
        );
        hooks.select_paste(plan, false, files);
        hooks.emit_field_strings(false, header, swift);
        hooks.emit(swift);
        let commands = Commands {
            field_drain: hooks.field,
            // The declared drain links even before the plan has a command.
            player: self.command_drain,
            ..commands
        };
        let answers = commands.reveal_results
            || commands.selection_results
            || commands.text_ranges
            || commands.share_results
            || commands.url_results;
        sharing::emit(Some(carrier), commands, files, header, swift);
        let composition =
            hooks.field && captured_inputs::add_composition_sources(files, plan, false);
        let native = hooks.hrefs
            || exact_core_plan::atom_press(plan)
            || hooks.press_detail
            || hooks.control_events
            || hooks.paragraph_selection
            || receiver
            || keys
            || hooks.hover
            || hooks.alerts
            || composition
            || answers
            || hooks.paste;
        captured_inputs::add_event_sources(files, plan, hooks.field, hooks.control_events, native);
        hooks.link_focus_pairs(files, key_surface);
        if hooks.field {
            files.swift(hooks.field_length, "controls/FieldLength");
            files.swift(editor_find, "keyboard/TextAreaFind");
            files.swift(hint_size, "controls/HintSize");
            files.swift(hint_choices, "controls/HintChoices");
            if open_editor_find {
                files.focus(true);
                files.swift(true, "keyboard/OpenEditorFind");
            }
            let refuses = hooks.field_length || selection::field_refuses(plan);
            files.swift(refuses, "controls/FieldPaste");
            files.swift(refuses, "controls/FieldLimit");
            files.swift(selection::field_graphemes(plan), "controls/FieldGraphemes");
            let fields = FieldEntries {
                selected: Some(carrier),
                submit,
                next: selection::next_on_pad(plan),
                number,
                completion: selection::field_completion(plan),
                commands: self.command_drain,
                autofocus: selection::autofocus(plan),
                secure: selection::secure_field_text(plan),
                shown: carrier.shown,
                ..Default::default()
            };
            captured_inputs::emit_field_entries(files, header, swift, fields);
        }
        hooks.select_menus(swift, files, false, false, false);
        haptics::Patterns::default().link(None, hooks.gestures, header, swift, files);

        if hooks.scroll_zoom || display_corner || hooks.glass_unions {
            let moments = super::moments::for_sources(files, swift)?;
            *swift += &moments;
        }
        // The file starts with UIKit. Presenters also import it when built alone.
        *swift = swift.replace("\nimport UIKit\n", "\n");
        Ok(bindings)
    }
}

#[cfg(test)]
#[path = "native_session_tests.rs"]
mod tests;
