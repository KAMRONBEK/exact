//! Select and build the plain Android host for a Windows development APK.
use crate::build::{cargo, io};
use crate::hybrid_verify::HYBRID_ACTIVITY;
use crate::sdk::{self, run, Sdk, RUST_TARGET};
use crate::Result;
use exact_core_link as link;
use exact_core_plan::{vocab::PropId, BindingKey};
use exact_plan::Plan;
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) const KOTLIN: &str = "android/hybrid/app/src/main/java/exact/android";

#[derive(Default)]
pub(crate) struct Features {
    // A staged host already contains its selected Kotlin sources.
    development: bool,
    localized: bool,
    stub_inputs: bool,
    field_length: bool,
    field_decorations: bool,
    field_commands: bool,
    markdown_field: bool,
    field_scheme: bool,
    field_sizing: bool,
    vertical_input: bool,
    hint_size: bool,
    caret: bool,
    disclosures: bool,
    keyboard: bool,
    keyboard_dismissal: bool,
    scroll_drags: bool,
    swipe_rows: bool,
    tile_reorder: bool,
    snap_changes: bool,
    pinch: bool,
    pointer_events: bool,
    pointer_facts: bool,
    event_facts: bool,
    key_routes: bool,
    focus_groups: bool,
    choice_keys: bool,
    focus_stops: bool,
    key_shortcuts: bool,
    tap_positions: bool,
    images: bool,
    image_sizes: bool,
    image_data: bool,
    paragraphs: bool,
    inline_controls: bool,
    link_role: bool,
    progress: bool,
    dials: bool,
    decoration: bool,
    language: bool,
    overflow: bool,
    scroll_clip: bool,
    line_ink: bool,
    scroll_snap: bool,
    pull_refresh: bool,
    scroll_zoom: bool,
    image_fade: bool,
    source_pictures: bool,
    picture_cache: Option<String>,
    rounded_clips: bool,
    gradients: bool,
    atoms: bool,
    markdown: bool,
    line_room: bool,
    atom_press: bool,
    backdrop_blur: bool,
    material_backdrop: bool,
    child_order: bool,
    select: bool,
    option_groups: bool,
    option_lines: bool,
    toggles: bool,
    two_states: bool,
    slider: bool,
    own_spinbutton: bool,
    text_groups: bool,
    text_selection: bool,
    selection_events: bool,
    context: bool,
    border_patterns: bool,
    box_shadows: bool,
    status_bar: bool,
    image_blur: bool,
    hit_slop: bool,
    hit_test: bool,
    box_lists: bool,
    transforms: bool,
    clock: bool,
    keyframes: bool,
    animation_start: bool,
    exits: bool,
    press: bool,
    hover: bool,
    interest: bool,
    invokers: bool,
    access_actions: bool,
    access_sets: bool,
    button_value: bool,
    descriptions: bool,
    tier2: bool,
    colours: bool,
    viewport_scheme: bool,
    set_scheme: bool,
    material: Option<String>,
    /// How the app's sounds share the speaker. None in an app without a sound.
    sound_session: Option<String>,
    /// The rows of `event_streams`, which the engine takes from the APK.
    pub(crate) streams: String,
    pub link_flags: Vec<&'static str>,
}

fn kotlin_files(src: &Path) -> Result<Vec<PathBuf>> {
    let mut sources = Vec::new();
    for entry in io(fs::read_dir(src), "list Kotlin sources")? {
        let file = io(entry, "read Kotlin source")?.path();
        if file.extension().is_some_and(|ext| ext == "kt") && file.is_file() {
            sources.push(file);
        }
    }
    Ok(sources)
}

