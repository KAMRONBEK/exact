use super::sites::{selected_layout_kind, BindingKey};
use super::support::{Field, Lower};
use crate::vocab::{NodeType, StyleId as S};
use crate::{Admission, AdmissionHost, AdmissionSite, StyleColumn};
use alloc::{boxed::Box, string::String, vec::Vec};
use core::{any::Any, cell};
use exact_core::keyed::{
    instances::Instances,
    schedule::Interval,
    tree::{Node, StyleOf},
};
use exact_core::{CoreFault, SlotId, Turn};
use exact_core_regions::template::{component_scopes, Template};
use exact_plan::{BindingCache, NodesId, Plan, Value};

/// The shortcuts in LLP 1190 C9.2 refresh text or styles. A computed property
/// such as an image source needs the ordinary row renderer.
pub fn refreshes_leaves(p: &Plan) -> bool {
    use exact_plan::RegionKind;
    p.theme.is_empty()
        && p.nodes.iter().any(|node| {
            let mut arms = core::iter::successors(node.arm, |&id| p.region(p.arm(id).region).arm);
            if !node.handlers.is_empty()
                || !arms.any(|id| p.region(p.arm(id).region).kind == RegionKind::Each)
            {
                return false;
            }
            let mut computed = false;
            for binding in crate::node_bindings(p, &node) {
                if crate::binding_literal_value(p, &binding).is_some() {
                    continue;
                }
                if node.node_type == NodeType::Text as u8 {
                    return true;
                }
                // The registry writer need not link the image table itself.
                if binding.is_prop(crate::vocab::PropId::ImageSource)
                    || matches!(crate::rule_of(&binding, None), Some(Lower::Property(_)))
                {
                    return false;
                }
                computed = true;
            }
            computed
        })
}

pub(crate) type RegionStyles<'a> = (&'a crate::StyleUnit, StyleOf<Value>, Option<StyleColumn>);

pub(crate) type RegionTemplate = fn(
    &Plan,
    Option<RegionStyles<'static>>,
    Option<&'static crate::ColumnLink>,
) -> Result<Template, &'static str>;

