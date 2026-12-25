//! Plan facts shared by cold projection and the browser window.
use crate::control_emission::{choose, optional, select};
use crate::events::{reach::EdgeMargin, Template};
use crate::plan::{descendants, first_prop, first_style, literal_string, scalar_literal, Plan};
use exact_core_engine::SsrCollection;
use exact_kernel_style::{Dimension, NodeType, PropId, RowValue, StyleId, StyleProps, StyleValue};
use exact_plan::{BindingKind, EventKind, NodesId, NodesRow, Opcode, RegionKind, Value};
use std::collections::{BTreeMap, BTreeSet};

#[path = "list_window_lazy.rs"]
mod lazy;
pub(crate) use lazy::lazy_parent;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Widget {
    Set,
    Grid,
}

#[derive(Clone, Copy)]
pub(crate) struct Window {
    pub widget: Option<Widget>,
    pub pitch: f64,
    pub section_spacing: Option<(f64, f64)>,
    project_sections: bool,
    pub port: Option<f64>,
    pub document: bool,
    pub measured: bool,
    padded: bool,
    pub pins: bool,
    keep: Option<exact_plan::Code>,
    estimate: Option<exact_plan::Code>,
    pub end: bool,
    pub start: bool,
    pub scroll: bool,
    pub fragments: bool,
    patch_items: bool,
    fragment_children: bool,
    pub edge_margin: bool,
    margin: Option<EdgeMargin>,
    pub image_rows: bool,
    pub lazy: bool,
    pub recycle: bool,
    pub item_only_key: bool,
    images: bool,
    pub row_root: usize,
}

impl Window {
    // Both the viewport and the snapshot limit the number of rows in the HTML.
    pub fn cold_count(self, list: &SsrCollection) -> usize {
        list.rows.len().min(cold_rows(self.port, self.pitch))
    }

    pub fn complete(self, list: Option<&SsrCollection>) -> bool {
        list.is_some_and(|list| self.cold_count(list) == list.count)
    }

    pub fn row_fields(self, plan: &Plan, scope: &crate::expr::Scope) -> Result<String, String> {
        let mut fields = if let Some(code) = self.estimate {
            format!(
                ",windowPitch:Math.max(1,{}||32)",
                crate::expr::lower(plan, code, scope)?
            )
        } else {
            format!(",windowPitch:{}", self.pitch)
        };
        match self.widget {
            Some(Widget::Set) => fields.push_str(",windowWidget:'set'"),
            Some(Widget::Grid) => fields.push_str(",windowWidget:'grid'"),
            None => (),
        }
        if let Some((top, inset)) = self.section_spacing {
            fields.push_str(&format!(",sectionTop:{top},sectionInset:{inset}"));
        }
        if let Some(code) = self.keep {
            fields.push_str(&format!(
                ",windowKeep:{}",
                crate::expr::lower(plan, code, scope)?
            ));
        }
        let mixed = |fact: fn(&Window) -> bool| windows(plan).values().any(|w| !fact(w));
        for (selected, property) in [
            (self.padded, ",windowPadded:true"),
            (
                self.document && mixed(|w| w.document),
                ",windowDocument:true",
            ),
            (
                self.measured && mixed(|w| w.measured),
                ",windowEstimate:true",
            ),
            (self.pins && mixed(|w| w.pins), ",windowPins:true"),
            (self.scroll, ",windowScroll:true"),
            (self.fragments, ",windowFragment:true"),
            (
                self.patch_items && mixed(|w| w.patch_items),
                ",windowPatch:true",
            ),
            (
                self.edge_margin && mixed(|w| w.edge_margin),
                ",windowMargin:true",
            ),
            (self.recycle && mixed(|w| w.recycle), ",windowRecycle:true"),
            (self.images && mixed(|w| w.images), ",windowImages:true"),
            (
                self.measured && self.image_rows && mixed(|w| !w.measured || w.image_rows),
                ",windowImageRows:true",
            ),
        ] {
            fields.push_if(selected, property);
        }
        Ok(fields)
    }
}

/// The arm and the element of a loop that draws one element and no component in each round.
pub(crate) fn single_row(
    plan: &Plan,
    region: &exact_plan::RegionsRow,
) -> Option<(exact_plan::ArmsId, usize, NodesRow)> {
    let mut arms = region.arms.iter();
    let arm = arms.next()?;
    let mut rows = plan.nodes_at(None, Some(arm));
    let (root, row) = rows.next()?;
    (arms.next().is_none()
        && rows.next().is_none()
        && plan.uses_at(None, Some(arm)).next().is_none()
        && plan.slots_at(None, Some(arm)).next().is_none())
    .then_some((arm, root, row))
}

/// The rows that the HTML holds before the page knows the height of the list.
fn cold_rows(port: Option<f64>, pitch: f64) -> usize {
    ((port.unwrap_or(960.0) / pitch).ceil() as usize).saturating_add(1)
}

