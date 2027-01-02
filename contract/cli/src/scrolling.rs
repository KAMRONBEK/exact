//! Resolve overflow at target admission, after the complete layout is known.
use crate::SourceMap;
use contract_lower::tags::AttrTarget;
use exact_core_plan::{AdmissionHost, AdmissionSite, ComponentCache, Links, Mounts, StyleColumn};
use exact_kernel_style::NodeType;
use exact_plan::{NodesId, Plan};
use std::collections::{BTreeMap, BTreeSet};

/// The engine and presenter selected by a named target check.
pub fn target_links(host: &str, plan: &Plan) -> (Links, AdmissionHost) {
    const IMAGES: Links = exact_core_link::dynamic_images(StyleColumn::Web);
    let links = match host {
        "ios" => exact_core_link::ios_target(),
        "macos" => exact_core_link::apple_development(true, true),
        "android" => exact_core_link::android_target(),
        _ => IMAGES,
    };
    let links = links
        .with_wakelock(matches!(host, "ios" | "macos" | "android"))
        .with_orientationlock(matches!(host, "ios" | "android"))
        .with_clipboard_writer(exact_core_plan::clipboard_writer_required(plan));
    match host {
        "macos" => (
            exact_core_link::split_readers(links, false),
            AdmissionHost::AppKit,
        ),
        "ios" => (
            exact_core_link::split_readers(links, false),
            AdmissionHost::UIKit,
        ),
        "android" => (
            exact_core_link::android_accounts(links, plan),
            AdmissionHost::AndroidHybrid,
        ),
        _ => (links, AdmissionHost::CURRENT),
    }
}

/// The name in an app that an admission key stands for, or the key itself when it stands for more.
pub fn written_name(key: &str) -> String {
    if let Some(row) = key.strip_prefix("style.") {
        let of_row =
            |target: &AttrTarget| matches!(target, AttrTarget::Styles([id]) if id.name() == row);
        let attrs = contract_lower::vocab::attrs();
        if let Some((name, _)) = attrs.iter().find(|(_, target)| of_row(target)) {
            return name.to_string();
        }
    }
    let prefixes = ["stdlib.", "command.", "handlers.event.", "prop."];
    let name = prefixes.iter().find_map(|prefix| key.strip_prefix(prefix));
    name.filter(|name| !name.contains('.'))
        .unwrap_or(key)
        .into()
}

impl SourceMap {
    /// Make each box with an `overflow` that scrolls a scroll view, unless the target then finds
    /// something else. `inspect` reads the whole plan, passes the site and the text of each
    /// refusal to its last argument, and returns what else the target found. A refusal without a
    /// site costs inspections for each box that it stops.
    pub fn select_scroll_views<E: Eq>(
        &self,
        plan: &mut Plan,
        inspect: impl Fn(&Plan, &mut dyn FnMut(AdmissionSite, &str)) -> E,
    ) {
        let ids = &self.parts().0.scroll_boxes;
        if ids.is_empty() {
            return;
        }
        let inspect = |p: &Plan| {
            let mut sites = Vec::new();
            let rest = inspect(p, &mut |id, text| sites.push((id, text.to_owned())));
            (sites, rest)
        };
        let original = inspect(plan);
        admit_scroll_boxes(plan, ids, &original, &inspect);
    }

    /// The same for a target of [`target_links`] and its presenter.
    pub fn select_native_scroll_views<E: Eq>(
        &self,
        plan: &mut Plan,
        host: &str,
        presenter: impl Fn(&Plan, bool) -> E,
    ) {
        self.select_presented_scroll_views(plan, host, |p, linked, _| presenter(p, linked));
    }

    /// The same with a presenter that passes its refusals on, as `inspect` does in
    /// [`Self::select_scroll_views`].
    pub fn select_presented_scroll_views<E: Eq>(
        &self,
        plan: &mut Plan,
        host: &str,
        presenter: impl Fn(&Plan, bool, &mut dyn FnMut(AdmissionSite, &str)) -> E,
    ) {
        let (links, target) = target_links(host, plan);
        self.select_scroll_views(plan, |p, site| {
            let missing = links
                .admit_on(target, p, &mut *site)
                .map(|admission| admission.missing);
            let linked = missing.as_ref().is_ok_and(|gaps| gaps.is_empty());
            let android = (host == "android").then(|| {
                exact_core_link::android_presenter_refusals(p)
                    .map(|r| {
                        r.sites.iter().for_each(|&id| site(id, &r.key));
                        (r.key, r.message)
                    })
                    .collect::<Vec<_>>()
            });
            (missing, android, presenter(p, linked, site))
        });
    }
}

/// The site and the text of each finding, and what an inspection found besides.
type Findings<E> = (Vec<(AdmissionSite, String)>, E);

