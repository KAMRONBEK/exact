//! Navigation keys, back guards, scene extent and native rows that depend on several nodes.
use super::*;
use exact_core::SmallSort;

/// Defects a structural revision can be seeded with.
#[cfg(test)]
#[derive(Clone, Copy, Default)]
pub(crate) struct Defects {
    /// It leaves the kept place of each row a splice moved.
    pub unshifted: bool,
    /// It keeps a removed row's entry in the published-row index.
    pub stale_index: bool,
    /// It splices each changed parent's children as one run.
    pub one_splice: bool,
    /// It numbers new siblings and all children of new nodes in reverse order.
    pub misnumbered: bool,
    /// It leaves the created nodes' side rows out of its revision and the kept tables.
    pub drop_fresh_side: bool,
    /// It keeps the snap rows of every other node, whatever changed.
    #[cfg(exact_native)]
    pub stand: bool,
}

pub(crate) fn side<R: exact_scene::Side>(sides: &mut exact_scene::Sides, row: R) {
    insert(sides, row, String::new())
}
pub(crate) fn insert<R: exact_scene::Side>(sides: &mut exact_scene::Sides, row: R, text: String) {
    R::of_mut(sides).insert(row.key(), (row, text));
}

/// Drawings keep their roles. A label keeps window selection ink until paint.
#[cfg(exact_host_appkit)]
pub(super) fn appkit_text_colours(row: &TextNode, kind: Kind) -> (u8, Option<TextNode>) {
    let Some(mut layout) = row.layout.filter(|l| l.text.role_ink()) else {
        return (0, None);
    };
    let role = layout.color as u8;
    let selection = crate::border::selection_role(role);
    if matches!(kind, Kind::Svg | Kind::SvgPart) {
        return (selection, None);
    }
    let mut paired = row.clone();
    [layout.color, layout.dark] = crate::border::apple_pair(role);
    layout.text = layout.text.with_pair();
    paired.layout = Some(layout);
    (selection, Some(paired))
}

/// The ordinary rows hold the fallback, even for a named colour absent on this OS.
#[cfg(exact_platform_paint)]
pub(super) fn platform_paint(
    plan: &exact_plan::Plan,
    sides: &mut exact_scene::Sides,
    node: u32,
    style: &exact_core::style_ir::ComputedStyle,
    text: bool,
    paint: Option<&exact_core_plan::paint::PaintInputs>,
) {
    use exact_core::style_ir::{StylePropId, StyleValue};
    let host = if cfg!(exact_host_appkit) {
        "macos"
    } else {
        "ios"
    };
    let name = |key: u16| {
        let css = exact_core_plan::platform_paints(plan).nth(usize::from(key))?;
        exact_core_plan::platform_name(css, host).map(String::from)
    };
    if text {
        let lines = style.platform_lines().map(|key| key.and_then(name));
        if lines.iter().any(Option::is_some) {
            let names = lines.map(Option::unwrap_or_default).join("\0");
            insert(sides, exact_scene::PlatformLines::new(node), names);
        }
        if let Some(StyleValue::PlatformColor(key, _)) = style.extension(StylePropId::COLOR) {
            if let Some(ink) = name(key) {
                insert(sides, exact_scene::PlatformInk::new(node), ink);
            }
        }
    }
    if let Some(background) = paint.and_then(|p| p.platform_background).and_then(name) {
        insert(
            sides,
            exact_scene::PlatformBackground::new(node),
            background,
        );
    }
}

/// The kind of a control whose plan sets no property word, as the kernel answers it.
pub(crate) const UNNAMED_CONTROL: exact_schema::ControlKind = exact_schema::ControlKind::Checkbox;

/// The last projection: its tables, each host node's place among their items, and the
/// rows that decide its navigation entries.
#[derive(Clone)]
pub(crate) struct Projection {
    pub rows: exact_core::scene_names::PublishedRows,
    pub tables: Tables,
    pub keyed: Keyed,
    pub stacking_inputs: Option<alloc::rc::Rc<crate::stacking::Retained>>,
    #[cfg(exact_native)]
    pub nav: Option<crate::native::Navigation>,
    #[cfg(exact_native)]
    pub dialogs: crate::native::Dialogs,
}

#[cfg(exact_native)]
impl AsRef<Tables> for Projection {
    fn as_ref(&self) -> &Tables {
        &self.tables
    }
}

