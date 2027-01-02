//! Admit plans at runtime or emit their links at build time. Generated products use
//! `exact-core-plan` and the selected links, so they omit this crate and the kernel style parser.
#![forbid(unsafe_code)]
use exact_core::layout_seam::Constraints;
use exact_core_plan::{
    binding_closed_values, grid_guard_in_scope, grid_template_id, grid_templates, grid_track_count,
    native_tables::NativeTables, paint, parse_scalar_open, style_operand, Admission, AdmissionHost,
    AdmissionSite, Declaration, Direction, GridLink, Links, Session, StyleColumn, StyleUnit,
    StyleValue, COMPONENTS, HIDDEN_TEXT, ROUTES, THEME,
};
use exact_plan::{code_links::WITH_SERVERS, Plan, Value};
use std::{collections::BTreeSet, fmt::Write};

mod android_url;
#[cfg(test)]
mod android_url_tests;
pub use android_url::android_open_url;
mod appkit;
#[cfg(any(not(exact_core_product), exact_core_dynamic, exact_mac_table))]
pub use appkit::appkit_workspace_refusal;
pub use appkit::{
    appkit_fill_keyframes, appkit_presenter_refusals, appkit_scale_keyframes, appkit_scale_pairs,
    uikit_vertical_refusals,
};
mod atoms;
// A host made for one app links this crate too, without the readers of features it lacks.
#[cfg(any(not(exact_core_product), exact_core_dynamic))]
pub mod command;
pub use atoms::{check_atoms, check_canvas_atoms, plan_uses_markdown_field};
mod decorations;
pub use decorations::{check_decorations, check_node_decorations};
mod development;
#[cfg(feature = "desktop")]
mod dynamic_desktop;
#[cfg(feature = "desktop")]
pub use dynamic_desktop::dynamic_desktop;
mod fonts;
mod grid;
mod layout;
pub(crate) use exact_core_plan::literal_value;
use layout::driver;
pub use layout::layout_link;
mod lengths;
mod links;
pub use links::{
    android_accounts, apple_columns, dynamic, dynamic_images, ios_target, DYNAMIC, STATUS_COLUMNS,
};
#[cfg(not(exact_core_product))]
pub use links::{authored, lenient, VISIBILITY_COLUMNS};
use links::{
    column_links, parse_in, APPKIT_LITERAL_COLOURS, BOUND_ROWS, DYNAMIC_LITERAL_COLOURS,
    DYNAMIC_STYLES, METRIC_COLUMNS,
};
mod native;
pub use native::{
    admit_appkit, admit_appkit_with_sites, admit_ios, admit_ios_account, admit_ios_product,
    admit_ios_with_sites, android_image_literals, android_presenter_refusals, android_target,
    app_clipboard_writer, app_manifest, check_android_commands, check_android_source_plan,
    clipboard_writer, each_appkit_style, each_uikit_style, emit, emit_android, emit_appkit,
    emit_appkit_development, emit_apple_product, emit_apple_with_sites, emit_images,
    emit_images_tier2, emit_module_development, emit_native, emit_native_with_colours, emit_tier2,
    emit_uikit, emit_uikit_development, enable_plan_updates, length_refusals, linked_styles,
    paint_refusal, reads_update_length, refused_filter, uikit_filter_repair, uikit_paint_repair,
    unlinked_uikit_paint, AppkitGaps, IosArchive, PaintGap, PresenterRefusal,
    PresenterRefusal as AndroidPresenterRefusal, ProductGaps, ANDROID_FILTER_REPAIR,
    ANDROID_STYLES, COMPOSITION_START_REPAIR, COMPUTED, FILTER_VALUE, MOTION_REPAIR,
    MOTION_THEN_REPAIR, UIKIT_FILTER_REPAIR, UIKIT_PAINT_REPAIR,
};
use native::{emit_for, NativeTarget};
mod open_colours;
mod open_lengths;
mod post_stream;
pub use post_stream::PostStream;
mod predicates;
mod reach;
pub use reach::{instruction, kinds, Reach};
pub mod reader;
#[cfg(exact_route_results)]
mod returned_lengths;
mod style;
mod style_entries;
mod style_reader;
pub use lengths::{loaded_input, record_texts};
pub use open_colours::follows_view;
pub use style::{accent_follows_dial, app_accent, font_stack};
use style_entries::style_entries;
pub use style_reader::StyleReader;
mod terminal;
pub mod tier2;

pub use development::{
    apple_development, apple_window, development, drawing_window, dynamic_window, split_readers,
    DATA as DEVELOPMENT_SOURCES,
};
pub use fonts::*;
pub use predicates::*;
pub use style::paint_values::*;
pub use terminal::{emit_terminal, emit_terminal_module, terminal};

pub use tier2::{
    format_tier2_promotion_diagnostic, plan_needs_tier2_text, plan_tier2_text_promotions,
    Tier2Promotion,
};

const DISPLAY_CHOICES: u32 = exact_core_plan::DISPLAY_TOGGLE | exact_core_plan::OPTIONAL_DISPLAY;
const KEYWORDS: u32 = DISPLAY_CHOICES | exact_core_plan::POSITION_CHOICES;
const STYLE_CHOICES: u32 = exact_core_plan::GUARD_CALLS | KEYWORDS | exact_core_plan::STATEFUL;

