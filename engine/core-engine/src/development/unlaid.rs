use super::*;
use exact_core_plan::{BindingKey, Links};
use exact_plan::BindingsId;
use exact_schema::StyleId;

impl Compiled {
    /// Name the styles that stop a hostless test, where they are first written. Other refusals
    /// keep `reason`.
    pub(super) fn unlaid_styles(&self, links: Links, reason: String) -> String {
        let missing = links.admit(&self.plan).unwrap_or_default().missing;
        let styles: BTreeSet<String> = missing
            .keys()
            .filter_map(|key| {
                let name = key
                    .strip_prefix("value.")
                    .unwrap_or(key)
                    .strip_prefix("style.")?;
                let style = StyleId::from_name(name)?;
                let node = self.plan.nodes.iter().position(|n| {
                    (n.bindings.start..n.bindings.start + n.bindings.len)
                        .any(|id| self.plan.binding(BindingsId(id)).is_style(style))
                })?;
                let at = self.dev.locations.table.get(0, node as u64)?;
                let line = at.position[0];
                Some(format!("`{}` ({}:{line})", name.replace('_', "-"), at.path))
            })
            .collect();
        if styles.is_empty() {
            return reason;
        }
        let styles = Vec::from_iter(styles).join(", ");
        format!("The app cannot run without a host, because only a host applies these styles: {styles}. Test it in a browser with `exact test web`.")
    }
}