#[cfg(exact_native)]
pub(super) fn route_insets(
    node: u32,
    sides: &mut exact_scene::Sides,
    edges: [f32; 4],
    ignores_bottom: bool,
) {
    let (policy, _) = sides
        .controller_margins
        .entry(node.into())
        .or_insert_with(|| (exact_scene::ControllerMargins::new(node, 0), String::new()));
    policy.ignores_bottom = u32::from(ignores_bottom);
    [
        policy.additional_top,
        policy.additional_right,
        policy.additional_bottom,
        policy.additional_left,
    ] = edges;
}

// An unpainted box normally has no UIView. Give a local region reader a
// default margin row, replaced below by any authored margin inputs.
#[cfg(exact_native)]
pub(super) fn mount_view_reader(
    core: &exact_core::CoreSession,
    slot: SlotId,
    node: u32,
    sides: &mut exact_scene::Sides,
) {
    let regions = core.layout_driver().and_then(|d| d.view_regions());
    if regions
        .and_then(|v| v.get(&slot))
        .is_some_and(|r| r.edges != 0)
    {
        side(
            sides,
            exact_scene::ViewMargins::new(node, 0, 0, 0, 0., 0., 0., 0.),
        );
    }
}

impl<const SELECT: u32> Sites<SELECT> {
    /// A spinner in a button has the colour of the button's words. The host draws every spinner, and
    /// has a colour of its own for any other.
    #[cfg(all(exact_native, feature = "uniform"))]
    pub(super) fn spinner_ink(
        &self,
        core: &exact_core::CoreSession,
        sides: &mut exact_scene::Sides,
        node: u32,
        kind: Kind,
        row: &TextNode,
    ) {
        let own = row.layout.filter(|_| kind == Kind::Progress);
        let Some(own) = own.filter(|own| own.text.colour()) else {
            return;
        };
        let around = core::iter::successors(own.parent, |&id| core.layout_output(id)?.parent);
        let mut kinds = around.filter_map(|id| Some(self.site(core, id)?.0));
        if kinds.any(|kind| matches!(kind, Kind::Button | Kind::Pressable)) {
            let [light, dark] = own.text.ink(own.color, own.dark);
            side(sides, exact_scene::TextColour::new(node, light, dark));
        }
    }

    #[cfg(all(exact_native, exact_list_selection))]
    pub(super) fn list_selection(&self, declaration: u32) -> Option<exact_plan::ActionsId> {
        let apple = self.uikit || cfg!(exact_host_appkit);
        if !apple || declaration == exact_core_plan::lists::VIEW {
            return None;
        }
        let list = self.plan.node(exact_plan::NodesId(declaration));
        exact_core_plan::lists::selection(&self.plan, &list)
    }

    /// A list that answers keys on macOS, or that can select several rows with UIKit's circles
    /// and its two-finger drag.
    #[cfg(all(exact_native, exact_list_selection))]
    pub(super) fn bound_list(&self, declaration: u32) -> bool {
        self.list_selection(declaration).is_some_and(|action| {
            cfg!(exact_host_appkit) || !exact_core_plan::lists::selects_one(&self.plan, action)
        })
    }

    #[cfg(all(exact_native, exact_list_selection))]
    pub(crate) fn row_list(&self, core: &exact_core::CoreSession, id: SlotId) -> Option<u32> {
        core.layout_output(id)
            .and_then(|row| row.parent)
            .filter(|&wrapper| core.declaration(wrapper) == Some(exact_core_plan::lists::VIEW))
            .and_then(|wrapper| core.layout_output(wrapper)?.parent)
            .and_then(|list| self.site(core, list).map(|(_, site)| site.declaration))
    }

