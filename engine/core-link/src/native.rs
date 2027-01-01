use super::{
    link_product, Admission, AdmissionHost, Reach, StyleColumn, StyleReader,
    DYNAMIC_LITERAL_COLOURS,
};
use exact_core_plan::{AdmissionSite, BindingKey};
use exact_kernel_style::StyleId;
use exact_plan::{BindingsId, BindingsRow, NodesId, Plan};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

/// The declarations of a computed style that the product's own parser reads.
pub(super) fn product_forms(
    plan: &Plan,
    binding: &BindingsRow,
    links: super::Links,
) -> Option<Vec<(exact_plan::Value, exact_core_plan::Declaration)>> {
    exact_core_plan::guarded_forms::<{ super::STYLE_CHOICES }>(plan, binding, links.styles?.parse)
}

/// A Rust expression for the plan's runtime links. Matching the complete
/// wire body prevents a different plan's operand from selecting stale code.
pub fn emit(p: &Plan) -> Result<String, String> {
    emit_current(p, false, false, false)
}

/// Emit product-scoped runtime links for a host whose scene catalogue carries
/// image nodes and sources (`exact_canvas_images`), even when the build tool
/// itself is compiled without that cfg.
pub fn emit_images(p: &Plan) -> Result<String, String> {
    emit_current(p, true, false, false)
}

/// Emit product-scoped Tier-2 runtime links selecting `driver_*_tier2` for `p`'s exact
/// solver set (`LLP 1236.000` D1, `P9`, `P18`).
pub fn emit_tier2(p: &Plan) -> Result<String, String> {
    emit_current(p, false, true, false)
}

/// Emit product-scoped Tier-2 runtime links with image nodes enabled (`LLP 1236.000` D1).
pub fn emit_images_tier2(p: &Plan) -> Result<String, String> {
    emit_current(p, true, true, false)
}

// The Android build uses the general emitters. Its compiled configuration
// selects the canvas tables. An explicit terminal or Apple target takes precedence.
fn emit_current(p: &Plan, images: bool, tier2: bool, development: bool) -> Result<String, String> {
    let canvas = (cfg!(exact_native)
        && AdmissionHost::CURRENT.presenter() == AdmissionHost::AndroidCanvas)
        .then_some(NativeTarget {
            host: AdmissionHost::CURRENT,
            scene_admission: None,
        });
    let images = images || exact_core_plan::IMAGE_NODES;
    emit_for(p, false, images, tier2, canvas, false, development).map(|(src, _)| src)
}

/// Generate canvas links on a build host without Android configuration flags.
pub fn emit_android(p: &Plan) -> Result<String, String> {
    let canvas = NativeTarget {
        host: AdmissionHost::AndroidCanvas,
        scene_admission: None,
    };
    emit_for(p, false, false, false, Some(canvas), false, false).map(|(src, _)| src)
}

/// Emit product-scoped links for a target native archive whose `exact_native` /
/// `exact_scene_admission` cfgs are known at build time (independent of the host tool's cfgs).
pub fn emit_native(
    p: &Plan,
    with_images: bool,
    tier2: bool,
    native: bool,
    scene_admission: bool,
) -> Result<String, String> {
    emit_native_with_colours(p, with_images, tier2, native, scene_admission, false)
}

/// Like [`emit_native`], optionally forcing literal-colour admission (`literal_colours = true`)
/// for target archives compiled with `--cfg exact_no_scene_colours` (`LLP 1252` D2.2).
pub fn emit_native_with_colours(
    p: &Plan,
    images: bool,
    tier2: bool,
    native: bool,
    scene: bool,
    colours: bool,
) -> Result<String, String> {
    let target = native.then_some(NativeTarget {
        scene_admission: Some(scene),
        host: AdmissionHost::Portable,
    });
    emit_for(p, false, images, tier2, target, colours, false).map(|(src, _)| src)
}

#[derive(Clone, Copy)]
pub(super) struct NativeTarget {
    pub scene_admission: Option<bool>,
    pub host: AdmissionHost,
}

// Both Apple archives use literal colours. Development builds select the
// same presenters as release builds and supply their own expression bodies.
macro_rules! apple_emitter {
    ($name:ident, $host:ident, $development:literal) => {
        pub fn $name(
            p: &Plan,
            with_images: bool,
            tier2: bool,
            native: bool,
            scene_admission: bool,
        ) -> Result<String, String> {
            let target = Some(NativeTarget {
                scene_admission: native.then_some(scene_admission),
                host: AdmissionHost::$host,
            });
            emit_for(p, false, with_images, tier2, target, true, $development).map(|(src, _)| src)
        }
    };
}

apple_emitter!(emit_uikit, UIKit, false);
apple_emitter!(emit_uikit_development, UIKit, true);
apple_emitter!(emit_appkit, AppKit, false);
apple_emitter!(emit_appkit_development, AppKit, true);

/// Check AppKit product admission without formatting Rust link source.
pub fn admit_appkit(p: &Plan, images: bool, native: bool, scene: bool) -> Result<(), String> {
    admit_appkit_with_sites(p, images, native, scene, &mut ProductGaps::default())
}

pub fn admit_appkit_with_sites(
    p: &Plan,
    images: bool,
    native: bool,
    scene: bool,
    sites: &mut ProductGaps,
) -> Result<(), String> {
    let target = Some(NativeTarget {
        scene_admission: native.then_some(scene),
        host: AdmissionHost::AppKit,
    });
    let reach = Reach::Development;
    link_product::<false>(p, false, images, false, target, true, reach, false, sites).map(drop)
}

/// Return the generated links and their property mask for archive selection.
pub fn emit_apple_with_sites(
    p: &Plan,
    images: bool,
    tier2: bool,
    host: AdmissionHost,
    scene_admission: Option<bool>,
    reach: Reach,
    gaps: &mut ProductGaps,
) -> Result<(String, u32), String> {
    emit_apple_product(p, images, tier2, host, scene_admission, reach, false, gaps)
}

/// An App Intent consumes the tools table at packaging. Keep its entry points visible to every link analysis.
pub fn emit_apple_product(
    p: &Plan,
    images: bool,
    tier2: bool,
    host: AdmissionHost,
    scene_admission: Option<bool>,
    reach: Reach,
    intents: bool,
    gaps: &mut ProductGaps,
) -> Result<(String, u32), String> {
    let target = Some(NativeTarget {
        host,
        scene_admission,
    });
    link_product::<true>(p, false, images, tier2, target, true, reach, intents, gaps)
        .map(|(src, _, mask)| (src, mask))
}

const fn android_unit<const ROWS: u32, const PREVIEW: bool>(
    base: super::StyleUnit,
) -> super::StyleUnit {
    super::StyleUnit {
        parse: super::open_colours::android,
        paint: Some(&const { super::links::loader_paint::<ROWS, PREVIEW>().picture_filters() }),
        ..base
    }
}

pub const ANDROID_STYLES: super::Links = {
    use super::{dynamic, Links, BOUND_ROWS};
    const BASE: Links = dynamic(StyleColumn::Web);
    Links {
        columns: Some(&const { BASE.columns.unwrap().with_canvas_visibility() }),
        styles: Some(&const { android_unit::<BOUND_ROWS, true>(*BASE.styles.unwrap()) }),
        ..BASE
    }
};