fn positive(value: Value) -> Option<f64> {
    match value {
        Value::Number(n) if n.is_finite() && n > 0.0 => Some(n),
        _ => None,
    }
}

fn fixed_pixels(value: Value) -> Option<f64> {
    let Some(text) = value.as_str() else {
        return positive(value);
    };
    let mut style = StyleProps::default();
    style
        .set_dynamic(StyleId::Height, &StyleValue::Text(text.into()))
        .ok()?;
    match style.get(StyleId::Height) {
        RowValue::Dimension(Dimension::Points(height)) if height.is_finite() && height > 0. => {
            Some(f64::from(height))
        }
        _ => None,
    }
}

// Descendant margins can collapse through a block row before its slot becomes absolute.
pub(crate) fn contains_margin(node: exact_core_engine::SsrNode<'_>) -> bool {
    [StyleId::MarginTop, StyleId::MarginBottom]
        .into_iter()
        .any(|side| {
            node.style.mask.has(side)
                && (node.style.relative.get(side).is_some_and(|(_, n)| n != 0.)
                    || !matches!(
                        node.style.get(side),
                        RowValue::Dimension(Dimension::Points(0.))
                    ))
        })
        || node.child_nodes().any(contains_margin)
}

fn admit(plan: &Plan, id: NodesId, node: &NodesRow) -> Option<Window> {
    use NodeType::{Image, Text, View};
    use StyleId::*;
    let prop = |n: &NodesRow, p: PropId| scalar_literal(plan, first_prop(plan, n, p)?.expr);
    let style = |n: &NodesRow, s: StyleId| scalar_literal(plan, first_style(plan, n, s)?.expr);
    let has_style = |n: &NodesRow, s: StyleId| first_style(plan, n, s).is_some();
    let any_style = |n: &NodesRow, ids: &[StyleId]| ids.iter().any(|&s| has_style(n, s));
    let one_of = |n: &NodesRow, id, values: &[&str]| {
        style(n, id)
            .as_ref()
            .and_then(Value::as_str)
            .is_some_and(|v| values.contains(&v))
    };
    let allows = |n: &NodesRow, id, values: &[&str]| !has_style(n, id) || one_of(n, id, values);
    let in_flow = |n: &NodesRow| {
        allows(n, PositionType, &["static", "relative"])
            && !any_style(n, &[Top, Right, Bottom, Left, Transform])
    };
    (node.node_type == NodeType::List as u8
        && matches!(prop(node, PropId::Virtualized), Some(Value::Bool(true)))
        && allows(node, Display, &["block"])
        && plan.nodes_at(Some(id), node.arm).next().is_none()
        && in_flow(node)
        && !any_style(node, &[RowGap, ScrollSnapType]))
    .then_some(())?;
    let mut regions = plan.regions_at(Some(id), node.arm);
    let (_, region) = regions.next()?;
    (region.kind == RegionKind::Each && region.key.len != 0 && regions.next().is_none())
        .then_some(())?;
    let (arm, root, row) = single_row(plan, &region)?;
    let (tag, _) = crate::projection::nodes::plan_element(plan, &row).ok()?;
    let kind = NodeType::from_wire(row.node_type);
    let passive = matches!(kind, Some(View | Text | Image));
    // Plain views and text can vary in height. A percentage needs the list
    // as its containing block, which an absolute slot cannot provide.
    let other = [MarginTop, MarginBottom, MinHeight, MaxHeight];
    let variable = matches!(kind, Some(View | Text))
        && !any_style(&row, &other)
        && !any_style(node, &[BorderWidthTop, BorderWidthBottom])
        && first_style(plan, &row, Height)
            .and_then(|b| literal_string(plan, b.expr))
            .is_none_or(|height| !height.contains('%'));
    let pixels = |id| {
        first_style(plan, &row, id)
            .is_none_or(|b| crate::list_hint::literal_length(plan, b.expr, id).is_some())
    };
    // A negative margin makes a slot shorter than its row, and a computed one can be negative.
    // Contract refuses both on this element, except in `margin-block`.
    let overlaps = |margin| {
        has_style(&row, margin)
            && !style(&row, margin).is_some_and(|value| match value.as_str() {
                Some(text) => !text.contains('-'),
                None => matches!(value, Value::Number(n) if n >= 0.),
            })
    };
    // Past its `max-height`, a row that doesn't clip paints over the rows after it.
    let spills = kind != Some(Image)
        && has_style(&row, MaxHeight)
        && !one_of(&row, OverflowY, &["hidden", "clip", "auto", "scroll"]);
    (plan.regions_at(None, Some(arm)).next().is_none()
        && (passive || matches!(tag.as_str(), "a" | "button"))
        && in_flow(&row)
        && !spills
        && pixels(MinHeight)
        && pixels(MaxHeight)
        && (variable || pixels(Height))
        && ![MarginTop, MarginBottom].into_iter().any(overlaps)
        && allows(&row, Display, &["block", "flex", "grid"]))
    .then_some(())?;
    // The platform button bezel can impose its own minimum height.
    let plain = passive || one_of(&row, Appearance, &["none"]);
    let edges = [PaddingTop, PaddingBottom, BorderWidthTop, BorderWidthBottom];
    let fixed = style(&row, Height)
        .and_then(fixed_pixels)
        .filter(|_| plain && !any_style(&row, &edges) && !any_style(&row, &other));
    allows(node, OverflowY, &["auto", "scroll"]).then_some(())?;
    let port = style(node, Height).and_then(fixed_pixels);
    let content = ["none", "auto", "min-content", "max-content", "fit-content"];
    // The page measures a height it cannot know here.
    let bounded = !allows(node, Height, &content) || !allows(node, MaxHeight, &content);
    let flex_port = style(node, FlexGrow).and_then(positive).is_some()
        && matches!(style(node, MinHeight), Some(Value::Number(0.0)));
    let document = !bounded && !flex_port;
    // Document ports already account for padding via the rail bounding rect.
    let padded = !document && has_style(node, PaddingTop);
    if document {
        (one_of(node, Display, &["block"])
            && one_of(node, MaxHeight, &["none"])
            && !any_style(node, &[Height, MinHeight, FlexGrow, FlexBasis, OverflowY]))
        .then_some(())?;
        for site in crate::mode::ancestry(plan, crate::mode::parent(plan, node)) {
            // A constrained ancestor can shrink the auto-overflow list into its own port.
            let owner = plan.node(site);
            let kind = NodeType::from_wire(owner.node_type);
            (!matches!(kind, Some(NodeType::ScrollView | NodeType::List))
                && in_flow(&owner)
                && !any_style(&owner, &[OverflowY, OverflowX])
                && [Height, MaxHeight, FlexBasis]
                    .into_iter()
                    .all(|s| allows(&owner, s, &["auto", "none"])))
            .then_some(())?;
        }
    }
    let keep = first_prop(plan, node, PropId::KeepMounted).map(|b| b.expr);
    let (pitch, estimate) = match fixed {
        Some(n) => (n, None),
        None => {
            let estimate = first_prop(plan, node, PropId::EstimatedItemHeight).map(|b| b.expr);
            match estimate.and_then(|expr| scalar_literal(plan, expr)) {
                Some(value) => (positive(value)?, None),
                None => (32.0, estimate),
            }
        }
    };
    // The HTML already holds every row of a short list that is written out in the source.
    if bounded
        && !flex_port
        && port.is_none()
        && estimate.is_none()
        && crate::list_hint::literal_list_count(plan, region.subject)
            .is_some_and(|count| count <= cold_rows(port, pitch))
    {
        return None;
    }
    let start = plan
        .events(node)
        .any(|event| event == EventKind::Reachstart);
    let scroll =
        node.handlers.iter().map(|h| plan.handler(h)).any(|h| {
            h.event == EventKind::Scroll && plan.action(h.action).params.len > h.args.len + 2
        });
    let row_id = |node: &NodesRow, depth| {
        first_prop(plan, node, PropId::Id).is_some_and(|id| {
            [Opcode::LoadItem, Opcode::LoadIndex]
                .into_iter()
                .any(|op| crate::active::access(plan, id.expr, op).contains(&depth))
        })
    };
    let parent = Some(NodesId(root as u32));
    let fragment_children = descendants(plan, parent, row.arm, 0, &row_id);
    let changing = |node: &NodesRow, depth| {
        depth != 0
            || !node.handlers.is_empty()
            || matches!(
                NodeType::from_wire(node.node_type),
                Some(NodeType::TextInput | NodeType::Control | NodeType::Video)
            )
            || crate::plan::bindings(plan, node)
                .any(|binding| !exact_plan::bytecode::is_literal(plan, plan.code(binding.expr)))
    };
    let patch_items = changing(&row, 0) || descendants(plan, parent, row.arm, 0, &changing);
    let end = plan.events(node).any(|event| event == EventKind::Reachend);
    let margin = match prop(node, PropId::ReachMargin) {
        Some(value) => value.as_str().and_then(EdgeMargin::parse),
        None if first_prop(plan, node, PropId::ReachMargin).is_none() => {
            Some(EdgeMargin::default())
        }
        None => None,
    };
    let mut image_rows = tag == "img";
    let mut pins = keep.is_some() || can_pin(plan, &row);
    reached(plan, vec![(parent, row.arm)], |node| {
        image_rows |= node.node_type == Image as u8
            && crate::projection::nodes::plan_element(plan, node)
                .is_ok_and(|(tag, _)| tag == "img");
        pins |= can_pin(plan, node);
        true
    });
    let edge_margin =
        end && fixed.is_none() || (start || end) && margin.is_none_or(EdgeMargin::nonzero);
    let fragments = fragment_children || row_id(&row, 0);
    let (lazy, recycle, item_only_key) =
        lazy::classify(plan, arm, &row, root, region, fragments, patch_items);
    let image = |node: &NodesRow, _| lazy::image(plan, node);
    // Section margins collapse in ordinary flow. An absolute slot already
    // includes the preceding section's full bottom margin in its measured height.
    let section_spacing = if prop(node, PropId::ListStyle)
        .is_some_and(|value| matches!(value.as_str(), Some("plain" | "grouped" | "inset-grouped")))
    {
        // Contract proves each margin is a fixed length across rows and modes.
        let margin = |key| {
            let binding = crate::mode::style(plan, &row, key)?;
            let value = scalar_literal(plan, binding.expr)?;
            let (style, _) = crate::mode::read(plan, &binding, &value, 0).ok()?;
            let RowValue::Dimension(length) = style.get(key) else {
                return None;
            };
            Some(f64::from(length.at_basis(&Default::default(), 0.)))
        };
        let top = margin(MarginTop)?;
        let inset = top.min(margin(MarginBottom)?);
        Some((top - inset, inset))
    } else {
        None
    };
    let role = fixed_role(plan, id).filter(|_| section_spacing.is_none());
    let widget = match role.as_deref().and_then(crate::press_keys::applied) {
        Some("grid" | "treegrid") => Some(Widget::Grid),
        Some("listbox" | "menu" | "tree" | "tablist" | "radiogroup" | "feed") => Some(Widget::Set),
        _ => None,
    };
    Some(Window {
        widget,
        pitch,
        section_spacing,
        project_sections: lazy
            && section_spacing.is_some()
            && prop(node, PropId::AccessibilityRole).is_none(),
        port,
        document,
        measured: fixed.is_none(),
        padded,
        keep,
        estimate,
        pins,
        start,
        scroll,
        fragments,
        patch_items,
        fragment_children,
        end,
        edge_margin,
        margin,
        image_rows,
        lazy,
        recycle,
        item_only_key,
        images: lazy && (image(&row, 0) || descendants(plan, parent, row.arm, 0, &image)),
        row_root: root,
    })
}

