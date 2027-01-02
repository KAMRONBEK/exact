//! Copy the kernel schema's named text styles, each at every body size the schema gives,
//! and its per-column font rows.
use exact_schema::metrics;
use std::{env, fmt::Write, fs, path::PathBuf};

#[path = "../../plan/build/product.rs"]
#[allow(dead_code)]
mod product;

fn main() {
    product::marked("exact_inline_flex", product::code_links::INLINE_FLEX);
    println!("cargo:rustc-check-cfg=cfg(exact_platform_paint)");
    product::marked("exact_font_leading", product::code_links::FONT_LEADING);
    product::marked("exact_native_slots", product::code_links::NATIVE_SLOTS);
    println!(
        "cargo:rustc-env=EXACT_BUTTON_SPINNER={}",
        exact_schema::BUTTON_SPINNER
    );
    let [inline_sides, _, item_order, ..] = product::style_readers();
    product::fixed_boxes();
    product::marked("exact_safe_alignment", product::code_links::SAFE_ALIGNMENT);
    product::marked("exact_text_language", product::code_links::TEXT_LANGUAGE);
    product::marked("exact_text_transform", product::code_links::TEXT_TRANSFORM);
    product::marked("exact_run_room", product::code_links::RUN_ROOM);
    product::marked(
        "exact_tab_stack_reads",
        product::code_links::TAB_STACK_READS,
    );
    product::marked(
        "exact_component_calls",
        product::code_links::COMPONENT_CALLS,
    );
    product::marked("exact_list_refresh", product::code_links::LIST_REFRESH);
    product::marked("exact_moved_rows", product::code_links::MOVED_ROWS);
    let modes = product::marked("exact_theme_modes", product::code_links::THEME_MODES);
    product::marked("exact_dials", product::code_links::DIALS);
    println!("cargo:rustc-check-cfg=cfg(exact_inline_atoms)");
    let enabled = |name: &str| env::var_os(format!("CARGO_CFG_EXACT_{name}")).is_some();
    // Without typography or item order, a mode needs the last byte of the layout record.
    println!("cargo:rustc-check-cfg=cfg(exact_packed_flow)");
    if modes && !item_order && !enabled("TYPOGRAPHY") {
        println!("cargo:rustc-cfg=exact_packed_flow");
    }
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap();
    // The rows of a bound iOS list make room for their selection marks at the inline start.
    let selection = os == "ios" && enabled("LIST_SELECTION");
    if selection && !inline_sides {
        println!("cargo:rustc-cfg=exact_inline_sides");
    }
    let development = enabled("ANDROID_DIAGNOSTICS") || enabled("IOS_DEVELOPMENT");
    if development || !matches!(os.as_str(), "android" | "ios") {
        println!("cargo:rustc-cfg=exact_layout_diagnostics");
    }
    if enabled("APPLE_MARKDOWN")
        || enabled("MARKDOWN_LABELS")
        || (enabled("TIER2_TEXT") && !enabled("CORE_PRODUCT"))
    {
        println!("cargo:rustc-cfg=exact_markdown_runs");
    }
    // The names are apart from the rows: a product's literals are read by name, and only
    // a product whose plan names a style links the rows.
    let bodies = exact_schema::TEXT_STYLE_BODIES;
    let mut out = String::from("const NAMES: &[(&str, &str)] = &[\n");
    for row in exact_schema::TEXT_STYLES {
        writeln!(out, "({:?}, {:?}),", row.name, row.alias).unwrap();
    }
    write!(
        out,
        "];\nstatic ROWS: [Row; {}] = [\n",
        exact_schema::TEXT_STYLES.len()
    )
    .unwrap();
    for row in exact_schema::TEXT_STYLES {
        let leading = row.leadings.map(|v| v.unwrap_or(0.).to_bits());
        writeln!(
            out,
            "Row {{ sizes: {:?}, ios_pitches: {:?}, weights: {:?}, leading: {:?} }},",
            row.sizes, row.ios_pitches, row.weights, leading
        )
        .unwrap();
    }
    out.push_str("];\nconst HEADING: [u16; 4] = ");
    use metrics::Column::*;
    let metric = metrics::named("-exact-heading-title-weight").unwrap();
    let weights = [Web, Ios, Mac, Neutral].map(|column| match metrics::value(metric, column) {
        exact_schema::MetricValue::Number(v) => v as u16,
        exact_schema::MetricValue::Text("unset") => 0,
        _ => panic!("heading weight must be numeric or unset"),
    });
    let [ios, mac] = [Ios, Mac].map(metrics::column_index);
    let body = exact_schema::TEXT_STYLES
        .iter()
        .position(|row| row.name == "body")
        .unwrap();
    let (w, h) = metrics::BUTTON_DEFAULT_SIZE;
    let button = [(w * 64.) as i32, (h * 64.) as i32];
    let to_u = |v: f32| (v * 64. + 0.5) as i32;
    let web = |id, fallback| metrics::length_in(id, Web, 16., 16.).unwrap_or(fallback);
    use exact_schema::metric::{MARK_SIZE, RANGE_HEIGHT, SWITCH_HEIGHT, SWITCH_WIDTH};
    let mark = web(MARK_SIZE, 13.);
    let controls = [
        [mark, mark], // Checkbox and radio
        [web(SWITCH_WIDTH, 38.), web(SWITCH_HEIGHT, 22.)],
        [46., 36.], // Select
        [129., web(RANGE_HEIGHT, 16.)],
        [347., 25.],       // File
        [164., 36.],       // Date
        [131.796_88, 36.], // Time
        [247., 36.],       // DateTimeLocal
        [94., 32.],        // Stepper
        [36., 36.],        // Color
    ]
    .map(|size| size.map(to_u));
    // The light and dark colour of each inset side, top first, as the kernel paints it:
    // the core writes no border colour, so an inset side is shaded from the same grey.
    let shadowed = (
        metrics::INSET_DEFAULT_SHADOWED_RGBA,
        metrics::INSET_DEFAULT_SHADOWED_RGBA,
    );
    let lit = (metrics::INSET_CURRENT_RGBA, metrics::INSET_CURRENT_RGBA);
    let shades = [shadowed, lit, lit, shadowed];
    let ramps = exact_schema::LENGTH_RAMPS;
    assert!(ramps.len() <= 256);
    writeln!(
        out,
        "{weights:?};
const IOS_COLUMN: usize = {ios};
#[cfg(all(target_vendor = \"apple\", not(exact_no_system_spacing)))]
const MAC_COLUMN: usize = {mac};
#[cfg(all(target_vendor = \"apple\", not(exact_no_system_spacing), not(exact_host_appkit)))]
const BODY_PITCHES: [f32; BODY_COUNT] = ROWS[{body}].ios_pitches;
pub(crate) const BUTTON_SIZE: [i32; 2] = {button:?};
pub(crate) const CONTROL_SIZES: [[i32; 2]; 10] = {controls:?};
pub(crate) const INSET_SHADES: [(u32, u32); 4] = {shades:?};
const LENGTHS: &[[f32; BODY_COUNT]] = &["
    )
    .unwrap();
    for (_, sizes) in ramps {
        writeln!(out, "{sizes:?},").unwrap();
    }
    out.push_str("];\n");
    // Material font size and line height in sp. One Android conversion per distinct value.
    let mut sp = Vec::new();
    let mut roles = Vec::new();
    for row in exact_schema::TEXT_STYLES {
        let (size, pitch) = match row.name {
            "large-title" => (36, 44),
            "title1" => (28, 36),
            "title2" => (24, 32),
            "title3" => (22, 28),
            "headline" | "body" | "callout" => (16, 24),
            "subheadline" => (14, 20),
            "footnote" | "caption1" | "list-footer" => (12, 16),
            "caption2" => (11, 16),
            name => panic!("missing Material type for {name}"),
        };
        roles.push((size, pitch));
        sp.extend([size, pitch]);
    }
    sp.sort_unstable();
    sp.dedup();
    let index = |n| sp.binary_search(&n).unwrap();
    let rows: Vec<_> = roles.iter().map(|&(s, h)| (index(s), index(h))).collect();
    let count = sp.len();
    let body = index(16);
    writeln!(
        out,
        "pub const MATERIAL_SP: [u8; {count}] = {sp:?};
#[cfg(any(test, exact_material_type))] const MATERIAL: &[(usize, usize)] = &{rows:?};
#[cfg(any(test, exact_material_type))] const BODY_SP: usize = {body};"
    )
    .unwrap();
    let dest = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(dest.join("fonts.rs"), out).unwrap();
    // A limit on the text size reads the bodies without the styles' rows.
    let count = bodies.len();
    let bodies = format!(
        "pub(super) const BODY_COUNT: usize = {count};\npub(super) static BODIES: [f32; BODY_COUNT] = {bodies:?};\n"
    );
    fs::write(dest.join("bodies.rs"), bodies).unwrap();
}