/// Emit the native collection entries named by the admitted plan's census, the page loop
/// among them when the plan was read from a paged envelope.
pub fn emit_collection(plan: &exact_plan::collection::CollectionPlan) -> String {
    let pages = if plan.plan().resource_pages.is_empty() {
        ""
    } else {
        ".with_resource_pages()"
    };
    if exact_plan::collection::notebook_write_stamps(plan) {
        return format!("exact_engine_origin::CollectionLinks::NOTEBOOK{pages}");
    }
    let declaration = plan.declaration();
    let mut links = String::from("exact_engine_origin::CollectionLinks::FLAT");
    if declaration.has_mapped_fields() {
        links.push_str(".with_mapped_fields()");
    }
    if declaration.is_in_served_order() {
        links.push_str(".with_served_order()");
    } else if declaration.has_composite_key() {
        links.push_str(".with_composite_window()");
    }
    if declaration.projected_order().is_some() {
        links.push_str(".with_projected_order()");
    }
    // Only a paged envelope's reader leaves paging in the plan.
    if plan.paging().is_some() {
        links.push_str(".with_paging()");
    }
    links.push_str(pages);
    links
}

fn fenced_sends(plan: &Plan) -> bool {
    !plan.route_guards.is_empty() && !plan.mutations.is_empty()
}

/// Whether the design has an axis, or a dial that changes while the app runs.
fn changes_colours(plan: &Plan) -> bool {
    !plan.axes.is_empty() || plan.has_dials()
}

/// The code storage and evaluator features an archive needs for this plan.
pub fn archive_code(plan: &Plan) -> exact_plan::code_links::Archive {
    use exact_core_plan::BindingKey;
    exact_plan::code_links::Archive {
        paged: plan.needs_code_paging(),
        resource_pages: !plan.resource_pages.is_empty(),
        defaults: !plan.declared_defaults().is_empty(),
        functions: plan.populated_tables_mask() & exact_plan::table_id::FUNCTION_MASK != 0,
        live: plan.has_live_sources(),
        rereads: plan.has_http_context(),
        timeouts: plan.has_timeouts(),
        scalars: plan.counts_scalars(),
        dates: plan.has_date_styles(),
        full_dates: plan.has_full_dates(),
        file_sizes: formats(plan, false, true).0,
        first_day: exact_origin_state::time::reads_first_day(plan),
        locale_choice: plan.chooses_locale(),
        route_results: plan.has_route_results(),
        shared_answers: plan.shares_answers(),
        send_keys: plan.has_send_keys(),
        skipped_lists: plan.has_skipped_lists(),
        code_shapes: plan.shares_code_shapes(),
        shared_derives: exact_core_eval::shares(plan),
        run_room: exact_core_plan::pads_runs(plan),
        font_leading: exact_core_plan::font_leading(plan),
        text_language: exact_core_plan::text_language(plan),
        text_size_limit: exact_core_plan::text_size_limit(plan),
        decoration_ink: exact_core_plan::decoration_ink(plan),
        numerals: plan
            .bindings
            .unique_iter()
            .any(|b| b.is_style(exact_kernel_style::StyleId::ContentTransition)),
        accent_roles: predicates::follows_accent(plan),
        theme_modes: changes_colours(plan),
        confirm_leave: exact_core_plan::confirms_leave(plan),
        visit_visible: plan.covered_slot().is_some(),
        visit_status: plan.visit_status().next().is_some(),
        swipe_groups: authored_swipes(plan),
        pointer_capture: plan.captures_down(),
        dials: plan.has_dials(),
        action_calls: calls_actions(plan),
        bottom_bar: exact_core_plan::has_bottom_bar(plan),
        fenced_sends: fenced_sends(plan),
        inline_flex: layout::inline_flex(plan),
    }
}

/// Shared Tier-2 promotion predicate re-exported from `exact-core-plan` (`LLP 1236.000` D1/D4).
pub use exact_core_plan::{
    dialog_commands_required, needs_tier2_text, tier2_carried_style, tier2_text_promotions,
};
/// The current engine's rule for a binding written as a literal: a field's value policy.
pub use exact_plan::is_literal;
/// Lower a sequence of interned `StyleValue::Math` IDs into `#![no_std]` `MathTable` buffers.
pub use style::math::build_table as build_math_table;
/// Look up an interned CSS math / environment dimension by its `StyleValue::Math` id.
pub use style::math::dimension as math_dimension;
/// Lower a single `Dimension` into `#![no_std]` `MathOp` instructions (`P11`).
pub use style::math::lower_dimension;
/// Dynamic `StyleValue::Math` evaluator (for parity tests against static `MathTable`).
pub use style::math::resolve as resolve_math;
/// The current engine's style parser for one declaration.
pub use style::parse as parse_style;

/// The column a call that builds no session is in: the one the process shows, read once
/// as the call's input.
fn hostless() -> Links {
    dynamic(exact_kernel_style::style::metrics::column())
}

/// Inspect table rows and referenced bodies, without issuing work or booting.
pub fn admit(plan: &Plan) -> Result<Admission, String> {
    hostless().admit(plan)
}

/// Boot under a fresh host-issued session identity, in the column its caller states.
pub fn boot(
    plan: impl exact_core_plan::IntoPlan,
    session_id: u64,
    space: Constraints,
    column: StyleColumn,
) -> Result<Session, String> {
    boot_at(plan, session_id, space, "/", 0.0, column)
}

/// Boot with the location and monotonic clock supplied for this session. A session's
/// column is its caller's input, as an engine's is its host's: the style links and the
/// layout are given that one, and no session reads the process's switch.
pub fn boot_at(
    plan: impl exact_core_plan::IntoPlan,
    session_id: u64,
    space: Constraints,
    location: &str,
    now: f64,
    column: StyleColumn,
) -> Result<Session, String> {
    let index = exact_kernel_style::style::relative::column_index(column);
    let inputs = exact_core::layout_seam::SessionInputs::with_column(session_id, index)
        .ok_or("the column names no text style column")?;
    exact_core_plan::boot_selected(plan, inputs, space, location, now, dynamic(column))
}