    #[cfg(exact_native)]
    pub(super) fn publish_href(
        &self,
        core: &exact_core::CoreSession,
        id: SlotId,
        sides: &mut exact_scene::Sides,
        node: u32,
        href: String,
        springload: bool,
    ) -> Result<(), String> {
        let _ = (core, id);
        let external = !href.starts_with('/') || href.starts_with("//");
        if external && !exact_core_plan::valid_href_scheme(&href) {
            return Err(format!(
                "href `{href}` needs an absolute app path or URL; write a path starting / or include the URL scheme"
            ));
        }
        let springload = !external && springload;
        let link = exact_scene::Href::new(node, external.into(), springload.into());
        // UIKit follows an href before delivering the press with its modifiers.
        #[cfg(all(target_os = "ios", exact_list_selection, exact_list_primary))]
        let primary = self
            .row_list(core, id)
            .is_some_and(|id| self.primary_list(id));
        #[cfg(not(all(target_os = "ios", exact_list_selection, exact_list_primary)))]
        let primary = false;
        if !primary {
            insert(sides, link, href);
        }
        Ok(())
    }

    #[cfg(all(exact_native, exact_list_selection, exact_list_primary))]
    pub(super) fn primary_list(&self, declaration: u32) -> bool {
        self.plan
            .node(exact_plan::NodesId(declaration))
            .handlers
            .iter()
            .any(|h| self.plan.is_list_press(self.plan.handler(h)))
    }

    /// A pressed look owned by its own box follows the controls inside it.
    /// A named child's look gives the distance up to its control.
    #[cfg(exact_native)]
    pub(super) fn place_press(
        &self,
        sides: &mut exact_scene::Sides,
        node: u32,
        core: &exact_core::CoreSession,
        id: SlotId,
        owner: u32,
    ) {
        let above = |&id: &SlotId| core.layout_output(id)?.parent;
        let mut boxes = core::iter::successors(Some(id), above);
        let owns = |id| {
            let site = self.site(core, id);
            site.is_some_and(|(_, site)| site.declaration == owner)
        };
        let row = sides.press_feedback.get_mut(&node.into());
        if let Some(((press, _), up)) = row.zip(boxes.position(owns)) {
            use exact_scene::motion::press_flag;
            press.flags |= if up == 0 {
                press_flag::FOLLOWS_CONTROLS
            } else {
                (up as u32) << press_flag::UP_SHIFT
            };
        }
    }

    #[cfg(exact_native)]
    pub(super) fn publish_controls(
        &self,
        projection: &mut Projection,
        core: &exact_core::CoreSession,
        numbers: &NodeNumbers,
        entries: &routing::Entries,
    ) -> Result<(), String> {
        projection.publish_bars_and_dialogs::<SELECT>(
            core,
            numbers,
            &entries.pushed,
            &self.plan,
            self.has_dialogs(),
            self.native.copied(),
        )?;
        self.publish_tab_bars(core, numbers, projection);
        Ok(())
    }

    pub(crate) fn repeated_site(&self, declaration: u32) -> Option<(Kind, Site)> {
        if const { SELECT & exact_core_plan::WINDOWS != 0 }
            && declaration == exact_core_plan::lists::VIEW
        {
            let view = Site {
                declaration,
                node_type: NodeType::View as u8,
                ..Site::default()
            };
            return Some((Kind::Box, view));
        }
        let declared = exact_plan::NodesId(declaration);
        let read = || {
            #[cfg(test)]
            self.repeated_reads.set(self.repeated_reads.get() + 1);
            Self::kind(
                &self.plan,
                Site::with_styles::<SELECT>(&self.plan, declared, None, self.clips, self.stacking),
                None,
                self.hidden_text(),
            )
            .ok()
        };
        // Only declaration facts are shared. A control's live role and value
        // still select its kind each time the row is projected.
        #[cfg(any(exact_host_appkit, all(target_os = "linux", not(exact_core_no_std))))]
        let cache = {
            let enabled = SELECT & exact_core_plan::WINDOWS != 0;
            #[cfg(exact_native)]
            let enabled = enabled || !self.plan.regions.is_empty();
            enabled.then_some(&self.repeated)
        };
        #[cfg(all(exact_native, not(any(exact_host_appkit, target_os = "linux"))))]
        let cache = self.repeated.as_deref();
        #[cfg(any(
            exact_native,
            exact_host_appkit,
            all(target_os = "linux", not(exact_core_no_std))
        ))]
        if let Some(cache) = cache {
            return *cache.borrow_mut().entry(declaration).or_insert_with(read);
        }
        read()
    }
}