fn can_pin(plan: &Plan, node: &NodesRow) -> bool {
    let kind = NodeType::from_wire(node.node_type);
    matches!(
        kind,
        Some(NodeType::Pressable | NodeType::TextInput | NodeType::Control | NodeType::Video)
    ) || crate::plan::bindings(plan, node).any(|b| {
        b.kind == BindingKind::Prop
            && matches!(
                PropId::from_wire(b.id),
                Some(
                    PropId::Href
                        | PropId::Focusable
                        | PropId::Markup
                        | PropId::Selectable
                        | PropId::TabIndex
                )
            )
    }) || kind == Some(NodeType::Text)
        && first_style(plan, node, StyleId::UserSelect).and_then(|b| literal_string(plan, b.expr))
            != Some("none")
}

pub(crate) fn visit_list(plan: &Plan, id: NodesId) -> bool {
    crate::resource::outlet_key(plan).is_some() && crate::resource::navigation_shell(plan, id)
}

fn windows<'a>(plan: &'a Plan) -> &'a BTreeMap<usize, Window> {
    plan.facts.list_windows.get_or_init(|| {
        plan.nodes
            .iter()
            .enumerate()
            .filter_map(|(i, node)| {
                (node.node_type == NodeType::List as u8 && !crate::routes::split::pane(plan, i))
                    .then_some(())?;
                let id = NodesId(i as u32);
                (!visit_list(plan, id)).then_some(())?;
                admit(plan, id, &node).map(|window| (i, window))
            })
            .collect()
    })
}