/// Each inspection reads the whole plan. Try boxes together, separating nested
/// boxes if a refusal could come from either the child or its parent.
fn admit_scroll_boxes<E: Eq>(
    plan: &mut Plan,
    ids: &[NodesId],
    original: &Findings<E>,
    inspect: &impl Fn(&Plan) -> Findings<E>,
) {
    set_node_types(plan, ids, NodeType::ScrollView);
    if inspect(plan) == *original {
        return;
    }
    set_node_types(plan, ids, NodeType::View);
    let boxes: BTreeSet<_> = ids.iter().copied().collect();
    let tree = plan.clone();
    let mut index = ComponentCache::default();
    let mounts = <Mounts>::new(&tree, &mut index);
    let above = |id: NodesId| {
        let mut above = mounts.ancestors(&tree.node(id));
        above.retain(|id| boxes.contains(id));
        above
    };
    // A box has more boxes above it than each of those has.
    let mut layers = BTreeMap::<_, Vec<_>>::new();
    for &id in ids {
        layers.entry(above(id).len()).or_default().push(id);
    }
    let owners = binding_owners(&tree);
    for layer in layers.values() {
        admit_scroll_layer(plan, layer, &above, &owners, original, inspect);
    }
}

/// The nodes that hold each binding.
fn binding_owners(plan: &Plan) -> Vec<Vec<NodesId>> {
    let mut owners = vec![Vec::new(); plan.bindings.len()];
    for (index, node) in plan.nodes.iter().enumerate() {
        for id in node.bindings.iter() {
            owners[id.0 as usize].push(NodesId(index as u32));
        }
    }
    owners
}

fn admit_scroll_layer<E: Eq>(
    plan: &mut Plan,
    layer: &[NodesId],
    above: &impl Fn(NodesId) -> Vec<NodesId>,
    owners: &[Vec<NodesId>],
    original: &Findings<E>,
    inspect: &impl Fn(&Plan) -> Findings<E>,
) {
    set_node_types(plan, layer, NodeType::ScrollView);
    let before: BTreeSet<_> = original.0.iter().collect();
    let mut left: BTreeSet<_> = layer.iter().copied().collect();
    let mut retried = Vec::new();
    // A target can stop at its first refusals, so each round may show more of them.
    loop {
        let found = inspect(plan);
        if found == *original {
            break;
        }
        let after: BTreeSet<_> = found.0.iter().collect();
        let mut refused = BTreeSet::new();
        let mut unsure = BTreeSet::new();
        for (site, _) in before.symmetric_difference(&after) {
            use AdmissionSite::{Binding, Handler, Node, NodeBinding};
            let id = match *site {
                Node(id) | Handler(id, _) | NodeBinding(id, _) => id,
                Binding(id) => match owners[id.0 as usize][..] {
                    [owner] => owner,
                    ref several => {
                        unsure.extend(several.iter().filter(|id| left.contains(id)));
                        continue;
                    }
                },
                _ => continue,
            };
            if left.contains(&id) {
                refused.insert(id);
            } else {
                // A menu can cause a refusal on its opener in another box.
                // Retry that box even when it is the opener's only scroll ancestor.
                unsure.extend(above(id).into_iter().filter(|id| left.contains(id)));
            }
        }
        unsure.retain(|id| !refused.contains(id));
        let stopped: Vec<_> = refused.union(&unsure).copied().collect();
        if stopped.is_empty() {
            // A finding has no site, or the site is not in the box that causes it.
            set_node_types(plan, layer, NodeType::View);
            admit_scroll_batch(plan, layer, original, inspect);
            return;
        }
        set_node_types(plan, &stopped, NodeType::View);
        stopped.iter().for_each(|id| _ = left.remove(id));
        retried.extend(unsure);
    }
    if !retried.is_empty() {
        admit_scroll_batch(plan, &retried, original, inspect);
    }
}

fn admit_scroll_batch<E: Eq>(
    plan: &mut Plan,
    ids: &[NodesId],
    original: &E,
    inspect: &impl Fn(&Plan) -> E,
) {
    set_node_types(plan, ids, NodeType::ScrollView);
    if inspect(plan) == *original {
        return;
    }
    set_node_types(plan, ids, NodeType::View);
    if ids.len() == 1 {
        return;
    }
    let (left, right) = ids.split_at(ids.len() / 2);
    admit_scroll_batch(plan, left, original, inspect);
    admit_scroll_batch(plan, right, original, inspect);
}

fn set_node_types(plan: &mut Plan, ids: &[NodesId], kind: NodeType) {
    let nodes = plan.nodes.to_mut();
    for id in ids {
        nodes[id.0 as usize].node_type = kind as u8;
    }
}