pub(super) fn header_flags<const SELECT: u32>(
    plan: &exact_plan::Plan,
    site: exact_core_plan::Site,
    row: &TextNode,
) -> u32 {
    let android = cfg!(exact_android_canvas);
    if (android || SELECT & exact_core_plan::PROPERTY_WORDS != 0)
        && row.layout.is_some_and(|layout| layout.sticky_top_edge())
        && (android
            || site.declaration != exact_core_plan::lists::VIEW
                && exact_core_plan::Site::section_header(
                    plan,
                    exact_plan::NodesId(site.declaration),
                ))
    {
        exact_scene::flag::STICKYTOPHEADER
    } else {
        0
    }
}

pub(super) fn custom_segments<const SELECT: u32>(role: u32, row: &TextNode) -> bool {
    use exact_scene::Role;
    let none = |mask| row.layout.is_some_and(|l| l.appearance & mask == mask & 10);
    SELECT & exact_core_plan::PROPERTY_WORDS != 0
        && match Role::of(role) {
            Some(Role::Radiogroup | Role::Tablist) => none(3),
            // A tab with a layout of its own computes to none too. Bit 3 says that the app wrote it.
            Some(Role::Tab) => none(11),
            _ => false,
        }
}

// A product for one app selects its pickers, as every Android host does. An Apple host for any
// app has them, and the drawn Apple canvas has none.
pub(crate) const PICKERS: bool = cfg!(all(
    exact_native,
    any(
        exact_date_input,
        not(any(
            exact_core_product,
            exact_android_canvas,
            exact_canvas_draw
        ))
    )
));

/// Whether a date or time input is `readonly`. Android's picker button reads this from its own
/// flag. UIKit and AppKit pickers have no read-only mode, so Core publishes theirs disabled.
pub(crate) fn read_only_picker(
    kind: Kind,
    properties: &exact_core::scene_delta::Properties,
) -> bool {
    PICKERS
        && matches!(kind, Kind::Date | Kind::Time | Kind::DateTimeLocal)
        && properties.flag(PropId::Editable as u16) == Some(false)
}

pub(super) fn editor_flags(kind: Kind, row: &TextNode) -> u32 {
    if read_only_picker(kind, &row.properties) {
        return if cfg!(exact_android_canvas) {
            exact_scene::flag::FIELDREADONLY
        } else {
            exact_scene::flag::DISABLED
        };
    }
    if kind != Kind::Field {
        // The Android canvas draws a select with `appearance="none"` without its fill and arrow.
        let plain = cfg!(all(exact_android_canvas, exact_select_control)) && kind == Kind::Select;
        return u32::from(plain && row.layout.is_some_and(|l| l.appearance & 11 == 10))
            * exact_scene::flag::FIELDBARE;
    }
    let multiline = row
        .properties
        .string(StringProperty::SemanticTag)
        .is_some_and(|t| t == "textarea");
    // The low two bits hold the computed appearance, including an implied
    // none when an authored background or border resolves to transparent.
    let bare = row.layout.is_some_and(|layout| layout.appearance & 3 == 2);
    (u32::from(multiline) * exact_scene::flag::FIELDMULTILINE)
        | (u32::from(bare) * exact_scene::flag::FIELDBARE)
}

/// The rows a navigation entry is read from: each node with a back action, and each node
/// with a navigation key below one, with its key and outlet, by node and by key. A visit's
/// entry names the first such node in preorder whose key is the visit's, and its outlet.
#[derive(Clone, Default)]
pub(crate) struct Keyed {
    pub backs: alloc::collections::BTreeSet<u32>,
    pub nodes: alloc::collections::BTreeMap<u32, (u64, u32)>,
    pub by_key: alloc::collections::BTreeMap<u64, alloc::collections::BTreeSet<u32>>,
}

impl Keyed {
    /// Whether the node is held as keyed below an outlet or as having a back action.
    pub fn holds(&self, node: u32) -> bool {
        self.nodes.contains_key(&node) || self.backs.contains(&node)
    }
    pub(crate) fn walked_with_key(&mut self, host: &HostRow, key: Option<u64>) {
        if has_back_action(&host.row) {
            self.backs.insert(host.node);
        }
        if let (Some(key), Some(outlet)) = (key, host.outlet) {
            self.put(host.node, Some((key, outlet)));
        }
    }
    /// Make `node` a keyed node below an outlet, or no longer one.
    pub fn put(&mut self, node: u32, keyed: Option<(u64, u32)>) {
        if let Some((key, _)) = self.nodes.remove(&node) {
            let set = self
                .by_key
                .get_mut(&key)
                .expect("a keyed node is listed by key");
            set.remove(&node);
            if set.is_empty() {
                self.by_key.remove(&key);
            }
        }
        if let Some((key, outlet)) = keyed {
            self.nodes.insert(node, (key, outlet));
            self.by_key.entry(key).or_default().insert(node);
        }
    }
}