impl Features {
    pub(crate) fn for_plan(plan: &Plan) -> Self {
        let atoms = exact_core_plan::atom_faces(plan);
        let markdown = atoms || exact_core_plan::shows_markdown(plan);
        // An icon can be a picture that only the running app names.
        let images = atoms || plan.has_pictures() || link::plan_uses_images(plan);
        let image_sizes = exact_core_plan::native_tables::uses_image_sizes(plan);
        let tier2 = link::plan_needs_tier2_text(plan);
        let colours = link::plan_uses_android_palette(plan);
        let material = link::material_sp(plan);
        let decoration = link::plan_uses_text_decoration(plan);
        let language = exact_core_plan::text_language(plan);
        let scroll_clip = exact_core_plan::scroll_clip_margin(plan);
        let line_ink = exact_core_plan::decoration_ink(plan);
        let hover = exact_core_plan::hover_looks(plan);
        let typography =
            tier2 || images || material.is_some() || link::plan_uses_android_typography(plan);
        let keyboard = crate::uses_ime(plan);
        let scheme = link::plan_uses_color_scheme(plan);
        let caret = link::binds_style(plan, &[exact_core_plan::vocab::StyleId::CaretColor]);
        let admission =
            caret || scheme || link::plan_uses_accent_color(plan) || link::plan_uses_head(plan);
        let event_facts = plan.reads_event_facts();
        let pointer_facts = link::android_pointer_facts(plan);
        let mut flags = vec!["--cfg=exact_android_canvas", "--cfg=exact_native"];
        flags.extend(
            plan.reads_mouse_record()
                .then_some("--cfg=exact_press_detail"),
        );
        flags.extend(pointer_facts.then_some("--cfg=exact_android_pointer_facts"));
        flags.extend((event_facts || pointer_facts).then_some("--cfg=exact_event_facts"));
        flags.extend(exact_core_plan::lists::uses_marks(plan).then_some("--cfg=exact_list_marks"));
        flags.extend(link::plan_uses_resize(plan).then_some("--cfg=exact_geometry_observers"));
        flags.extend(link::plan_uses_set_range_text(plan).then_some("--cfg=exact_set_range_text"));
        let swipe_rows = exact_core_plan::swipes::has_delete_rows(plan);
        flags.extend(swipe_rows.then_some("--cfg=exact_swipe_rows"));
        let swipe_toggles = exact_core_plan::presentation::has_swipe_toggles(plan);
        flags.extend(swipe_toggles.then_some("--cfg=exact_swipe_toggles"));
        flags.extend(
            exact_core_plan::calls_command(plan, exact_plan::FORGET)
                .then_some("--cfg=exact_forget"),
        );
        let restores = plan.has_restoration_state();
        flags.extend(restores.then_some("--cfg=exact_restoration_state"));
        let localized = plan.locale.is_some();
        if localized {
            flags.extend(["--cfg=exact_localized", "--cfg=exact_wall_clock"]);
        }
        flags.extend((!colours).then_some("--cfg=exact_no_scene_colours"));
        flags.extend(typography.then_some("--cfg=exact_typography"));
        flags.extend(decoration.then_some("--cfg=exact_text_decoration"));
        flags.extend(language.then_some("--cfg=exact_text_language"));
        flags.extend(scroll_clip.then_some("--cfg=exact_scroll_clip"));
        flags.extend(line_ink.then_some("--cfg=exact_text_line_ink"));
        flags.extend(hover.then_some("--cfg=exact_hover_look"));
        flags.extend(tier2.then_some("--cfg=exact_tier2_text"));
        flags.extend(images.then_some("--cfg=exact_canvas_images"));
        flags.extend(image_sizes.then_some("--cfg=exact_android_image_sizes"));
        flags.extend(admission.then_some("--cfg=exact_scene_admission"));
        flags.extend(caret.then_some("--cfg=exact_caret_color"));
        let text_groups = exact_core_plan::uses_selection_group(plan, false);
        flags.extend(text_groups.then_some("--cfg=exact_android_groups"));
        let text_selection = exact_core_plan::uses_text_selection(plan);
        flags.extend(text_selection.then_some("--cfg=exact_android_selection"));
        let selection_events = exact_core_plan::selection_events(plan);
        flags.extend(selection_events.then_some("--cfg=exact_selection_events"));
        let context = link::plan_uses_context_menus(plan);
        flags.extend(context.then_some("--cfg=exact_context_events"));
        let sizing_titles = exact_core_plan::sizing_titles(plan);
        flags.extend(sizing_titles.then_some("--cfg=exact_sizing_titles"));
        flags.extend(link::canvas_visibility(plan).then_some("--cfg=exact_canvas_visibility"));
        let keyframes = link::plan_uses_entry_keyframes(plan);
        flags.extend(keyframes.then_some("--cfg=exact_android_keyframes"));
        let animation_start = link::plan_uses_animation_start(plan);
        flags.extend(animation_start.then_some("--cfg=exact_android_animation_start"));
        let drags = link::plan_uses_drag_timelines(plan);
        flags.extend(drags.then_some("--cfg=exact_android_drag_timelines"));
        let box_lists = link::plan_uses_box_lists(plan);
        flags.extend(box_lists.then_some("--cfg=exact_box_transforms"));
        if box_lists && exact_core_plan::presentation::uses_list_transition(plan) {
            flags.push("--cfg=exact_list_transitions");
        }
        let transforms = link::plan_uses_android_transforms(plan);
        flags.extend(transforms.then_some("--cfg=exact_transforms"));
        // A sound has a time on the session's clock.
        let clock = !exact_core_plan::never_wakes(plan) || exact_core_plan::sounds_required(plan);
        flags.extend(clock.then_some("--cfg=exact_clock"));
        let layers = link::plan_uses_background_layers(plan);
        flags.extend(layers.then_some("--cfg=exact_background_layers"));
        let exits = link::plan_uses_exits(plan);
        flags.extend(exits.then_some("--cfg=exact_exit_motion"));
        let live_options = exact_core_plan::select_mounts(plan).next().is_some();
        flags.extend(live_options.then_some("--cfg=exact_live_options"));
        let keyboard_dismissal = exact_core_plan::keyboard_dismissal(plan);
        flags.extend(keyboard_dismissal.then_some("--cfg=exact_keyboard_dismissal"));
        let scroll_drags = exact_core_plan::scroll_drags(plan);
        flags.extend(scroll_drags.then_some("--cfg=exact_scroll_drags"));
        let tile_reorder = exact_core_plan::lists::uses_tile_reorder(plan);
        flags.extend(tile_reorder.then_some("--cfg=exact_tile_reorder"));
        let snap_changes = exact_core_plan::snap_changes(plan);
        flags.extend(snap_changes.then_some("--cfg=exact_snap_changes"));
        let pinch = exact_core_plan::pinches(plan);
        flags.extend(pinch.then_some("--cfg=exact_pinch"));
        let pointer_events = link::android_pointer_events(plan);
        flags.extend(pointer_events.then_some("--cfg=exact_pointer_events"));
        let focus_groups = link::plan_uses_focus_groups(plan);
        flags.extend(focus_groups.then_some("--cfg=exact_focus_groups"));
        let choice_keys = link::plan_uses_choice_keys(plan);
        flags.extend(choice_keys.then_some("--cfg=exact_choice_keys"));
        let key_routes = link::android_key_routes(plan);
        flags.extend(key_routes.then_some("--cfg=exact_key_routes"));
        let field_sizing = link::plan_uses_growing_textarea(plan);
        flags.extend(field_sizing.then_some("--cfg=exact_field_sizing"));
        let vertical_input = link::plan_uses_vertical_input(plan);
        flags.extend(vertical_input.then_some("--cfg=exact_vertical_input"));
        Self {
            development: true,
            localized,
            stub_inputs: !crate::uses_single_line_inputs(plan),
            field_length: exact_core_plan::native_tables::uses_field_length(plan),
            field_decorations: exact_core_plan::field_decorations(plan),
            field_commands: link::plan_uses_field_commands(plan),
            markdown_field: link::plan_uses_markdown_field(plan),
            keyboard,
            keyboard_dismissal,
            scroll_drags,
            swipe_rows,
            tile_reorder,
            snap_changes,
            pinch,
            pointer_events,
            pointer_facts,
            event_facts,
            focus_groups,
            choice_keys,
            key_routes,
            focus_stops: exact_core_plan::has_focus_stops(plan),
            key_shortcuts: exact_core_plan::key_shortcuts(plan),
            field_scheme: scheme && keyboard,
            field_sizing,
            vertical_input,
            hint_size: exact_core_plan::native_tables::android_hint_paint(plan),
            caret,
            disclosures: exact_core_plan::disclosures(plan),
            tap_positions: plan.uses_tap_positions()
                || plan.reads_mouse_record()
                || context
                || pointer_events
                || pinch,
            images,
            image_sizes,
            image_data: images && contract::uses_image_data(plan),
            tier2,
            gradients: link::plan_uses_gradient(plan),
            atoms,
            markdown,
            line_room: exact_core_plan::line_room(plan),
            atom_press: exact_core_plan::atom_press(plan),
            backdrop_blur: link::plan_uses_progressive_blur(plan),
            material_backdrop: crate::needs_material_backdrop(plan),
            overflow: link::plan_uses_android_overflow(plan),
            scroll_clip,
            line_ink,
            scroll_snap: exact_core_plan::native_tables::uses_scroll_snap(plan),
            pull_refresh: link::plan_uses_refresh(plan),
            scroll_zoom: exact_core_plan::max_zoom(plan),
            image_fade: exact_core_plan::image_fade(plan),
            source_pictures: plan.has_pictures(),
            picture_cache: None,
            rounded_clips: link::plan_uses_android_rounded_clips(plan),
            child_order: crate::needs_child_order(plan),
            select: link::plan_uses_select(plan),
            option_groups: exact_core_plan::option_groups(plan).next().is_some(),
            option_lines: exact_core_plan::option_lines(plan).next().is_some(),
            toggles: exact_core_plan::needs_toggle(plan),
            two_states: exact_core_plan::two_states(plan),
            slider: exact_core_plan::needs_slider(plan),
            own_spinbutton: exact_core_plan::own_spinbutton(plan),
            text_groups,
            text_selection,
            selection_events,
            context,
            border_patterns: link::plan_uses_border_patterns(plan),
            box_shadows: link::plan_uses_canvas_shadow(plan),
            status_bar: link::plan_uses_status_bar_style(plan),
            image_blur: link::plan_uses_foreground_blur(plan),
            hit_slop: link::plan_uses_hit_slop(plan),
            // This development host always has the gesture controller, which moves boxes.
            hit_test: true,
            box_lists,
            transforms,
            clock,
            keyframes,
            animation_start,
            exits,
            press: link::plan_uses_press_feedback(plan),
            hover,
            interest: exact_core_plan::interest_hints(plan),
            invokers: exact_core_plan::access_actions(plan)
                || exact_core_plan::interest_hints(plan),
            access_actions: exact_core_plan::swipes::android_actions(plan),
            access_sets: exact_core_plan::access_sets(plan),
            button_value: exact_core_plan::button_value(plan),
            descriptions: exact_core_plan::descriptions(plan),
            // The paragraph's measurer takes the language of a plain text too.
            paragraphs: markdown || language || link::plan_uses_paragraphs(plan),
            inline_controls: link::plan_uses_inline_controls(plan),
            link_role: link::plan_uses_link_role(plan),
            progress: link::plan_uses_android_progress(plan),
            dials: plan.has_dials(),
            decoration,
            language,
            colours,
            viewport_scheme: crate::reads_viewport_scheme(plan),
            set_scheme: link::plan_uses_set_scheme(plan),
            material,
            sound_session: None,
            streams: String::new(),
            link_flags: flags,
        }
    }

