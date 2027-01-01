//! Drag timelines as CSS (LLP 1057.003 D1). The gesture runtime writes the distance of a drag to
//! `--exact-at--name` on the dragged element, and on the `timeline-scope` that exports the name. A
//! follower inherits it. Its animation is paused, and its negative delay is the time that the
//! distance gives, so the browser applies the delay, the easing and the fill.
use crate::{css_sheet::fmt_css_num, plan::Plan};
use exact_kernel_style::style::RowValue;
use exact_kernel_style::{StyleId, StyleProps};
use exact_motion::Animations;
use exact_plan::NodesId;
use std::fmt::Write;

/// Only the distance inherits.
pub(super) const RESET: &str = ":where(*){--exact-drag:initial;--exact-scope:initial;--exact-run:initial;--exact-progress:initial}";

impl super::Motion {
    /// Whether the runtime must find this element, which can hold a drag for its descendants.
    pub(crate) fn scopes_drags(&self, plan: &Plan, site: NodesId) -> bool {
        let node = plan.node(site);
        !self.drags.is_empty()
            && crate::mode::style_binding(plan, &node, StyleId::TimelineScope).is_some()
    }
}

/// Completes the declaration of row `id` on a page with drag timelines.
pub(crate) fn declare(plan: &Plan, style: &StyleProps, id: StyleId, css: &mut String) {
    let drags = &plan.facts.motion.drags;
    if drags.is_empty() || !style.mask.has(id) {
        return;
    }
    match style.get(id) {
        RowValue::Animations(list) if !list.0.is_empty() => *css = animation(plan, list),
        RowValue::AnimationTimeline(t) => {
            if let Some(name) = t.name().filter(|name| drags.contains(*name)) {
                // With no drag in scope, `none` makes the whole animation invalid: no effect.
                let at = if plan.facts.motion.knee_range {
                    "var(--exact-position)".to_owned()
                } else {
                    format!("var(--exact-at{name},none)")
                };
                *css = format!("--exact-run:paused;--exact-progress:calc(({at} - var(--exact-from))/(var(--exact-to) - var(--exact-from)));");
                if plan.facts.motion.knee_range {
                    write!(css, "--exact-points:var(--exact-at{name},none);--exact-percent:var(--exact-knee{name},none);").unwrap();
                }
            }
        }
        RowValue::AnimationRange(range) => {
            if let Some([from, to]) = range.lengths().or_else(|| range.knee()) {
                if plan.facts.motion.knee_range {
                    let unit = if range.knee().is_some() {
                        "percent"
                    } else {
                        "points"
                    };
                    write!(css, "--exact-position:var(--exact-{unit});").unwrap();
                }
                // An empty range steps from the start to the end.
                let from = if from == to { from - 1e-3 } else { from };
                let [from, to] = [from, to].map(fmt_css_num);
                write!(css, "--exact-from:{from};--exact-to:{to};").unwrap();
            }
        }
        RowValue::TimelineScope(scope) => {
            let names: Vec<_> = drags.iter().filter(|name| scope.scopes(name)).collect();
            if !names.is_empty() {
                css.push_str("--exact-scope:");
                for name in &names {
                    write!(css, "{name} ").unwrap();
                }
                css.push(';');
            }
            for name in names {
                write!(css, "--exact-at{name}:0;").unwrap();
                if plan.facts.motion.knee_range {
                    write!(css, "--exact-knee{name}:0;").unwrap();
                }
            }
        }
        RowValue::DragTimeline(drag) => {
            if let Some(name) = &drag.name {
                write!(css, "--exact-at{name}:0;").unwrap();
                if plan.facts.motion.knee_range {
                    write!(css, "--exact-knee{name}:0;").unwrap();
                }
            }
        }
        _ => {}
    }
}

/// The shorthand for an animation that can follow a drag. Without one it plays as authored.
fn animation(plan: &Plan, list: &Animations) -> String {
    let entries = list.0.iter().map(|a| {
        let (delay, end) = (a.delay, a.end_time());
        // An endless animation has no end to span, so it holds its start.
        let end = if end.is_finite() { end } else { 0. };
        let state = if a.paused { "paused" } else { "running" };
        let mut a = a.clone();
        (a.delay, a.paused) = (0., false);
        let css = crate::keyframes::shorthand(plan, &Animations(vec![a]));
        let [delay, end] = [delay, end].map(fmt_css_num);
        css.replacen(
            " 0s ",
            &format!(" calc({delay}s - {end}s*var(--exact-progress,0)) "),
            1,
        )
        .replacen(" running ", &format!(" var(--exact-run,{state}) "), 1)
    });
    format!("animation:{};", entries.collect::<Vec<_>>().join(","))
}