/// The links of a check for Android. A build selects the image host by its plan.
pub const fn android_target() -> super::Links {
    use super::{dynamic_images, links::IMAGE_ROWS, Links};
    const BASE: Links = dynamic_images(StyleColumn::Web);
    Links {
        columns: Some(&const { BASE.columns.unwrap().with_canvas_visibility() }),
        styles: Some(&const { android_unit::<IMAGE_ROWS, false>(*BASE.styles.unwrap()) }),
        ..BASE
    }
}

pub(super) fn product_styles(
    terminal_surface: bool,
    literal_colours: bool,
    host: AdmissionHost,
) -> super::Links {
    use super::{column_links, terminal, APPKIT_LITERAL_COLOURS, BOUND_ROWS};
    match (terminal_surface, literal_colours, host) {
        (true, _, _) => terminal(),
        // Computed choices use the parser directly. Give it the same column as the Android session.
        (_, false, AdmissionHost::AndroidCanvas) => ANDROID_STYLES,
        (_, false, _) => {
            column_links::<BOUND_ROWS, true>(exact_kernel_style::style::metrics::column())
        }
        (_, true, AdmissionHost::AppKit) => APPKIT_LITERAL_COLOURS,
        (_, true, AdmissionHost::UIKit) => DYNAMIC_LITERAL_COLOURS.in_column(StyleColumn::Ios),
        _ => DYNAMIC_LITERAL_COLOURS,
    }
}

/// The calculations of a declaration: one, or the two axes of a `translate`.
pub(super) fn math_sources(d: &super::Declaration) -> Vec<super::style::math::Source> {
    let ids: &[u32] = match d {
        super::Declaration::Set(super::StyleValue::Math(id)) => std::slice::from_ref(id),
        super::Declaration::Paint(op) => match &op.value {
            super::paint::PaintValue::Math(ids) => ids,
            _ => &[],
        },
        _ => &[],
    };
    ids.iter()
        .map(|&id| super::style::math::Source::Dimension(id))
        .collect()
}

pub(super) fn named_reader(
    named: bool,
    scaled: bool,
    lengths: bool,
    body: bool,
    scalar: bool,
) -> &'static str {
    match (named, lengths, body) {
        (_, true, _) if scaled => "named: Some(exact_core::style_ir::named::SCALED_WITH_LENGTHS), ",
        (_, false, _) if scaled => "named: Some(exact_core::style_ir::named::SCALED_STYLES), ",
        (true, true, _) => "named: Some(exact_core::style_ir::named::WITH_LENGTHS), ",
        (false, true, _) => "named: Some(exact_core::style_ir::named::LENGTHS_ONLY), ",
        (true, false, _) => "named: Some(exact_core_plan::NAMED_STYLES), ",
        (false, false, true) => "named: Some(exact_core::style_ir::named::BODY_READERS), ",
        _ if scalar => "",
        _ => "named: None, ",
    }
}

pub(super) fn style_choices(p: &Plan) -> u32 {
    exact_core_plan::guard_calls(p)
        | exact_core_plan::display_toggles(p)
        | exact_core_plan::optional_displays(p)
        | exact_core_plan::position_choices(p)
}

/// The styles reached by the plan's computed bindings, lowered before product link.
pub fn linked_styles(p: &Plan) -> Option<String> {
    super::style_entries::<true>(
        p,
        &exact_core_plan::bound_overflows(p).0,
        &mut BTreeSet::new(),
        exact_core_plan::unread_rows(p),
        style_choices(p),
        exact_core_plan::needs_offset_bases(&super::DYNAMIC.admit(p).ok()?.used),
        false,
        false,
        super::DYNAMIC,
        AdmissionHost::CURRENT,
        &mut Vec::new(),
        |_, _, _, _| Some(()),
    )
    .map(|(styles, _, _)| styles)
}

fn update_literal(host: AdmissionHost) -> exact_core_plan::StyleLink {
    product_styles(false, true, host).styles.unwrap().parse
}

/// Omit a literal case only if the installed reader gives the same
/// declaration as the full product linker.
pub fn reads_update_length(plan: &Plan, binding: &BindingsRow) -> bool {
    reads_apple_length(plan, binding, AdmissionHost::UIKit)
}

fn reads_apple_length(plan: &Plan, binding: &BindingsRow, host: AdmissionHost) -> bool {
    let Some(v) = exact_core_plan::literal_value(plan, binding) else {
        return false;
    };
    exact_core_plan::update_lengths::parse(plan, binding, &v)
        .is_some_and(|d| update_literal(host)(plan, binding, &v) == Some(d))
}

pub fn each_uikit_style(
    p: &Plan,
    visit: &mut dyn FnMut(BindingsId, &str, Option<StyleReader>),
) -> Result<(), String> {
    each_apple_style(p, AdmissionHost::UIKit, visit)
}

/// A release with the full expression evaluator also links guard calls
/// and the reader for literal lengths.
pub fn each_appkit_style(
    p: &Plan,
    any_expression: bool,
    visit: &mut dyn FnMut(BindingsId, &str),
) -> Result<(), String> {
    let mut last = None;
    let mut covered = false;
    each_apple_style(p, AdmissionHost::AppKit, &mut |id, key, reader| {
        if last != Some(id) {
            last = Some(id);
            covered =
                any_expression && reads_apple_length(p, &p.binding(id), AdmissionHost::AppKit);
        }
        match reader {
            None if covered => {}
            Some(StyleReader::GuardCalls) if any_expression => {}
            _ => visit(id, key),
        }
    })
}

/// Visit generated cases and selected reader keys before coalescing identical arms.
/// A calculation is identified by its own operations. Table indices depend
/// on which other declarations the product links.
fn each_apple_style(
    p: &Plan,
    host: AdmissionHost,
    visit: &mut dyn FnMut(BindingsId, &str, Option<StyleReader>),
) -> Result<(), String> {
    use super::{style::math, style_entries};
    let mut gaps = Vec::new();
    let links = product_styles(false, true, host);
    if let Some(issue) = length_refusals(p, links).next() {
        return Err(format!("{} {}", issue.message, issue.repair));
    }
    let result = style_entries::<false>(
        p,
        &exact_core_plan::bound_overflows(p).0,
        &mut BTreeSet::new(),
        exact_core_plan::unread_rows(p),
        style_choices(p),
        false,
        false,
        false,
        links,
        host,
        &mut gaps,
        |index, case, math, reader| {
            let id = BindingsId(index as u32);
            if let Some(source) = math {
                let b = p.binding(id);
                let mut key = format!("{} {} {case}", b.id, b.written);
                let mut ops = Vec::new();
                source.lower(&mut ops)?;
                for op in ops {
                    key.push_str(&math::format_op(op));
                }
                visit(id, &key, reader);
            } else {
                visit(id, case, reader);
            }
            Some(())
        },
    );
    if !gaps.is_empty() {
        return Err(paint_refusal(p, &gaps).0);
    }
    result
        .map(drop)
        .ok_or_else(|| "Cannot link Apple style values. Rebuild the plan.".into())
}

