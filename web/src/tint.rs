//! `AccentColor` on the web, from the design or an `accent-color`: the accent of controls, links
//! and fills.
use crate::{
    census::Census,
    dial, mode,
    plan::Plan,
    projection::{props, styles},
};
use exact_kernel_style::{gradient::color_css, style::roles, ColorValue, StyleId};
use exact_plan::{BindingKind, BindingsRow, Code, StrId, Value};

/// Black or white on `--exact-accent`, whichever has the higher contrast ratio of WCAG 2.2. The two
/// are equal at a relative luminance, the Y of XYZ, of 0.17913.
const INK: &str = "--exact-accent-text:color(from var(--exact-accent) xyz calc((.17913 - y)*1e6) calc((.17913 - y)*1e6) calc((.17913 - y)*1e6)/1);";

/// Reads the accent again. An inherited `accent-color` holds the side of `light-dark()` that the
/// scheme around it chose.
pub(crate) const AGAIN: &str = "accent-color:var(--exact-accent,auto);";

#[derive(Default)]
pub(crate) struct Accent {
    pub css: String,
    pub sides: styles::Sides,
}

fn value(plan: &Plan) -> Option<StrId> {
    let mut roles = plan.theme.iter();
    let row = roles.find(|row| plan.str(row.role) == "AccentColor")?;
    Some(row.value)
}

pub(crate) fn mentions_accent(text: &str) -> bool {
    text.contains("AccentColor") || text == contract_lower::dataset::BAR_ACTION_KEY
}

fn local(plan: &Plan) -> bool {
    plan.bindings
        .iter()
        .any(|b| b.kind == BindingKind::Style && b.id == StyleId::AccentColor as u16)
}

/// Whether a role or the track of a switch reads a local `accent-color`.
fn read(plan: &Plan) -> bool {
    local(plan)
        && (plan.strings.iter().any(mentions_accent)
            || (0..plan.nodes.len()).any(|site| props::switches(plan, site)))
}

/// Publish the accent variables for a design accent, or when a role, a preferred alert button or the
/// track of a switch reads a local `accent-color`.
pub(crate) fn enabled(plan: &Plan) -> bool {
    value(plan).is_some()
        || read(plan)
        || local(plan) && crate::press_keys::ALERT_DEFAULT.emitted(plan)
}

/// The document's rules, empty for a design without an accent whose app publishes none of its own.
/// A link keeps the page's accent where an `accent-color` replaces it for the controls.
pub(crate) fn sheet(plan: &Plan, census: &Census) -> Result<Accent, String> {
    let Some(accent) = value(plan) else {
        if !read(plan) {
            return Ok(Accent::default());
        }
        let root = match &census.fragment {
            Some(_) => ":scope",
            None => ":root",
        };
        let id = roles::role("AccentColor").expect("the kernel declares the accent role");
        let mut css = format!("{root}{{--exact-linktext:");
        color_css(&mut css, ColorValue::Role(id));
        css.push('}');
        return Ok(Accent {
            css,
            ..Accent::default()
        });
    };
    let binding = BindingsRow {
        kind: BindingKind::Style,
        id: StyleId::AccentColor as u16,
        expr: Code { offset: 0, len: 0 },
        written: true,
    };
    let text = plan.str(accent);
    let default = |name: &str| plan.dial_default(name);
    let open = exact_color::dial::resolved(text, default);
    let fixed = Value::str(open.as_deref().unwrap_or(text));
    let (style, _) = mode::read(plan, &binding, &fixed, 0)?;
    let accent = match &open {
        Some(_) => text.to_owned(),
        None => styles::value(&style, StyleId::AccentColor, styles::Printer::Color, plan)?,
    };
    let (root, page) = match (&census.fragment, &census.embed) {
        (Some(_), _) => (":scope", ":scope"),
        // The element that has the dial.
        (None, Some(_)) if open.is_some() => (dial::root(census), dial::root(census)),
        _ => (":root", "html,body"),
    };
    Ok(Accent {
        css: format!("{root}{{--exact-accent:{accent};--exact-linktext:var(--exact-accent);{INK}}}{page}{{accent-color:var(--exact-accent)}}"),
        sides: styles::sides(style.get(StyleId::AccentColor)),
    })
}

pub(crate) fn fill(value: &str) -> String {
    format!("--exact-accent:{value};{INK}")
}

/// Publish a local accent for the fills below it. A role that reads the accent
/// or its ink cannot also define it.
pub(crate) fn apply(plan: &Plan, id: StyleId, css: &mut String) {
    if id != StyleId::AccentColor || !enabled(plan) {
        return;
    }
    match css
        .trim_start_matches("accent-color:")
        .trim_end_matches(';')
    {
        "unset" => *css = AGAIN.into(),
        "auto" => css.push_str("--exact-accent:initial;--exact-accent-text:initial;"),
        value if value.contains("--exact-accent") => {}
        value => css.push_str(&fill(value)),
    }
}