    /// Adds what the plan and `app.json` select together.
    pub(crate) fn for_app(plan: &Plan, app: &Path) -> Result<Self> {
        let mut features = Self::for_plan(plan);
        features.picture_cache = link::android_picture_cache(plan, &app.join("app.json"))?;
        features.sound_session = link::app_sound_session(plan, &app.join("app.json"))?;
        let sounds = features.sound_session.is_some();
        features.streams = stream_rows(app, plan)?;
        let streams = !features.streams.is_empty();
        for (selected, flag) in [
            (sounds, "--cfg=exact_sounds"),
            (streams, "--cfg=exact_event_streams"),
            (streams, "--cfg=exact_packaged_streams"),
            (features.sockets(), "--cfg=exact_socket_streams"),
        ] {
            features.link_flags.extend(selected.then_some(flag));
        }
        Ok(features)
    }

    fn sockets(&self) -> bool {
        self.streams.lines().any(|row| row.ends_with(" socket"))
    }

    /// The Cargo features of `exact-android` that build.sh takes from the plan too.
    pub(crate) fn cargo_features(&self) -> impl Iterator<Item = &'static str> {
        [
            (self.paragraphs, "inline-text"),
            (self.tier2, "tier2-text"),
            (self.select, "select"),
            (self.toggles, "toggles"),
            (self.border_patterns, "border-patterns"),
            (self.box_shadows, "box-shadows"),
            (self.status_bar, "status-bar"),
            (self.image_blur, "image-blur"),
            (self.hit_slop, "hit-slop"),
            (self.press, "press"),
            (!self.streams.is_empty(), "app-modules"),
        ]
        .into_iter()
        .filter_map(|(selected, name)| selected.then_some(name))
    }

    pub(crate) fn jni_map(&self) -> String {
        let mut map = String::from("{ global: Java_exact_android_Native_*;");
        if self.localized {
            map.push_str(" Java_exact_android_WallClockNative_*;");
        }
        if self.viewport_scheme {
            map.push_str(" Java_exact_android_WindowScheme_setDark;");
        }
        if self.set_scheme {
            map.push_str(" Java_exact_android_SchemeNative_take;");
        }
        if self.focus_groups {
            map.push_str(" Java_exact_android_FocusNative_order;");
        }
        if self.choice_keys {
            map.push_str(" Java_exact_android_ChoiceNative_choose;");
        }
        if self.key_routes {
            map.push_str(" Java_exact_android_KeyNative_send;");
        }
        if self.atoms {
            map.push_str(" Java_exact_android_AtomNative_tokens;");
        }
        if self.markdown_field {
            map.push_str(" Java_exact_android_MarkdownNative_*;");
        }
        if self.colours {
            map.push_str(" Java_exact_android_DynamicPaletteNative_*;");
        }
        if self.image_sizes {
            map.push_str(" Java_exact_android_images_ImageNative_report;");
        }
        if self.link_flags.contains(&"--cfg=exact_list_transitions") {
            map.push_str(" Java_exact_android_ListNative_*;");
        }
        if self.keyframes {
            map.push_str(" Java_exact_android_KeyframesNative_*;");
        }
        if self.exits {
            map.push_str(" Java_exact_android_ExitNative_*;");
        }
        if self.sound_session.is_some() {
            map.push_str(" Java_exact_android_SoundNative_*;");
        }
        if !self.streams.is_empty() {
            map.push_str(" Java_exact_android_StreamNative_*;");
        }
        map.push_str(" local: *; };");
        map
    }

    pub(crate) fn kotlin_sources(&self, src: &Path, dir: &Path) -> Result<Vec<PathBuf>> {
        let mut sources = kotlin_files(src)?;
        if self.link_flags.contains(&"--cfg=exact_press_detail") {
            sources.retain(|p| !p.ends_with("PressDetailStub.kt"));
            sources.push(src.join("press/PressDetail.kt"));
        }
        if self.stub_inputs {
            sources.retain(|p| !p.ends_with("InputEditText.kt"));
            sources.push(src.join("fields/InputEditTextStub.kt"));
        }
        if self.tier2 {
            sources.retain(|p| !p.ends_with("Tier2HostStub.kt"));
            sources.extend(kotlin_files(&src.join("tier2"))?);
        } else if src.join("Tier2HostStub.kt").is_file() {
            sources.retain(|p| !p.ends_with("Tier2Shaper.kt"));
        }
        if self.localized {
            sources.push(src.join("clock/OffsetWakeStub.kt"));
            sources.push(src.join("clock/InstalledVersionStub.kt"));
            sources.push(src.join("clock/PreferredLanguages.kt"));
            // Admission refuses an app that reads the clock or writes a time.
            sources.push(src.join("clock/ChosenHoursStub.kt"));
        }
        for (selected, directory, name) in [
            (self.development, "dump", "ScreenDump"),
            (self.clock, "clock", "DeadlineWake"),
            (self.localized, "clock", "ExactWallClock"),
            (self.overflow, "scroll", "WheelScroll"),
            (self.overflow, "scroll", "SceneOverflow"),
            (self.scroll_clip, "scroll", "ScrollClip"),
            (self.scroll_snap, "scroll", "ScrollSnap"),
            (self.scroll_drags, "scroll", "ScrollDrags"),
            (self.swipe_rows, "scroll", "SwipeRows"),
            (self.tile_reorder, "gestures", "TileReorder"),
            (self.snap_changes, "scroll", "SnapChanges"),
            (self.pinch, "gestures", "Pinches"),
            (self.event_facts, "press", "EventFacts"),
            (self.pointer_facts, "press", "PointerFacts"),
            (self.pointer_events, "press", "PointerInput"),
            (self.pull_refresh, "scroll", "PullRefresh"),
            (self.scroll_zoom, "scroll", "ScrollZoom"),
            (self.rounded_clips, "scroll", "RoundedClips"),
            (self.child_order, "order", "ChildOrder"),
            (self.keyboard, "order", "NodeViews"),
            (self.select, "pickers", "SelectMenu"),
            (self.border_patterns, "paint", "BorderPattern"),
            (self.box_shadows, "paint", "BoxShadow"),
            (self.status_bar, "window", "StatusBar"),
            (self.image_blur, "paint", "ImageBlur"),
            (self.image_fade, "paint", "ImageFade"),
            (self.picture_cache.is_some(), "kept", "PictureCache"),
            (self.source_pictures, "images", "SourcePictures"),
            (self.hit_slop, "geometry", "HitSlop"),
            (self.keyframes, "keyframes", "Keyframes"),
            (self.animation_start, "keyframes", "AnimationStart"),
            (self.exits, "motion", "ExitMotion"),
            (self.exits, "motion", "InView"),
            (self.press, "press", "PressFeedback"),
            (self.hover, "hover", "HoverLook"),
            (self.context, "press", "ContextPress"),
            (self.access_actions, "press", "ElementActions"),
            (self.access_sets, "controls", "AccessSets"),
            (self.button_value, "controls", "ButtonValue"),
            (self.interest, "controls", "Interest"),
            (self.descriptions, "controls", "Description"),
            (self.gradients, "gradients", "ExactGradients"),
            (self.atoms, "atoms", "Atoms"),
            (self.atoms, "atoms", "FieldAtoms"),
            (self.markdown, "atoms", "TextRuns"),
            (self.line_room, "text", "LineRoom"),
            (self.material_backdrop, "glass", "MaterialBackdrop"),
            (self.progress, "controls", "Progress"),
            (self.toggles, "controls", "Toggles"),
            (self.two_states, "controls", "StateWords"),
            (self.slider, "controls", "Slider"),
            (self.own_spinbutton, "controls", "Spinbutton"),
            (self.backdrop_blur, "backdrop", "ExactBackdropBlur"),
            (self.colours, "colours", "ExactDynamicPalette"),
            (self.viewport_scheme, "scheme", "WindowScheme"),
            (self.set_scheme, "scheme", "AppScheme"),
            (self.paragraphs, "paragraph", "Paragraph"),
            (self.inline_controls, "paragraph", "InlineControls"),
            (self.link_role, "links", "LinkRole"),
            (self.images, "images", "AppFiles"),
            (self.images, "images", "AppImages"),
            (self.images, "images", "ImageDiskCache"),
            (self.images, "images", "ImageShrink"),
            (self.images, "images", "ImageStore"),
            (self.image_data, "images", "ImageData"),
            (self.images && self.image_sizes, "images", "ImageSizes"),
            (self.hit_test, "geometry", "VirtualHitTest"),
            (
                self.link_flags.contains(&"--cfg=exact_list_transitions"),
                "transforms",
                "ListTransitions",
            ),
            (self.box_lists, "transforms", "BoxLists"),
            (self.transforms, "transforms", "ExactTransforms"),
            (self.dials, "text", "DialPaints"),
            (self.decoration, "text", "TextDecoration"),
            (self.language, "text", "TextLanguage"),
            (self.line_ink, "text", "TextLineInk"),
            (self.text_groups, "text", "TextGroups"),
            (self.text_selection, "text", "TextSelection"),
            (self.selection_events, "text", "SelectionEvents"),
            (self.text_selection && self.tier2, "text", "ShapedSelection"),
            (self.keyboard, "keyboard", "KeyboardMotion"),
            (self.keyboard_dismissal, "keyboard", "KeyboardDismissal"),
            (self.key_routes, "keyboard", "KeySurface"),
            (self.focus_groups, "keyboard", "FocusGroups"),
            (self.choice_keys, "keyboard", "ChoiceKeys"),
            (self.focus_stops, "keyboard", "FocusStops"),
            (self.key_shortcuts, "keyboard", "Shortcuts"),
            (
                self.key_routes || self.key_shortcuts,
                "keyboard",
                "KeyNames",
            ),
            (self.tap_positions, "gestures", "TapPositions"),
            (self.field_length, "fields", "FieldLength"),
            (self.field_decorations, "fields", "FieldDecorations"),
            (self.field_commands, "fields", "FieldCommands"),
            (
                self.markdown_field || self.link_flags.contains(&"--cfg=exact_set_range_text"),
                "fields",
                "FieldToolbar",
            ),
            (self.markdown_field, "fields", "MarkdownField"),
            (self.field_scheme, "fields", "FieldScheme"),
            (self.field_sizing, "fields", "GrowingField"),
            (self.vertical_input, "fields", "VerticalInput"),
            (self.hint_size, "fields", "HintSize"),
            (self.caret, "fields", "Caret"),
            (self.disclosures, "fields", "Disclosure"),
            (self.sound_session.is_some(), "sounds", "Sounds"),
            (!self.streams.is_empty(), "streams", "EventStreams"),
        ] {
            if selected {
                let stub = format!("{name}Stub.kt");
                sources.retain(|p| !p.ends_with(&stub));
                sources.push(src.join(directory).join(format!("{name}.kt")));
            }
        }
        if let Some(session) = &self.sound_session {
            sources.push(src.join("sounds/SoundOutput.kt"));
            // This builder refuses the media that can play in the background.
            let file = dir.join("SoundSession.kt");
            let fast = session.ends_with("+fast");
            let session = session.trim_end_matches("+fast");
            let body = format!("package exact.android\n\ninternal const val FAST_SOUND = {fast}\ninternal const val SOUND_SESSION = \"{session}\"\ninternal const val BACKGROUND_AUDIO = false\n");
            io(fs::write(&file, body), "stage the Android sound session")?;
            sources.push(file);
        }
        if !self.streams.is_empty() {
            let suffix = if self.sockets() { "" } else { "Stub" };
            sources.push(src.join(format!("streams/SocketStream{suffix}.kt")));
        }
        if self.markdown && !self.atoms {
            sources.retain(|p| !p.ends_with("AtomsStub.kt"));
            sources.push(src.join("atoms/MarkdownLabels.kt"));
        }
        if self.gradients {
            let layers = self.link_flags.contains(&"--cfg=exact_background_layers");
            let suffix = if layers { "" } else { "Stub" };
            sources.push(src.join(format!("gradients/BackgroundLayers{suffix}.kt")));
        }
        if self.select {
            for (selected, name) in [
                (self.option_groups, "OptionGroups"),
                (self.option_lines, "OptionLines"),
            ] {
                let suffix = if selected { "" } else { "Stub" };
                sources.push(src.join("pickers").join(format!("{name}{suffix}.kt")));
            }
        }
        if let Some(samples) = &self.material {
            sources.retain(|p| !p.ends_with("WindowFont.kt"));
            let font = dir.join("WindowFont.kt");
            let template = include_str!("../app/src/material/WindowFont.kt");
            let body = format!("{template}\nprivate val materialSp = intArrayOf({samples})\n");
            io(fs::write(&font, body), "stage Android font samples")?;
            sources.push(font);
        }
        if self.images {
            sources.retain(|p| !p.ends_with("ExactSymbolStub.kt"));
            sources.push(src.join("symbols/ExactSymbolRenderer.kt"));
            if !self.image_data {
                sources.push(src.join("images/stubs/ImageDataStub.kt"));
            }
            let hybrid = contract::root::checkout().join("android/hybrid");
            sources.push(sdk::tool_path(&hybrid.join("compile/ImageResultsStub.kt"))?);
        }
        sources.sort();
        Ok(sources)
    }
}