/// The admission and mount operations are selected together for regional descriptions.
pub struct DescriptionMargins {
    pub(crate) accepts: fn(&Plan, &exact_plan::NodesRow, &str) -> bool,
    pub(crate) mount: fn(&Plan, &mut Turn<'_>, SlotId, Option<&Value>) -> Result<(), CoreFault>,
}

/// The renderer shares these operations so each region needs only one pointer to them.
pub struct RegionTree {
    pub(super) paragraphs: Option<fn(&Plan, &mut Admission, &mut dyn FnMut(AdmissionSite, &str))>,
    pub attach: fn(&mut Turn<'_>, SlotId) -> Result<(), CoreFault>,
    pub reconcile: fn(
        &mut Turn<'_>,
        SlotId,
        Vec<Node<Value>>,
        &Instances<Value>,
        &mut Instances<Value>,
        Option<&exact_core::keyed::tree::Siblings<Value>>,
        &crate::Repeated<'_>,
        Option<StyleOf<Value>>,
    ) -> Result<(), CoreFault>,
}

/// Keyed renderer operations selected by products with regions.
#[derive(Clone, Copy)]
pub struct RegionLinks {
    /// An authored test has no presenter to place the list or retain its initial rows.
    #[cfg(not(exact_core_product))]
    pub hostless_lists: bool,
    pub shape: crate::RegionShape,
    /// The child interval the plan's outer regions share, which places the marker.
    pub interval: fn(&Plan) -> Option<Interval<NodesId>>,
    pub lower: fn(
        &Plan,
        crate::BodyLink,
        Option<RegionStyles<'static>>,
        Option<&'static crate::ColumnLink>,
        Option<RegionTemplate>,
    ) -> Result<Box<dyn Any>, String>,
    pub tree: &'static RegionTree,
    pub render: crate::RegionRender,
    /// Implied margins for fixed description tags mounted by this region renderer.
    pub descriptions: Option<&'static DescriptionMargins>,
    /// A plan whose regions are all conditional links no kept rows.
    pub kept: Option<crate::KeptLinks>,
    /// A plan whose root has no list among other content links none.
    pub beside: Option<crate::RootLists>,
}

/// The keyed forest also mounts static siblings between outer regions and their descendants.
pub(crate) fn in_forest(
    p: &Plan,
    span: Option<Interval<NodesId>>,
    mut node: exact_plan::NodesRow,
) -> bool {
    let Some(span) = span else {
        return node.arm.is_some();
    };
    loop {
        if node.arm.is_some() || span.contains(node.parent, node.order) {
            return true;
        }
        let Some(parent) = node.parent else {
            return false;
        };
        node = p.node(parent);
    }
}

/// A computed border also needs the authored edge ordinal to select its reader.
pub(crate) fn computed_field(ordinal: u16, field: Field) -> Field {
    match field {
        Field::Style(p, written) => Field::border(ordinal, p, written).unwrap_or(field),
        _ => field,
    }
}

fn unread<const ROWS: u32>(b: &exact_plan::BindingsRow) -> bool {
    ROWS & crate::UNREAD_ROWS != 0
        && b.kind == exact_plan::BindingKind::Style
        && super::support::unread_style::<ROWS>(b.id)
}

/// An authored test leaves a style it cannot read at its initial value.
#[inline(always)]
fn classify_binding<const LISTS: bool, const ROWS: u32>(
    p: &Plan,
    b: &exact_plan::BindingsRow,
    styles: Option<RegionStyles<'_>>,
    columns: Option<&'static crate::ColumnLink>,
) -> Result<Option<Field>, &'static str> {
    let field = classify_read::<LISTS, ROWS>(p, b, styles, columns);
    #[cfg(not(exact_core_product))]
    if b.kind == exact_plan::BindingKind::Style && columns.is_some_and(|c| c.authored) {
        return Ok(field.unwrap_or(None));
    }
    field
}

#[inline(always)]
fn classify_read<const LISTS: bool, const ROWS: u32>(
    p: &Plan,
    b: &exact_plan::BindingsRow,
    styles: Option<RegionStyles<'_>>,
    columns: Option<&'static crate::ColumnLink>,
) -> Result<Option<Field>, &'static str> {
    if crate::support::browser_only(b) {
        return Ok(None);
    }
    if const { ROWS & crate::HIDDEN_TEXT != 0 }
        && crate::visibility::declaration(b)
        && !columns.is_some_and(crate::ColumnLink::visibility)
    {
        return Ok(None);
    }
    let scalar = crate::code::Scan::scalar(&p.code_at(b.expr)).is_some();
    if unread::<ROWS>(b) {
        return scalar
            .then_some(None)
            .ok_or("regions.style-binding.computed");
    }
    let unit = styles.map(|(unit, ..)| unit);
    let column = styles.and_then(|(_, _, column)| column);
    match crate::rule_of(b, columns) {
        Some(Lower::Metadata) => Ok(None),
        Some(Lower::ControlType) => {
            Ok(columns.and_then(|_| crate::theme::dynamic_control_field(p, b)))
        }
        Some(rule @ (Lower::PlaceholderColour | Lower::Paint(_))) => {
            if scalar {
                return Ok(None);
            }
            unit.and_then(|unit| unit.prepare(p, b, true, None, column))
                .map(|_| rule.field(b.written))
                .ok_or("regions.style-binding.computed")
        }
        Some(rule) => {
            let Some(mut f) = rule.field(b.written) else {
                return (ROWS & crate::CONTROLS != 0)
                    .then_some(None)
                    .ok_or("regions.arm-bindings");
            };
            if let Field::Style(property, _) = f {
                if !scalar && b.kind == exact_plan::BindingKind::Style {
                    let closed = super::code::guarded_values::<ROWS>(p, b, |v| {
                        crate::baked::region_value(p, b, property, &v, styles)
                    });
                    if closed.is_none()
                        && (super::code::guarded_values::<ROWS>(p, b, |_| Some(())).is_some()
                            || unit
                                .and_then(|u| {
                                    if property == exact_core::style_ir::StylePropId::LINE_HEIGHT {
                                        u.region_height(p, b, column)
                                    } else {
                                        u.prepare(p, b, false, None, column)
                                    }
                                })
                                .is_none())
                    {
                        return Err("regions.style-binding.computed");
                    }
                    f = computed_field(b.id, f);
                }
            }
            Ok(Some(f))
        }
        None if (p.surface == "terminal" || crate::IMAGE_NODES || ROWS & crate::IMAGES != 0)
            && b.is_prop(crate::vocab::PropId::ImageSource) =>
        {
            Ok(Some(Field::String(
                exact_core::scene_delta::StringProperty::ImageSource,
            )))
        }
        None if ROWS & crate::IMAGES != 0
            && matches!(b.style_id(), Some(S::Mode | S::Widows | S::Orphans)) =>
        {
            Ok(None)
        }
        None if LISTS && crate::lists::owned_option(b) => Ok(None),
        None if crate::support::noted(b) => Ok(None),
        None if const { ROWS & crate::CONTROLS != 0 }
            && !crate::visibility::declaration(b)
            && !crate::style_selection::outline_binding(b) =>
        {
            Ok(None)
        }
        None => Err("regions.arm-bindings"),
    }
}