/// Android supplies its native selection via the tool's own build configuration.
pub fn emit_module_development(p: &Plan, images: bool, tier2: bool) -> Result<String, String> {
    emit_current(p, images, tier2, true)
}

/// Select the reader for replacement plans before compiling the product.
pub fn enable_plan_updates(links: &mut String) {
    use exact_plan::code_links::*;
    if links.starts_with(header(false)) {
        links.replace_range(..header(false).len(), header(true));
    } else {
        assert!(links.starts_with(header(true)), "regenerate the core links");
    }
    for marker in [
        FAMILY_HEADINGS,
        SWIPE_GROUPS,
        BOTTOM_BAR,
        FENCED_SENDS,
        INLINE_SIDES,
        GRID_ROWS,
        ITEM_ORDER,
        SAFE_ALIGNMENT,
        FIXED_BOXES,
        OUT_OF_FLOW,
        DIALOG_ROWS,
        LAYOUT_READS,
        PANE_QUERIES,
        TAB_STACK_READS,
        COMPONENT_CALLS,
        LEAF_REFRESH,
        NATIVE_SLOTS,
        POINTER_CAPTURE,
        TEXT_FIT,
        TEXT_TRANSFORM,
        HYPHENS,
        NUMERALS,
        VIEW_TIMELINES,
        KEYFRAME_WIRE,
        FACE_OPTIONS,
        TEXT_SIZE_LIMIT,
        DECORATION_INK,
        TEXT_LANGUAGE,
        REREADS,
        SHARED_ANSWERS,
        FORMAT_HOURS,
        FIRST_DAY,
        REQUEST_BODIES,
        LIVE_TIME,
        VISIBILITY_MOTION,
        VISIBILITY_KEYFRAMES,
        TRANSITIONS,
        LOCALE_CHOICE,
        FULL_DATES,
        FILE_SIZES,
        ACCENT_ROLES,
        THEME_MODES,
        VISIT_VISIBLE,
        VISIT_STATUS,
        CODE_SHAPES,
    ] {
        if !links.contains(marker) {
            links.insert_str(header(true).len(), marker);
        }
    }
    if !links.contains(WITH_SERVERS) {
        for link in ["REFUSAL_FIELDS", "FAILURE_RECORDS", "FETCHES"] {
            let link = format!("exact_core_fetch::{link}");
            *links = links.replace(&link, &format!("{WITH_SERVERS}({link})"));
        }
    }
    // A replacement can introduce a table even without any style bindings.
    use exact_core_layout::{solver_link, FlexMode};
    if links.contains(crate::layout::TEXT_DRIVER) {
        enable_text_updates(links);
    }
    for flex in [FlexMode::Off, FlexMode::Rows, FlexMode::Full] {
        for buttons in [false, true] {
            for tier2 in [false, true] {
                let old = solver_link(flex, false, buttons, tier2);
                if links.contains(old) {
                    *links = links
                        .replace(old, solver_link(flex, true, buttons, tier2))
                        .replace("grid: false", "grid: true");
                }
            }
        }
    }
    shrink_text(links);
}

fn enable_text_updates(links: &mut String) {
    use exact_core_layout::{solver_link, FlexMode};
    // The fixed text driver has no session and an empty set of compiled bodies.
    let start = links.find(STATIC_BODIES).expect("fixed text bodies");
    let end = links.find("    opcodes:").expect("product opcodes");
    links.replace_range(
        start..end,
        "exact_core_plan::Links {\n    body: exact_core_plan::Bodies::LITERAL_STRINGS,\n",
    );
    let mask = links
        .split_once("property_mask: ")
        .unwrap()
        .1
        .split_once(',')
        .unwrap()
        .0;
    let general = (mask.parse::<u32>().unwrap() & !exact_core_plan::TEXT_ROOT)
        | exact_core_plan::PROPERTY_WORDS;
    *links = links
        .replace(
            crate::layout::TEXT_DRIVER,
            solver_link(FlexMode::Off, true, false, false),
        )
        .replace("grid: false", "grid: true")
        .replace("run: None,", "run: Some(exact_core_eval::run),")
        .replace(
            &format!("property_mask: {mask},"),
            &format!("property_mask: {general},"),
        )
        .replace(
            &format!("({mask}, PAGED_CODE"),
            &format!("({general}, PAGED_CODE"),
        );
}

/// Measure text so that a line can shrink to its box.
pub(super) fn shrink_text(links: &mut String) {
    *links = links.replace(
        "exact_core_layout::with_typography",
        "exact_core_layout::with_text_fit",
    );
}

/// An Apple development archive parses style values and theme colours from the plan it
/// opens, as the shared host does. An edited value then leaves these links as they were.
pub(super) fn read_values(
    host: AdmissionHost,
    images: bool,
    styles: &mut String,
    theme: &mut String,
) {
    let mac = host == AdmissionHost::AppKit;
    if !mac && host != AdmissionHost::UIKit {
        return;
    }
    for (link, field) in [(styles, "styles"), (theme, "theme")] {
        if link != "None" {
            *link = format!("exact_core_link::apple_development({mac}, {images}).{field}");
        }
    }
}

pub(super) fn body_links(p: &Plan, session: bool, any: bool) -> Result<String, String> {
    let mut out = String::from(exact_plan::code_links::header(any || p.needs_code_paging()));
    if any || p.shares_code_shapes() {
        out.push_str(exact_plan::code_links::CODE_SHAPES);
    }
    let mut bodies = BTreeSet::new();
    if session {
        p.each_step_body(&mut |row| {
            if row.len > 0 {
                bodies.insert(p.code_at(row));
            }
        });
    }
    // Local packages can relocate every string operand without changing a host feature.
    // Validate the same code as a release, then resolve it from the current plan on boot.
    if session && any {
        for bytes in bodies {
            exact_core_eval::lower(&bytes)?;
        }
        // An edit can make an action long enough to be shared instead of copied into its callers.
        writeln!(out, "// {}", exact_plan::code_links::ACTION_CALLS).unwrap();
        out.push_str("exact_core_plan::Links {\n    body: exact_core_plan::Bodies { admits: None, lower: exact_core_eval::lower },\n    opcodes: exact_core_eval::supports,\n");
        return Ok(out);
    }
    let shares = exact_core_eval::shares(p);
    if bodies.len() > 4_096 || bodies.iter().map(|b| b.len()).sum::<usize>() > 262_144 {
        capped_bodies(p, &mut out, bodies, shares)?;
    } else {
        static_bodies(p, &mut out, bodies, shares)?;
        out.push_str("    fn admits_body(wire: &[u8]) -> bool { linked(wire).is_some() }\n");
        out.push_str(BODY_LINK);
        out.push_str("        if let Some(steps) = linked(wire) { return Ok(steps.to_vec()); }\n");
    }
    out.push_str("        Err(\"unlinked Contract body; regenerate the evaluator links\".into())\n    } },\n    opcodes: |_| true,\n");
    Ok(out)
}

const BODY_LINK: &str = "exact_core_plan::Links {\n    body: exact_core_plan::Bodies { admits: Some(admits_body), lower: |wire| {\n";