/// Includes constant derives, which can remain runtime reads in the emitted role.
pub(crate) fn fixed_role(plan: &Plan, id: NodesId) -> Option<String> {
    crate::projection::props::constant(plan, id.0 as usize, PropId::AccessibilityRole, true)
}

pub(crate) fn pitch(plan: &Plan, id: NodesId) -> Option<Window> {
    windows(plan).get(&(id.0 as usize)).copied()
}

/// Inline row roots need an explicit block display in their slots.
pub(crate) fn block_row(plan: &Plan, site: usize, tag: &str) -> bool {
    matches!(tag, "a" | "button" | "img" | "svg")
        && first_style(plan, &plan.node(NodesId(site as u32)), StyleId::Display).is_none()
        && windows(plan).values().any(|w| w.row_root == site)
}

pub(crate) fn contains_region(plan: &Plan, id: usize) -> bool {
    !windows(plan).is_empty()
        && plan
            .facts
            .window_regions
            .get_or_init(|| window_regions(plan))
            .contains(&id)
}

// A shared factory must emit element rows if any caller is in a window.
fn window_regions(plan: &Plan) -> BTreeSet<usize> {
    let lists = windows(plan)
        .keys()
        .map(|&i| NodesId(i as u32))
        .map(|site| (Some(site), plan.node(site).arm))
        .collect();
    reached(plan, lists, |node| {
        !matches!(
            NodeType::from_wire(node.node_type),
            Some(NodeType::List | NodeType::ScrollView)
        )
    })
}