// Standalone iOS sessions use the dynamic engine even when their menus are fixed.
pub(super) const LIVE_OPTIONS: bool =
    cfg!(exact_live_options) || !cfg!(any(exact_core_product, target_os = "ios"));

/// Selects, and groups in them, whose options can change without replacing the control.
pub fn select_mounts(p: &Plan) -> impl Iterator<Item = NodesId> + '_ {
    crate::mount_parents(p).filter(|&id| {
        crate::sites::form_control(p, &p.node(id))
            == Some(exact_core::layout_seam::LayoutKind::Select)
            || option_group(p, &p.node(id))
    })
}

/// Headings over the options of a select's menu.
pub fn option_groups(p: &Plan) -> impl Iterator<Item = NodesId> + '_ {
    nodes(p, option_group)
}

/// Options whose text holds a title and the line under it.
pub fn option_lines(p: &Plan) -> impl Iterator<Item = NodesId> + '_ {
    nodes(p, |p, n| {
        option(p, n)
            && n.bindings
                .iter()
                .any(|id| p.binding(id).is_prop(crate::vocab::PropId::Rows))
    })
}

fn nodes(
    p: &Plan,
    test: fn(&Plan, &exact_plan::NodesRow) -> bool,
) -> impl Iterator<Item = NodesId> + '_ {
    let rows = (0..).map(NodesId).zip(p.nodes.iter());
    rows.filter(move |(_, n)| test(p, n)).map(|(id, _)| id)
}

fn option(p: &Plan, n: &exact_plan::NodesRow) -> bool {
    n.node_type == crate::vocab::NodeType::Text as u8
        && crate::sites::literal_text(p, n, crate::vocab::PropId::SemanticTag) == Some("option")
}

fn option_group(p: &Plan, n: &exact_plan::NodesRow) -> bool {
    n.node_type == crate::vocab::NodeType::View as u8
        && crate::sites::literal_text(p, n, crate::vocab::PropId::SemanticTag) == Some("optgroup")
}

