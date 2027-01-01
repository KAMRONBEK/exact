//! The styles that only the uniform renderer draws in a Linux window (LLP 1172.023.007 D10, D18).
use super::refusal::only;
use exact_core_plan::BindingKey;
use exact_plan::{BindingsRow, Plan};
use exact_schema::{NodeType, StyleId};

const EFFECTS: &[StyleId] = &[
    StyleId::BackgroundImage,
    StyleId::BoxShadow,
    StyleId::Filter,
    StyleId::TextShadow,
    StyleId::TextStrokeWidth,
    StyleId::TextStrokeColor,
];
const BORDERS: &[StyleId] = &[
    StyleId::BorderStyleTop,
    StyleId::BorderStyleRight,
    StyleId::BorderStyleBottom,
    StyleId::BorderStyleLeft,
];

/// Whether the renderer draws this style of an element. A text field and every control but a button are
/// GTK's own, with GTK's looks.
pub(super) fn draws(p: &Plan, kind: NodeType, control: Option<&str>, b: &BindingsRow) -> bool {
    let is = |styles: &[StyleId]| styles.iter().any(|style| b.is_style(*style));
    let own = match kind {
        NodeType::TextInput => false,
        NodeType::Control => control == Some("button"),
        _ => true,
    };
    own && (is(EFFECTS) || is(BORDERS) && only(p, b, &["solid", "dashed", "dotted", "none"]))
}

/// Why an app with the renderer cannot have a style that Linux has not elsewhere.
pub(super) fn refusal(style: StyleId, name: &str) -> Option<String> {
    let is_effect = EFFECTS.contains(&style);
    is_effect.then(|| {
        format!("Linux does not draw `{name}` on this control. Put it on a box around the control.")
    })
}