pub(crate) fn check_host_api<'a>(
    entries: impl Iterator<Item = Result<crate::verify::Entry<'a>>>,
    exports: &str,
    min_sdk: u32,
    from_jars: bool,
) -> Result<()> {
    use crate::hybrid_verify::{dex_entry_index, order_dex, HYBRID_LIB};
    let mut library = None;
    let mut plan = None;
    let mut dex = Vec::new();
    for item in entries {
        let item = item?;
        if item.name == HYBRID_LIB {
            if library.replace(item.data).is_some() {
                return Err(format!("Duplicate {HYBRID_LIB}. Restage the Android host."));
            }
        } else if item.name == crate::hybrid_verify::HYBRID_PLAN {
            plan = Some(Plan::decode(item.data).map_err(|e| format!("Invalid Android plan: {e}"))?);
        } else if let Some(index) = dex_entry_index(item.name) {
            dex.push((index, item.data));
        }
    }
    let lib = library.ok_or("Missing Android library. Restage the host pack.")?;
    check_native_api(lib, crate::verify::elf(lib)?, min_sdk)?;
    order_dex(&mut dex)?;
    let mut classes = std::collections::HashSet::new();
    for &(_, bytes) in &dex {
        crate::game::collect_dex_classes(bytes, &mut classes)?;
    }
    let plan = plan.ok_or("Missing app.plan. Restage the Android host.")?;
    crate::plan::check_scene_wire(&plan, &classes, exports)?;
    check_host_dex(&classes, &dex, min_sdk, from_jars)
}