const STATIC_BODIES: &str =
    "    fn linked(wire: &[u8]) -> Option<&'static [exact_core_eval::Step]> {\n";

fn static_bodies(
    plan: &Plan,
    out: &mut String,
    bodies: BTreeSet<exact_plan::CodeSlice<'_>>,
    shares: bool,
) -> Result<(), String> {
    // Thousands of overlapping patterns exhaust rustc's pattern checker.
    let indexed = bodies.len() > 256;
    let mut natives = exact_core_eval::native::link::Functions::default();
    let start = out.len();
    out.push_str(STATIC_BODIES);
    out.push_str(if indexed {
        "        static BODIES: &[(&[u8], &[exact_core_eval::Step])] = &[\n"
    } else {
        "        match wire {\n"
    });
    for bytes in bodies {
        if indexed {
            write!(out, "            (b\"{}\", ", bytes.escape_ascii()).unwrap();
        } else if bytes.len() > 256 {
            // Slice patterns recurse once per byte. Compare long bodies in a guard.
            write!(
                out,
                "        _ if wire == b\"{}\" => Some(",
                bytes.escape_ascii()
            )
            .unwrap();
        } else {
            write!(out, "        {bytes:?} => Some(").unwrap();
        }
        exact_core_eval::write_linked_body(&bytes, Some(plan), shares, &mut natives, out)?;
        out.push_str("),\n");
    }
    out.push_str(if indexed {
        r#"        ];
        BODIES.binary_search_by(|(bytes, _)| (*bytes).cmp(wire)).ok().map(|i| BODIES[i].1)
    }
"#
    } else {
        "        _ => None,\n        }\n    }\n"
    });
    let bodies = out.split_off(start);
    natives.write(out);
    out.push_str(&bodies);
    Ok(())
}

