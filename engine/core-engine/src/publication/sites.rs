//! What the plan says about an authored or a repeated site: its kind, control, caption and image.
use super::*;

#[cfg(any(
    exact_native,
    exact_host_appkit,
    all(target_os = "linux", not(exact_core_no_std))
))]
pub(super) type RepeatedSites =
    core::cell::RefCell<alloc::collections::BTreeMap<u32, Option<(Kind, Site)>>>;

#[derive(Default)]
pub(crate) struct Concentric {
    pub code: Option<&'static exact_core_plan::paint::Following>,
    pub boxes: Vec<SlotId>,
    pub window: exact_core_plan::paint::WindowCorners,
}

/// A desktop host can draw the tab row and still project an aside.
/// Keep both choices in the byte that selects how the host shows bars.
#[derive(Clone, Copy)]
enum Bars {
    Native,
    NativeWithSidebar,
    Drawn,
    DrawnWithSidebar,
}

#[cfg(exact_drawing_limits)]
#[derive(Default)]
struct DrawingLimits {
    reported: BTreeSet<u32>,
    pending: Vec<String>,
}

pub(crate) struct Sites<const SELECT: u32> {
    // Authored rows never grow. A boxed slice saves the word that `concentric` needs.
    pub(super) authored: Box<[(Kind, Site)]>,
    pub(super) clips: Option<&'static exact_core_plan::ClipUnit>,
    /// What `next_limit` says of each shape left blank because its data is over a limit.
    #[cfg(exact_drawing_limits)]
    undrawn: core::cell::OnceCell<Box<core::cell::RefCell<DrawingLimits>>>,
    #[cfg(any(exact_host_appkit, all(target_os = "linux", not(exact_core_no_std))))]
    pub(crate) repeated: RepeatedSites,
    #[cfg(all(exact_native, not(any(exact_host_appkit, target_os = "linux"))))]
    pub(super) repeated: Option<Box<RepeatedSites>>,
    pub(super) columns: Option<&'static exact_core_plan::ColumnLink>,
    #[cfg(exact_inline_atoms)]
    pub(crate) atoms: alloc::rc::Rc<crate::carried::atoms::Reader>,
    #[cfg(exact_native)]
    pub(crate) native: Option<&'static exact_core_plan::native_tables::NativeTables>,
    #[cfg(exact_native)]
    pub(crate) presentation: exact_core_plan::presentation::Policies,
    #[cfg(not(exact_lazy_keys))]
    pub roots: Vec<SlotId>,
    // Roots never grow. Their capacity word can hold the optional key rules instead.
    #[cfg(exact_lazy_keys)]
    pub roots: Box<[SlotId]>,
    pub(super) root_font: bool,
    visibility: bool,
    pub stacking: bool,
    #[cfg(exact_fixed_boxes)]
    pub(super) fixed: bool,
    /// Tracks writes and clone copies of retained stacking inputs during development.
    pub(crate) stacking_written: crate::stacking::Written,
    pub(crate) plan: exact_core_plan::PlanRef,
    pub(crate) keyboard_policy: core::cell::OnceCell<Option<KeyboardPolicy>>,
    #[cfg(feature = "development")]
    pub(super) unsupported_colours: Vec<(u32, &'static str, String)>,
    pub back_guards: bool,
    bars: Bars,
    /// Whether the plan has a bottom bar that reserves space on a named scroller.
    #[cfg(all(exact_native, exact_bottom_bar))]
    pub(crate) bottom_bar: bool,
    pub(crate) uikit: bool,
    #[cfg(exact_dynamic_slider_text)]
    pub(super) slider_text: bool,
    #[cfg(any(
        exact_hover_look,
        exact_focus_look,
        not(any(target_os = "android", target_os = "ios", exact_no_scene_colours))
    ))]
    pub(super) hovers: Option<Box<exact_core_plan::paint::hover::StateLooks>>,
    #[cfg(exact_canvas_images)]
    pub portable_symbols: bool,
    #[cfg(exact_native)]
    pub navigation: bool,
    #[cfg(all(exact_native, exact_host_appkit))]
    pub history_policy: bool,
    #[cfg(exact_native)]
    pub dialogs: bool,
    #[cfg(exact_native)]
    pub modal_back: bool,
    #[cfg(all(exact_native, exact_invokers))]
    pub invokers: bool,
    #[cfg(exact_native)]
    pub submit: bool,
    #[cfg(exact_native)]
    pub field_policy: bool,
    #[cfg(exact_native)]
    pub selectable_paragraphs: Option<Box<Vec<u32>>>,
    #[cfg(not(exact_core_no_std))]
    pub focus_bubbles: bool,
    #[cfg(exact_native)]
    pub hover: bool,
    #[cfg(all(exact_native, any(exact_host_appkit, exact_key_routes)))]
    pub key_capture: bool,
    #[cfg(all(exact_native, any(exact_host_appkit, exact_key_routes)))]
    pub key_release: bool,
    #[cfg(all(exact_native, any(exact_host_appkit, exact_key_routes)))]
    pub bubbling_keys: alloc::collections::BTreeSet<exact_plan::ActionsId>,
    #[cfg(exact_lazy_keys)]
    pub key_rules: core::cell::OnceCell<Box<BTreeSet<exact_plan::ActionsId>>>,
    #[cfg(all(exact_native, any(exact_host_appkit, exact_pointer_events)))]
    pub(crate) pointer: Option<crate::carried::PointerListeners>,
    /// The boxes with a corner that follows the box around, and the code for them.
    pub(crate) concentric: core::cell::Cell<Option<Box<Concentric>>>,
    /// The boxes whose `translate` calculates with the viewport or their own size.
    #[cfg(exact_translate_math)]
    pub(super) offsets: core::cell::Cell<offsets::Offsets>,
    /// The style whose changes alone publish only a transform: `translate`, where the plan
    /// computes one. Snap points read the boxes that it moves.
    #[cfg(exact_native)]
    pub moves: Option<u16>,
    #[cfg(exact_accent_roles)]
    pub(super) accents: Option<Box<accents::Accents>>,
    #[cfg(exact_native)]
    pub snap: bool,
    #[cfg(exact_native)]
    pub reorder: bool,
    #[cfg(exact_native)]
    pub refresh: bool,
    /// Seed: an update in place fails after its first rebuilt row.
    #[cfg(test)]
    pub refuse_after_row: bool,
    /// Seed: a structural revision rebuilds every child of each changed parent.
    #[cfg(test)]
    pub rebuild_siblings: bool,
    /// Seed a needless clone of the stacking map while publishing the original.
    #[cfg(test)]
    pub copy_stacking: bool,
    #[cfg(test)]
    pub repeated_reads: core::cell::Cell<usize>,
    /// Seeds in the structural builder.
    #[cfg(test)]
    pub defects: Defects,
}