/// Whether a row carries `navigationSplit="placeholder"` (`LLP 1212.003` D1).
pub(crate) fn is_split_placeholder(row: &exact_core::scene_delta::TextNode) -> bool {
    let id = exact_core_plan::vocab::PropId::NavigationSplit as u16;
    row.properties.carried().is_some_and(|s| {
        matches!(s.get(id), Some(exact_core::scene_delta::columns::Value::Str(t)) if *t == "placeholder")
    })
}

pub(super) fn has_back_action(row: &TextNode) -> bool {
    row.properties
        .string(StringProperty::NavigationBack)
        .is_some()
}

/// Whether a row carries a navigation key, a back action, or a split placeholder.
pub(crate) fn navigates(row: &exact_core::scene_delta::TextNode) -> bool {
    row.properties
        .string(StringProperty::NavigationKey)
        .is_some()
        || has_back_action(row)
        || is_split_placeholder(row)
}

pub(crate) fn fault(e: exact_core::CoreFault) -> String {
    format!("published scene: {e:?}")
}

pub(super) fn sort_removals(removals: &mut [exact_scene::Removal]) {
    // The catalogue assigns table numbers in visitor order.
    removals.small_sort_by_key(|r| (r.table, r.key));
}

/// Whether `id` is one of `rows`, the updated rows in ascending slot order.
#[cfg(any(exact_native, exact_tier2_text))]
pub(super) fn is_updated(core: &exact_core::CoreSession, rows: &[TextNode], id: SlotId) -> bool {
    let compare = |row: &TextNode| {
        core.table_work().count(|c| c.entries_compared += 1);
        row.id.cmp(&id)
    };
    rows.binary_search_by(compare).is_ok()
}

impl<const SELECT: u32> Sites<SELECT> {
    pub(crate) fn check_stacking_updates(
        &self,
        core: &exact_core_plan::paint::Reader<'_>,
        numbers: Option<&NodeNumbers>,
        last: &Projection,
        updates: &[TextNode],
    ) -> Option<Vec<(SlotId, crate::stacking::Inputs)>> {
        #[cfg(test)]
        if self.copy_stacking {
            drop(last.stacking_inputs.as_deref().cloned());
        }
        let inputs = (const { SELECT & exact_core_plan::PAINT_ORDER != 0 } && self.stacking)
            .then_some(last.stacking_inputs.as_deref())
            .flatten();
        let Some(inputs) = inputs else {
            return Some(Vec::new());
        };
        let reader = core.reader();
        let mut changed = Vec::new();
        for row in updates {
            let Some(held) = inputs.get(&row.id) else {
                continue;
            };
            let (kind, site) = self.site(core, row.id)?;
            let next = self.stacking_inputs(core, row, kind, site);
            if next == *held {
                continue;
            }
            let numbers = numbers.filter(|_| next.own_eq(*held))?;
            for &child in &last.tables.items[last.rows.index(row.id)?].children {
                let id = numbers.id(child)?;
                let (_, s) = self.site(core, id)?;
                if crate::stacking::child_reads_item(core, &reader.get(id)?, s) {
                    return None;
                }
            }
            changed.push((row.id, next));
        }
        Some(changed)
    }

