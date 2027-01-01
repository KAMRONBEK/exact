//! Routes that say how they enter and leave (LLP 1013 D3). They play in the view transition that
//! `web_routes.transition` uses, and change at once where the browser cannot capture their page.
use crate::{
    diagnostic::unsupported,
    plan::Plan,
    projection::props,
    routes::{select_template, slide, split},
};
use exact_kernel_style::PropId;
use exact_motion::Animations;
use exact_plan::{RoutePresentation, Value};

/// Let page changes move: every one if `web_routes.transition` asks for it (`page_slide`,
/// `page_fade`), and those of routes with blocks (`page_motion`).
pub(crate) fn admit(plan: &mut Plan, standalone: bool) -> Result<(), Box<exact_diag::Diagnostic>> {
    let blocks = exact_core_plan::page_motion::has_page_motion(plan);
    let slides = plan.facts.route_options.slide;
    let fades = plan.facts.route_options.page_fade;
    // A fade has no direction, so it takes any routes that one document serves.
    if fades && !(standalone && plan.facts.route_options.client_shell) {
        return Err(unsupported(
            "web_routes.transition needs a web client shell",
            "Set web_routes.client_shell to true and publish the whole page, or remove web_routes.transition",
        ));
    }
    let options = &mut plan.facts.route_options;
    (options.slide, options.page_slide) = (slides || blocks, slides);
    let captured = slide::admit(plan, standalone);
    let options = &mut plan.facts.route_options;
    options.page_motion = blocks && captured.is_ok();
    if slides {
        return captured;
    }
    options.slide = options.page_motion || fades;
    Ok(())
}

/// Whether a page can open as something that the browser cannot capture. A `fullscreen` page is
/// captured like a pushed one, but `web_routes.transition` does not take it.
pub(crate) fn presents(plan: &Plan) -> bool {
    let slides = plan.facts.route_options.page_slide;
    let declared = |r: &exact_plan::RoutesRow| match r.presentation {
        RoutePresentation::Push | RoutePresentation::Peer => false,
        RoutePresentation::FullScreen => slides,
        _ => true,
    };
    let asked = |site| {
        let asked = props::binding(plan, site, PropId::NavigationPresentation);
        let values = asked.and_then(|b| exact_core_plan::result_literals(plan, b.expr));
        let plain = |v: &Value| matches!(v.as_str(), Some("" | "push" | "fullscreen"));
        slides || !values.is_some_and(|values| values.iter().all(plain))
    };
    let presented = |site| split::owns_modal_presentation(plan, site) && asked(site);
    plan.routes.iter().any(declared) || (0..plan.nodes.len()).any(presented)
}

/// The script that captures a page change. In `page-motion.js` the page in view is the one that is
/// not inert, and a page with one block changes at once the other way.
/// A step back in the history restores scroll and focus, so a fade shows the page only after it.
pub(crate) fn script(plan: &Plan) -> String {
    let options = &plan.facts.route_options;
    if !options.slide {
        return String::new();
    }
    let blocks = options.page_motion;
    // The browser's step moves the page that leaves to the offset of the next one. A fade puts it
    // back in the frame that captures it.
    let capture = select_template(
        include_str!("route-slide.js"),
        "page-fade",
        options.page_fade,
    );
    let capture = select_template(&capture, "page-motion", blocks);
    if !blocks {
        return capture;
    }
    let motion = select_template(
        include_str!("page-motion.js"),
        "page-fade",
        options.page_fade,
    );
    select_template(&motion, "page-slide", options.page_slide) + &capture
}

/// The keyframes that the blocks of this plan name.
pub(crate) fn keyframes(plan: &Plan) -> impl Iterator<Item = String> {
    let plays = plan.facts.route_options.page_motion;
    let texts = plays.then(|| exact_core_plan::page_motion::texts(plan));
    let lists = texts.into_iter().flatten();
    let lists = lists.filter_map(|text| Animations::parse(&text).ok());
    lists
        .flat_map(|list| list.0)
        .map(|animation| animation.name)
}