/// Large products keep one reference per handler instead of one per instruction.
/// Check membership before decoding so even a valid foreign operand is refused.
fn capped_bodies(
    plan: &Plan,
    out: &mut String,
    bodies: BTreeSet<exact_plan::CodeSlice<'_>>,
    shares: bool,
) -> Result<(), String> {
    let mut handlers = BTreeSet::new();
    for bytes in &bodies {
        exact_core_eval::resolve_symbols(bytes, Some(plan), |op, call, name| {
            let name = exact_core_eval::linked_name(op, name, shares);
            handlers.insert((op as u8, call.map(|f| f as u8), name));
        })?;
    }
    let exact_core::vm::bodies::Index {
        directory,
        data,
        hashed,
    } = exact_core::vm::bodies::encode(&bodies)?;
    writeln!(out, "    fn admits_body(wire: &[u8]) -> bool {{\n        exact_core::vm::bodies::contains::<{hashed}>(&{directory:?}, b\"{}\", wire)\n    }}", data.escape_ascii()).unwrap();
    out.push_str(BODY_LINK);
    out.push_str(
        r#"        if admits_body(wire) {
            return exact_core_eval::lower_linked(wire, |op, call| match (op as u8, call.map(|f| f as u8)) {
"#,
    );
    for (op, call, name) in handlers {
        writeln!(
            out,
            "                ({op}, {call:?}) => Some(exact_core_eval::{name}),"
        )
        .unwrap();
    }
    out.push_str("                _ => None,\n            });\n        }\n");
    Ok(())
}

pub(super) fn decoder_link(p: &Plan, property_mask: u32, reach: Reach) -> String {
    let open = reach == Reach::Expressions;
    let failures = !p.mutation_failures.is_empty();
    let mut decoder = if !(open || p.has_timer_delays()) {
        let name = if failures { "with_failures" } else { "new" };
        format!("{name}({property_mask}, PAGED_CODE)")
    } else {
        format!("with_timer_delays({property_mask}, PAGED_CODE, {failures})")
    };
    if !p.declared_defaults().is_empty() {
        decoder.push_str(exact_plan::code_links::FIELD_DEFAULTS);
    }
    if open || p.populated_tables_mask() & exact_plan::table_id::FUNCTION_MASK != 0 {
        decoder.push_str(exact_plan::code_links::FUNCTIONS);
    }
    if !p.refusals.is_empty() {
        decoder.push_str(".with_refusals()");
    }
    if p.has_live_sources() {
        decoder.push_str(exact_plan::code_links::LIVE_READS);
    }
    if p.has_timeouts() {
        decoder.push_str(exact_plan::code_links::TIMEOUTS);
    }
    decoder
}

pub(super) fn clipboard_admission_link(plan: &Plan) -> &'static str {
    if plan
        .modules
        .iter()
        .any(|row| exact_core_plan::clipboard_module(plan, row))
    {
        "Some(exact_core_plan::admit_clipboard::<true>)"
    } else if ["copyText", exact_core_plan::COPY_IMAGE]
        .iter()
        .any(|&command| {
            plan.strings.iter().any(|name| name == command)
                && plan.module_named(command).is_none()
                && exact_core_plan::any_command(plan, |name, argc| name == command && argc == 1)
        })
    {
        "Some(exact_core_plan::admit_clipboard::<false>)"
    } else {
        "None"
    }
}

/// Whether the compiled app needs the built-in clipboard writer and grants its use.
pub fn clipboard_writer(
    plan: &exact_plan::Plan,
    manifest: &serde_json::Value,
) -> Result<bool, String> {
    if !exact_core_plan::clipboard_writer_required(plan) {
        return Ok(false);
    }
    if exact_core_plan::any_command(plan, |name, argc| {
        argc != 1 && exact_core_plan::clipboard_command(plan, name)
    }) {
        return Err("copyText takes one text argument".into());
    }
    let granted = manifest
        .get("grants")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .any(|v| v.as_str() == Some("clipboard.write"));
    if !granted {
        let command = if exact_core_plan::copy_image_required(plan) {
            "copyImage"
        } else {
            "copyText(text)"
        };
        return Err(format!(
            "{command} requires the clipboard.write grant in app.json"
        ));
    }
    Ok(true)
}

/// Read the app's grant only when its plan uses the clipboard writer.
pub fn app_clipboard_writer(plan: &Plan, manifest: &std::path::Path) -> Result<bool, String> {
    if !exact_core_plan::clipboard_writer_required(plan) {
        return Ok(false);
    }
    clipboard_writer(plan, &app_manifest(manifest)?)
}

/// The app's `app.json`, or null for an app without one.
pub fn app_manifest(path: &std::path::Path) -> Result<serde_json::Value, String> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(serde_json::Value::Null),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum IosArchive {
    Origin,
    Account,
    Standalone,
}

/// Use the archive's iOS column and literal colours even on macOS (P13).
pub fn admit_ios(plan: &Plan, with_images: bool) -> Result<Admission, String> {
    admit_ios_with_sites(
        plan,
        with_images,
        IosArchive::Origin,
        &mut ProductGaps::default(),
    )
}

/// The account archive opens its engine with the account door's sources (LLP 1172.026.006 §8).
pub fn admit_ios_account(plan: &Plan) -> Result<Admission, String> {
    let images = super::plan_uses_images(plan);
    admit_ios_with_sites(
        plan,
        images,
        IosArchive::Account,
        &mut ProductGaps::default(),
    )
}

pub fn admit_ios_with_sites(
    plan: &Plan,
    with_images: bool,
    archive: IosArchive,
    sites: &mut ProductGaps,
) -> Result<Admission, String> {
    admit_ios_product(plan, with_images, archive, false, sites)
}

pub fn admit_ios_product(
    plan: &Plan,
    with_images: bool,
    archive: IosArchive,
    intents: bool,
    sites: &mut ProductGaps,
) -> Result<Admission, String> {
    let links = DYNAMIC_LITERAL_COLOURS.in_column(StyleColumn::Ios);
    let mut links = super::split_readers(links, archive == IosArchive::Account);
    if archive == IosArchive::Standalone {
        links.native = Some(&super::NativeTables::UIKIT_WINDOW);
    }
    admit_product(
        plan,
        AdmissionHost::UIKit,
        links,
        with_images,
        archive != IosArchive::Origin,
        archive != IosArchive::Standalone,
        intents && archive == IosArchive::Standalone,
        sites,
    )
    .map(|(admission, _)| admission)
}

pub(super) fn admit_product(
    plan: &Plan,
    target: AdmissionHost,
    mut links: super::Links,
    with_images: bool,
    product: bool,
    collection: bool,
    intents: bool,
    sites: &mut ProductGaps,
) -> Result<(Admission, u32), String> {
    *sites = ProductGaps::default();
    if product {
        sites.calculations.extend(length_refusals(plan, links));
    }
    let host = target.presenter();
    if !matches!(host, AdmissionHost::UIKit | AdmissionHost::AppKit)
        && plan
            .bindings
            .unique_iter()
            .any(exact_core_plan::scales_font(plan))
    {
        return Err(
            "Only iOS and macOS support `-exact-scaled()`. Use `font-size=20` for a fixed size."
                .into(),
        );
    }
    if host == AdmissionHost::UIKit {
        sites
            .calculations
            .extend(crate::appkit::uikit_vertical_refusals(plan));
    }
    if !collection
        && matches!(host, AdmissionHost::UIKit | AdmissionHost::AppKit)
        && super::apple_visibility(plan)
    {
        links.columns = Some(super::apple_columns(host == AdmissionHost::AppKit));
    }
    let providers = provider_mask(host, plan);
    links.property_mask |= providers;
    if with_images {
        links.property_mask |= exact_core_plan::IMAGES;
    }
    let mut reported = Reports::new();
    let mut admission = links.admit_on(target, plan, |site, key| {
        if matches!(host, AdmissionHost::UIKit | AdmissionHost::AppKit) {
            let (count, sites) = reported.entry(key.into()).or_default();
            *count += 1;
            sites.insert(site);
        }
    })?;
    if collection {
        for key in ["command.openURL.reply", "command.canOpenURL"] {
            if let Some(&count) = admission.used.get(key) {
                admission.missing.insert(key.into(), count);
            }
        }
    }
    if intents && host == AdmissionHost::UIKit {
        admission.missing.remove("table.tools");
    }
    if matches!(host, AdmissionHost::UIKit | AdmissionHost::AppKit) && !admission.missing.is_empty()
    {
        super::check_decorations(plan, host)?;
    }
    if host == AdmissionHost::UIKit && admission.missing.contains_key("table.profiles") {
        super::check_atoms(plan)?;
    }
    reported.retain(|key, _| admission.missing.contains_key(key));
    if host == AdmissionHost::AppKit && !admission.missing.is_empty() {
        sites.appkit = Some(Box::new(AppkitGaps {
            missing: admission.missing.clone(),
            sites: reported
                .into_iter()
                .map(|(key, (_, ids))| (key, ids))
                .collect(),
        }));
    } else if host == AdmissionHost::UIKit && !sites.calculations.is_empty()
        || refused_filter(plan, |key| reported.get(key).map(|(_, sites)| sites))
    {
        sites.collect(plan, &admission.missing, reported);
        if !sites.paint.is_empty() && sites.other.is_empty() {
            return Err(paint_refusal(plan, &sites.paint).0);
        }
    }
    exact_core_plan::require_supported::<{ u32::MAX }>(&admission)?;
    if let Some(issue) = sites.calculations.first() {
        return Err(format!("{} {}", issue.message, issue.repair));
    }
    Ok((admission, providers))
}

pub(super) fn emit_for(
    p: &Plan,
    term: bool,
    images: bool,
    tier2: bool,
    target: Option<NativeTarget>,
    colours: bool,
    dev: bool,
) -> Result<(String, bool), String> {
    let mut sites = ProductGaps::default();
    let reach = if dev { Reach::Development } else { Reach::Plan };
    link_product::<true>(
        p, term, images, tier2, target, colours, reach, false, &mut sites,
    )
    .map(|(src, data, _)| (src, data))
}

pub(super) fn uses_open_srgb(
    host: AdmissionHost,
    id: StyleId,
    field: Option<exact_core_plan::paint::PaintField>,
) -> bool {
    use exact_core_plan::paint::PaintField as F;
    matches!(id, StyleId::TextColor | StyleId::TextDecorationColor)
        || matches!(
            field,
            Some(F::Background | F::PressBackgroundColor | F::CaretColor | F::Border(_))
        )
        || match host {
            AdmissionHost::AndroidCanvas => matches!(field, Some(F::Fill | F::Stroke)),
            _ => field == Some(F::GlassTint),
        }
}

pub(super) fn supports_open_paint(
    host: AdmissionHost,
    id: StyleId,
    field: Option<exact_core_plan::paint::PaintField>,
) -> bool {
    use exact_core_plan::paint::PaintField as F;
    field.is_some_and(F::supports_open_scalar)
        || host == AdmissionHost::AppKit && id == StyleId::PlaceholderColor
        || host == AdmissionHost::UIKit && field == Some(F::CaretColor)
        || matches!(host, AdmissionHost::AppKit | AdmissionHost::AndroidCanvas)
            && matches!(
                field,
                Some(F::Fill | F::Stroke | F::CaretColor | F::ColorScheme)
            )
}

pub const COMPUTED: &str = "style-binding.computed";
pub const FILTER_VALUE: &str = "value.style.filter";
pub type PaintGap = (&'static str, AdmissionSite);

/// Keep the archive's exact admission result for the build diagnostic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppkitGaps {
    pub missing: exact_core_plan::Counts,
    pub sites: BTreeMap<String, BTreeSet<AdmissionSite>>,
}

#[derive(Default)]
pub struct ProductGaps {
    pub calculations: Vec<PresenterRefusal>,
    pub appkit: Option<Box<AppkitGaps>>,
    pub paint: Vec<PaintGap>,
    pub other: Vec<(String, Option<AdmissionSite>)>,
}

// The census counts each call. One Send site can locate several calls of the same module.
type Reports = BTreeMap<String, (usize, BTreeSet<AdmissionSite>)>;

pub(super) fn is_filter(plan: &Plan, site: &AdmissionSite) -> bool {
    site.binding(plan)
        .is_some_and(|b| b.is_style(StyleId::Filter))
}

pub fn refused_filter<'a>(
    plan: &Plan,
    sites: impl Fn(&str) -> Option<&'a BTreeSet<AdmissionSite>>,
) -> bool {
    sites(FILTER_VALUE).is_some()
        || sites(COMPUTED).is_some_and(|group| group.iter().any(|s| is_filter(plan, s)))
}