pub(crate) fn check_host_dex(
    dex_classes: &std::collections::HashSet<String>,
    dex: &[(usize, &[u8])],
    min_sdk: u32,
    from_jars: bool,
) -> Result<()> {
    // D8 can produce a valid DEX from one populated JAR and one empty JAR.
    if from_jars {
        for class in [
            "exact.android.ExactApplication",
            HYBRID_ACTIVITY,
            "exact.android.Native",
            "kotlin.jvm.internal.Intrinsics",
        ] {
            if !dex_classes.contains(class) {
                return Err(format!("Restage the host pack. DEX lacks {class}."));
            }
        }
    }
    // DEX 039 alone does not distinguish API 29 from higher minimums.
    for &(index, bytes) in dex {
        let mut markers = dex_markers(bytes, from_jars).peekable();
        if index != 1 && markers.peek().is_none() {
            continue;
        }
        if !markers.eq([u64::from(min_sdk)]) {
            return Err(format!("Restage the Android host for API {min_sdk}. The D8 or R8 marker in DEX {index} must match the app minimum."));
        }
    }
    Ok(())
}

// collect_dex_classes already checked the bounds of the string ID table.
fn dex_markers(dex: &[u8], from_jars: bool) -> impl Iterator<Item = u64> + '_ {
    use crate::verify::word;
    let start = word(dex, 0x3c) as usize;
    (0..word(dex, 0x38) as usize).filter_map(move |i| {
        let data = dex.get(word(dex, start + i * 4) as usize..)?;
        let size = data.iter().take(5).position(|b| b & 128 == 0)? + 1;
        let string = &data[size..];
        let json = string.strip_prefix(b"~~D8").or_else(|| {
            if from_jars {
                None
            } else {
                string.strip_prefix(b"~~R8")
            }
        })?;
        let end = json.iter().position(|&b| b == 0)?;
        let marker: serde_json::Value = serde_json::from_slice(&json[..end]).ok()?;
        marker["min-api"].as_u64()
    })
}

