use super::STYLE_CHOICES;
use exact_core_layout::FlexMode;
use exact_plan::Plan;

pub(super) const TEXT_DRIVER: &str = "Some(exact_core_layout::driver_text_root)";

/// The layout driver a plan's product links, as the path the generated links name.
/// Each solver is linked where a display form names it: a literal's keyword, or a
/// closed alternative of a computed binding. An open domain names them all.
pub fn layout_link(p: &Plan) -> &'static str {
    let (flex, grid) = exact_core_plan::solvers::<STYLE_CHOICES>(p);
    let buttons = p.nodes.iter().any(|n| exact_core_plan::button_box(p, &n));
    driver(p, flex, grid, buttons, false, inline_flex(p), true).0
}

pub(super) fn inline_flex(p: &Plan) -> bool {
    exact_core_plan::display_forms(p).is_none_or(|forms| forms.contains("inline-flex"))
}

/// `fixed` is false for a product whose later plans can change the text of a lone text node.
pub(super) fn driver(
    p: &Plan,
    flex: bool,
    grid: bool,
    buttons: bool,
    tier2: bool,
    inline: bool,
    fixed: bool,
) -> (&'static str, u32) {
    if !exact_core_plan::needs_layout(p) {
        return ("None", 0);
    }
    if fixed && !tier2 && exact_core_plan::plain_text_root(p) {
        return (TEXT_DRIVER, exact_core_plan::TEXT_ROOT);
    }
    let flex = if !flex {
        FlexMode::Off
    } else if exact_core_plan::flex_columns(p) {
        FlexMode::Full
    } else {
        FlexMode::Rows
    };
    let link = if inline && !tier2 && !matches!(flex, FlexMode::Off) {
        inline_driver(flex, grid)
    } else {
        exact_core_layout::solver_link(flex, grid, buttons, tier2)
    };
    (link, 0)
}

fn inline_driver(flex: FlexMode, grid: bool) -> &'static str {
    match (flex, grid) {
        (FlexMode::Full, true) => "Some(exact_core_layout::driver_inline_flex::<true, true>)",
        (FlexMode::Full, false) => "Some(exact_core_layout::driver_inline_flex::<true, false>)",
        (_, true) => "Some(exact_core_layout::driver_inline_flex::<false, true>)",
        (_, false) => "Some(exact_core_layout::driver_inline_flex::<false, false>)",
    }
}

/// A replacement can introduce a table. Keep the original product's inline capability.
pub(super) fn enable_updates(links: &mut String) {
    use exact_core_layout::solver_link;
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
    for flex in [FlexMode::Rows, FlexMode::Full] {
        let old = inline_driver(flex, false);
        if links.contains(old) {
            *links = links
                .replace(old, inline_driver(flex, true))
                .replace("grid: false", "grid: true");
        }
    }
}
