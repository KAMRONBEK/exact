//! The field's placeholder binding carries the alternatives, separated by line feeds.
//! Its dataset marks that binding so an ordinary placeholder stays a single string.

use crate::{plan::Plan, projection::props::html_attribute, scroll_start::BoxScript};
use exact_kernel_style::NodeType;

pub(crate) const ATTRIBUTE: &str = "data-exact-placeholder-choices";

pub(crate) const SCRIPT: BoxScript = BoxScript {
    // The attribute name alone can occur in page text.
    attribute: " data-exact-placeholder-choices=\"",
    source: include_str!("hint-fit.js"),
    holds: |plan, site, node| node.node_type == NodeType::TextInput as u8 && choices(plan, site),
    added: "",
    ended: "widths.clear();sizes.disconnect();changes.disconnect();document.fonts.removeEventListener('loading',loading);",
};

pub(crate) fn choices(plan: &Plan, site: usize) -> bool {
    crate::expr::dataset::has_key(plan, site, contract_lower::dataset::HINT_CHOICES_KEY) == Ok(true)
}

pub(crate) fn markup(text: &str) -> String {
    let fallback = text
        .rsplit('\n')
        .find(|s| !s.is_empty())
        .unwrap_or_default();
    html_attribute("placeholder", fallback) + &html_attribute(ATTRIBUTE, text)
}

#[test]
fn mentioning_the_attribute_does_not_install_the_observer() {
    let html = crate::expr_tests::build(
        r#"component App:
  view:
    input placeholder="data-exact-placeholder-choices" aria-label="Search"
"#,
    )
    .unwrap();
    assert!(!html.contains("<script"), "{html}");
}