pub(crate) fn check_native_api(bytes: &[u8], headers: &[u8], min_sdk: u32) -> Result<()> {
    use crate::verify::{wide, word};
    let mut api = None;
    for header in headers.chunks_exact(56).filter(|h| word(h, 0) == 4) {
        let start = wide(header, 8);
        let end = start.saturating_add(wide(header, 32));
        let mut notes = bytes
            .get(start as usize..end as usize)
            .ok_or("Invalid ELF notes. Restage the Android host.")?;
        while !notes.is_empty() {
            let invalid = "Invalid ELF note. Restage the Android host.";
            let head = notes.split_off(..12).ok_or(invalid)?;
            let name = word(head, 0) as usize;
            let len = word(head, 4) as usize;
            let owner = notes.split_off(..name.next_multiple_of(4)).ok_or(invalid)?;
            let data = notes.split_off(..len.next_multiple_of(4)).ok_or(invalid)?;
            if &owner[..name] == b"Android\0" && word(head, 8) == 1 {
                if len < 4 || api.replace(word(data, 0)).is_some() {
                    return Err(invalid.into());
                }
            }
        }
    }
    if api != Some(min_sdk) {
        return Err(format!("Restage the Android host for API {min_sdk}. The ELF Android API note must match the app minimum."));
    }
    Ok(())
}

fn linker(sdk: &Sdk, min_sdk: u32) -> Result<PathBuf> {
    let clang = sdk
        .clang
        .with_file_name(format!("{RUST_TARGET}{min_sdk}-clang"));
    sdk::executable(
        clang,
        "install the Android NDK or choose a supported host.android.minSdkVersion",
    )
}

pub(crate) fn check_source(root: &Path, sdk: &Sdk, app: Option<&Path>) -> Result<()> {
    let config = app
        .map(crate::hybrid_verify::app_config)
        .transpose()?
        .unwrap_or_default();
    if config.pointer("/worlds/world").is_some() {
        return Err("Windows Android builds do not support embedded worlds.".into());
    }
    if !crate::surfaces::declared(&config)?.is_empty() {
        return Err(crate::NO_SURFACES.into());
    }
    linker(sdk, crate::minimum_sdk(&config, false)?)?;
    crate::kotlin_lib(&root.join(KOTLIN)).map(drop)
}

const LINKER: &str = "CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER";

const LIBRARY_ARGS: [&str; 4] = [
    "--target",
    RUST_TARGET,
    "--config",
    "profile.host-dev.strip=false",
];

/// The version script follows the last argument.
const LINK_ARGS: [&str; 4] = [
    "-Clink-arg=-Wl,--gc-sections,--icf=all",
    "-Clink-arg=-Wl,--pack-dyn-relocs=android+relr,--use-android-relr-tags",
    "-Clink-arg=-Wl,--exclude-libs,ALL,-z,max-page-size=16384",
    "-Clink-arg=-Xlinker",
];

/// The unstripped sound library that [`compile_rust`] leaves beside `host.so`.
pub(crate) const SOUND: &str = "sound.so";