pub(super) fn check_options<const SELECT: u32>(
    mounts: &crate::Mounts<'_, SELECT>,
    admission: &mut crate::Admission,
    site: &mut dyn FnMut(crate::AdmissionSite, &str),
) {
    let p = mounts.plan;
    let mut refuse = |id, key| {
        site(crate::AdmissionSite::Node(id), key);
        admission.count_str(key, 1, false);
    };
    let selects: alloc::collections::BTreeSet<_> = select_mounts(p).collect();
    if selects.is_empty() {
        return;
    }
    // The outer interval can sit above the select. Check every attachment,
    // including inactive arms and fills shared between component calls.
    mounts.visit_children(|child, parent, _| {
        if selects.contains(&parent) {
            let n = p.node(child);
            if !option(p, &n) && !option_group(p, &n) {
                refuse(child, "select.child");
            }
        }
    });
}

fn scopes<const ROWS: u32>(p: &Plan) -> Vec<exact_core_regions::template::ComponentScope> {
    (ROWS & crate::COMPONENTS != 0)
        .then(|| component_scopes(p))
        .unwrap_or_default()
}

/// The template of a plan's regions. `ROWS` selects the bindings, layout kinds
/// and component calls an arm can declare.
pub(crate) fn shape<const LISTS: bool, const ROWS: u32>(
    p: &Plan,
    styles: Option<RegionStyles<'static>>,
    columns: Option<&'static crate::ColumnLink>,
) -> Result<Template, &'static str> {
    let slots = p.bindings.cacheable_len().min(64);
    let checked = cell::LazyCell::new(move || cell::RefCell::new(BindingCache::new(slots)));
    Template::declared(
        p,
        scopes::<ROWS>(p),
        (ROWS & crate::UNREAD_ROWS != 0).then_some(unread::<ROWS>),
        selected_layout_kind::<LISTS, ROWS>,
        move |p, b| {
            checked.borrow_mut().get_or_insert_with(*b, || {
                classify_binding::<LISTS, ROWS>(p, b, styles, columns)
            })
        },
    )
}

/// A region, component or slot can supply runs to a paragraph.
pub fn paragraph_regions(p: &Plan) -> bool {
    crate::mount_parents(p).any(|id| p.node(id).node_type == NodeType::Text as u8)
}

pub(super) fn reject(
    id: NodesId,
    admission: &mut Admission,
    site: &mut dyn FnMut(AdmissionSite, &str),
) {
    site(AdmissionSite::Node(id), "regions.container");
    admission.count_str("regions.container", 1, true);
}

pub(super) fn paragraphs<const ROWS: u32>(
    p: &Plan,
    admission: &mut Admission,
    site: &mut dyn FnMut(AdmissionSite, &str),
) {
    let text = NodeType::Text as u8;
    let paragraph = |id| p.node(id).node_type == text;
    // An arm root can attach at multiple calls or slot outlets, even
    // when the initial state selects a different arm.
    let cache = (ROWS & crate::COMPONENTS != 0).then(Default::default);
    let mounts = crate::Mounts::<ROWS> {
        plan: p,
        components: cache.as_ref(),
    };
    for (i, n) in p.nodes.iter().enumerate() {
        if n.parent.is_none()
            && n.arm.is_some()
            && n.node_type != text
            && !mounts
                .ancestors_until(None, n.arm, Some(&paragraph), |_, _, _| true)
                .is_empty()
        {
            reject(NodesId(i as u32), admission, site);
        }
    }
}