// A shared component has no lexical parent, so walk to it from its calls. `enter` sees each
// node on the way and says whether to walk its children. The answer is the regions reached.
fn reached(
    plan: &Plan,
    mut pending: Vec<(Option<NodesId>, Option<exact_plan::ArmsId>)>,
    mut enter: impl FnMut(&NodesRow) -> bool,
) -> BTreeSet<usize> {
    let mut regions = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let scopes = exact_core_regions::template::component_scopes(plan);
    while let Some((parent, arm)) = pending.pop() {
        for (i, node) in plan.nodes_at(parent, arm) {
            if enter(&node) {
                pending.push((Some(NodesId(i as u32)), arm));
            }
        }
        for (i, region) in plan.regions_at(parent, arm) {
            regions.insert(i);
            pending.extend(region.arms.iter().map(|a| (None, Some(a))));
        }
        for (i, call) in plan.uses_at(parent, arm) {
            if seen.insert(call.def) {
                pending.push((None, Some(plan.component_def(call.def).arm)));
            }
            if let Some(fill) = scopes[i].slot_arm {
                pending.push((None, Some(fill)));
            }
        }
    }
    regions
}

pub(crate) fn owns_intersection(plan: &Plan, node: &NodesRow) -> bool {
    contains(plan, node, true) || first_prop(plan, node, PropId::IntersectMargin).is_some()
}

pub(crate) fn contains_node(plan: &Plan, node: &NodesRow) -> bool {
    contains(plan, node, false)
}

fn contains(plan: &Plan, node: &NodesRow, stop_at_list: bool) -> bool {
    for site in crate::mode::ancestry(plan, crate::mode::parent(plan, node)) {
        if NodeType::from_wire(plan.node(site).node_type) == Some(NodeType::List) {
            let window = pitch(plan, site).is_some();
            if window || stop_at_list {
                return window;
            }
        }
    }
    false
}

pub(crate) fn widgets(plan: &Plan) -> bool {
    windows(plan).values().any(|w| w.widget.is_some())
}

pub(crate) fn enabled(plan: &Plan) -> bool {
    !windows(plan).is_empty()
}

pub(crate) fn kept_ports(plan: &Plan, qualified_keys: bool) -> Option<(bool, bool)> {
    let mut ports = (false, false);
    for (&site, window) in windows(plan).iter().filter(|(_, window)| window.measured) {
        let id = NodesId(site as u32);
        let node = plan.node(id);
        if !crate::regions::included(plan, node.parent, node.arm)
            || crate::bindings::dead_length_site(plan, &node)
        {
            continue;
        }
        // A short enclosing key disables height reuse for the whole document.
        (qualified_keys || !plan.repeated(node.arm)).then_some(())?;
        ports = (true, ports.1 || window.document);
    }
    Some(ports)
}

pub(crate) fn route_restore(
    runtime: &str,
    keep_rows: bool,
    document_window: bool,
    split: bool,
    task: bool,
) -> Result<String, String> {
    let entry_key = "/*native-pop{*/entry.key/*}else{*/key/*}native-pop*/";
    let wait_at = choose(split, "waitAt(path)", "waiting=true");
    let element_target = format!("if(next===undefined){wait_at};else y=next;");
    let restore_row = if document_window {
        format!(
            "const list=windowLists.get(node);if(list?.port===node){{const next=windowRestore(list,{entry_key},y);{element_target}}}else if(top===recorded)top=windowRestore(list,{entry_key},top);"
        )
    } else if keep_rows {
        format!("const next=windowRestore(windowLists.get(node),{entry_key},y);{element_target}")
    } else {
        String::new()
    };
    let (before, after, reached) = if document_window {
        let pending = if split {
            "if(top===undefined){top=recorded;waiting=outside=true;}"
        } else {
            "if(top===undefined){top=recorded;waiting=true;}"
        };
        (
            "const [left,recorded]=saved?.window||[0,0];let top=recorded;",
            pending,
            "left||Math.abs(scrollY-top)>=1",
        )
    } else {
        let reached = if task {
            "left||scrollY!==top"
        } else {
            "saved.window[0]||scrollY!==saved.window[1]"
        };
        ("", "const [left,top]=saved?.window||[0,0];", reached)
    };
    let (binding, element_reached) = if keep_rows {
        ("let", "Math.abs(node.scrollTop-y)>=1")
    } else {
        ("const", "node.scrollTop!==y")
    };
    crate::control_emission::parts(
        runtime,
        &[
            ("scroll-binding", binding),
            ("restore-row", &restore_row),
            ("element-reached", element_reached),
            ("window-before", before),
            ("window-after", after),
            ("window-reached", reached),
        ],
    )
}