pub(crate) fn compile_rust(
    root: &Path,
    sdk: &Sdk,
    dir: &Path,
    input: &Path,
    features: &Features,
    min_sdk: u32,
) -> Result<()> {
    let clang = linker(sdk, min_sdk)?;
    let step = "prepare Android source inputs";
    let links = dir.join("core-links.rs");
    let map = dir.join("jni.map");
    io(fs::write(&map, features.jni_map()), step)?;
    let target = dir.join("target");
    let command = |op: &str, package: &str| {
        let mut cmd = cargo(root, sdk);
        cmd.args([op, "--frozen", "--profile", "host-dev", "-p", package])
            .arg("--target-dir")
            .arg(&target)
            .env_remove("RUSTFLAGS")
            .env_remove("EXACT_CORE_LINKS");
        cmd
    };
    let mut flags = features.link_flags.clone();
    run(
        command("run", "exact-core-link")
            .env("CARGO_ENCODED_RUSTFLAGS", flags.join("\x1f"))
            .arg("--")
            .arg(input)
            .arg(&links)
            .args(features.images.then_some("--images"))
            .args(features.tier2.then_some("--tier2")),
        "generate Android core links",
    )?;
    for (selected, flag) in [
        (features.field_commands, "--cfg=exact_field_commands"),
        (features.field_length, "--cfg=exact_field_length"),
        (features.field_decorations, "--cfg=exact_field_decorations"),
        (features.markdown_field, "--cfg=exact_markdown_field"),
        (features.field_scheme, "--cfg=exact_field_scheme"),
        (!features.stub_inputs, "--cfg=exact_single_line_inputs"),
        (features.colours, "--cfg=exact_dynamic_colours"),
        (features.viewport_scheme, "--cfg=exact_viewport_scheme"),
        (features.set_scheme, "--cfg=exact_app_scheme"),
        (features.child_order, "--cfg=exact_android_child_order"),
        (features.interest, "--cfg=exact_interest"),
        (features.invokers, "--cfg=exact_invokers"),
        (features.access_actions, "--cfg=exact_access_actions"),
        (features.access_sets, "--cfg=exact_access_sets"),
        (features.button_value, "--cfg=exact_access_options"),
        (features.descriptions, "--cfg=exact_advisory"),
        (features.key_shortcuts, "--cfg=exact_android_shortcuts"),
        (features.select, "--cfg=exact_select_control"),
        (features.option_groups, "--cfg=exact_option_groups"),
        (features.status_bar, "--cfg=exact_android_bar_styles"),
        (features.option_lines, "--cfg=exact_option_lines"),
        (features.toggles, "--cfg=exact_android_toggles"),
        (features.toggles, "--cfg=exact_control_label"),
        (features.pull_refresh, "--cfg=exact_pull_refresh"),
        (features.scroll_zoom, "--cfg=exact_scroll_zoom"),
        (features.image_fade, "--cfg=exact_image_fade"),
        (
            features.picture_cache.is_some(),
            "--cfg=exact_picture_cache",
        ),
        (features.source_pictures, "--cfg=exact_source_pictures"),
        (features.hint_size, "--cfg=exact_hint_size"),
        (features.slider, "--cfg=exact_android_slider"),
        (
            features.slider || features.own_spinbutton,
            "--cfg=exact_slider_text",
        ),
        (features.own_spinbutton, "--cfg=exact_own_spinbutton"),
        (features.gradients, "--cfg=exact_gradients"),
        (features.atoms, "--cfg=exact_inline_atoms"),
        (features.markdown, "--cfg=exact_markdown_labels"),
        (features.atom_press, "--cfg=exact_atom_press"),
        (features.material_backdrop, "--cfg=exact_material_backdrop"),
        (features.backdrop_blur, "--cfg=exact_backdrop_blur"),
        (features.material.is_some(), "--cfg=exact_material_type"),
    ] {
        if selected {
            flags.push(flag);
        }
    }
    let script = |map: &Path| format!("-Clink-arg=--version-script={}", map.display());
    let map = script(&map);
    flags.extend([
        "--cfg=exact_core_product",
        "--cfg=exact_android_diagnostics",
        "-Cforce-unwind-tables=no",
        "-Clink-arg=-Wl,--no-eh-frame-hdr,--build-id=sha1",
    ]);
    flags.extend(LINK_ARGS);
    flags.push(&map);
    run(
        command("build", "exact-android")
            .args(
                features
                    .cargo_features()
                    .flat_map(|name| ["--features", name]),
            )
            .args(LIBRARY_ARGS)
            .env(LINKER, &clang)
            .env("CARGO_ENCODED_RUSTFLAGS", flags.join("\x1f"))
            .env(
                "EXACT_ANDROID_PICTURE_CACHE",
                features.picture_cache.as_deref().unwrap_or("0"),
            )
            .env("EXACT_CORE_LINKS", links),
        "compile Android Rust host",
    )?;
    let built = target.join(RUST_TARGET).join("host-dev");
    let host = built.join("libexact_android.so");
    io(fs::rename(host, dir.join("host.so")), step)?;
    if features.sound_session.is_none() {
        return Ok(());
    }
    let map = dir.join("sound.map");
    let exports = "{ global: Java_exact_android_SoundOutput_*; local: *; };";
    io(fs::write(&map, exports), step)?;
    let map = script(&map);
    let flags: Vec<_> = LINK_ARGS.into_iter().chain([&*map]).collect();
    run(
        command("build", "exact-android-sound")
            .args(LIBRARY_ARGS)
            .env(LINKER, &clang)
            .env("CARGO_ENCODED_RUSTFLAGS", flags.join("\x1f")),
        "compile the Android sound library",
    )?;
    let sound = built.join("libexact_android_sound.so");
    io(fs::rename(sound, dir.join(SOUND)), step)
}

/// Check the installed recipe without fetching the builder. Setup checks Hello itself.
pub fn check_installed(root: &Path, app: Option<&Path>) -> Result<()> {
    let example = root.join("examples/hello");
    let app = app.unwrap_or(&example);
    crate::check_plain_app(app)?;
    let sdk = |dir: &Path| crate::minimum_sdk(&contract::Manifest::read(dir)?.json, false);
    let api = sdk(&example)?;
    if sdk(app)? != api {
        return Err(format!(
            "Select a host with the app's minimum SDK. This Android host requires API {api}."
        ));
    }
    compile_for(app, Some(&root.join("android")), true, true)
        .map(drop)
        .map_err(|e| {
            format!("{e} Select a toolchain with a matching Android host or use --host-pack STAGE.")
        })
}

pub fn compile(app: &Path, pack: Option<&Path>, relink: bool) -> Result<Plan> {
    compile_for(app, pack, relink, false).map(|(plan, _, _)| plan)
}

pub(crate) fn compile_for(
    app: &Path,
    pack: Option<&Path>,
    relink: bool,
    installed: bool,
) -> Result<(Plan, Option<PathBuf>, Vec<String>)> {
    let source = app.join("app.contract");
    let contract::PortCompiled::Ordinary(mut plan, map) =
        contract::compile_path_ported_for_target(&source, "android").map_err(|errors| {
            errors
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("\n")
        })?
    else {
        return Err("The Windows Android builder requires a plain Contract app.".into());
    };
    let drawings = map
        .bundled_svg_images()
        .filter(|path| path.starts_with("assets"))
        .map(|path| path.to_str().unwrap().to_owned())
        .collect();
    map.select_native_scroll_views(&mut plan, "android", |_, _| ());
    if crate::surfaces::first_shader(&plan).is_some() {
        return Err(crate::NO_SURFACES.into());
    }
    crate::leaves_out_widgets(app, &plan, "a build on Windows has no widget library")?;
    let pack = pack.map(|root| {
        // The directory selects a candidate. Compatibility still requires the full plan check.
        if installed && link::plan_uses_images(&plan) {
            root.join("card")
        } else if installed && crate::uses_single_line_inputs(&plan) {
            root.join("editor")
        } else if installed && !plan.handlers.is_empty() {
            root.join("counter")
        } else {
            root.to_owned()
        }
    });
    if pack.is_some() {
        crate::check_plain_app(app)?;
        if !relink {
            return Ok((plan, pack, drawings));
        }
    } else {
        crate::check_contract_app(app)?;
    }
    if link::plan_uses_custom_fonts(&plan)
        || link::plan_uses_vectors(&plan)
        || link::plan_uses_video(&plan)
        || exact_core_plan::native_tables::uses_audio(&plan)
        || (pack.is_some() && exact_core_plan::sounds_required(&plan))
        || link::plan_uses_native_views(&plan)
        || plan.account_call().is_some()
        || !plan.package_extensions().is_empty()
    {
        return Err(
            "Android resource linking requires a plain Contract app with text or images.".into(),
        );
    }
    crate::native_views::stage_or_check(&plan, app, None, None, false)?;
    let streams = match pack {
        Some(_) => String::new(),
        None => stream_rows(app, &plan)?,
    };
    crate::hybrid_verify::package::check_resources(pack.as_deref(), &plan, installed, &streams)?;
    images(app, &plan, None)?;
    Ok((plan, pack, drawings))
}

