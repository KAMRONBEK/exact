use super::*;
use exact_plan::{Code, CodeSlice, NodesId};
use AdmissionHost::AndroidCanvas;

pub(super) fn support<const DATA: bool, const SELECT: u32, const DOCUMENT: bool>(
    p: &Plan,
    links: Links,
    host: AdmissionHost,
    lookup: &impl Fn(&str) -> Option<Lower>,
    a: &mut Admission,
    duplicate_layout: bool,
) {
    let controls = || SELECT & links.property_mask & CONTROLS != 0;
    let control_host = controls().then_some(host);
    for (key, &n) in &a.used {
        // The page draws a dial's colours. Its value is a slot and a derive here.
        // The document graph evaluates the gates of package reads and runs no action of a
        // reader. The renderer refuses any package call that the engine releases, before it
        // asks the host (LLP 1153.004 §8).
        let in_browser = |key: &str| match key.strip_prefix("command.") {
            Some(name) => p.module_named(name).is_some(),
            None => matches!(
                key,
                "table.dials"
                    | "modules.send"
                    | "send.modules"
                    | "resource.modules"
                    | "completion.modules"
            ),
        };
        if DOCUMENT && in_browser(key) {
            continue;
        }
        if (duplicate_layout && key == "style-binding.duplicate-computed")
            || (host != AndroidCanvas
                && key == "command.stopPropagation"
                && code::non_key_stop(p, links.windows_events()))
            || code::conditional_wheel_veto(p, host, key)
            || !links.supports::<DATA, SELECT>(key, lookup, p.router.is_some(), control_host)
        {
            Admission::set_count(&mut a.missing, key, n);
        }
    }
    if DATA
        && !p.fetches.is_empty()
        && needs_failure_records::<SELECT>(p, &a.used)
        && links.fetches.is_some_and(|fetch| fetch.failure.is_none())
    {
        a.count_str("fetches.failure-unlinked", 1, false);
    }
}

pub(super) fn code_counts<'a, const DATA: bool, const SELECT: u32>(
    p: &Plan,
    links: Links,
    host: AdmissionHost,
    scan: &mut code::Scan,
    (pooled, code_at): (bool, &impl Fn(Code) -> CodeSlice<'a>),
    site: &mut impl FnMut(AdmissionSite, &str),
    mut record: impl FnMut(&str, usize),
) -> (census::Counts, Vec<usize>) {
    let code_counts =
        census::count::<DATA, SELECT>(p, links, host, scan, (pooled, code_at), site, &mut record);
    events::inspect::<SELECT>(p, links, host, &mut record);
    crate::admission_support::check_derives(p, scan, code_at, &mut record);
    let (order, _) = code::derive_order::<DATA, SELECT>(p, false).unwrap_or_else(|reason| {
        record(reason, 1);
        Default::default()
    });
    (code_counts, order)
}

pub(super) fn text_root(p: &Plan, links: Links, mut record: impl FnMut(&str, usize)) {
    let root = p.node(NodesId(0));
    record("node.Text", 1);
    record("prop.text", 1);
    record("nodes.arm", usize::from(root.arm.is_some()));
    record("nodes.surface", usize::from(root.surface.is_some()));
    record(
        "layout.container-unlinked",
        usize::from(links.layout.is_none() && needs_layout(p)),
    );
}

pub(super) fn nodes_and_regions<const SELECT: u32>(
    p: &Plan,
    links: Links,
    host: AdmissionHost,
    mut record: impl FnMut(&str, usize),
) -> impl Fn(&exact_plan::NodesRow) -> Option<NodesId> + '_ {
    let nodes = p.nodes.len();
    record("nodes.empty-revision", usize::from(nodes == 0));
    record(
        "nodes.boot-budget",
        nodes.saturating_sub(exact_core::launch::MOUNT_LIMIT),
    );
    if SELECT & COMPONENTS == 0 || links.property_mask & COMPONENTS == 0 {
        record("components.unlinked", p.component_defs.len());
    }
    let parent = p.layout_parents();
    if !p.regions.is_empty() || !p.component_uses.is_empty() {
        if links.regions.is_some_and(|r| r.kept.is_none())
            && p.regions
                .iter()
                .zip(p.component_regions())
                .any(|(r, skip)| !skip && r.kind == exact_plan::RegionKind::Each)
        {
            record("regions.kept-unlinked", 1);
        }
        let columns = links.selected_columns::<SELECT>();
        let region_styles = links.region_styles::<SELECT>().map(|(unit, read, column)| {
            let mut s = *unit;
            s.baked = s.baked.filter(|_| SELECT & MOUNTED_STYLE != 0);
            (host, s, read, column)
        });
        if let Err(r) = links
            .region_shape::<SELECT>(p)
            .ok_or("regions.unlinked")
            .and_then(|f| f(p, region_styles.as_ref(), columns))
        {
            record(r, 1);
        }
    }
    parent
}