pub(super) fn check<const LISTS: bool, const ROWS: u32>(
    p: &Plan,
    styles: Option<&(
        AdmissionHost,
        crate::StyleUnit,
        StyleOf<Value>,
        Option<StyleColumn>,
    )>,
    columns: Option<&'static crate::ColumnLink>,
    refuse: &mut dyn FnMut(exact_plan::BindingsId, &'static str),
) -> Result<(), &'static str> {
    // An update can introduce a select mount below the outer region's root.
    if !LIVE_OPTIONS && select_mounts(p).next().is_some() {
        return Err("select.options");
    }
    let uikit = matches!(styles, Some((AdmissionHost::UIKit, ..)));
    let styles = styles.map(|(_, unit, read, column)| (unit, *read, *column));
    let mut checked = None;
    Template::check(
        p,
        scopes::<ROWS>(p),
        |n| selected_layout_kind::<LISTS, ROWS>(p, n),
        |id| {
            let b = p.binding(id);
            // UIKit checks every filter at its declaration, where a refusal
            // can name the binding even when several arms share it.
            if uikit && b.is_style(S::Filter) {
                return Ok(None);
            }
            let cache =
                checked.get_or_insert_with(|| BindingCache::new(p.bindings.cacheable_len()));
            let field = cache.get_or_insert_with(b, || {
                classify_binding::<LISTS, ROWS>(p, &b, styles, columns)
            });
            // A host may have a specific repair for just one of the refused styles.
            if let Err(key @ "regions.style-binding.computed") = field {
                refuse(id, key);
                return Ok(None);
            }
            field
        },
    )
}

pub(super) fn lower<const ROWS: u32>(
    p: &Plan,
    body: crate::BodyLink,
    styles: Option<RegionStyles<'static>>,
    columns: Option<&'static crate::ColumnLink>,
    template: Option<RegionTemplate>,
) -> Result<Box<dyn Any>, String> {
    let template = template.unwrap_or(shape::<false, ROWS>)(p, styles, columns)?;
    let forest = template.lower_forest(p, body)?;
    if const { ROWS & crate::TIMERS != 0 } {
        forest.scope_timed_arms(p);
    }
    Ok(Box::new(forest))
}

impl crate::RegionLinks {
    pub(crate) fn hostless_lists(&self) -> bool {
        #[cfg(not(exact_core_product))]
        return self.hostless_lists;
        #[cfg(exact_core_product)]
        false
    }

    /// Link the paragraph child check only for plans with inline regions.
    pub const fn with_paragraphs<const ROWS: u32>(mut self) -> Self {
        self.tree = crate::links::tree::<true, ROWS>();
        self
    }

    /// Install the implied margins of fixed description tags on each region mount.
    pub const fn with_descriptions(mut self) -> Self {
        self.descriptions = Some(&DescriptionMargins {
            accepts: crate::tags::conditional_scope,
            mount: crate::tags::mount,
        });
        self
    }

    /// Keep the rows of the root's lists that stand among other content.
    pub const fn with_rows_beside(mut self) -> Self {
        self.beside = Some(crate::links::ROOT_LISTS);
        self
    }

    /// Select the same regional features for admission and lowering.
    /// [`crate::tab_regions_with`] wraps the lowering to place panels.
    pub(crate) const fn with_rows<const ROWS: u32>(self) -> Self {
        Self {
            beside: None,
            tree: crate::links::tree::<false, ROWS>(),
            shape: check::<false, ROWS>,
            lower: lower::<ROWS>,
            ..self
        }
    }
}

impl crate::Links {
    pub fn region_styles<const SELECT: u32>(&self) -> Option<RegionStyles<'static>> {
        Some((
            self.styles?,
            crate::baked::row_literals::<SELECT>(false)?,
            self.style_column,
        ))
    }

    pub(super) fn selects_list_shape<const SELECT: u32>(&self, p: &Plan) -> bool {
        SELECT & self.property_mask & crate::LISTS != 0
            && p.nodes
                .iter()
                .any(|n| n.node_type == crate::vocab::NodeType::List as u8)
    }

    pub(super) fn region_shape<const SELECT: u32>(&self, p: &Plan) -> Option<crate::RegionShape> {
        let region = self.regions.as_ref()?;
        Some(if self.selects_list_shape::<SELECT>(p) {
            check::<true, SELECT>
        } else if SELECT & self.property_mask & crate::IMAGES != 0 {
            check::<false, SELECT>
        } else {
            region.shape
        })
    }
}
