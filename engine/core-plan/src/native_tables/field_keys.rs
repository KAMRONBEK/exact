//! Reserved dataset keys that select a native field reader.
#[cfg(not(exact_core_no_std))]
use super::{NodeType, Plan};

pub(crate) const HINT_SIZE_KEY: &str = "exact-placeholder-size";

pub fn placeholder_size(data: &str) -> Option<u8> {
    exact_core_eval::native_props::string_property(data, HINT_SIZE_KEY)?
        .parse()
        .ok()
        .filter(|size| (1..=127).contains(size))
}

#[cfg(not(exact_core_no_std))]
pub fn hint_size(plan: &Plan) -> bool {
    field_key(plan, HINT_SIZE_KEY)
}

#[cfg(any(
    not(exact_core_no_std),
    all(
        exact_native,
        any(not(exact_core_product), exact_apple_hint_choices, exact_hint_size)
    )
))]
pub(crate) const CHOICES: &str = "exact-placeholder-choices";

/// Whether this dataset says that each line of the placeholder is a hint of its own.
#[cfg(not(exact_core_no_std))]
pub fn placeholder_choices(data: &str) -> bool {
    exact_core_eval::native_props::string_property(data, CHOICES).as_deref() == Some("true")
}

#[cfg(not(exact_core_no_std))]
pub fn hint_choices(plan: &Plan) -> bool {
    field_key(plan, CHOICES)
}

#[cfg(not(exact_core_no_std))]
fn field_key(plan: &Plan, key: &str) -> bool {
    plan.strings.iter().any(|s| s == key)
        && plan.nodes.iter().any(|node| {
            node.node_type == NodeType::TextInput as u8
                && crate::presentation::may_have_dataset_key(plan, &node, key)
        })
}

/// Android shares the optional hint paint between sizing and fitting.
#[cfg(not(exact_core_no_std))]
pub fn android_hint_paint(plan: &Plan) -> bool {
    hint_size(plan) || hint_choices(plan)
}

/// A reserved dataset key selects the field reader even on a plain textarea.
#[cfg(not(exact_core_no_std))]
pub fn editor_find(plan: &Plan) -> bool {
    field_key(plan, "exact-find")
}

#[test]
fn hint_size_fits_the_field_traits() {
    let sizes = [0, 1, 127, 128, 200].map(|size| {
        let data = alloc::format!(r#"{{"exact-placeholder-size":"{size}"}}"#);
        placeholder_size(&data)
    });
    assert_eq!(sizes, [None, Some(1), Some(127), None, None]);
}