/// Validate before the CLI creates the output directory. Keep the checked plan
/// for staging and the final APK comparison.
pub fn prepare<'a>(
    app: &'a Path,
    pack: Option<&'a Path>,
    explicit: bool,
    link_resources: bool,
) -> Result<impl FnOnce(&Path) -> Result<()> + 'a> {
    let installed = pack.is_some() && !explicit;
    let relink = !explicit || link_resources;
    let (plan, pack, drawings) = compile_for(app, pack, relink, installed)?;
    if installed
        && pack
            .as_ref()
            .is_some_and(|dir| !dir.join("dex/classes.dex").is_file())
    {
        return Err("Missing installed Android DEX. Reinstall the Android builder.".into());
    }
    Ok(move |apk: &Path| {
        let dir = apk.parent().ok_or("Missing APK output directory")?;
        let assets = relink
            .then(|| stage(app, dir, &plan, &drawings))
            .transpose()?;
        crate::hybrid_verify::package::package(
            pack.as_deref(),
            app,
            apk,
            Some(&plan),
            assets.as_deref(),
            installed,
        )
        .map(drop)
    })
}

pub(crate) fn stage(app: &Path, dir: &Path, plan: &Plan, drawings: &[String]) -> Result<PathBuf> {
    let payload = dir.join("resources");
    let assets = payload.join("assets");
    fs::create_dir_all(&assets).map_err(|e| e.to_string())?;
    let bytes = plan.encode();
    fs::write(assets.join("app.plan"), &bytes).map_err(|e| e.to_string())?;
    let streams = stream_rows(app, plan)?;
    if !streams.is_empty() {
        io(
            fs::write(assets.join("event-streams"), &streams),
            "stage event streams",
        )?;
    }
    if let Some(manifest) = exact_loader::exls::encode_without(&bytes, &streams) {
        fs::write(assets.join("launch.exls"), manifest).map_err(|e| e.to_string())?;
    }
    images(app, plan, Some(&assets.join("app_assets")))?;
    clips(app, plan, &assets)?;
    crate::stage_assets(app, &assets)?;
    crate::delivery::stage_drawings(app, &assets, plan, drawings)?;
    Ok(payload)
}

/// The rows of `event_streams` in `app.json`, which the APK carries. Empty without a stream.
fn stream_rows(app: &Path, plan: &Plan) -> Result<String> {
    Ok(contract::Manifest::read(app)?.android_streams(plan, true)?)
}

/// Copies the files of the declared sounds, which compiling the plan has read.
fn clips(app: &Path, plan: &Plan, assets: &Path) -> Result<()> {
    for sound in plan.sounds.iter() {
        let src = plan.str(sound.src);
        let to = assets.join(format!("app_{src}"));
        io(
            fs::create_dir_all(to.parent().unwrap()),
            "stage Android sounds",
        )?;
        io(fs::copy(app.join(src), to), "stage Android sounds")?;
    }
    Ok(())
}

fn images(app: &Path, plan: &Plan, dest: Option<&Path>) -> Result<()> {
    let mut required = std::collections::BTreeSet::new();
    let mut dynamic = false;
    for binding in plan
        .bindings
        .iter()
        .filter(|b| b.is_prop(PropId::ImageSource) || b.is_prop(PropId::ImagePlaceholder))
    {
        let Some(paths) = link::android_image_literals(plan, binding) else {
            dynamic = true;
            continue;
        };
        for src in paths {
            if let Some(path) = src.trim_start_matches("./").strip_prefix("assets/") {
                if !binding.is_prop(PropId::ImageSource)
                    || !path.to_ascii_lowercase().ends_with(".svg")
                {
                    required.insert(path);
                }
            }
        }
    }
    if required.is_empty() && (!dynamic || dest.is_none()) {
        return Ok(());
    }
    let input = app.join("assets");
    if input.try_exists().map_err(|e| e.to_string())? {
        visit_images(&input, &mut |file| {
            let relative = file.strip_prefix(&input).unwrap();
            let path = relative.to_str().unwrap().replace('\\', "/");
            let referenced = required.remove(path.as_str());
            // A prebuilt host can select a bundled path at runtime.
            if let Some(out) = dest.filter(|_| referenced || dynamic) {
                let output = out.join(relative);
                fs::create_dir_all(output.parent().unwrap())?;
                fs::copy(file, output)?;
            }
            Ok(())
        })
        .map_err(|e| format!("Read Android images: {e}"))?;
    }
    if let Some(path) = required.first() {
        return Err(format!(
            "Expected a nonempty bundled image at assets/{path}."
        ));
    }
    Ok(())
}

fn excluded(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Junctions and other reparse points can also lead outside the app.
        const HIDDEN: u32 = 0x2;
        const REPARSE_POINT: u32 = 0x400;
        meta.file_attributes() & (HIDDEN | REPARSE_POINT) != 0
    }
    #[cfg(unix)]
    meta.is_symlink()
}

pub(crate) fn visit_images(
    src: &Path,
    visit: &mut impl FnMut(&Path) -> std::io::Result<()>,
) -> std::io::Result<()> {
    if excluded(&src.symlink_metadata()?) {
        return Ok(());
    }
    for item in fs::read_dir(src)? {
        let path = item?.path();
        let name = path
            .file_name()
            .unwrap()
            .to_str()
            .ok_or(std::io::ErrorKind::InvalidData)?;
        let meta = path.symlink_metadata()?;
        if name.starts_with('.') || excluded(&meta) {
            continue;
        }
        if meta.is_dir() {
            visit_images(&path, visit)?;
        } else if meta.is_file() && meta.len() > 0 && crate::hybrid_verify::bundled_image(name) {
            visit(&path)?;
        }
    }
    Ok(())
}