pub(crate) fn styles_rows(plan: &Plan, site: usize, virtualized: exact_plan::BindingsRow) -> bool {
    !windows(plan).contains_key(&site)
        && !matches!(
            scalar_literal(plan, virtualized.expr),
            Some(Value::Bool(false))
        )
}

pub(crate) fn containment(plan: &Plan) -> bool {
    plan.nodes.iter().enumerate().any(|(i, node)| {
        first_prop(plan, &node, PropId::Virtualized).is_some_and(|b| styles_rows(plan, i, b))
    })
}

pub(crate) fn unwindowed_reach(plan: &Plan) -> bool {
    plan.nodes.iter().enumerate().any(|(i, node)| {
        !windows(plan).contains_key(&i)
            && plan.events(&node).any(|event| event == EventKind::Reachend)
    })
}

// Each flag records whether any selected window needs the feature.
// Keep the per-window predicate and the cross-document union together.
macro_rules! window_flags {
    ($window:ident, $($vis:vis $field:ident => $value:expr,)+) => {
        #[derive(Default, Clone, Copy)]
        pub(crate) struct Selection {
            $($vis $field: bool,)+
            pub reach: bool,
            pub margin: Option<EdgeMargin>,
            pub page_items_indexed: Option<bool>,
            pub lazy: bool,
            pub recycle: bool,
        }

        impl Selection {
            fn include_flags(&mut self, $window: Window) {
                $(self.$field |= $value;)+
            }

            pub(crate) fn merge_from(&mut self, other: &Self) {
                $(self.$field |= other.$field;)+
                self.reach |= other.reach;
                self.margin = self.margin.or(other.margin);
                self.page_items_indexed = self.page_items_indexed.or(other.page_items_indexed);
                self.lazy |= other.lazy;
                self.recycle |= other.recycle;
            }
        }
    };
}

window_flags! {
    window,
    widgets => window.widget.is_some(),
    sections => window.section_spacing.is_some(),
    project_sections => window.project_sections,
    document => window.document,
    element => !window.document,
    proven => !window.measured,
    estimated => window.measured,
    measured_document => window.measured && window.document,
    measured_element => window.measured && !window.document,
    padded => window.padded,
    pins => window.pins,
    keep => window.keep.is_some(),
    resize_pitch => window.estimate.is_some(),
    unpinned => !window.pins,
    pub measured_reach => (window.start || window.end) && window.measured,
    pub measured_end => window.end && window.measured,
    start => window.start,
    end => window.end,
    pub scroll => window.scroll,
    pub(crate) fragments => window.fragments,
    pub(crate) patch_items => window.patch_items,
    literal_items => !window.patch_items,
    fragment_children => window.fragment_children,
    images => window.images,
    no_images => !window.images,
    pub edge_margin => window.edge_margin,
    no_edge_margin => !window.edge_margin,
    image_rows => window.image_rows && window.measured,
    no_image_rows => !window.image_rows && window.measured,
    no_recycle => !window.recycle,
}

impl Selection {
    // A split template paints with the opening document's patcher on every route.
    pub(crate) fn include_siblings(&mut self, opening: &Plan, session: &Plan) {
        for (&site, &window) in windows(session) {
            let id = NodesId(site as u32);
            let node = session.node(id);
            if crate::regions::included(opening, node.parent, node.arm)
                || !crate::regions::included(session, node.parent, node.arm)
                || crate::bindings::dead_length_site(session, &node)
            {
                continue;
            }
            self.include(window);
            self.include_lazy(window);
            if window.lazy
                && window.item_only_key
                && session
                    .regions_at(Some(id), node.arm)
                    .any(|(_, r)| crate::derive::page_view(session, r.subject).is_some())
            {
                self.page_items_indexed = Some(crate::expr::indexed(session));
            }
        }
    }

    pub(crate) fn include(&mut self, window: Window) {
        if window.start || window.end {
            let previous = self.margin.and_then(EdgeMargin::uniform);
            let margin = if self.reach && previous != window.margin {
                None
            } else {
                window.margin
            };
            self.margin = if self.end || window.end {
                margin
            } else {
                Some(EdgeMargin::start_only(margin))
            };
            self.reach = true;
        }
        self.include_flags(window);
    }

    pub(crate) fn include_lazy(&mut self, window: Window) {
        self.lazy |= window.lazy;
        self.recycle |= window.recycle;
    }

    pub(crate) fn enabled(self) -> bool {
        self.proven || self.estimated
    }
}