    /// Once the updated inputs agree, keep ranks when no edited parent held a stacking
    /// descendant and all new inputs are neutral. Retain new dynamic inputs.
    pub(crate) fn structure_keeps_stacking(
        &self,
        core: &exact_core_plan::paint::Reader<'_>,
        last: &Projection,
        change: &exact_core::scene_delta::PendingChange,
        numbers: &NodeNumbers,
    ) -> Option<Vec<(SlotId, crate::stacking::Inputs)>> {
        if !(const { SELECT & exact_core_plan::PAINT_ORDER != 0 } && self.stacking) {
            return Some(Vec::new());
        }
        // A positioned descendant can isolate a later sibling of its wrapper.
        // Each such source has a paint row even if its wrapper has none. The old
        // subtree includes any removed or moved child. New children are checked below.
        let ranks = &last.tables.sides.stacking;
        if !ranks.is_empty() {
            for &parent in &change.parents {
                let start = last.rows.index(parent)?;
                let mut end = start;
                while let Some(&node) = last.tables.items[end].children.last() {
                    end = last.rows.index(numbers.id(node)?)?;
                }
                // Items are in preorder. Probe the smaller of this interval and
                // the sparse paint table, without fetching any retained core row.
                let descendants = &last.tables.items[start + 1..end + 1];
                if descendants.len() <= ranks.len() {
                    for item in descendants {
                        core.table_work().count(|c| c.entries_compared += 1);
                        if ranks.contains_key(&u64::from(item.node.node)) {
                            return None;
                        }
                    }
                } else {
                    for &key in ranks.keys() {
                        core.table_work().count(|c| c.entries_compared += 1);
                        let at = last.rows.index(numbers.id(key as u32)?)?;
                        if start < at && at <= end {
                            return None;
                        }
                    }
                }
            }
        }
        let reader = core.reader();
        let mut fresh = Vec::new();
        for &id in &change.created {
            let row = reader.get(id)?;
            let (kind, site) = self.site(core, id)?;
            let inputs = self.stacking_inputs(core, &row, kind, site);
            if inputs.has_effect() {
                return None;
            }
            if site.dynamic_stacking {
                fresh.push((id, inputs));
            }
        }
        Some(fresh)
    }
}

/// The rows the pending delta rebuilds, held beside the last projection until the revision
/// they make is published.
#[derive(Default)]
pub(crate) struct Staged {
    #[cfg(exact_native)]
    pub(crate) nav_updates: Vec<(u32, crate::native::NavUpdate)>,
    #[cfg(exact_native)]
    pub(crate) dialog_updates: Vec<(u32, crate::native::DialogEntry)>,
    pub(crate) stacking_updates: Vec<(SlotId, crate::stacking::Inputs)>,
    /// The records that changed, in preorder, with their children.
    pub items: Vec<(usize, Item)>,
    pub rows: exact_scene::Sides,
    pub removals: Vec<exact_scene::Removal>,
}

impl Staged {
    /// Install only the changed records, upserts, and removals into `last`.
    pub(crate) fn install(
        self,
        last: &mut Projection,
        rows: exact_scene::Sides,
        removals: &[exact_scene::Removal],
    ) {
        #[cfg(exact_native)]
        if exact_core_plan::DIALOG_ROWS {
            for (node, entry) in self.dialog_updates {
                last.dialogs.apply(node, entry);
            }
        }
        for (at, item) in self.items {
            last.tables.items[at].node = item.node;
        }
        for r in removals {
            last.tables.sides.remove(*r);
        }
        last.tables.sides.merge(rows);
    }
}

impl<const SELECT: u32> Sites<SELECT> {
    /// Resolve the corners that follow the box around, and remember the box that has them.
    pub(super) fn round(
        &self,
        core: &exact_core_plan::paint::Reader<'_>,
        row: &TextNode,
        paint: &mut exact_core_plan::paint::PaintInputs<'_>,
    ) {
        let declared = |id| Some(self.site(core, id)?.1.declaration);
        if let Some(code) = paint.concentric.following() {
            let mut held = self.concentric.take().unwrap_or_default();
            paint.round(core, &declared, row, &held.window);
            held.code = Some(code);
            held.boxes.push(row.id);
            self.concentric.set(Some(held));
        }
    }