pub(crate) fn binds_href(plan: &Plan, declaration: u32) -> bool {
    // Virtual list spacers and wrappers have no authored node.
    let Some(node) = plan.nodes.get(declaration as usize) else {
        return false;
    };
    exact_core_plan::node_bindings(plan, &node)
        .any(|b| exact_core_plan::BindingKey::is_prop(&b, PropId::Href))
}

impl<const SELECT: u32> Sites<SELECT> {
    /// Only the plan decides which actions pass a key on. Each press still follows live slots.
    #[cfg(all(
        not(exact_core_no_std),
        any(not(exact_core_product), exact_host_appkit, exact_key_routes)
    ))]
    pub(crate) fn bubbling_keys(&self) -> &BTreeSet<exact_plan::ActionsId> {
        #[cfg(exact_lazy_keys)]
        return self
            .key_rules
            .get_or_init(|| Box::new(exact_core_plan::bubbling_keys(&self.plan)));
        #[cfg(not(exact_lazy_keys))]
        &self.bubbling_keys
    }

    /// Whether the product can compute a style that a transform publishes.
    #[cfg(exact_native)]
    pub(crate) const MOVES: bool = exact_core::scene_delta::MOVES
        && SELECT & exact_core_plan::MOUNTED_STYLE != 0
        && SELECT & exact_core_plan::BOUND_STYLE != 0;

    #[cfg(exact_native)]
    pub(crate) fn has_dialogs(&self) -> bool {
        exact_core_plan::DIALOG_ROWS
            && SELECT & exact_core_plan::PROPERTY_WORDS != 0
            && self.dialogs
    }

    #[cfg(exact_drawing_limits)]
    pub(super) fn report_outline_limit(
        &self,
        node: u32,
        properties: &exact_core::scene_delta::Properties,
        element: &str,
        limit: exact_vector::lower::OutlineLimit,
    ) {
        use exact_vector::{
            lower::OutlineLimit,
            record::{RUNTIME_MAX_SEGMENTS, RUNTIME_MAX_WIRE_BYTES},
        };
        let mut log = self.undrawn.get_or_init(Default::default).borrow_mut();
        if !log.reported.insert(node) {
            return;
        }
        let name = properties
            .string(StringProperty::TestId)
            .map_or_else(String::new, |id| id.with_str(|id| format!(" `{id}`")));
        let bound = match limit {
            OutlineLimit::Segments => format!("{RUNTIME_MAX_SEGMENTS} segments"),
            OutlineLimit::Bytes => format!("{} KiB", RUNTIME_MAX_WIRE_BYTES / 1024),
        };
        log.pending.push(format!(
            "The {element}{name} draws nothing because its data exceeds {bound}. Split it into several elements."
        ));
    }

    #[cfg(exact_drawing_limits)]
    pub(crate) fn next_drawing_limit(&mut self) -> Option<String> {
        self.undrawn.get_mut()?.get_mut().pending.pop()
    }

    #[cfg(any(
        exact_native,
        not(exact_core_no_std),
        exact_engine_development,
        exact_phone_saves
    ))]
    pub(crate) fn drawn_bars(&self) -> bool {
        matches!(self.bars, Bars::Drawn | Bars::DrawnWithSidebar)
    }

    pub(crate) fn custom_sidebar(&self) -> bool {
        matches!(self.bars, Bars::NativeWithSidebar | Bars::DrawnWithSidebar)
    }

    pub(crate) fn set_drawn_bars(&mut self, drawn: bool) {
        self.bars = match (drawn, self.custom_sidebar()) {
            (true, true) => Bars::DrawnWithSidebar,
            (false, true) => Bars::NativeWithSidebar,
            (true, false) => Bars::Drawn,
            (false, false) => Bars::Native,
        };
    }

    pub(crate) fn hidden_text(&self) -> bool {
        self.visibility
            && !self
                .columns
                .is_some_and(exact_core_plan::ColumnLink::visibility)
    }

    pub(crate) fn projects_visibility(&self) -> bool {
        SELECT & exact_core_plan::HIDDEN_TEXT != 0
            && self.visibility
            && self
                .columns
                .is_some_and(exact_core_plan::ColumnLink::projects_visibility)
    }

    // A press can arrive before the host sees the next frame. Read the live row.
    pub(crate) fn canvas_hidden(&self, row: &TextNode) -> bool {
        self.columns.is_some_and(|c| {
            c.visibility()
                && (c.state)(&row.properties).authored.0 & exact_scene::state::DISPLAYNONE != 0
        })
    }

    pub fn new(
        shared: exact_core_plan::PlanRef,
        _uses: &exact_core_plan::Counts,
        links: exact_core_plan::Links,
    ) -> Result<Self, String> {
        let plan = &*shared;
        let uikit = !cfg!(target_os = "android") && links.uikit_scene();
        let stacking =
            SELECT & exact_core_plan::PAINT_ORDER != 0 && exact_core_plan::needs_paint_order(_uses);
        #[cfg(exact_core_no_std)]
        if stacking {
            return Err("paint order needs the kernel's stacking rules, which a product built without the standard library does not link; build the product with the standard library".into());
        }
        let visibility = SELECT & links.property_mask & exact_core_plan::HIDDEN_TEXT != 0
            && exact_core_plan::visibility::selected(_uses);
        let hidden_text = visibility && !links.carries_visibility();
        let order = if links.mounts_scene() {
            exact_core_plan::mount_order(plan, links.regions)
        } else {
            Vec::new()
        };
        let mut authored = Vec::with_capacity(order.len());
        let mut roots = Vec::new();
        #[cfg(exact_lazy_keys)]
        if !order.is_empty() {
            roots.reserve_exact(1);
        }
        for id in order {
            let s = Site::with_styles::<SELECT>(plan, id, None, links.clips, stacking);
            if s.root {
                roots.push(SlotId::initial(authored.len() as u32));
            }
            authored.push(Self::kind(plan, s, None, hidden_text).map_err(fault)?);
        }
        #[cfg(not(exact_core_no_std))]
        let has = |key: &str| _uses.contains_key(key);
        #[cfg(not(exact_core_no_std))]
        let focus_bubbles = has("handlers.event.focusin") || has("handlers.event.focusout");
        #[cfg(exact_native)]
        let dialogs =
            SELECT & exact_core_plan::PROPERTY_WORDS != 0 && crate::native::needs_dialogs(plan);
        #[cfg(exact_native)]
        if dialogs && !exact_core_plan::DIALOG_ROWS {
            return Err(
                "dialog rows are missing. Regenerate the product links for this plan".into(),
            );
        }
        #[cfg(exact_native)]
        let navigation =
            has("prop.navigationKey") || has("prop.navigationBar") || has("prop.navigationScroll");
        // Check for a missing bar during development. A release uses its own plan's links.
        #[cfg(exact_native)]
        debug_assert!(
            SELECT & exact_core_plan::NATIVE_BAR != 0 || !navigation,
            "prop.navigationKey: regenerate the product links with its bar"
        );
        #[cfg(exact_native)]
        let snap = links.native.is_some_and(|n| n.snap.is_some())
            && (has("style.scroll_snap_type") || has("style.scroll_snap_align"));
        #[cfg(exact_native)]
        let reorder = crate::carried::uses_reorder(_uses);
        Ok(Self {
            clips: links.clips,
            #[cfg(exact_drawing_limits)]
            undrawn: Default::default(),
            #[cfg(any(exact_host_appkit, all(target_os = "linux", not(exact_core_no_std))))]
            repeated: Default::default(),
            #[cfg(all(exact_native, not(any(exact_host_appkit, target_os = "linux"))))]
            repeated: (!plan.regions.is_empty()).then(Box::default),
            columns: links.columns,
            #[cfg(exact_inline_atoms)]
            atoms: crate::carried::atoms::Reader::new(links.columns),
            #[cfg(exact_native)]
            native: links.native,
            #[cfg(exact_native)]
            presentation: links
                .native
                .and_then(|n| n.presentation)
                .map(|resolve| resolve(plan, links.styles.map(|s| s.parse)))
                .unwrap_or_default(),
            authored: authored.into_boxed_slice(),
            visibility,
            #[cfg(exact_lazy_keys)]
            roots: roots.into_boxed_slice(),
            #[cfg(not(exact_lazy_keys))]
            roots,
            root_font: SELECT & exact_core_plan::ROOT_FONT != 0
                && exact_core_plan::sets_root_font(_uses),
            stacking,
            #[cfg(exact_fixed_boxes)]
            fixed: links.draws_fixed(plan),
            stacking_written: Default::default(),
            plan: shared.clone(),
            keyboard_policy: Default::default(),
            #[cfg(feature = "development")]
            unsupported_colours: crate::border::unsupported_colours(plan),
            back_guards: false,
            #[cfg(any(exact_core_product, exact_core_no_std))]
            bars: if cfg!(all(exact_host_appkit, exact_custom_sidebar)) {
                Bars::NativeWithSidebar
            } else {
                Bars::Native
            },
            #[cfg(not(any(exact_core_product, exact_core_no_std)))]
            bars: if has("prop.toolbarPlacement") && exact_core_link::plan_uses_custom_sidebar(plan)
            {
                Bars::NativeWithSidebar
            } else {
                Bars::Native
            },
            #[cfg(all(exact_native, exact_bottom_bar))]
            bottom_bar: cfg!(exact_core_product) || exact_core_plan::has_bottom_bar(plan),
            uikit,
            #[cfg(exact_dynamic_slider_text)]
            slider_text: (cfg!(exact_slider_text) || uikit)
                && exact_core_plan::needs_slider_text(plan)
                || (cfg!(exact_own_spinbutton) || uikit) && exact_core_plan::own_spinbutton(plan),
            #[cfg(any(
                exact_hover_look,
                exact_focus_look,
                not(any(target_os = "android", target_os = "ios", exact_no_scene_colours))
            ))]
            hovers: links
                .styles
                .and_then(|s| exact_core_plan::paint::hover::StateLooks::new(plan, s.parse))
                .map(Box::new),
            #[cfg(exact_canvas_images)]
            portable_symbols: false,
            #[cfg(exact_native)]
            navigation,
            #[cfg(exact_native)]
            modal_back: cfg!(exact_invokers)
                && has("prop.commandfor")
                && exact_core_plan::modal_back_required(plan),
            #[cfg(all(exact_native, exact_invokers))]
            invokers: exact_core_plan::native_tables::uses_invokers(plan),
            #[cfg(all(exact_native, exact_host_appkit))]
            history_policy: has("prop.navigationHistory"),
            #[cfg(exact_native)]
            dialogs,
            #[cfg(exact_native)]
            submit: false,
            #[cfg(exact_native)]
            selectable_paragraphs: links.publishes_selectable_text::<SELECT>(plan, _uses).then(
                || {
                    Box::new(
                        exact_core_plan::paragraph_readers::<SELECT>(
                            plan,
                            exact_core_plan::AdmissionHost::CURRENT,
                        )
                        .map(|id| id.0)
                        .collect(),
                    )
                },
            ),
            #[cfg(not(exact_core_no_std))]
            focus_bubbles,
            #[cfg(exact_native)]
            field_policy: focus_bubbles
                || has("handlers.event.submit")
                || has("handlers.event.focus")
                || has("handlers.event.blur"),
            #[cfg(exact_native)]
            hover: false,
            #[cfg(all(exact_native, any(exact_host_appkit, exact_key_routes)))]
            key_capture: _uses.contains_key("handlers.event.keycapture"),
            #[cfg(all(exact_native, any(exact_host_appkit, exact_key_routes)))]
            key_release: _uses.contains_key("handlers.event.keyup"),
            #[cfg(all(exact_native, any(exact_host_appkit, exact_key_routes)))]
            bubbling_keys: exact_core_plan::bubbling_keys(plan),
            #[cfg(exact_lazy_keys)]
            key_rules: Default::default(),
            #[cfg(all(exact_native, any(exact_host_appkit, exact_pointer_events)))]
            pointer: crate::carried::uses_pointer(_uses),
            concentric: Default::default(),
            #[cfg(exact_translate_math)]
            offsets: Default::default(),
            #[cfg(exact_accent_roles)]
            accents: accents::Accents::new(plan, links).map(Box::new),
            #[cfg(exact_native)]
            moves: (Self::MOVES && !snap && exact_core_plan::computes_translate(plan))
                .then_some(exact_schema::StyleId::Translate as u16),
            #[cfg(exact_native)]
            snap,
            #[cfg(exact_native)]
            reorder,
            #[cfg(exact_native)]
            refresh: has("handlers.event.refresh") || has("prop.refreshing"),
            #[cfg(test)]
            refuse_after_row: false,
            #[cfg(test)]
            rebuild_siblings: false,
            #[cfg(test)]
            copy_stacking: false,
            #[cfg(test)]
            repeated_reads: Default::default(),
            #[cfg(test)]
            defects: Defects::default(),
        })
    }
    #[cfg(feature = "development")]
    pub(super) fn admit_colours(&self, node: u32, declaration: u32) -> Result<(), String> {
        let mut unsupported = self.unsupported_colours.iter();
        match unsupported.find(|(decl, _, _)| *decl == declaration) {
            Some((_, prop, raw)) => Err(format!(
                "node {node} has an unsupported colour for {prop} ({raw:?}); add its colour record to the scene"
            )),
            None => Ok(()),
        }
    }

    #[cfg(exact_atom_press)]
    pub(super) fn hears_atoms(&self, site: Site) -> bool {
        let node = self.plan.node(exact_plan::NodesId(site.declaration));
        exact_core_plan::handles(&self.plan, &node, exact_plan::EventKind::Atompress)
    }
    #[cfg(feature = "development")]
    pub(crate) fn has_unsupported_colour(&self, decl: u32) -> bool {
        self.unsupported_colours.iter().any(|(d, _, _)| *d == decl)
    }
    pub(crate) fn kind(
        plan: &Plan,
        mut s: Site,
        row: Option<&TextNode>,
        hidden_text: bool,
    ) -> Result<(Kind, Site), exact_core::CoreFault> {
        use exact_core::scene_delta::StringProperty::{RoleTokens, Value};
        let missing = exact_core::CoreFault::InvalidPlan;
        let ty = NodeType::from_wire(s.node_type).ok_or(missing)?;
        if const { SELECT & exact_core_plan::HIDDEN_TEXT != 0 }
            && hidden_text
            && matches!(ty, NodeType::Text | NodeType::View)
            && exact_core_plan::visibility::at(plan, exact_plan::NodesId(s.declaration))
        {
            s.hidden = true;
            return Ok((Kind::Box, s));
        }
        // A plan that sets no property word authors no control type and no accessibility
        // role, so its nodes keep the implicit roles of their kinds and a product of one
        // links no table of control kinds. The compiler gives each control a `type` or a role,
        // which is a property word.
        let control = if ty != NodeType::Control {
            // A host without the system's colour picker keeps the text field.
            (exact_core_plan::COLOR_WELLS
                && ty == NodeType::TextInput
                && s.control(plan) == Some("color"))
            .then_some(exact_schema::ControlKind::Color)
        } else if SELECT & exact_core_plan::PROPERTY_WORDS != 0 {
            let property = |field| row.map_or(Ok(None), |r| r.properties.owned(field));
            let role = property(RoleTokens)?;
            let has_value = property(Value)?.is_some();
            exact_schema::ControlKind::from_parts(ty, s.control(plan), role.as_deref(), has_value)
        } else {
            Some(UNNAMED_CONTROL)
        };
        let kind = exact_scene::kind_of_schema(ty, control)
            .or_else(|| matches!(ty, NodeType::Image | NodeType::Head).then_some(Kind::Box))
            .ok_or(missing)?;
        Ok((kind, s))
    }
    /// A site's literal control type, read from the plan these sites were made from.
    pub(crate) fn control(&self, site: Site) -> Option<&str> {
        site.control(&self.plan)
    }
    #[cfg(any(exact_canvas_images, not(exact_core_no_std)))]
    pub(crate) fn button_caption(&self, core: &exact_core::CoreSession, row: &TextNode) -> bool {
        row.layout
            .and_then(|l| l.parent)
            .and_then(|p| self.site(core, p))
            .is_some_and(|(k, _)| k == Kind::Button)
    }

    #[cfg(any(exact_canvas_images, not(exact_core_no_std)))]
    pub(crate) fn image_paint(
        &self,
        core: &exact_core::CoreSession,
        row: &TextNode,
        kind: u32,
        ink: Option<[u32; 2]>,
        tint: Option<exact_core_plan::paint::Tint>,
    ) -> Option<exact_core_plan::paint::Tint> {
        use exact_core_plan::paint::Tint;
        if kind != 2 {
            return tint;
        }
        let caption = self.button_caption(core, row);
        // Only a native button face accepts a symbol tint. With no tint,
        // leave the template image to the control, including its pressed state.
        if caption && tint != Some(Tint::Current) {
            tint
        } else {
            match row.layout {
                Some(l) if l.text.role_ink() && ink.is_some() => Some(Tint::Role(l.color as u8)),
                _ => ink.map(Tint::Pair),
            }
        }
    }

    pub(crate) fn authored(&self, id: SlotId) -> Option<(Kind, Site)> {
        self.authored.get(id.slot as usize).copied()
    }
    pub(crate) fn site(&self, core: &exact_core::CoreSession, id: SlotId) -> Option<(Kind, Site)> {
        self.authored(id)
            .or_else(|| self.repeated_site(core.declaration(id)?))
    }
}
