//! The design's `AccentColor` on the web: the accent of controls, links and fills.
use crate::{mode, plan::Plan, projection::styles};
use exact_kernel_style::StyleId;
use exact_plan::{BindingKind, BindingsRow, Code, StrId, Value};

/// Black or white on `--exact-accent`, whichever has the higher contrast ratio of WCAG 2.2. The two
/// are equal at a relative luminance, the Y of XYZ, of 0.17913.
const INK: &str = "--exact-accent-text:color(from var(--exact-accent) xyz calc((.17913 - y)*1e6) calc((.17913 - y)*1e6) calc((.17913 - y)*1e6)/1);";

/// Reads the accent again. An inherited `accent-color` holds the side of `light-dark()` that the
/// scheme around it chose.
const AGAIN: &str = "accent-color:var(--exact-accent,auto);";

#[derive(Default)]
pub(crate) struct Accent {
    pub css: String,
    pub paired: bool,
}

fn value(plan: &Plan) -> Option<StrId> {
    let mut roles = plan.theme.iter();
    let row = roles.find(|row| plan.str(row.role) == "AccentColor")?;
    Some(row.value)
}

pub(crate) fn enabled(plan: &Plan) -> bool {
    value(plan).is_some()
}

/// The document's rules, empty for a design without an accent. A link keeps the design's accent
/// where an `accent-color` replaces it for the controls.
pub(crate) fn sheet(plan: &Plan, fragment: bool) -> Result<Accent, String> {
    let Some(accent) = value(plan) else {
        return Ok(Accent::default());
    };
    let binding = BindingsRow {
        kind: BindingKind::Style,
        id: StyleId::AccentColor as u16,
        expr: Code { offset: 0, len: 0 },
        written: true,
    };
    let (style, _) = mode::read(plan, &binding, &Value::str(plan.str(accent)), 0)?;
    let accent = styles::value(&style, StyleId::AccentColor, styles::Printer::Color, plan)?;
    let (root, page) = if fragment {
        (":scope", ":scope")
    } else {
        (":root", "html,body")
    };
    Ok(Accent {
        css: format!("{root}{{--exact-accent:{accent};--exact-linktext:var(--exact-accent);{INK}}}{page}{{accent-color:var(--exact-accent)}}"),
        paired: styles::paired_value(style.get(StyleId::AccentColor)),
    })
}

/// What a style declaration carries under a design with an accent. An `accent-color` hands its
/// colour to the fills below it.
pub(crate) fn beside(plan: &Plan, id: StyleId, declaration: &str) -> String {
    if !matches!(id, StyleId::AccentColor | StyleId::ColorScheme) || !enabled(plan) {
        return String::new();
    }
    if id == StyleId::ColorScheme {
        return AGAIN.into();
    }
    match declaration
        .trim_start_matches("accent-color:")
        .trim_end_matches(';')
    {
        "unset" => AGAIN.into(),
        "auto" => "--exact-accent:initial;--exact-accent-text:initial;".into(),
        // A role that reads the accent or its ink cannot also define it.
        value if value.contains("--exact-accent") => String::new(),
        value => format!("--exact-accent:{value};{INK}"),
    }
}