    /// Add the boxes whose corners change with a box around them, which the delta does not name.
    /// Without a delta every row is published. The boxes stay known in case that is refused.
    pub(crate) fn add_concentric(
        &self,
        core: &exact_core_plan::paint::Reader<'_>,
        numbers: &NodeNumbers,
        change: Option<(&Projection, &mut Vec<TextNode>)>,
    ) {
        let Some(mut held) = self.concentric.take() else {
            return;
        };
        let (last, changed) = change.unzip();
        let declared = |id| Some(self.site(core, id)?.1.declaration);
        let differ = |id, corners: &exact_core_plan::paint::Corners| {
            // A node can have its number before it is published.
            let held = last.filter(|last| last.rows.index(id).is_some());
            let Some((last, node)) = held.zip(numbers.held(id).map(u64::from)) else {
                return false;
            };
            let sides = &last.tables.sides;
            let Some((p, _)) = sides.paints.get(&node) else {
                // A native button without a fill or a border has its one radius in its face.
                #[cfg(exact_native)]
                if let Some((face, _)) = sides.button_faces.get(&node) {
                    return face.corner_radius != corners[0][0];
                }
                return *corners != [[0.; 2]; 4];
            };
            let shown = [
                [p.top_left_x, p.top_left_y],
                [p.top_right_x, p.top_right_y],
                [p.bottom_right_x, p.bottom_right_y],
                [p.bottom_left_x, p.bottom_left_y],
            ];
            shown != *corners
        };
        if let Some(code) = held.code {
            (code.refresh)(
                core,
                &declared,
                &differ,
                &held.window,
                &mut held.boxes,
                changed,
            );
        }
        self.concentric.set(Some(held));
    }
}

#[cfg(exact_native)]
impl<const SELECT: u32> Sites<SELECT> {
    pub(crate) fn scene_wide(&self) -> bool {
        self.snap || self.reorder
    }

    /// Whether the snap rows of the nodes that did not change stand beside the changed
    /// `items`, `rows` and `removals`. A changed port decides the rows of the areas inside
    /// it. A moved wrapper places its areas, so it compares each held row with the current one.
    /// No other area can gain a row, because a node's declaration decides whether it scrolls.
    pub(super) fn keeps_snap(
        &self,
        core: &exact_core_plan::paint::Reader<'_>,
        numbers: &NodeNumbers,
        last: &Projection,
        items: &[(usize, Item)],
        rows: &exact_scene::Sides,
        removals: &[exact_scene::Removal],
    ) -> bool {
        #[cfg(all(test, exact_native))]
        if self.defects.stand {
            return true;
        }
        let held = &last.tables.sides;
        if !rows.snapports.is_empty()
            || (removals.iter()).any(|r| r.table == exact_scene::Table::SnapPort as u32)
        {
            return false;
        }
        let moved = |(i, next): &(usize, Item)| {
            let (old, new) = (&last.tables.items[*i], next.node);
            !old.children.is_empty()
                && !next.children.is_empty()
                && (old.node.x, old.node.y) != (new.x, new.y)
        };
        if held.snapports.is_empty() {
            return true;
        }
        // A window's rule reads its mounted targets even when no wrapper moved.
        if !items.iter().any(moved) {
            let window = |owner| {
                numbers
                    .id(owner)
                    .and_then(|id| core.list_total_count(id))
                    .is_some()
            };
            return !rows.snapareas.values().any(|(area, _)| window(area.owner))
                && !removals.iter().any(|r| {
                    r.table == exact_scene::Table::SnapArea as u32
                        && held
                            .snapareas
                            .get(&r.key)
                            .is_some_and(|(area, _)| window(area.owner))
                })
                && !rows
                    .scroll_extents
                    .keys()
                    .any(|key| held.snapports.contains_key(key) && window(*key as u32));
        }
        let reader = core.reader();
        let mut now = exact_scene::Sides::default();
        core.table_work()
            .count(|c| c.entries_compared += (held.snapports.len() + held.snapareas.len()) as u64);
        held.snapports
            .keys()
            .chain(held.snapareas.keys())
            .all(|key| {
                let id = numbers.id(*key as u32);
                // A removed node takes its rows with it.
                let Some(row) = id.and_then(|id| reader.get(id)) else {
                    return true;
                };
                self.snap_row(core, &reader, &row, &mut now);
                let area = now.snapareas.get(key);
                now.snapports.get(key) == held.snapports.get(key)
                    && (area == held.snapareas.get(key)
                        || area.is_some() && area == rows.snapareas.get(key))
            })
    }

    pub(super) fn snap_row(
        &self,
        core: &exact_core_plan::paint::Reader<'_>,
        reader: &exact_core::scene_delta::ReaderProjection,
        row: &TextNode,
        sides: &mut exact_scene::Sides,
    ) {
        let snap = reader.extended(row.id).map_or(0, |e| e.snap);
        if snap != 0 {
            self.publish_snap(core, reader, row, snap, sides);
        }
    }