/// Boot with explicit location, monotonic clock, style column, and optional host-owned facts.
pub fn boot_at_with_facts(
    plan: impl exact_core_plan::IntoPlan,
    session_id: u64,
    space: Constraints,
    location: &str,
    now: f64,
    column: StyleColumn,
    host_facts: Option<exact_core_plan::host_facts::HostFacts>,
) -> Result<Session, String> {
    let index = exact_kernel_style::style::relative::column_index(column);
    let inputs = exact_core::layout_seam::SessionInputs::with_column(session_id, index)
        .ok_or("the column names no text style column")?;
    let mut links = dynamic(column);
    links.property_mask |= exact_core_plan::CONTROLS;
    let admitted = exact_core_plan::Admitted::<true, { u32::MAX }>::new(plan, links)?;
    admitted.boot_with_facts(inputs, space, location, now, host_facts)
}

fn selected(enabled: bool, link: &str) -> &str {
    if enabled {
        link
    } else {
        "None"
    }
}

/// Whether an action runs another action by its index.
fn calls_actions(plan: &Plan) -> bool {
    plan.actions.iter().any(|row| {
        exact_plan::bytecode::instructions_of(plan.code_at(row.body))
            .flatten()
            .any(|op| plan.direct_call(&op).is_some())
    })
}

fn authored_swipes(plan: &Plan) -> bool {
    plan.bindings
        .unique_iter()
        .any(|b| exact_core_plan::swipes::authored_swipe_group(plan, &b))
}

/// Whether any code prints a file size, and whether any prints a time or a day.
/// `formatNumber` takes its style three instructions before the call, then a code and a locale.
/// An answer that is `true` on entry is not looked for.
fn formats(p: &Plan, mut files: bool, mut times: bool) -> (bool, bool) {
    use exact_plan::{Opcode, Stdlib, StrId};
    let mut prior = [None; 3];
    for op in exact_plan::bytecode::instructions(&p.code_bytes()).flatten() {
        if op.op == Opcode::Call {
            let f = op.args[0];
            times |= f == Stdlib::FormatTime as u64 || f == Stdlib::FormatDay as u64;
            let file = |id| p.str(id) == "file";
            files = files || f == Stdlib::FormatNumber as u64 && prior[0].is_some_and(file);
            if files && times {
                break;
            }
        }
        prior.rotate_left(1);
        prior[2] = (op.op == Opcode::Str).then_some(StrId(op.args[0] as u32));
    }
    (files, times)
}

/// Whether the app writes a time in its own language or reads the tag that names its hours.
pub fn plan_uses_format_hours(p: &Plan) -> bool {
    exact_origin_state::time::reads_format_locale(p)
        || p.format.is_some() && formats(p, true, false).1
}

// Keep the CSS parser in the generator. A replacement plan must match
// the fixed colours that supplied the generated paint operands.
fn linked_theme(p: &Plan) -> String {
    if p.theme.is_empty() {
        return "None".into();
    }
    let colours: Vec<_> = exact_core_plan::theme_css_colours(p).collect();
    if colours.is_empty() {
        return "Some(exact_core_plan::THEME)".into();
    }
    format!("Some(exact_core_plan::ThemeLink {{ colour: |p, name| exact_core_plan::theme_linked_colour(p, name, &{colours:?}), ..exact_core_plan::THEME }})")
}