impl ProductGaps {
    fn collect(&mut self, plan: &Plan, missing: &exact_core_plan::Counts, mut reported: Reports) {
        for (key, &count) in missing {
            let (covered, sites) = reported.remove(key).unwrap_or_default();
            if covered < count {
                self.other.push((key.clone(), None));
            }
            let style = [COMPUTED, FILTER_VALUE].into_iter().find(|&k| k == key);
            for site in sites {
                match style.filter(|_| site.binding(plan).and_then(|b| b.style_id()).is_some()) {
                    Some(cause) => self.paint.push((cause, site)),
                    None => self.other.push((key.clone(), Some(site))),
                }
            }
        }
        self.paint.extend(unlinked_uikit_paint(plan, missing));
        self.paint.sort_unstable();
        self.paint.dedup();
    }
}

pub const UIKIT_PAINT_REPAIR: &str = r#"Choose supported literal values in every branch. For example, use color-scheme=(scheme == "dark" ? "dark" : "light")."#;
pub const ANDROID_FILTER_REPAIR: &str = "Android supports `filter` only on an `image`, as one `blur()` from 0px to 64px, written out or chosen between written values. An image of a symbol takes no filter. Move the blur to an image or omit `filter`.";
pub const UIKIT_FILTER_REPAIR: &str = r#"UIKit supports one drop-shadow() or one blur() between 0px and 64px. To combine them or stack shadows, put the shadow on an element around it. Use a string in scope, as in filter=(query.trim().isEmpty() ? "none" : "blur(4px)")."#;

/// A grouped diagnostic can suggest a blur only if it covers filters alone.
pub fn uikit_filter_repair<'a>(
    p: &Plan,
    count: usize,
    sites: impl IntoIterator<Item = &'a AdmissionSite, IntoIter: ExactSizeIterator>,
) -> Option<String> {
    let mut sites = sites.into_iter();
    (count > 0
        && sites.len() == count
        && sites.all(|&site| site.binding(p).is_some_and(|b| b.is_style(StyleId::Filter))))
    .then(|| UIKIT_FILTER_REPAIR.into())
}

/// A filter refusal can stop emission before it reports other open paints.
/// Use the archive's literal parser. A metric or a linked declaration
/// already has a literal value, and a rejected style needs its own repair.
pub fn unlinked_uikit_paint<'a>(
    p: &'a Plan,
    missing: &'a exact_core_plan::Counts,
) -> impl Iterator<Item = PaintGap> + 'a {
    let forms = exact_core_plan::guarded_forms::<{ super::STYLE_CHOICES }>;
    p.bindings.iter().enumerate().filter_map(move |(index, b)| {
        let id = b.style_id()?;
        let field = exact_core_plan::paint::field(id.name());
        if id == StyleId::Filter
            || (field.is_none() && id != StyleId::PlaceholderColor)
            || supports_open_paint(AdmissionHost::UIKit, id, field)
            || super::literal_value(p, &b).is_some()
            || missing.contains_key(&format!("style.{}", id.name()))
            || forms(p, &b, super::style::ios_literal).is_some()
        {
            return None;
        }
        Some((COMPUTED, AdmissionSite::Binding(BindingsId(index as u32))))
    })
}

const LENGTH_REPAIR: &str = "Use a pixel length such as `24px`, or choose between literal lengths.";

/// Check the same whole values and live templates that the product emits.
/// A reader serves every node with the same property and written bit.
pub fn length_refusals(p: &Plan, links: super::Links) -> impl Iterator<Item = PresenterRefusal> {
    use super::open_lengths::{lowers, open_lengths, Missing};
    use super::style::is_length;
    use exact_kernel_style::style::calc::math_function;
    let _batch = super::style::theme_batch::enter(p);
    let by_platform = p.resources.iter().any(|row| {
        p.str(row.source) == exact_plan::page::SOURCE && p.field_index(row.ty, "platform").is_some()
    });
    let mut readers = BTreeMap::<_, Vec<_>>::new();
    let mut pending = Vec::new();
    let mut unread = BTreeMap::new();
    let mut returned = BTreeMap::new();
    for (index, b) in p.bindings.iter().enumerate() {
        let Some(id) = b.style_id().filter(|&id| is_length(id)) else {
            continue;
        };
        let Some(styles) = links.styles else { continue };
        let parse = styles.parse;
        let key = BindingsId(index as u32);
        let words = readers.entry((b.id, b.written)).or_default();
        // A closed choice must link every alternative, even on an inactive arm.
        if let Some(value) = super::literal_value(p, &b) {
            if parse(p, &b, &value).is_some_and(|decl| !lowers(&decl)) {
                unread.insert(key, value.as_str().and_then(math_function));
            } else if let (StyleId::LineHeight, Some(word)) = (id, value.as_str()) {
                words.push((key, word.to_owned(), String::new()));
            }
        } else if let Some(forms) = product_forms(p, &b, links) {
            for (value, decl) in forms {
                if !lowers(&decl) {
                    unread.insert(key, value.as_str().and_then(math_function));
                }
            }
        } else {
            // A helper can choose a line height that no single template spells.
            let known = (id == StyleId::LineHeight)
                .then(|| exact_core_plan::LineHeights::known(p, &b))
                .flatten();
            for (v, _) in known.map(|(values, _)| values).unwrap_or_default() {
                let decl =
                    super::style::metric(p, &b, &v, links.style_column.unwrap_or(StyleColumn::Web))
                        .or_else(|| parse(p, &b, &v));
                if let (Some(text), true) = (v.as_str(), decl.as_ref().is_some_and(lowers)) {
                    words.push((key, text.into(), String::new()));
                }
            }
            let lengths = open_lengths(p, &b, index, parse);
            for (v, _) in lengths.fixed {
                if let Some(text) = v.as_str() {
                    words.push((key, text.into(), String::new()));
                }
            }
            for term in lengths.terms {
                let (head, tails) = term.pieces.split_first().expect("a text before the number");
                words.push((key, head.clone(), tails.join("0")));
            }
            if !by_platform {
                let texts = lengths.returned.into_iter();
                returned.extend(texts.map(|(text, action)| ((action, id.name()), text)));
            }
            if !by_platform && !lengths.unread.is_empty() {
                pending.push((key, b, lengths.unread));
            }
        }
    }
    for (key, b, texts) in pending {
        // The values that shared writers assemble for this line height cover its parts.
        let joined = std::cell::LazyCell::new(|| {
            b.is_style(StyleId::LineHeight) && exact_core_plan::LineHeights::covers_fragments(p, &b)
        });
        for (text, tail) in texts {
            let linked = readers[&(b.id, b.written)]
                .iter()
                .any(|(owner, prefix, suffix)| {
                    let head = text.trim_end_matches('-') == prefix;
                    let whole = |tail| {
                        suffix.is_empty() && prefix.starts_with(&*text) && prefix.contains(tail)
                    };
                    match tail {
                        Missing::Invalid => false,
                        Missing::Template(tail) => head && suffix == tail || *joined && whole(tail),
                        Missing::Partial(tail) => {
                            head && suffix.starts_with(tail)
                                || (*owner != key || *joined) && whole(tail)
                        }
                        Missing::Whole | Missing::Part => {
                            let covered = *owner != key || matches!(tail, Missing::Part) && *joined;
                            head || suffix.contains(&*text)
                                || covered && prefix.contains(text.trim())
                        }
                    }
                });
            if !linked {
                unread.insert(key, math_function(&text));
                break;
            }
        }
    }
    let mut refused = Vec::new();
    for (index, node) in (0..).zip(p.nodes.iter()) {
        for id in node.bindings.iter() {
            let Some(&name) = unread.get(&id) else {
                continue;
            };
            let b = p.binding(id);
            let Some(property) = b.style_id() else {
                continue;
            };
            let mut names = property.name().replace('_', "-");
            // A shorthand expands to one binding per side at the same site.
            if let Some((group, count)) = shorthand(property) {
                let mut sides = node.bindings.iter().filter(|&other| {
                    let row = p.binding(other);
                    row.expr == b.expr && row.style_id().and_then(shorthand) == Some((group, count))
                });
                let first = sides.next();
                if sides.count() + 1 == count {
                    if first != Some(id) {
                        continue;
                    }
                    names = group.into();
                }
            }
            let live = super::style_operand(property).is_some_and(|p| p.accepts_math_input());
            let (key, message, repair) = match name {
                Some(name) if live => (
                    format!("style.{names}"),
                    format!("The product cannot link this computed `{name}()` for {names}."),
                    "Use one live number, as in `calc(50% - ${gap}px)`, or add two in one unit, as in `calc(${a}px + ${b}px)`. Write a zero length as 0px.",
                ),
                _ => (COMPUTED.into(), format!("The product cannot read a length computed for {names}."), LENGTH_REPAIR),
            };
            refused.push(PresenterRefusal {
                key,
                message,
                repair: repair.into(),
                sites: [AdmissionSite::NodeBinding(exact_plan::NodesId(index), id)].into(),
            });
        }
    }
    for ((action, property), text) in returned {
        let name = property.replace('_', "-");
        refused.push(PresenterRefusal {
            key: format!("style.{name}"),
            message: format!(
                "The product cannot read `{text}` for {name}, which this action gives to the screen that opened it."
            ),
            repair: format!(
                "Return a length that {name} can take as a literal, such as `24px` or `calc(10vw + 4px)`."
            ),
            sites: [AdmissionSite::Action(action)].into(),
        });
    }
    refused.into_iter()
}