    /// A snap area depends on every ancestor up to its nearest scroller.
    fn publish_snap(
        &self,
        core: &exact_core_plan::paint::Reader<'_>,
        reader: &exact_core::scene_delta::ReaderProjection,
        row: &TextNode,
        snap: u8,
        sides: &mut exact_scene::Sides,
    ) {
        let frame = core.host_frame(row);
        let port = || {
            let mut at = row.layout?.parent?;
            let [mut x, mut y, ..] = frame;
            loop {
                let (kind, _) = self.site(core, at)?;
                if kind.flags() & exact_scene::flag::SCROLLS != 0 {
                    let bits = reader.extended(at).map_or(0, |e| e.snap);
                    let rtl =
                        reader.get(at)?.layout?.direction() == exact_core_plan::Direction::Rtl;
                    return Some((reader.number(at)?, bits & 0x0f, rtl, [x, y]));
                }
                let parent = reader.get(at)?;
                let [dx, dy, ..] = core.host_frame(&parent);
                x += dx;
                y += dy;
                at = parent.layout?.parent?;
            }
        };
        let owner = (snap >> 4 != 0).then(port).flatten();
        let emit = self
            .native
            .and_then(|t| t.snap)
            .expect("selected snap publisher");
        emit(core, row.id, row.number, snap, frame, owner, sides);
    }

    pub(crate) fn publish_scene_wide(
        &self,
        core: &exact_core_plan::paint::Reader<'_>,
        numbers: &NodeNumbers,
        items: Option<&[Item]>,
        sides: &mut exact_scene::Sides,
    ) {
        if !self.scene_wide() {
            return;
        }
        let reader = core.reader();
        if self.reorder {
            sides.reorders.clear();
            let site = |id| self.site(core, id);
            crate::reorder::publish_reorder(core, &reader, numbers, site, sides);
        }
        // A full walk already emitted snap rows with each node.
        if let Some(items) = items.filter(|_| self.snap) {
            sides.snapports.clear();
            sides.snapareas.clear();
            for item in items {
                let id = numbers.id(item.node.node).expect("published node");
                let snap = reader.extended(id).map_or(0, |e| e.snap);
                if snap != 0 {
                    let row = reader.get(id).expect("mounted snap node");
                    self.publish_snap(core, &reader, &row, snap, sides);
                }
            }
        }
    }
}

#[cfg(any(test, exact_android_canvas))]
pub(super) fn fixed_label(host: &HostRow, sides: &mut exact_scene::Sides, text: String) {
    if !text.is_empty() {
        insert(sides, Text::new(host.node), text);
    }
    if let Some(layout) = host.row.layout {
        let size = layout.text.size(layout.font_size);
        side(sides, Font::new(host.node, size));
    }
}

/// The policy of a mounted row. An edge with a computed border is the author's only while the
/// border has a value: with `none` the separator is back.
#[cfg(any(
    feature = "row-lines",
    all(exact_native, any(exact_host_appkit, target_os = "ios"))
))]
pub(crate) fn grouped_edges(
    policy: u32,
    style: Option<&exact_core::style_ir::ComputedStyle>,
) -> u32 {
    use exact_core::style_ir::StylePropId as P;
    use exact_core_plan::presentation::GROUPED_ASKED;
    let mut edges = policy;
    for (edge, borders) in [
        (2, [P::BORDER_WIDTH_TOP, P::BORDER_STYLE_TOP]),
        (4, [P::BORDER_WIDTH_BOTTOM, P::BORDER_STYLE_BOTTOM]),
    ] {
        let asked = edge << GROUPED_ASKED;
        if policy & asked != 0 {
            edges &= !asked;
            if style.is_some_and(|s| !borders.iter().any(|&b| s.written(b))) {
                edges &= !edge;
            }
        }
    }
    edges
}

/// Whether the author laid out the content in a row.
#[cfg(exact_native)]
pub(super) fn written_row(style: &exact_core::style_ir::ComputedStyle) -> bool {
    use exact_core::style_ir::{Display, FlexDirection, StylePropId};
    matches!(
        style.flex_direction,
        FlexDirection::Row | FlexDirection::RowReverse
    ) && (style.written(StylePropId::FLEX_DIRECTION)
        || style.display.blockified() == Display::Flex && style.written(StylePropId::DISPLAY))
}