fn link_product<const EMIT: bool>(
    p: &Plan,
    terminal_surface: bool,
    with_images: bool,
    tier2: bool,
    native_target: Option<NativeTarget>,
    literal_colours: bool,
    reach: Reach,
    intents: bool,
    sites: &mut ProductGaps,
) -> Result<(String, bool, u32), String> {
    let _batch = style::theme_batch::enter(p);
    let target = native_target.map_or(AdmissionHost::CURRENT, |t| t.host);
    let host = target.presenter();
    let style_links = native::product_styles(terminal_surface, literal_colours, host);
    let mut base_links = style_links;
    if base_links.style_column.is_none() {
        base_links = base_links.in_column(StyleColumn::Web);
    }
    let public_account = host == AdmissionHost::AndroidCanvas && p.account_call().is_some();
    if matches!(host, AdmissionHost::UIKit | AdmissionHost::AppKit) {
        base_links.native = Some(if host == AdmissionHost::AppKit {
            &NativeTables::APPKIT_WINDOW
        } else {
            &NativeTables::UIKIT_WINDOW
        });
        base_links = split_readers(base_links, false);
    } else if host == AdmissionHost::AndroidCanvas
        && exact_core_plan::host_facts::navigation_reader(p).is_some()
    {
        return Err(format!(
            "Android {}",
            exact_core_plan::host_facts::NAVIGATION_REMEDY
        ));
    } else if p.reads_split() {
        return Err(Plan::SPLIT_REMEDY.into());
    } else if p.visits_follow_split() {
        return Err(Plan::VISIT_SPLIT_REMEDY.into());
    } else if public_account {
        base_links = android_accounts(base_links, p);
    }
    let (admission, providers) = native::admit_product(
        p,
        target,
        base_links,
        with_images,
        EMIT && host != AdmissionHost::AndroidCanvas,
        false,
        intents,
        sites,
    )?;
    let used = &admission.used;
    let has = |key: &str| used.contains_key(key);
    let android = host == AdmissionHost::AndroidCanvas;
    let leaves_app = has("command.openURL") || has("command.share") || has("command.showFile");
    if android && leaves_app && !exact_core_plan::ANDROID_URL_BRIDGE {
        return Err(
            "Android openURL, share and showFile require --cfg exact_android_open_url".into(),
        );
    }
    native::require_presenters(p, native_target)?;
    let any = matches!(reach, Reach::Expressions | Reach::Development);
    let visible = exact_core_plan::visibility::selected(used)
        && (android || matches!(host, AdmissionHost::UIKit | AdmissionHost::AppKit))
        && canvas_visibility(p);
    let session = visible
        || reach == Reach::Expressions
        || exact_core_plan::needs_session(p, used, base_links.opcodes);
    let mut out = native::body_links(p, session, any)?;
    if !p.resource_pages.is_empty() {
        out.push_str(exact_plan::code_links::RESOURCE_PAGES);
    }
    if any || p.fetches.iter().any(|row| !p.str(row.body).is_empty()) {
        out.push_str(exact_plan::code_links::REQUEST_BODIES);
    }
    let apple_panel = matches!(host, AdmissionHost::UIKit | AdmissionHost::AppKit)
        && exact_core_plan::visibility::timed(p);
    let timed_panel =
        apple_panel || android && visible && exact_core_plan::visibility::has_changing_panel(p);
    if any || timed_panel && exact_core_plan::visibility::fades(p) {
        out.push_str(exact_plan::code_links::VISIBILITY_KEYFRAMES);
    }
    if any || timed_panel {
        out.push_str(exact_plan::code_links::VISIBILITY_MOTION);
    }
    if any || timed_panel || exact_core_plan::needs_live_time(has) {
        out.push_str(exact_plan::code_links::LIVE_TIME);
    }
    if any || exact_core_plan::needs_transitions(has) {
        out.push_str(exact_plan::code_links::TRANSITIONS);
    }
    if any || has("style.grid_template_rows") {
        out.push_str(exact_plan::code_links::GRID_ROWS);
    }
    if reach == Reach::Development || has("handlers.event.pointerdowncapture") {
        out.push_str(exact_plan::code_links::POINTER_CAPTURE);
    }
    if any || has("style.order") {
        out.push_str(exact_plan::code_links::ITEM_ORDER);
    }
    let inline_flex = layout::inline_flex(p);
    if inline_flex {
        out.push_str(exact_plan::code_links::INLINE_FLEX);
    }
    if any || exact_core_plan::uses_safe_alignment(p) {
        out.push_str(exact_plan::code_links::SAFE_ALIGNMENT);
    }
    if any || exact_core_plan::LayoutReads::of(used).any {
        out.push_str(exact_plan::code_links::LAYOUT_READS);
    }
    let dialogs = any || exact_core_plan::needs_dialogs(p);
    if dialogs
        || exact_core_plan::access_actions(p)
        || exact_core_plan::access_details(p)
        || has("prop.navigationDetent")
        || has("prop.navigationGrabber")
    {
        out.push_str(exact_plan::code_links::DIALOG_ROWS);
    }
    if dialogs
        || p.router.is_some()
        || p.bindings
            .unique_iter()
            .any(|b| exact_core_plan::out_of_flow_binding(&b))
    {
        out.push_str(exact_plan::code_links::OUT_OF_FLOW);
    }
    if any || exact_core_plan::uses_fixed(p) {
        out.push_str(exact_plan::code_links::FIXED_BOXES);
    }
    if any || plan_uses_native_slots(p) {
        out.push_str(exact_plan::code_links::NATIVE_SLOTS);
    }
    if any || has("style.fit") {
        out.push_str(exact_plan::code_links::TEXT_FIT);
    }
    if any || has("style.text_transform") {
        out.push_str(exact_plan::code_links::TEXT_TRANSFORM);
    }
    if any || host == AdmissionHost::UIKit && exact_core_plan::divides_words(p) {
        out.push_str(exact_plan::code_links::HYPHENS);
    }
    if any || has("style.view_that_fits") {
        out.push_str(exact_plan::code_links::VIEW_THAT_FITS);
    }
    if any
        || has("style.font_variant_caps")
        || has("style.symbol_variant")
        || has("style.allows_tightening")
    {
        out.push_str(exact_plan::code_links::FACE_OPTIONS);
    }
    if any || host == AdmissionHost::UIKit && has("style.max_text_size") {
        out.push_str(exact_plan::code_links::TEXT_SIZE_LIMIT);
    }
    if any
        || !p.keyframes.is_empty()
        || p.bindings.unique_iter().any(|b| {
            use exact_core_plan::BindingKey;
            b.style_id()
                .and_then(|id| paint::field(id.name()))
                .is_some_and(|f| f.is_timeline())
        })
    {
        out.push_str(exact_plan::code_links::KEYFRAME_WIRE);
    }
    if any
        || has("style.view_timeline_name")
        || has("style.view_timeline_axis")
        || has("style.view_timeline_inset")
    {
        out.push_str(exact_plan::code_links::VIEW_TIMELINES);
    }
    if any || has("style.content_transition") {
        out.push_str(exact_plan::code_links::NUMERALS);
    }
    if any
        || has("style.text_decoration_color")
        || has("style.text_underline_offset")
        || exact_core_plan::underlines_children(p)
    {
        out.push_str(exact_plan::code_links::DECORATION_INK);
    }
    if reach == Reach::Development || exact_core_plan::text_language(p) {
        out.push_str(exact_plan::code_links::TEXT_LANGUAGE);
    }
    if any || changes_colours(p) {
        out.push_str(exact_plan::code_links::THEME_MODES);
    }
    if p.has_dials() {
        out.push_str(exact_plan::code_links::DIALS);
    }
    if reach == Reach::Development || fenced_sends(p) {
        out.push_str(exact_plan::code_links::FENCED_SENDS);
    }
    if p.has_kept_mutations() {
        out.push_str(exact_plan::code_links::KEPT_MUTATIONS);
    }
    if p.has_restoration_state() {
        out.push_str(exact_plan::code_links::RESTORATION_STATE);
    }
    if any || p.has_surface_colors() {
        out.push_str(exact_plan::code_links::SURFACE_COLORS);
    }
    let labels = matches!(
        host,
        AdmissionHost::UIKit | AdmissionHost::AppKit | AdmissionHost::Gtk
    );
    if matches!(host, AdmissionHost::UIKit | AdmissionHost::AppKit)
        && (reach == Reach::Development || exact_core_plan::font_leading(p))
    {
        out.push_str(exact_plan::code_links::FONT_LEADING);
    }
    let places = labels || host == AdmissionHost::AndroidCanvas;
    if labels && reach == Reach::Development || places && exact_core_plan::pads_runs(p) {
        out.push_str(exact_plan::code_links::RUN_ROOM);
    }
    // Rows that no timer moves change once for each event, which a whole render can afford.
    let paced = !p.timers.is_empty();
    if any || paced && exact_core_plan::lists::refreshes_rows(p) {
        out.push_str(exact_plan::code_links::LIST_REFRESH);
    }
    if any || paced && exact_core_plan::computes_translate(p) {
        out.push_str(exact_plan::code_links::MOVED_ROWS);
    }
    if any || p.has_http_context() {
        out.push_str(exact_plan::code_links::REREADS);
    }
    if any || has("prop.confirmLeave") {
        out.push_str(exact_plan::code_links::CONFIRM_LEAVE);
    }
    if any || p.covered_slot().is_some() {
        out.push_str(exact_plan::code_links::VISIT_VISIBLE);
    }
    if any || p.visit_status().next().is_some() {
        out.push_str(exact_plan::code_links::VISIT_STATUS);
    }
    if any || has("table.route_results") {
        out.push_str(exact_plan::code_links::ROUTE_RESULTS);
    }
    if any || p.shares_answers() {
        out.push_str(exact_plan::code_links::SHARED_ANSWERS);
    }
    if any || has("table.send_keys") {
        out.push_str(exact_plan::code_links::SEND_KEYS);
    }
    if p.has_skipped_lists() {
        out.push_str(exact_plan::code_links::SKIPPED_LISTS);
    }
    if any || has("table.date_styles") {
        out.push_str(exact_plan::code_links::DATE_STYLES);
    }
    if any || p.has_full_dates() {
        out.push_str(exact_plan::code_links::FULL_DATES);
    }
    let (files, times) = if any {
        (true, true)
    } else {
        formats(p, false, false)
    };
    if files {
        out.push_str(exact_plan::code_links::FILE_SIZES);
    }
    if any || exact_origin_state::time::reads_format_locale(p) || p.format.is_some() && times {
        out.push_str(exact_plan::code_links::FORMAT_HOURS);
    }
    if any || exact_origin_state::time::reads_first_day(p) {
        out.push_str(exact_plan::code_links::FIRST_DAY);
    }
    if any || p.chooses_locale() {
        out.push_str(exact_plan::code_links::LOCALE_CHOICE);
    }
    if any || exact_core_plan::has_bottom_bar(p) {
        out.push_str(exact_plan::code_links::BOTTOM_BAR);
    }
    if any || authored_swipes(p) {
        out.push_str(exact_plan::code_links::SWIPE_GROUPS);
    }
    if any || plan_uses_family_headings(p) {
        out.push_str(exact_plan::code_links::FAMILY_HEADINGS);
    }
    if any
        || p.bindings.unique_iter().any(|b| {
            use exact_core_plan::BindingKey;
            b.style_id()
                .and_then(style_operand)
                .is_some_and(|p| p.physical(Direction::Ltr) != p)
        })
    {
        out.push_str(exact_plan::code_links::INLINE_SIDES);
    }
    if !EMIT {
        return Ok((out, false, 0));
    }
    let (flex, grid) = exact_core_plan::solvers::<STYLE_CHOICES>(p);
    let grid = grid || any || terminal_surface;
    let sheet_headers =
        host == AdmissionHost::UIKit && exact_core_plan::native_tables::needs_sheet_headers(p);
    let flex = flex || sheet_headers;
    let buttons = p.nodes.iter().any(|n| exact_core_plan::button_box(p, &n));
    let (layout, layout_mask) = if terminal_surface {
        ("Some(exact_core_layout::driver_terminal)", 0)
    } else {
        driver(
            p,
            flex,
            grid,
            buttons,
            tier2,
            inline_flex,
            reach != Reach::Expressions,
        )
    };
    let uses_data = exact_core_plan::uses_data(p, used);
    let routes = match (p.router.is_some(), uses_data) {
        (false, _) => "None",
        (true, true) => "Some(exact_core_plan::ROUTES)",
        (true, false) => "Some(exact_core_plan::RouteLinks::selected::<false>())",
    };
    let run = selected(session, "Some(exact_core_eval::run)");
    let (used_overflows, list_port) = exact_core_plan::bound_overflows(p);
    let clips = if used_overflows.is_empty() {
        selected(
            p.nodes.iter().any(|n| exact_core_plan::needs_clips(p, &n)),
            "Some(exact_core_plan::CLIPS)",
        )
        .into()
    } else {
        let chosen = p.nodes.iter().any(|n| exact_core_plan::clip_choice(p, &n));
        let link = if chosen { "chosen" } else { "bound" };
        format!("Some(exact_core_plan::{link}_clips::<{list_port}>())")
    };
    // Kept rows serve a keyed region; a plan whose regions are all conditional links none.
    // A navigation tab's panel beside a carried property is made by the panel link.
    let columns = exact_core_plan::needs_columns(p);
    let panels = columns && exact_core_plan::tab_panels(p) > 0;
    let windows = exact_core_plan::lists::uses_window(p);
    // The rows of the admission table with no unit that the plan declares: the product
    // selects those, in its table and in each link that walks a node's style bindings.
    let unread = exact_core_plan::unread_rows(p);
    let mut choices = native::style_choices(p);
    if reach == Reach::Expressions {
        choices |= exact_core_plan::GUARD_CALLS;
    }
    let has_components = !p.component_defs.is_empty();
    let mut rows = unread | (choices & exact_core_plan::GUARD_CALLS);
    if exact_core_plan::visibility::selected(used) {
        rows |= HIDDEN_TEXT;
    }
    if with_images && has("node.Image") {
        rows |= exact_core_plan::IMAGES;
    }
    if has_components {
        rows |= COMPONENTS;
    }
    if !p.component_def_timers.is_empty() {
        rows |= exact_core_plan::TIMERS;
    }
    // The decoder and row matcher must agree on which fetched lists can report
    // changed positions. Select each eligible keyed region with its resource.
    let delivered = exact_core_plan::delivered_regions(p);
    let resources: BTreeSet<_> = delivered.iter().map(|fed| fed.1.to_string()).collect();
    let delivers = !delivered.is_empty();
    let mut ordinary = p
        .regions
        .iter()
        .enumerate()
        .filter(|(i, _)| !p.is_component_region(exact_plan::RegionsId(*i as u32)))
        .peekable();
    let regions = if !has_components && ordinary.peek().is_none() {
        None
    } else if panels && windows {
        Some("tab_regions_with")
    } else if panels {
        Some("tab_regions_without_windows")
    } else if ordinary.any(|(_, r)| r.kind == exact_plan::RegionKind::Each) {
        Some("keyed_regions_with")
    } else {
        Some("regions_with")
    };
    let mut options = String::new();
    if any || p.router.is_some() {
        out.push_str(exact_plan::code_links::TAB_STACK_READS);
    }
    if any || has_components {
        out.push_str(exact_plan::code_links::COMPONENT_CALLS);
    }
    if any || has_components || exact_core_plan::refreshes_leaves(p) {
        out.push_str(exact_plan::code_links::LEAF_REFRESH);
    }
    if exact_core_plan::rows_beside(p) {
        options.push_str(".with_rows_beside()");
    }
    if regions.is_some() && exact_core_plan::needs_conditional_descriptions(p) {
        options.push_str(".with_descriptions()");
    }
    if exact_core_plan::paragraph_regions(p) {
        write!(options, ".with_paragraphs::<{rows}>()").unwrap();
    }
    let regions = match regions {
        None => "None".to_owned(),
        Some(with) if delivers => {
            let occurrences = if panels { "tabs" } else { "rows" };
            let fed = (delivered.iter())
                .map(|(region, resource)| format!("{region} => Some({resource}), "))
                .collect::<String>();
            let own = (delivered.iter())
                .map(|(region, _)| {
                    let row = &p.regions[*region as usize];
                    let (subject, key) = (p.code_at(row.subject), p.code_at(row.key));
                    format!("({region}, &{subject:?}, &{key:?}), ")
                })
                .collect::<String>();
            format!(
                "Some(exact_core_plan::delivering(exact_core_plan::RegionLinks {{ interval: |p| exact_core_plan::delivered_interval(p, &[{own}]), ..exact_core_plan::{with}::<{rows}>(){options} }}, |program, p, region, scope, kept| exact_core_plan::delivered_{occurrences}(program, p, region, scope, kept, |_, region| match region {{ {fed}_ => None }})))"
            )
        }
        Some(with) => format!("Some(exact_core_plan::{with}::<{rows}>(){options})"),
    };
    let mut edges = BTreeSet::new();
    let (mut styles, rotation_calls, pane_queries) = style_entries::<true>(
        p,
        &used_overflows,
        &mut edges,
        unread,
        choices,
        exact_core_plan::needs_offset_bases(used),
        terminal_surface,
        reach == Reach::Expressions,
        style_links,
        host,
        &mut sites.paint,
        |_, _, _, _| Some(()),
    )
    .unwrap_or_else(|| ("None".into(), false, false));
    if any || pane_queries {
        out.push_str(exact_plan::code_links::PANE_QUERIES);
    }
    if host == AdmissionHost::UIKit && !sites.paint.is_empty() {
        return Err(native::paint_refusal(p, &sites.paint).0);
    }
    let unread_filter = (sites.paint.iter()).any(|(_, site)| native::is_filter(p, site));
    if android && unread_filter {
        return Err(ANDROID_FILTER_REPAIR.into());
    }
    let game_send = exact_plan::GAME_SENDS
        .iter()
        .any(|name| has(&format!("send.{name}")));
    let mut data = "None".to_owned();
    if uses_data {
        let local = p
            .package_extensions()
            .values()
            .any(|pkg| pkg.starts_with("local/"));
        let activity = has("send.startActivity")
            || has("send.updateActivity")
            || has("send.endActivity")
            || has("send.commitTextRange");
        let link = if local || public_account {
            "SOURCES"
        } else if !has("opcode.Send") {
            "READS"
        } else {
            let call_sends = has("send.sources") || has("send.@share") || game_send || activity;
            match (call_sends, has("send.scheduled")) {
                (true, true) => "SOURCES",
                (true, false) => "CALL_SENDS",
                (false, true) => "SCHEDULED_HTTP_SENDS",
                (false, false) => "HTTP_SENDS",
            }
        };
        let mut selectors = String::new();
        if public_account {
            selectors.push_str(".with_public_account()");
            if !exact_core_plan::secret_header_names(p).is_empty() {
                selectors.push_str(".with_accounts()");
            }
        }
        let mut families = p.resources.iter().filter(|r| r.each.len != 0);
        if families.any(|r| p.fetch_named(p.str(r.source)).is_none()) {
            selectors.push_str(".with_members()");
        } else if has("resources.each") {
            selectors.push_str(".with_http_members()");
        }
        development::source_readers(&mut selectors, p, &admission);
        if terminal_surface && has("resource.exactSurface") {
            selectors.push_str(".with_terminal_surface()");
        }
        if has("resource.exactTime")
            || has("resource.exactDelivery")
            || has("resource.exactActivities")
            || has("resource.placedWidgets")
            || has("resource.exactFrames")
            || (!terminal_surface && has("resource.exactSurface"))
            || activity
        {
            selectors.push_str(".with_host_facts()");
        }
        // The window's page also tells a live read when nothing is on screen.
        if has("resource.exactPage") || host == AdmissionHost::AppKit && p.has_live_sources() {
            selectors.push_str(".with_page()");
        }
        data = if !selectors.is_empty() {
            format!("Some(const {{ &exact_core_plan::{link}{selectors} }})")
        } else {
            format!("Some(exact_core_plan::{link})")
        };
    }
    let link = match exact_core_plan::needs_failure_records::<{ u32::MAX }>(p, used) {
        true if !p.refusals.is_empty() => "exact_core_fetch::REFUSAL_FIELDS",
        true => "exact_core_fetch::FAILURE_RECORDS",
        false => "exact_core_fetch::FETCHES",
    };
    let chosen = || p.fetches.iter().any(|row| p.fetch_server(&row).is_some());
    let link = match reach == Reach::Development || chosen() {
        true => format!("{WITH_SERVERS}({link})"),
        false => link.into(),
    };
    let link = if p.resource_pages.iter().any(|page| {
        p.fetch_named(p.str(p.resources[page.resource.0 as usize].source))
            .is_some()
    }) {
        format!("exact_core_fetch::with_pages({link})")
    } else {
        link
    };
    let fetches = match (p.fetches.is_empty(), delivers) {
        (true, _) => "None".to_owned(),
        (_, false) => format!("Some({link})"),
        (_, true) => {
            let asks = Vec::from_iter(resources).join(" | ");
            format!(
                "Some(exact_core_fetch::listing({link}, |p, row, ty, body, held| exact_core_fetch::listed(p, row, ty, body, held, |_, resource| matches!(resource, {asks}))))"
            )
        }
    };
    let mut theme = linked_theme(p);
    if reach == Reach::Development {
        native::read_values(host, with_images, &mut styles, &mut theme);
    }
    use exact_core_plan as plan;
    let (native_mask, property_words) = match native_target.and_then(|t| t.scene_admission) {
        Some(admission) => (
            plan::native_tables::selection_for_native(p, admission),
            plan::needs_property_words_for(p, true),
        ),
        None => (
            plan::native_tables::selection(p),
            plan::needs_property_words(p),
        ),
    };
    let selection = has("style.user_select");
    let paragraphs = selection && exact_core_plan::uses_selectable_paragraph(p, host);
    let groups =
        selection && exact_core_plan::uses_selection_group(p, host == AdmissionHost::UIKit);
    let native_mask = native_mask | u8::from(groups) * plan::native_tables::PRESENTATION;
    let vertical = matches!(host, AdmissionHost::AppKit | AdmissionHost::UIKit)
        && (any || has("style.writing_mode"));
    let restart = has("command.restartSession");
    let native =
        if !restart && !vertical && native_mask == 0 && !paragraphs && !groups && !sheet_headers {
            "None".to_owned()
        } else {
            let mut tables =
                format!("exact_core_plan::native_tables::NativeTables::select::<{native_mask}>()");
            if restart {
                tables.push_str(".with_session_restart()");
            }
            if vertical {
                tables.push_str(".with_vertical_text()");
            }
            if paragraphs || groups {
                write!(tables, ".with_selection({paragraphs}, {groups})").unwrap();
            }
            if sheet_headers {
                tables.push_str(".with_sheet_headers()");
            }
            format!("Some(const {{ &{tables} }})")
        };
    // The text and field paint that only this plan's own link can hold.
    let mut own = String::new();
    let canvas = host == AdmissionHost::AndroidCanvas;
    if plan::field_decorations(p) {
        own += &decorations::field(p, host)?;
    }
    if (canvas || matches!(host, AdmissionHost::UIKit | AdmissionHost::AppKit))
        && plan::atom_faces(p)
    {
        if canvas {
            atoms::check_canvas_atoms(p, tier2)?;
        }
        own += &atoms::field(p)?;
    }
    let placed =
        host == AdmissionHost::AppKit && plan::native_tables::plan_uses_menu_placement(p, "status");
    if !own.is_empty() || placed || visible {
        let base = if panels { "TAB_COLUMNS" } else { "COLUMNS" };
        own = format!("exact_core_plan::ColumnLink {{ {own}..exact_core_plan::{base} }}");
        if visible {
            own.push_str(if android {
                ".with_canvas_visibility()"
            } else {
                ".with_apple_visibility()"
            });
        }
        own = match placed {
            true => format!("Some(&const {{ {own}.with_status_items() }})"),
            false => format!("Some(&{own})"),
        };
    }
    let columns = match (columns, panels) {
        _ if !own.is_empty() => own.as_str(),
        (_, true) => "Some(&exact_core_plan::TAB_COLUMNS)",
        (true, false) => "Some(&exact_core_plan::COLUMNS)",
        _ => "None",
    };
    let style_column = selected(
        terminal_surface,
        "Some(exact_core_plan::StyleColumn::Terminal)",
    );
    let edges: Vec<_> = edges.into_iter().collect();
    let clipboard = native::clipboard_admission_link(p);
    use exact_plan::EventKind::{
        Scroll, Scrolldragend, Scrolldragstart, Scrollend, Scrollsnapchange,
    };
    let mut property_mask =
        layout_mask | (choices & KEYWORDS) | providers | rows | plan::native_bar(p) | plan::tabs(p);
    let mut select = |bit, needed| {
        if needed {
            property_mask |= bit;
        }
    };
    select(plan::GUARD_CALLS, rotation_calls);
    select(plan::PROPERTY_WORDS, property_words);
    select(plan::LISTS, has("node.List"));
    select(plan::WINDOWS, windows);
    select(
        plan::SCROLL_ACTIONS,
        p.handlers.iter().any(|h| {
            matches!(
                h.event,
                Scroll | Scrollend | Scrolldragstart | Scrolldragend | Scrollsnapchange
            )
        }) || plan::presentation::has_swipe_toggles(p),
    );
    select(plan::DELIVERED, delivers);
    select(plan::PAINT_ORDER, plan::needs_paint_order(used));
    select(
        plan::VIEWPORT_MINIMA,
        has(plan::POSITIONED_VIEWPORT_GEOMETRY),
    );
    select(plan::TIMERS, !p.timers.is_empty());
    select(plan::PAGINATED, !p.resource_pages.is_empty());
    select(plan::DECODE_COMPONENTS, p.uses_components_format());
    let apple = matches!(host, AdmissionHost::UIKit | AdmissionHost::AppKit);
    select(
        plan::HOST_COMMANDS,
        plan_uses_host_commands(p)
            || game_send
            || apple && (has("command.openURL.reply") || has("command.canOpenURL"))
            || (apple || android) && has("command.showPicker")
            || android && plan::any_command(p, |name, n| plan::frame_command(name, n as usize))
            || (android || apple)
                && (plan_uses_element_scroll(p)
                    || leaves_app
                    || has("command.fastSeek")
                    || has("command.captureScreenshot")
                    || has("command.motion")
                    || has("command.requestPictureInPicture")
                    || has("command.exitPictureInPicture"))
            || apple && (has("send.commitTextRange") || has("send.@share"))
            || apple && plan::document_commands_required(p)
            || host == AdmissionHost::AppKit
                && (has("command.saveFile.text")
                    || plan_closes_window(p)
                    || plan::lists::uses_selection(p)),
    );
    select(plan::ROOT_FONT, plan::sets_root_font(used));
    let mut decoder = native::decoder_link(p, property_mask, reach);
    if matches!(reach, Reach::Expressions | Reach::Updates) {
        let own = exact_core_plan::kinds(p, used).join(" ");
        write!(decoder, "{}{own:?})", exact_plan::code_links::KINDS).unwrap();
    }
    if reach == Reach::Development || styles.contains(style_entries::ACCENT_READER) {
        out.push_str(exact_plan::code_links::ACCENT_ROLES);
    }
    writeln!(
        out,
        "    product: Some(&exact_core_plan::Product {{ flex: {flex}, grid: {grid}, buttons: {buttons}, bound_edges: &{edges:?} }}),\n    clipboard: {clipboard},\n    property_mask: {property_mask},\n    decoder: exact_core_plan::Decoder::{decoder},\n    style_column: {style_column},\n    uikit_row_inset: None,\n    run: {run},\n    layout: {layout},\n    routes: {routes},\n    regions: {regions},\n    clips: {clips},\n    styles: {styles},\n    data: {data},\n    fetches: {fetches},\n    theme: {theme},\n    columns: {columns},\n    native: {native},\n}}\n}}"
    )
    .unwrap();
    if out.contains(exact_plan::code_links::TEXT_FIT) {
        native::shrink_text(&mut out);
    }
    Ok((out, uses_data, property_mask))
}

pub use canvas_visibility as apple_visibility;

/// Literal measurement boxes already hide through the passive text projection.
pub fn canvas_visibility(plan: &Plan) -> bool {
    if exact_core_plan::visibility::fades(plan) {
        return true;
    }
    let mut index = Default::default();
    let mounts: exact_core_plan::Mounts<'_> = exact_core_plan::Mounts::new(plan, &mut index);
    let leaf = exact_core_plan::leaf_test(plan);
    let passive = mounts.hidden_content(&leaf);
    plan.nodes.iter().enumerate().any(|(i, node)| {
        exact_core_plan::node_bindings(plan, &node)
            .any(|b| exact_core_plan::visibility::declaration(&b))
            && !passive(exact_plan::NodesId(i as u32))
    })
}