pub(crate) fn recycle_styles(
    windows: &mut String,
    plan: &Plan,
    census: &crate::census::Census,
) -> Result<(), String> {
    if !census.list_windows.recycle || !crate::expr::Helper::Custom.needed(plan) {
        return Ok(());
    }
    // A recycled node changes owners even when both rows have a style attribute.
    windows.after(
        "function windowReuse(node,row){",
        "if(node._customAttrs||row.attrs.$css)node.removeAttribute('style');node._customStyle=node._customAttrs=node._row=null;",
    )?;
    let mut step = crate::bindings::custom_step(plan).to_owned();
    if census.sdui_document {
        windows.after("function windowReuse(node,row){", "node._x3st=null;")?;
        if !census.development {
            let write = crate::sdui::publish::ROW_STYLE;
            step.push_str(&format!("if(name==='style'){{{write}continue;}}"));
        }
    }
    windows.after("const value=attrs[name];", &step)
}

#[derive(Default)]
pub(crate) struct Adoption<'a> {
    pub publication: Option<&'a crate::viewport_list::Adoption>,
    pub continued: bool,
    pub cold: bool,
    pub artwork: bool,
}

const SCROLL_TO: &str = "/*either-port{*/{if(port===node)node.scrollTo({top:offset/*padded{*/+(state.inset??0)/*}else{*//*}padded*/,behavior:'instant'});else window.scrollTo({top:scrollY+rail.getBoundingClientRect().top+offset,behavior:'instant'});}/*}else{*//*document-port{*/window.scrollTo({top:scrollY+rail.getBoundingClientRect().top+offset,behavior:'instant'});/*}else{*/node.scrollTo({top:offset/*padded{*/+(state.inset??0)/*}else{*//*}padded*/,behavior:'instant'});/*}document-port*//*}either-port*/";
const PREVIEW: &str = "/*lazy{*//*scoped{*/if(row._w){const probe={};row=row._r||windowResolve(probe,{...row});if(probe._windowScope)scopeRetire(probe._windowScope,null);}/*}else{*/if(row._w)row=row._r||windowResolve(null,{...row});/*}scoped*//*}else{*//*}lazy*/";

/// Keeps the first and last rows mounted while the reader is within the margin of their edge.
fn edge_pins(selection: Selection) -> Result<String, String> {
    let uniform_margin = selection.margin.and_then(EdgeMargin::uniform);
    let (read, [before, after]) = match uniform_margin {
        Some(margin) => ("", margin.expressions("height")),
        None => (
            "const [before,after]=listEdgeMargins(node,height);",
            ["before".into(), "after".into()],
        ),
    };
    let nearby = format!("offsetAt(last)<offset+height+{after}");
    let nearby = if selection.measured_end {
        let seen = format!("state.near?.(height,{after})");
        if before == "0" && after == "0" {
            seen
        } else if uniform_margin.is_none() {
            format!("(({before}>0||{after}>0)&&{nearby}||{seen})")
        } else {
            format!("({nearby}||{seen})")
        }
    } else {
        nearby
    };
    crate::control_emission::parts(
        include_str!("list-window-edge.js"),
        &[
            ("margins", read),
            (
                "leading-edge",
                &optional(selection.start, || {
                    format!("if(first>0&&node._startQueue&&offsetAt(1)>offset-({before})&&!pins.includes(0))pins.push(0);")
                }),
            ),
            (
                "trailing-edge",
                &optional(selection.end, || {
                    format!("if(last>=end&&node._edgeQueue&&{nearby}&&!pins.includes(last))pins.push(last);")
                }),
            ),
        ],
    )
}