fn shorthand(id: StyleId) -> Option<(&'static str, usize)> {
    if matches!(id, StyleId::RowGap | StyleId::ColumnGap) {
        return Some(("column-gap, row-gap", 2));
    }
    let field = super::style_operand(id)?;
    if field.padding_side().is_some() {
        Some(("padding", 4))
    } else if field.margin_side().is_some() {
        Some(("margin", 4))
    } else {
        None
    }
}

pub fn uikit_paint_repair(binding: &BindingsRow) -> &'static str {
    match binding.style_id() {
        Some(id) if super::style::is_length(id) => LENGTH_REPAIR,
        Some(StyleId::Filter) => UIKIT_FILTER_REPAIR,
        Some(StyleId::Display) => {
            r#"Choose a supported display value in each branch, as in display=(visible ? "flex" : "none")."#
        }
        Some(id) if !is_paint(id) => "Use a supported literal for this style in each branch.",
        _ => UIKIT_PAINT_REPAIR,
    }
}

fn is_paint(id: StyleId) -> bool {
    id == StyleId::PlaceholderColor || exact_core_plan::paint::field(id.name()).is_some()
}

pub fn paint_refusal(p: &Plan, gaps: &[PaintGap]) -> (String, &'static str) {
    use AdmissionSite::NodeBinding;
    if gaps
        .iter()
        .any(|g| matches!(g, &(FILTER_VALUE, NodeBinding(..))))
    {
        let hint = if gaps.iter().any(|gap| {
            matches!(gap, &(FILTER_VALUE, NodeBinding(id, _))
                if p.node(id).node_type == exact_core_plan::vocab::NodeType::View as u8)
        }) {
            "Use a literal blur on a childless box without borders. Limit other styles to width, height, background-color, align-self, opacity and one literal radius such as `border-radius=15`. Put margins and positioning on the parent."
        } else {
            "Apply filter to a standalone text label or image. Move the background and border to a wrapper."
        };
        let message = format!("UIKit cannot draw this foreground blur ({FILTER_VALUE}). {hint}");
        return (message, hint);
    }
    if !gaps.is_empty() && gaps.iter().all(|(key, _)| *key == FILTER_VALUE) {
        let message = format!("UIKit received an unsupported filter value. {UIKIT_FILTER_REPAIR}");
        return (message, UIKIT_FILTER_REPAIR);
    }
    let fields = gaps
        .iter()
        .filter_map(|(_, site)| site.binding(p)?.style_id());
    let paint = fields.clone().all(is_paint);
    let fields: BTreeSet<_> = fields.map(|id| id.name().replace('_', "-")).collect();
    let repair = match gaps.first().and_then(|(_, site)| site.binding(p)) {
        Some(b) if fields.len() == 1 => uikit_paint_repair(&b),
        _ => "Choose supported literal values in every branch.",
    };
    let fields = fields.into_iter().collect::<Vec<_>>().join(", ");
    let problem = if paint {
        "has no paint reader for"
    } else {
        "cannot evaluate"
    };
    let message = format!("The specialized iOS product {problem} {fields}. {repair}");
    (message, repair)
}

#[path = "android_admission.rs"]
mod android;
pub use android::{
    android_image_literals, android_presenter_refusals, check_android_commands,
    check_android_source_plan, PresenterRefusal,
};

/// For a host that plays a transition and cannot skip it for one update.
pub const MOTION_REPAIR: &str = "Remove `motion(transition=\"none\")` from this entry. The web, Android, iOS, macOS, Linux and Windows skip the transitions of one update. Here, bind `transition` to a state that each action sets, as in `transition=(still ? \"none\" : \"opacity 200ms ease\")`.";

/// What an app can do where the host does not say when a motion ends.
pub const MOTION_THEN_REPAIR: &str = "Remove `motion(…, then=…)` from this entry. The web, Android, Linux, Windows and standalone iOS and macOS apps report when motion ends. Here, call the action directly if it can run before the motion ends.";

/// What an app can do where the host does not report `compositionstart`.
pub const COMPOSITION_START_REPAIR: &str = "Only the web, iOS, macOS and Android report `compositionstart`. Linux runs `input` only after a composition ends, so it needs no flag.";

