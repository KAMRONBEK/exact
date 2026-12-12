//! LLP 1123 D4, D9, D10 as an app writes them: `-exact-safe-area-ignore`,
//! `var(--exact-safe-area-inset-*)` (including `start`/`end` and fallbacks),
//! and compiler refusals of the spellings they replace.

use crate::source::{boxed, Source};
use exact_kernel::kernel::{BlockAxis, HostBlock};
use exact_kernel::{Kernel, Offer};
use exact_plan::Plan;
use exact_runner::Runner;

const APP: &str = r#"routes nav
  home "/"

component App
  view
    main navigationKey=`${top(nav).id}` width="100%" height="100%"
      for e in stack(nav) key=e.id
        column navigationKey=`${e.id}` SAFE testId="route" position="absolute" inset=0
          column padding-top="var(--exact-safe-area-inset-top)" testId="hero"
            text "Hero" testId="hero-text"
          column --own="8px" testId="own"
            column height="var(--own)" testId="own-probe"
            column height="var(--exact-safe-area-inset-start, 12px)" testId="logical-probe"
"#;

fn boot(safe: &str) -> Runner<Source> {
    let source = APP.replace("SAFE", safe);
    let plan = contract::compile(&source).unwrap_or_else(|e| panic!("{e}"));
    let plan = Plan::decode(&plan.encode()).unwrap();
    Runner::boot(
        plan,
        boxed(()),
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap()
}

/// The route as a host bar covers it: 106 points of top safe-area band.
fn covered(runner: &mut Runner<Source>) -> exact_kernel::ViewId {
    let kernel = runner.kernel_mut();
    let route = kernel
        .node_by_key(kernel.find_by_test_id("route")[0])
        .unwrap()
        .id;
    kernel
        .set_host_block(
            route,
            Some(HostBlock {
                tactic: Default::default(),
                width: BlockAxis::Is(390.0),
                height: BlockAxis::Is(844.0),
            }),
        )
        .unwrap();
    kernel
        .set_owner_band(route, Some([106.0, 0.0, 0.0, 0.0]), &[])
        .unwrap();
    kernel
        .compute_layout(1, Offer::definite(390.0, 844.0))
        .unwrap();
    route
}

fn y(runner: &Runner<Source>, test_id: &str) -> (f32, f32) {
    let kernel = runner.kernel();
    let node = kernel
        .node_by_key(kernel.find_by_test_id(test_id)[0])
        .unwrap();
    (node.frame.y, node.frame.height)
}

#[test]
fn a_route_ignoring_its_top_band_starts_under_the_bar_and_pads_by_its_inset() {
    let mut runner = boot(r#"-exact-safe-area-ignore="container top""#);
    covered(&mut runner);
    assert_eq!(y(&runner, "hero").0, 0.0, "the background under the bar");
    assert_eq!(y(&runner, "hero-text").0, 106.0, "its text below it");
    assert_eq!(y(&runner, "own-probe").1, 8.0, "author custom property");
    assert_eq!(
        y(&runner, "logical-probe").1,
        0.0,
        "logical start safe-area observation resolves (0 on left)"
    );
}

#[test]
fn a_default_route_clears_its_band_and_observes_zero_inside_it() {
    let mut runner = boot("");
    covered(&mut runner);
    assert_eq!(y(&runner, "hero").0, 106.0, "route cleared below the bar");
    assert_eq!(
        y(&runner, "hero-text").0,
        106.0,
        "child inside cleared route observes 0 top inset"
    );
}

#[test]
fn retired_safe_area_and_scroll_edge_effect_spellings_name_their_replacements() {
    let app = |body: &str| format!("component App\n  view\n    column\n{body}");
    let refused = |source: &str, expected: &[&str]| {
        let error = contract::compile(source)
            .err()
            .unwrap_or_else(|| panic!("expected refusal for:\n{source}"))
            .to_string();
        for needle in expected {
            assert!(
                error.contains(needle),
                "expected `{needle}` in error:\n{error}\nfor:\n{source}"
            );
        }
    };
    refused(
        &app("      column -exact-safe-area=\"top\"\n"),
        &["-exact-safe-area-ignore"],
    );
    refused(
        &format!(
            "style S\n  -exact-safe-area=\"none\"\n{}",
            app("      column class=S\n")
        ),
        &["-exact-safe-area-ignore"],
    );
    refused(
        &app("      scroll height=100 -exact-scroll-edge-effect=\"soft\"\n"),
        &[
            "-exact-scroll-edge-effect-style",
            "-exact-scroll-edge-effect-hidden",
        ],
    );
    refused(
        &format!(
            "style S\n  -exact-scroll-edge-effect=\"hard\"\n{}",
            app("      scroll height=100 class=S\n")
        ),
        &[
            "-exact-scroll-edge-effect-style",
            "-exact-scroll-edge-effect-hidden",
        ],
    );
    refused(
        &app("      column --exact-safe-area-inset-top=\"8px\"\n"),
        &[
            "lower-host-name-declared",
            "var(--exact-safe-area-inset-top)",
        ],
    );
    refused(
        &format!(
            "style S\n  --exact-safe-area-inset-bottom=\"0px\"\n{}",
            app("      column class=S\n")
        ),
        &[
            "lower-host-name-declared",
            "var(--exact-safe-area-inset-bottom)",
        ],
    );
    for (region, edge) in [
        ("safe-area-corners", "top"),
        ("layout-margins", "left"),
        ("layout-margins-corners", "right"),
        ("readable-content", "bottom"),
        ("readable-content-corners", "left"),
    ] {
        refused(
            &app(&format!(
                "      column padding-left=\"env(-exact-{region}-inset-{edge})\"\n"
            )),
            &[&format!("var(--exact-{region}-inset-{edge})")],
        );
    }
    // Another `--exact-` custom property is no design token and no host's
    let other = APP.replace("SAFE", r#"padding-left="var(--exact-gutter)""#);
    assert!(contract::compile(&other).is_err());
}