#[allow(
    clippy::too_many_arguments,
    reason = "Runtime flags mirror emission facts."
)]
pub(crate) fn runtime(
    development: bool,
    (record_scroll, keep_heights): (bool, bool),
    route_links: bool,
    selection: Selection,
    after_scroll: bool,
    adoption: Adoption,
    retained: bool,
    intersection: bool,
    (scoped, qualified_keys, scoped_ids): (bool, bool, bool),
) -> Result<String, String> {
    let kept = keep_heights && selection.estimated;
    let publication = adoption.publication;
    let staged = publication.is_some_and(|a| a.window);
    let either_port = selection.document && selection.element;
    let either_extent = selection.proven && selection.estimated;
    let pinned = selection.pins || selection.edge_margin;
    let images = selection.images && selection.lazy;
    let mut source = String::from(include_str!("list-window.js"));
    // A slot that the first script made or adopted has a key. Its published item can be stale.
    let baked = publication.is_some();
    source.push_if(baked, include_str!("list-window-baked.js"));
    let keyed = baked || selection.scroll || selection.keep;
    source.push_if(keyed, include_str!("list-window-item.js"));
    source.push_if(selection.scroll, include_str!("list-window-scroll.js"));
    source.push_if(selection.keep, include_str!("list-window-keep.js"));
    source.push_if(intersection, include_str!("list-window-intersection.js"));
    if selection.lazy {
        source.push_str(include_str!("list-window-lazy.js"));
        source.push_if(selection.recycle, include_str!("list-window-reuse.js"));
        let pages = selection.page_items_indexed.is_some();
        source.push_if(pages, include_str!("list-window-pages.js"));
        source.push_if(selection.images, include_str!("list-window-images.js"));
    }
    source.push_if(record_scroll, include_str!("list-window-anchor.js"));
    if selection.edge_margin {
        source.push_str(&edge_pins(selection)?);
    }
    // Searches copies of unmounted rows, including stubs inside another list.
    source.push_if(selection.fragments, include_str!("list-window-fragment.js"));
    source.push_if(selection.estimated, include_str!("list-window-measured.js"));
    for (hook, body) in [
        ("/*list.scroll-to*/", SCROLL_TO),
        ("/*list.preview*/", PREVIEW),
        ("/*list.native-link*/", crate::routes::NATIVE_LINK),
        ("/*list.style*/", crate::mutation::BIND_STYLE),
        (
            "/*list.key-budget*/",
            &exact_plan::strings::MAX_STRING.to_string(),
        ),
    ] {
        source = source.replace(hook, body);
    }
    // A choice stands before each one that contains it. An `either-` choice reads a row's own
    // setting on a page with lists of both kinds.
    let source = select(
        &source,
        &[
            ("widgets", selection.widgets),
            ("sections", selection.sections),
            ("section-roles", selection.project_sections),
            ("work", development),
            ("padded", selection.padded),
            ("artwork", adoption.artwork),
            ("cold", adoption.cold),
            ("staged", staged),
            // Until the first frame, the adopted rows can be anywhere in the list.
            ("keeps-baked", staged || adoption.continued),
            ("baked", baked),
            ("reach", selection.reach),
            ("continued", adoption.continued),
            ("retained", retained),
            ("intersection", intersection),
            ("route-links", route_links),
            ("scoped", scoped),
            ("scoped-ids", scoped_ids),
            ("qualified", qualified_keys),
            ("indexed", selection.page_items_indexed == Some(true)),
            ("pages", selection.page_items_indexed.is_some()),
            ("discovers", !development && selection.lazy),
            ("lazy-scopes", selection.lazy && scoped),
            ("lazy", selection.lazy),
            ("document-port", selection.document),
            ("either-port", either_port),
            ("document-kept-port", selection.measured_document),
            (
                "either-kept-port",
                selection.measured_element && selection.measured_document,
            ),
            ("either-extent", either_extent),
            ("proven", selection.proven),
            ("resize-pitch", selection.resize_pitch),
            ("direct-width", kept && !either_port),
            (
                "saves-height",
                selection.reach || selection.measured_element,
            ),
            ("fresh", kept && selection.measured_reach),
            ("fragment-children", selection.fragment_children),
            ("fragments", selection.fragments),
            ("either-images", images && selection.no_images),
            ("images", images),
            (
                "either-rows",
                selection.image_rows && selection.no_image_rows,
            ),
            ("window-image", selection.image_rows),
            ("window-element", selection.measured_element),
            ("either-recycle", selection.no_recycle),
            (
                "either-items",
                selection.patch_items && selection.literal_items,
            ),
            (
                "literal-items",
                selection.literal_items || !selection.patch_items,
            ),
            ("patch-items", selection.patch_items),
            // A refused turn binds only the published slots. A frame would
            // evaluate additional rows after the restored preference returns.
            ("restores", publication.is_some_and(|a| a.restore_window)),
            // A newly built subtree can receive a focus command as soon as the turn mounts it.
            ("keep", selection.keep),
            ("either-pins", selection.unpinned),
            (
                "either-margin",
                selection.edge_margin && selection.no_edge_margin,
            ),
            ("margin", selection.edge_margin),
            ("pins", selection.pins),
            ("pinned", pinned),
            ("enters", selection.edge_margin || selection.keep),
            (
                "leads",
                selection.keep || selection.start && selection.edge_margin,
            ),
            ("start", selection.start),
            // A retained key must move inside the last index unless the list grows.
            // Remember the transition here; two accepted turns can precede one band.
            ("end", selection.end),
            ("after-scroll", after_scroll && selection.scroll),
            ("scroll", selection.scroll),
            ("measured", selection.estimated),
            // Until the reader moves or edits the list, measurements respect a pixel-only restore.
            ("recorded", record_scroll),
            ("window-kept", kept),
            // A measured end distinguishes retreat from forward travel. The rail's
            // gesture owner only reads whether scrolling is active.
            // Back can restore a position without a scroll event. Until the first event,
            // the band's position is where the next gesture starts.
            ("measured-end", selection.measured_end),
            ("recycle", selection.recycle),
            ("scroll-events", selection.estimated || selection.scroll),
        ],
    );
    if development {
        return Ok(source);
    }
    // Only the runtime templates and their fixed parts enter this fragment.
    let mut release = String::with_capacity(source.len());
    for line in source.lines().map(str::trim) {
        if !line.is_empty() && !line.starts_with("//") {
            release.push_str(line);
            release.push('\n');
        }
    }
    Ok(release)
}

#[cfg(test)]
mod tests;