// A list owns the complete layer transform. A separate keyframe track cannot
// scale or turn it about the same pivot, even when both use the same clock.
fn check_apple_lists(p: &Plan, mac: bool) -> Result<(), String> {
    use exact_core_plan::presentation::{may_have_gesture, transition_properties, LIST_TRANSITION};
    use exact_core_plan::{node_bindings, vocab::NodeType};
    use exact_motion::Property::{Rotate, Scale, Translate};
    if !crate::plan_uses_box_lists(p)
        && !p
            .bindings
            .unique_iter()
            .any(|b| b.is_style(StyleId::Transition))
    {
        return Ok(());
    }
    for node in p.nodes.iter() {
        let Some(kind) = NodeType::from_wire(node.node_type) else {
            continue;
        };
        if kind.svg_tag().is_some() {
            continue;
        }
        let rest = node_bindings(p, &node).any(|b| b.is_style(StyleId::Transform));
        let properties =
            node_bindings(p, &node).fold(0, |bits, b| bits | transition_properties(p, &b));
        let moving = properties & LIST_TRANSITION != 0;
        if moving {
            // The Apple layer player pairs functions by position.
            for b in node_bindings(p, &node).filter(|b| b.is_style(StyleId::Transform)) {
                use exact_motion::transform::TransformList;
                let mut first: Option<TransformList> = None;
                let mut mismatch = false;
                let _ = exact_core_plan::binding_closed_values(p, &b, |v| {
                    if let Some(list) = v
                        .as_str()
                        .and_then(TransformList::parse)
                        .filter(|l| !l.0.is_empty())
                    {
                        mismatch |= !first.get_or_insert_with(|| list.clone()).matches(&list);
                    }
                    Some(())
                });
                if mismatch {
                    return Err("For a `transform` transition on iOS and macOS give both ends the same functions in the same order, or use `none` at one end.".into());
                }
            }
            if may_have_gesture(p, &node) {
                return Err("A gesture owns the layer transform. Move the `transform` transition to a box inside the gesture.".into());
            }
            if properties & (1 | 4 | 128) != 0 {
                return Err("A `transform` transition owns the layer transform. Transition `translate`, `rotate` or `scale` on a surrounding `box`.".into());
            }
        }
        let mut listed = rest;
        let mut conflict = false;
        let mut list_frames = false;
        for b in node_bindings(p, &node)
            .filter(|b| b.is_style(StyleId::Animation) || b.is_style(StyleId::ExitAnimation))
        {
            let _ = exact_core_plan::binding_closed_values(p, &b, |v| {
                let Some(animations) = v
                    .as_str()
                    .and_then(|s| exact_core_plan::paint::named_animations(p, s.trim()))
                else {
                    return Some(());
                };
                let frames = animations.0.iter().flat_map(|a| a.keyframes.0.iter());
                let animated = frames.clone().any(|f| f.transform.is_some());
                let list = rest || animated;
                list_frames |= animated;
                listed |= list;
                conflict |= list
                    && frames
                        .flat_map(|f| &f.values)
                        .any(|(property, _)| matches!(property, Rotate | Scale | Translate));
                Some(())
            });
        }
        if moving && list_frames {
            return Err("Choose either a transition or keyframes for `transform` on this box. Move the other motion to a surrounding `box`.".into());
        }
        if conflict {
            return Err("On iOS and macOS a `transform` list cannot share a layer with `translate`, `rotate` or `scale` keyframes. Animate those properties on a surrounding `box`.".into());
        }
        if mac
            && listed
            && !matches!(kind, NodeType::View | NodeType::Pressable)
            && !exact_core_plan::button(p, &node)
        {
            return Err("On macOS, put the `transform` list or its animation on a surrounding `box` so presses follow the drawing.".into());
        }
    }
    Ok(())
}

/// Check that the selected native target can present every admitted style and control.
pub(super) fn require_presenters(p: &Plan, target: Option<NativeTarget>) -> Result<(), String> {
    use exact_core_plan::presentation::rotates;

    let scene = target.and_then(|t| t.scene_admission).is_some();
    let host = target.map(|t| t.host.presenter());
    // The Apple metric column alone does not select a scene presenter.
    let apple_scene = scene && matches!(host, Some(AdmissionHost::UIKit | AdmissionHost::AppKit));
    let composes = matches!(
        host,
        Some(AdmissionHost::UIKit | AdmissionHost::AppKit | AdmissionHost::AndroidCanvas)
    );
    if host == Some(AdmissionHost::Gtk) && crate::animates_list(p) {
        return Err(
            "This presenter cannot animate a transform list. Use translate, rotate and scale."
                .into(),
        );
    }
    if let Some(apple @ (AdmissionHost::UIKit | AdmissionHost::AppKit)) = host {
        check_apple_lists(p, apple == AdmissionHost::AppKit)?;
    }
    let reason = if !composes && super::plan_uses_composition_end(p) {
        "This host cannot report compositionend. Use submit on a single-line input."
    } else if !composes && super::plan_uses_composition_start(p) {
        COMPOSITION_START_REPAIR
    } else if !scene
        && host != Some(AdmissionHost::AndroidCanvas)
        && exact_core_plan::scroll_drags(p)
    {
        "Scroll drag events require a native scroll delegate"
    } else if !scene
        && host != Some(AdmissionHost::AndroidCanvas)
        && exact_core_plan::uses_text_selection(p)
    {
        "selectable paragraphs require a native text presenter"
    } else if host == Some(AdmissionHost::AndroidCanvas) {
        if let Some(issue) = android_presenter_refusals(p).next() {
            return Err(format!("{} {}", issue.message, issue.repair));
        }
        return check_android_commands(p, true, true, true, true).map_err(String::from);
    } else if !apple_scene && super::plan_uses_gradient(p) {
        "linear backgrounds require a native LinearGradient presenter"
    } else if !apple_scene && p.bindings.unique_iter().any(|b| rotates(&b)) {
        "Select the native UIKit transform presenter, use a z rotation on AppKit or an Android canvas leaf, or remove `rotate`."
    } else if scene || host == Some(AdmissionHost::UIKit) {
        return Ok(());
    } else if super::plan_uses_refresh(p) {
        "pull-to-refresh requires a native Table::Refresh presenter. Remove `refresh` and `refreshing`. Use a button to run the refresh action."
    } else if !matches!(host, Some(AdmissionHost::AppKit | AdmissionHost::Gtk))
        && super::plan_uses_press_feedback(p)
    {
        "press feedback (`-exact-press-opacity` / `:active` press styles) requires a native target with `Table::PressFeedback`; fix: target iOS or remove press-feedback styles"
    } else if super::plan_uses_animations(p) {
        "CSS keyframe animations (`animation` / `-exact-exit-animation`) require a native target with `Table::KeyframeAnim`; fix: target iOS or remove animation declarations"
    } else {
        return Ok(());
    };
    Err(reason.into())
}

/// Admission and the generated product must agree on which host readers are present.
fn provider_mask(host: AdmissionHost, plan: &Plan) -> u32 {
    use exact_core_plan as core;
    use AdmissionHost::{AndroidCanvas, AppKit, UIKit};
    let mut mask = 0;
    if !matches!(host, UIKit | AppKit | AndroidCanvas) {
        return 0;
    }
    if core::clipboard_writer_required(plan) {
        mask |= core::CLIPBOARD_WRITER;
    }
    if core::wakelock_required(plan) {
        mask |= core::WAKELOCK;
    }
    if host != AppKit && core::orientationlock_required(plan) {
        mask |= core::ORIENTATIONLOCK;
    }
    mask
}

#[cfg(test)]
#[path = "native_tests.rs"]
mod tests;
