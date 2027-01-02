//! The asynchronous slice is held to Engine::deliver until LLP 1172.011 step 3a.
use crate::control_emission::{choose, optional, pick};
use crate::events::{self, Template};
pub(crate) use crate::expr::expr;
use crate::expr::{lower, Scope};
use crate::grouped;
use crate::mode;
use crate::projection::props;
use crate::routes::{plain_link, split};
use crate::tx_opt::is_unconditional_static_keep as keep_static;
use crate::{active, census::Census, plan::Plan};
use exact_core_engine::style_snapshot::SsrOccurrence;
use exact_kernel_style::{NodeType, PropId, StyleId};
use exact_plan::{ArmsId, BindingKind, Code, NodesId};
type Checked<T> = Result<T, String>;
#[path = "range-rows.rs"]
pub(crate) mod range_rows;
#[path = "view-arms.rs"]
mod view_arms;
#[path = "view-walk.rs"]
mod walk;
pub(crate) use view_arms::repeat_keys_qualified;
use walk::nested;
pub(crate) use walk::{adopts_by_key, children, key_expr, row_key, row_suffix, view};
#[path = "js_value.rs"]
mod js_value;
pub(crate) use js_value::{comma, js_value, quote};
pub(crate) fn link_color(plan: &Plan, b: &exact_plan::BindingsRow, tag: &str) -> bool {
    b.id == exact_kernel_style::StyleId::TextColor as u16
        && tag == "a"
        && !matches!(
            crate::lowering::lower(plan, b.expr).map(|e| e.value),
            Ok(crate::lowering::Expr::Text(_))
        )
}
pub(crate) fn live(plan: &Plan, snapshot: bool) -> bool {
    !snapshot
        && (independent_live(plan)
            || crate::window_mode::repaints(plan)
            || extended_events(plan) && !active::form(plan)
            || active::needs_turns(plan))
}
fn extended_events(plan: &Plan) -> bool {
    crate::active::events::extended_events(
        plan.view_nodes().map(|(_, node)| node),
        plan.view_handlers().map(|h| h.event),
    )
}
fn independent_turns(plan: &Plan) -> bool {
    !plan.component_defs.is_empty() && crate::projection::nodes::turns(plan)
        || crate::texts::enabled(plan)
        || plan.takes_mouse_record()
        || !plan.mutations.is_empty()
        || plan.facts.replies.enabled()
        || crate::decorations::used(plan)
        || crate::live_reads::enabled(plan)
        || plan.has_timeouts()
        || !plan.resource_pages.is_empty()
        || crate::list_window::enabled(plan)
        || crate::web_persist::has_persisted_slots(plan)
        || crate::app_data::esm::enabled(plan)
        || plan.facts.modules.file_picker
        || !plan.module_events.is_empty()
        || crate::webmcp::enabled(plan)
        || crate::derive::needs_transaction(plan)
        || crate::mode::changing(plan)
        || props::live(plan)
        || !crate::wall_time::elements(plan).is_empty()
        || crate::projection::nodes::discrete_control(plan)
        || crate::projection::nodes::controlled(plan)
            && (!plan.resources.is_empty()
                || (!plan.handlers.is_empty() || !plan.timers.is_empty())
                    && !crate::control::admits_text_plan(plan))
        || crate::commands::enabled(plan)
        || plan
            .view_handlers()
            .any(|h| crate::events::key_record(plan, &h))
        || crate::drawing::Drawings::any_surface(plan)
        || crate::active::events::hover(plan)
        || crate::admission::clock::enabled(plan)
        || crate::admission::clock::action_clock(plan)
        || !plan.list_maxima.is_empty()
            && crate::active::writable(plan)
                .iter()
                .any(|&id| crate::list_maximum::contains(plan, plan.slots[id as usize].ty))
        || active::changing_regions(plan)
        || grouped::changing(plan)
}
pub(crate) fn ordinary_live(plan: &Plan) -> bool {
    independent_live(plan) || extended_events(plan)
}
pub(crate) fn independent_live(plan: &Plan) -> bool {
    independent_turns(plan)
        || !plan.resources.is_empty()
        || crate::routes::enabled(plan)
        || crate::active::events::reach::enabled(plan)
}
/// Whether the page runs each action as a transactional turn (several writes, forced refreshes,
/// failures with a reason): mutations, deadlines, list edges, GraphQL reads and web sign-in.
pub(crate) fn transactional(plan: &Plan) -> bool {
    *plan
        .facts
        .transactional
        .get_or_init(|| transactional_fact(plan))
}
/// Publication choices stay fixed when a route drops data or drawings.
/// Ask about live bindings on the plan that will actually be emitted.
pub(crate) struct Runtime {
    pub(crate) drag: bool,
    pub(crate) literal_mode: bool,
    pub(crate) standalone: bool,
}

impl Runtime {
    pub(crate) fn page_live(&self, plan: &Plan, snapshot: bool) -> bool {
        (self.drag || live(plan, snapshot)) && !self.literal_mode
    }

    pub(crate) fn turn_candidate(&self, plan: &Plan) -> bool {
        plan.view_bindings().any(|b| {
            crate::bindings::styles::live_choice(plan, &b) || crate::bindings::live_length(plan, &b)
        }) || self.standalone && crate::head::changing(plan)
    }
}

fn transactional_fact(plan: &Plan) -> bool {
    // Components, mutations and page requests need turns without scanning command roots.
    independent_turns(plan)
        || crate::height_drag::releases(plan)
        || plan.facts.local_turn()
        || crate::window_mode::repaints(plan)
        || extended_events(plan)
        // A live page without turns gets the resource script, which has no writer for a control.
        // A list with `virtualized` makes a page live on its own.
        || (crate::projection::nodes::controlled(plan)
            && (!crate::control::admission::outside(plan)
                || crate::active::events::reach::enabled(plan)))
        // The resource script has no routes, and a list without a window selects no routed script.
        || plan.router.is_some()
            && crate::active::events::reach::enabled(plan)
            && !crate::routes::enabled(plan)
        || sources::platforms(plan)
        || crate::admission::auth::declared(plan)
        || sources::keyed(plan)
        || plan.has_pictures()
        || sources::tracks_inputs(plan)
        // Only a turn stores an answer and starts from the stored one.
        || plan.resources.iter().any(|row| row.keep)
        // Two reads with fixed arguments trade an answer when a gate opens.
        || sources::shares_answers(plan) && plan.resources.iter().any(|r| !r.gate.is_empty())
        || !sources::failures(plan).current.is_empty()
        || sources::failures(plan).message
        || plan
            .resources
            .iter()
            .any(|r| sources::graphql(plan).any(|name| name == plan.str(r.source)))
        || plan
            .slots
            .iter()
            .enumerate()
            .any(|(id, s)| s.owner.is_some() && plan.delayed_slot(id))
        || plan.view_handlers().any(|h| {
            use exact_plan::EventKind::{Navigate, Reachend};
            matches!(h.event, Reachend | Navigate)
        })
        || active::needs_turns(plan)
        || active::refreshes_after(plan)
}
pub(crate) use crate::mutation::guarded;
#[path = "sources.rs"]
pub(crate) mod sources;
pub(crate) use sources::decode;

pub(crate) use crate::resource_heading::{navigation_shell, outlet_key, pane_inputs};

#[derive(Clone, Copy)]
struct View<'a> {
    plan: &'a Plan<'a>,
    parent: Option<NodesId>,
    arm: Option<ArmsId>,
    scope: &'a Scope,
    split: bool,
}

type Rows = Vec<(u32, String)>;

struct NodeContext<'a> {
    view: View<'a>,
    ink_reach: &'a [mode::Ink],
    ink: &'a str,
    outlet: &'a str,
    outlet_literal: Option<&'a str>,
    document_root: bool,
}

enum Content {
    Inline(String),
    Children(String),
}

impl<'a> NodeContext<'a> {
    fn project(
        &self,
        census: &mut Census,
        id: usize,
        node: exact_plan::NodesRow,
        part: grouped::Part,
    ) -> Checked<(
        Option<Box<Scope>>,
        Option<String>,
        Box<impl FnOnce(&mut Census, &Scope, Content) -> Checked<Option<String>> + 'a>,
    )> {
        let Self {
            view,
            ink_reach,
            ink,
            outlet,
            outlet_literal,
            document_root,
        } = *self;
        let View {
            plan, scope, split, ..
        } = view;
        let shape = plan
            .facts
            .shapes
            .get()
            .and_then(|shapes| shapes.site(id).map(|site| (shapes, site)));
        let (row_plan, node_scope) =
            crate::binding_elide::enter_row(plan, id, shape.is_some(), scope, census.development)?;
        let inner_scope = node_scope.as_ref().unwrap_or(scope);
        let node_site = id;
        let row_markup = crate::markup::row::children(plan, census, id, scope);
        let node_id = NodesId(id as u32);
        let retained_modes = mode::retained(plan);
        let folded = crate::mode::folded(plan, node_id);
        let boundary = folded.is_none() && mode::has_pin(plan, node_id);
        let (mode, tuples) = match folded {
            Some(tuple) => (String::new(), [tuple].into()),
            None => match mode::view_mode(plan, node_id, scope) {
                Ok(value) => value,
                Err(why) => {
                    let binding = mode::style_binding(plan, &node, StyleId::Mode)
                        .ok_or_else(|| why.clone())?;
                    census.refuse(format!("binding:{}", binding.0), why);
                    (String::new(), [0].into())
                }
            },
        };
        census.take(
            format!("node:{id}"),
            crate::active::events::reach::admit(plan, id),
            (),
        );
        let element_result = crate::projection::nodes::plan_element_in(plan, &node, Some(scope));
        let invalid_element = element_result.is_err();
        let (element, namespace) = census.take(
            format!("node:{id}"),
            element_result,
            ("div".into(), crate::projection::nodes::HTML),
        );
        let heading = census.take(
            format!("node:{id}"),
            crate::resource_heading::heading_tag(plan, &node, scope),
            None,
        );
        let is_heading = heading.is_some();
        let mut element = heading.unwrap_or(element);
        if mode::run(plan, &node) {
            let tag = crate::projection::nodes::inline_run(
                &element,
                crate::plan::first_prop(plan, &node, PropId::Href).is_some(),
            );
            if tag != element {
                element = tag.to_owned();
            }
        }
        let tag = element.as_str();
        census.input |= (tag == "input" && node.node_type != NodeType::Control as u8
            || matches!(tag, "select" | "input")
                && plan
                    .events(&node)
                    .any(|event| event == exact_plan::EventKind::Input))
            && node.handlers.len <= 1;
        census.events_multiple |= node.handlers.len > 1;
        let pressable = node.node_type == NodeType::Pressable as u8 && tag == "button";
        let editable_button = census.edit_scripts.is_some()
            && census.fragment.is_none()
            && tag == "button"
            && mode::style(plan, &node, StyleId::Appearance).is_some();
        census.editable_button_layout |= editable_button;
        let implicit_button = editable_button || shape.is_some() && tag == "button";
        let (mut attrs, mut text, mut press, mut inert) =
            (vec![], None, "null".to_string(), String::new());
        if census
            .uniform
            .as_ref()
            .is_some_and(|paint| paint.rounded(plan, id))
        {
            attrs.push(format!("'{}':''", crate::uniform::ROUNDED_ATTRIBUTE));
        }
        part.live(plan, id, &mut attrs);
        let role = props::direct(plan, id, PropId::AccessibilityRole);
        crate::projection::nodes::input_attributes(plan, node_id, tag, role, |name, value| {
            attrs.push(format!("'{name}':'{value}'"));
        });
        census.sides.pair |= crate::live_replies::pairs_face_colors(plan, id);
        let mut editor = crate::live_replies::editor(plan, id, tag, &mut attrs);
        let mut editor_rows = None;
        let mut style_parts = crate::bindings::styles::Parts::default();
        let (mut split_key, mut split_width, mut split_ask) = (None, None, String::new());
        let form = crate::active::events::form(plan, &node);
        let login = crate::control::submit::live(plan, id, census.fragment.as_deref(), &mut attrs);
        let mut form_attrs = (form && !plan.route_splits.is_empty()).then(Vec::new);
        let mut always_shown = false;
        let mut shown = None;
        let mut sizing = String::new();
        let mut sheet_visit = None;
        let mut sheet_limit = String::new();
        let sheets = split::declared_sheets(plan) && plan.facts.cold_region.is_none();
        let (mut presentation, mut modal_key) = (None, String::from("''"));
        let level = shape.map(|(_, site)| site.level);
        let site_expr = || level.map_or_else(|| id.to_string(), |level| format!("s[{level}]"));
        if let Some((name, paint)) = census.pointer.marker(id as u32) {
            census.sides |= paint.sides;
            attrs.push(format!("'{name}':{}", site_expr()));
        }
        let mut pin = String::new();
        if boundary && !mode::attached(plan, node_id) {
            if crate::window_mode::managed_pins(plan) {
                census.mode_children = true;
                let mode =
                    if crate::window_mode::floating_pins(plan) && mode::fixed_pin(plan, node_id) {
                        census.view_functions.constant(&mode, None)
                    } else {
                        mode
                    };
                pin = format!(",mode:{mode}");
            } else {
                attrs.push(format!("'data-exact-mode':{mode}"));
            }
        }
        let pins = crate::mode::attached_children(plan, node_id)
            .into_iter()
            .map(|child| {
                let (tuple, _) = crate::mode::compose(plan, child, scope)?;
                Ok(format!("['n{}'+k,{tuple}]", child.0))
            })
            .collect::<Checked<Vec<_>>>()?;
        let pins = if pins.is_empty() {
            String::new()
        } else {
            census.mode_children = true;
            let inputs = crate::bindings::inputs(plan, crate::mode::inputs(plan, node_id), scope)?;
            let body = format!("[{}]", pins.join(","));
            let value =
                crate::bindings::keep(plan, scope, &format!("'p{id}'"), inputs, &body, census);
            format!(",pins:{value}")
        };
        if let Some(name) = plan.facts.tab_keys.marker(id as u32) {
            attrs.push(format!("'{name}':''"));
        }
        if scope.instances
            && plan.router.is_some()
            && !crate::routes::pane_frames(plan)
            && crate::routes::entry_frame(plan, &node)
        {
            attrs.push("'data-route-frame':k".into());
        }
        if crate::css_sheet::anchor_scope(plan, node_id) {
            attrs.push("'data-exact-anchor-row':''".into());
        }
        let mut route_frame = String::new();
        let fixed = crate::css_sheet::fixed_context(plan, NodesId(id as u32));
        if !fixed.is_empty() {
            style_parts.static_css.push(quote(fixed));
        }
        let default_css = crate::projection::nodes::default_css(
            NodeType::from_wire(node.node_type).ok_or("node kind beyond the schema")?,
            tag,
            mode::style(plan, &node, StyleId::OverflowY).is_some(),
        );
        if !default_css.is_empty() {
            style_parts.static_css.push(quote(default_css));
        }
        if node.node_type == NodeType::Head as u8 {
            attrs.push("'data-head':true".into());
        }
        crate::sdui::publish::push_surface_attr(plan, node_site, &mut attrs);
        let demand = &ink_reach[id];
        let has_color = mode::style(plan, &node, StyleId::TextColor)
            .is_some_and(|b| crate::projection::nodes::keep_style(tag, b.id, b.written));
        // The page's sheet colors a header action that has no color of its own.
        let reads = demand.reads && (has_color || !props::bar_action(plan, id));
        let implied = reads && !has_color;
        let inherits = crate::projection::nodes::inherits_ink(plan, id, &node, tag);
        let fallback = if pressable || inherits {
            "unset"
        } else {
            "revert-layer"
        };
        let mut base = String::new();
        if pressable {
            attrs.push("type:\"button\"".into());
            let reset = props::pressable_reset(plan, id);
            base.push_str(if implied {
                reset.strip_suffix("color:inherit;").unwrap()
            } else {
                &reset
            });
        }
        if reads && demand.pin {
            attrs.push(format!("'data-exact-ink':{}", quote(fallback)));
            base.push_str(&mode::boundary_ink(plan, &tuples, ink, fallback, census));
        } else if implied {
            base.push_str(&format!("color:var({ink},{fallback});"));
        } else if inherits {
            base.push_str("color:inherit;");
        }
        if !base.is_empty() {
            style_parts.static_css.push(quote(&base));
        }
        let img_auto = crate::img_dims::auto_css(plan, id, tag);
        if !img_auto.is_empty() {
            style_parts.static_css.push(quote(&img_auto));
        }
        let style_prefix_len = style_parts.static_css.len();
        let omitted_color = census.paint.is_some()
            && census
                .sites
                .get(id)
                .is_some_and(|site| crate::paint_edit::direct_omitted_color(site).is_some());
        let style_site = crate::bindings::styles::Site {
            scope: inner_scope,
            tuples: &tuples,
            tag,
            ink,
            demand,
            node_site,
            shaped: shape.is_some(),
            declares_defaults: is_heading || pressable,
            omitted_color,
            root_background: view.parent.is_none(),
            document_root,
        };
        if tag == "dialog"
            && crate::projection::styles::alert_inherits_scheme(plan, node_site) == Some(true)
        {
            attrs.push("'data-exact-inherit':''".into());
        }
        if tag == "button" && crate::press_keys::alert_default(plan, node_site) {
            attrs.push("'data-exact-default':''".into());
        }
        if plan.marked_scroller(node_site) {
            attrs.push("'data-exact-scroll':''".into());
        }
        if crate::scroll_start::opens_at_end(plan, node_site, &node) {
            attrs.push(format!("'{}':''", crate::scroll_start::ATTRIBUTE));
        }
        if crate::text_fit::wraps(plan, node_site, &node) {
            attrs.push(format!("'{}':''", crate::text_fit::ATTRIBUTE));
        }
        if let Some(axis) = crate::view_that_fits::axis(plan, &node) {
            attrs.push(format!("'{}':'{axis}'", crate::view_that_fits::ATTRIBUTE));
        }
        if crate::scroll_clip::margin(plan, &node).is_some() {
            attrs.push(format!("'{}':{node_site}", crate::scroll_clip::ATTRIBUTE));
        }
        let label = range_rows::plain_label(plan, node_id, tag);
        for (owner, id) in node
            .bindings
            .iter()
            .map(|id| (node_id, id))
            .chain(label.map(|l| (l.node, l.text)))
        {
            let b = plan.binding(id);
            if props::inert_binding(&b)
                || label.is_some_and(|l| l.omits(&b))
                || crate::markup::row::source_binding(row_markup.is_some(), &b)
            {
                census.record(crate::census::binding_key(owner, id), "script");
                continue;
            }
            let site = format!("binding:{}", id.0);
            let emitted = (|| -> Checked<()> {
                if invalid_element && b.id == PropId::ImageSource as u16 {
                    return Ok(());
                }
                // Only the projection that uses the value registers its retained factory.
                let read =
                    |census: &mut Census| census.expression(plan, b.expr, inner_scope, &site);
                let keep = |census: &mut Census, value: String| {
                    if shape.is_some()
                        || crate::leaf_updates::row_covers_value(plan, scope, node_id, &b)?
                    {
                        Ok(value)
                    } else {
                        crate::bindings::value(plan, b.expr, inner_scope, id, value, census)
                    }
                };
                if b.kind == BindingKind::Style {
                    style_site.binding(plan, id, &b, census, &mut style_parts, &mut attrs)?;
                } else if b.kind == BindingKind::Prop {
                    let prop = PropId::from_wire(b.id).ok_or("unknown property")?;
                    if prop == PropId::AccessibilityRole
                        && crate::list_window::pitch(plan, node_id)
                            .is_some_and(|w| w.section_spacing.is_none())
                        && crate::list_window::fixed_role(plan, node_id).is_none()
                    {
                        return Err("A virtualized list needs a fixed role. Give the list a literal role or put each list in its own branch".into());
                    }
                    if split
                        && prop == PropId::NavigationSplit
                        && split::bound_width(plan, node_site)
                    {
                        let raw = read(census);
                        split_width = Some(keep(census, raw)?);
                    }
                    if split && prop == PropId::NavigationSplit && split::asks(plan, node_site) {
                        let raw = read(census);
                        split_ask = format!(",ask:{}", keep(census, raw)?);
                    }
                    split::push_placeholder_attr(split, plan, node_site, prop, &mut attrs);
                    if (prop == PropId::Destructive
                        && census
                            .unreachable_destructive
                            .contains(&NodesId(node_site as u32)))
                        || split && split::owns_property(plan, node_site, prop)
                        || split::default_binding(plan, prop, b.expr)
                    {
                        return Ok(());
                    }
                    if prop == PropId::NavigationPresentation
                        && split::owns_modal_presentation(plan, node_site)
                    {
                        let raw = read(census);
                        presentation = Some(keep(census, raw)?);
                        return Ok(());
                    }
                    let head = (node.node_type == NodeType::Head as u8)
                        .then(|| crate::head::field(prop))
                        .flatten();
                    if prop == PropId::NavigationBack && split::names_back(plan) {
                        let name = read(census);
                        attrs.push(format!("'data-sheet-back':{name}"));
                    }
                    let nav = matches!(prop, PropId::NavigationKey | PropId::NavigationBack);
                    let inert_key = prop == PropId::NavigationKey
                        && !outlet.is_empty()
                        && split::pane(plan, node_site);
                    let controlled =
                        || crate::projection::nodes::needs_control(plan, node_site, &node);
                    if head.is_none()
                        && !inert_key
                        && (nav
                            && (plan.router.is_some()
                                || crate::routes::joined(plan)
                                || crate::routes::has_navigate_handler(plan))
                            || prop == PropId::Value && tag == "select" && !controlled()
                            || matches!(prop, PropId::SemanticTag | PropId::Fe)
                            || prop == PropId::AccessibilityRole && part.role.is_some()
                            || matches!(
                                prop,
                                PropId::NativeViewModuleName | PropId::NativeViewProps
                            ) && plan.facts.modules.admits_view(plan, &node)
                            || prop == PropId::Type
                                && (pressable || matches!(tag, "progress" | "select"))
                            || is_heading
                                && matches!(
                                    prop,
                                    PropId::AccessibilityRole
                                        | PropId::AccessibilityHeadingLevel
                                        | PropId::FontShorthand
                                ))
                    {
                        return Ok(());
                    }
                    let atom = matches!(prop, PropId::Atoms | PropId::AtomFaces);
                    let atom_field = atom
                        .then(|| crate::live_replies::atom_field(plan, node_site, prop))
                        .flatten();
                    if atom && atom_field.is_none() {
                        return Ok(());
                    }
                    if prop == PropId::DecorationStyles {
                        let table = props::direct(plan, node_site, prop).unwrap_or("{}");
                        match crate::decorations::paints(plan, census, node_site, table) {
                            Ok(paints) => editor.push_str(&paints),
                            Err(why) => census.refuse(&site, why),
                        }
                        return Ok(());
                    }
                    let inert_prop =
                        matches!(props::disposition(prop), props::Disposition::Inert(_));
                    if props::dataset(&b) {
                        let (value, errors) =
                            crate::expr::dataset::collect_dataset(plan, b.expr, scope);
                        for why in errors {
                            census.refuse(&site, why);
                        }
                        if !census.refusals.keys().any(|(owner, _, _)| owner == &site) {
                            attrs.push(format!("...{}", keep(census, value)?));
                        }
                        return Ok(());
                    }
                    let value = match (shape, prop) {
                        (_, PropId::AccessibilityRole) if tag == "select" => {
                            use crate::projection::nodes;
                            let implicit = nodes::select_role(plan, node_site);
                            match split::literal_value(plan, b.expr) {
                                Some(role) if role == implicit => return Ok(()),
                                Some(_) => read(census),
                                None => {
                                    nodes::live_select_role(plan, b.expr, implicit, inner_scope)?
                                }
                            }
                        }
                        (Some(_), PropId::TestId) => "s[4]".into(),
                        (Some((shapes, site)), PropId::Text) => {
                            shapes.text(site, census.development)
                        }
                        _ if inert_prop => String::new(),
                        _ => read(census),
                    };
                    if census.refusals.keys().any(|(owner, _, _)| owner == &site) {
                        return Ok(());
                    }
                    // Attribute printers inspect literal strings before choosing a runtime helper.
                    // Routed views can move to separate modules, where a shared label needs a getter.
                    let value = if prop != PropId::Text || plan.router.is_some() {
                        crate::expr::fns::shared_string(plan, &value).unwrap_or(value)
                    } else {
                        value
                    };
                    if prop == PropId::NavigationDetent && split::limits_stops(plan, node_site) {
                        sheet_limit = format!(",{}", keep(census, value.clone())?);
                    }
                    if let Some(field) = head {
                        let value = crate::head::expression(plan, census, prop, value)?;
                        let value = keep(census, value)?;
                        attrs.push(crate::head::attribute(plan, census, field, &value));
                    } else if inert_key {
                        if let Some(index) = crate::route_scroll::frame(plan, b.expr, scope) {
                            route_frame = format!(",scrollFrame:items[{index}][0]");
                        }
                        let value = keep(census, value)?;
                        let declared = sheets
                            && !split::top_only(plan)
                            && split::presents_declared(plan, node_site);
                        let entry = (declared || split && !plan.route_splits.is_empty())
                            .then(|| split::visit_entry(plan, scope, node.arm))
                            .flatten();
                        let visit = entry
                            .as_ref()
                            .filter(|_| split && !plan.route_splits.is_empty())
                            .map(|item| format!("{item}[0]"));
                        let identity = visit
                            .as_ref()
                            .map_or_else(|| value.clone(), |id| format!("String({id})"));
                        if declared {
                            let lookup = || split::visit_by_key(plan, &identity, false);
                            sheet_visit = Some(entry.unwrap_or_else(lookup));
                        }
                        sizing = split::form_attrs(plan, node_site, b.expr, scope, &identity);
                        let (key, top) = match visit.as_deref() {
                            Some(id) => (id, "routeTop()[0]"),
                            None => (value.as_str(), outlet),
                        };
                        let covered = format!("{key}!=={top}");
                        let report = plan.facts.worlds.reports_navigation();
                        let names_visit = crate::routes::slide::names_page(plan, node_site)
                            || split::names_visit(plan, node_site)
                                && (!split || plan.route_splits.is_empty());
                        if report || names_visit {
                            // The key can be another text than the visit's id, such as its URL.
                            let entry = split::visit_entry(plan, scope, node.arm)
                                .map(|item| format!("{item}[0]"));
                            let marked = names_visit || split && !plan.route_splits.is_empty();
                            if report && (entry.is_none() || !marked) {
                                // Outside the stack's loop, the pane whose key is the outlet's
                                // shows the top visit.
                                let id = match &entry {
                                    Some(id) => id.clone(),
                                    None => format!("{covered}?{key}:routeTop()[0]"),
                                };
                                route_frame.push_str(&format!(",allocation:{id}"));
                            }
                            if names_visit {
                                let id = entry.as_deref().unwrap_or(key);
                                attrs.push(format!("'data-exact-visit':{id}"));
                            }
                        }
                        shown = (crate::static_pages::draws_top(plan)
                            && split::visit_page(plan, &node))
                        .then(|| format!("{key}==={top}"));
                        inert = match shown {
                            // Only the tab panel around the page reads this, for a joined stack.
                            Some(_) => pick(
                                active::reached(plan).tabs && crate::routes::joined(plan),
                                ",inert:false",
                            )
                            .into(),
                            None => format!(",inert:{covered}"),
                        };
                        always_shown = outlet_literal
                            .is_some_and(|key| split::literal_value(plan, b.expr) == Some(key));
                        if split {
                            if crate::output::page_in_flow(plan) {
                                form_attrs
                                    .iter_mut()
                                    .for_each(|a| a.push("style:''".into()));
                            }
                            let attrs = form_attrs.as_mut().unwrap_or(&mut attrs);
                            attrs.push(format!("'data-route-top':{key}==={top}"));
                            if !plan.route_splits.is_empty() {
                                attrs.push(format!("'data-exact-visit':{key}"));
                            }
                            modal_key = identity;
                            if split::pane_width(plan, node_site, attrs) {
                                split_key = Some(value);
                            }
                        } else if crate::routes::joined(plan) {
                            attrs.push(crate::routes::pane_attr(plan, node_site, &covered));
                        }
                    } else if let Some(field) = atom_field {
                        editor.push_str(&format!(",{field}:{}", keep(census, value)?));
                    } else if prop == PropId::Decorations {
                        editor.push_str(&format!(",decorations:{}", keep(census, value)?));
                    } else if prop == PropId::NavigationDetent
                        && !split::owns_stops(plan, node_site)
                    {
                    } else if prop == PropId::Text {
                        text = Some(keep(census, value)?);
                    } else if !(prop == PropId::AccessibilityRole
                        && ((pressable || implicit_button && !b.written) && value == r#""button""#
                            || node.node_type == NodeType::Control as u8
                                && value == r#""progressbar""#)
                        || props::omitted(plan, node_site, prop, &value)
                            && !(prop == PropId::Checked && controlled()))
                    {
                        if prop == PropId::Rows
                            && crate::decorations::change_letters(plan, node_site)
                        {
                            editor_rows = Some(keep(census, value.clone())?);
                        }
                        let expr = props::expression_scoped(
                            plan, node_site, prop, b.expr, &value, tag, namespace, scope, census,
                            keep,
                        )?;
                        if expr.is_empty() {
                            return Ok(());
                        }
                        if tag == "img" && prop == PropId::Loading {
                            attrs.insert(0, expr);
                        } else {
                            attrs.push(expr);
                        }
                    }
                } else {
                    return Err("resource binding projection".into());
                }
                Ok(())
            })();
            census.take(&site, emitted, ());
            if census.refusals.keys().any(|(owner, _, _)| owner == &site) {
                continue;
            }
            let key = crate::census::binding_key(owner, id);
            if !census.drops(&key) {
                census.record(key, "script");
            }
        }
        let control = crate::control::row_kind(plan, id, &node);
        if crate::control::readonly(plan, id, &node) {
            attrs.push("readonly:''".into());
        }
        if props::switches(plan, id) {
            attrs.push("switch:''".into());
        }
        let crate::bindings::styles::Parts {
            static_css: styles,
            live_css,
            declared,
            tokens,
            link_ink,
            paint_parts,
        } = style_parts;
        let mut live_styles = style_site.live(plan, live_css, census);
        // `live_replies::FONTS` reads the height of the field from this.
        live_styles.extend(
            editor_rows.map(|v| format!("(({v})>=1?'--exact-rows:'+Math.trunc({v})+';':'')")),
        );
        if let Some(number) = census.control_number(id) {
            attrs.push(format!("'data-exact-control-{number}':''"));
        }
        let layout = census.layout_marker(plan, node_id, tag, is_heading, pressable, declared);
        if let Some(marker) = layout.filter(|_| !editable_button) {
            attrs.push(format!("'data-exact-layout':'{marker}'"));
        }
        let kind = props::literal(plan, id, PropId::Type);
        if control == 1
            && kind.as_deref() == Some("checkbox")
            && !props::has_prop(plan, id, PropId::Checked)
        {
            attrs.push("checked:null".into());
        }
        if props::stepped_range(plan, id) {
            attrs.retain(|a| !a.starts_with("min:"));
            attrs.insert(0, format!("min:{}", props::range_min(plan, id, scope)?));
        }
        if kind.as_deref() == Some("range") {
            attrs.sort_by_key(|a| usize::from(a.starts_with("value:")));
        }
        let mut choice = String::new();
        if let Some(site) = census.sites.get_mut(id) {
            if let Some(selection) = crate::provenance::selection_expression(
                plan,
                census.selections.as_mut().expect("development sites"),
                id,
                scope,
            )? {
                if retained_modes {
                    choice = format!(",selection:()=>{selection}");
                } else {
                    attrs.push(format!("'data-selection':{selection}"));
                }
            }
            attrs.push(format!("'data-site':{}", site_expr()));
            // Each development view emits every route arm. Its fixed styles, token names
            // and layout markers belong to the plan. Selection expressions use this scope.
            let mut css = String::new();
            let brings_style = census.development && census.data_regions;
            if census.inspector.is_none() || brings_style {
                if editable_button {
                    site.patch().button_layout = Some(layout);
                }
                if let Some(tuple) = folded.filter(|_| !tokens.is_empty() && retained_modes) {
                    site.patch().tuple = Some(crate::mode::words(plan, tuple).join(" "));
                }
                site.patch().tokens = Some(tokens.into_iter().collect());
                let mut parts = Vec::new();
                let mut paint_parts = paint_parts.into_iter().peekable();
                for (index, part) in styles.iter().enumerate() {
                    if let Ok(part) = serde_json::from_str::<String>(part) {
                        let start = css.len();
                        css.push_str(&part);
                        if let Some((binding, _)) = paint_parts.next_if(|(_, part)| *part == index)
                        {
                            parts.push((binding, start..css.len()));
                        }
                    }
                }
                if let Some(paint) = &mut census.paint {
                    paint.record(
                        id,
                        crate::paint_edit::Record {
                            css: css.clone(),
                            parts,
                        },
                        omitted_color,
                    );
                }
                census.styles.insert(id, css.clone());
            }
            // The fixed style of a view that loads apart comes with the view's rows.
            let fixed = brings_style.then(|| format!("hostStyle({},{})", site_expr(), quote(&css)));
            let live = link_ink.into_iter().chain(live_styles);
            let suffix = fixed.into_iter().chain(live).collect::<Vec<_>>();
            attrs.push(format!(
                "style:{}",
                if suffix.is_empty() {
                    "''".into()
                } else {
                    suffix.join("+")
                }
            ));
        } else {
            crate::css_sheet::Sheet::emit_js_style_attrs(
                plan,
                id,
                tag,
                census,
                styles,
                style_prefix_len,
                live_styles,
                &mut attrs,
            );
        }
        if plan.facts.motion.scopes_drags(plan, node_id) {
            attrs.push("'data-exact-scope':''".into());
        }
        let mut handlers = Vec::new();
        let mut mounted_action = None;
        let mut within = String::new();
        let window = crate::list_window::pitch(plan, node_id);
        for id in node.handlers.iter() {
            use exact_plan::EventKind;
            let h = plan.handler(id);
            if plan.facts.cold_region.is_some() && h.event == EventKind::Navigate {
                continue;
            }
            if tag == "a" && crate::snapshot::navigation(plan, node_id, true) {
                let key = format!("handler {}", id.0);
                if !census.drops(&key) {
                    census.record(key, "markup");
                }
                census.emitted_handlers += 1;
                continue;
            }
            if plan.takes_tap_position(&h) {
                attrs.push("'data-exact-tap':''".into());
            }
            let site = format!("handler:{}", id.0);
            let mut action_scope = scope.clone();
            action_scope.gesture = matches!(h.event, EventKind::Press | EventKind::Submit)
                && !crate::control::gesture_values::slots(plan).is_empty();
            let (mut body, captures_row) =
                crate::commands::handler_body(plan, census, &action_scope, id, node_id, &site);
            if h.event == EventKind::Beforeunload {
                body.insert_str(0, &crate::reports::snapshot(plan, census, &site));
            }
            let routed_input =
                scope.instances && plan.facts.route_inputs.contains(&(id.0 as usize));
            // A lowered input runs as a press. Its action still takes the control's value.
            let delivered = if routed_input {
                EventKind::Input
            } else {
                h.event
            };
            let admitted = events::admit_for(delivered, window.is_some())
                .and_then(|event| events::on_node(plan, node_id, h.event, event));
            let event = match admitted {
                Ok(mut event)
                    if node.node_type == NodeType::Image as u8 && h.event == EventKind::Error =>
                {
                    event.carried = crate::active::events::Carried::ImageError;
                    event
                }
                Ok(event) if node.node_type == NodeType::Video as u8 => {
                    census.media.recorded.player_event(plan, event)
                }
                Ok(event) if node.node_type == NodeType::Text as u8 => events::on_text(plan, event),
                Ok(event) if crate::projection::nodes::several(plan, node_site) => {
                    events::on_control(event, "select multiple")
                }
                Ok(event) if node.node_type == NodeType::Control as u8 => {
                    let kind = props::literal(plan, node_site, PropId::Type).unwrap_or_default();
                    crate::active::events::on_control(event, &kind)
                }
                Ok(event) => event,
                Err(why) => {
                    census.refuse(&site, why);
                    continue;
                }
            };
            let link = tag == "a" && h.event == EventKind::Press;
            let waits = link && crate::routes::slide::link_waits(plan, &h);
            if link && !waits && plan.router.is_some() {
                if plan.facts.route_options.client_shell {
                    body.insert_str(0, &format!("if({})e.preventDefault();", plain_link(plan)));
                } else if census.development {
                    body.insert_str(0, &crate::routes::dev_link_press(plan));
                }
            }
            let setter = crate::shapes::local_setter(plan, scope, &h, shape.is_some(), &mut body);
            let extra = events::extended(h.event);
            let mut capture = String::new();
            let read = plan.event_field_read(h.action, events::WITHIN);
            if plan.view_event_name(&h).is_none()
                && (extra || matches!(h.event, EventKind::Press | EventKind::Input))
            {
                let (prefix, early) =
                    events::parameters(plan, &h, event, window.is_some(), read.as_deref())?;
                let authored = || props::idref::field::authored(plan);
                capture = props::idref::field::read_authored(authored, &early);
                body = props::idref::field::read_authored(authored, &prefix) + &body;
            }
            if h.event == EventKind::Press {
                let label = crate::press_keys::label(plan, &node);
                if shape.is_some() {
                    body.insert_str(0, label);
                } else {
                    capture.insert_str(0, label);
                }
            }
            let mode_arg = crate::window_mode::argument(plan);
            press = if let Some((shapes, _)) = shape {
                mounted_action = Some(shapes.action(&h, &body, mode_arg));
                "shapeDoor".into()
            } else {
                body = census
                    .view_functions
                    .hoist_action(plan, &action_scope, h.action, body)?;
                body = crate::expr::event_arguments(plan, census, &action_scope, &h, &site, body);
                let mut turn = crate::routes::slide::handler(plan, &h, mode_arg, &body, link);
                if census.data_regions && link && !waits {
                    turn = format!("/*split-blur{{*/if(/*}}split-blur*/{turn}/*split-blur{{*/==='Deferred'&&{})e.preventDefault();/*}}split-blur*/", plain_link(plan));
                }
                let transactional = census.development || transactional(plan);
                let focus = matches!(h.event, EventKind::Focusin | EventKind::Focusout);
                if let Some(test) = read.filter(|_| focus && plan.shared_focus_path()) {
                    within = format!(",within:{test}");
                }
                let stop = if focus && plan.focus_paths().contains(&id) {
                    pick(plan.shared_focus_path(), "stopFocus(e);")
                } else {
                    let passes = transactional && crate::commands::handles_key(plan, &h);
                    pick(!passes, events::stop(h.event))
                };
                if !transactional {
                    if scope.guarded_resource
                        || guarded(plan, None)
                        || crate::mutation::can_cycle_gates(plan)
                        || scope.instances
                            && crate::routes::wrap_direct_handlers(plan, census.development)
                    {
                        // The control writer settles a field whose edit this turn refuses.
                        format!("e=>{{{stop}{capture}{turn}}}")
                    } else {
                        format!("e=>{{{stop}{capture}{body}gates();render()}}")
                    }
                } else {
                    let control_result = matches!(h.event, EventKind::Input | EventKind::Change)
                        && !crate::control::admission::outside(plan);
                    if control_result {
                        crate::control::admission::writer();
                    }
                    let turn = crate::commands::menu_turn(plan, h.event, turn);
                    let answers = matches!(
                        h.event,
                        EventKind::Reachstart | EventKind::Reachend | EventKind::Hover
                    );
                    let result = pick(control_result || answers, "return ");
                    format!("e=>{{{stop}{capture}{result}{turn}}}")
                }
            };
            press = census.view_functions.flag_handler(setter, press);
            if captures_row {
                press = format!("(($ids)=>{press})($ids.slice())");
            }
            press = crate::modules::handler(plan, &h, event, press)?;
            if node.handlers.len > 1 {
                let shares = scope.flat && shape.is_none() && !census.data_regions;
                let event = events::node_event(plan, node_id, h.event);
                let event = census.view_functions.event(plan, shares, event);
                let focus = std::mem::take(&mut within);
                handlers.push(format!("{{press:{press},event:{event}{focus}}}"));
            }
            let key = format!("handler {}", id.0);
            if !census.drops(&key) {
                census.record(key, "script");
            }
        }
        if let Some(value) = presentation {
            attrs.push(split::modal_attrs(
                &value,
                &modal_key,
                props::has_prop(plan, id, PropId::AccessibilityRole),
                &sizing,
            ));
        }
        // A page that is alone in its document leaves nothing to follow.
        let shell = !outlet.is_empty()
            && navigation_shell(plan, node_id)
            && (crate::routes::joined(plan) || !crate::static_pages::draws_top(plan));
        if let Some(window) = window {
            census.list_windows.include(window);
            if !props::has_prop(plan, id, PropId::AccessibilityRole) {
                attrs.push("role:'list'".into());
            }
        }
        let content = if let Some(row) = row_markup {
            Some(row)
        } else if let Some(markup) = crate::static_pages::live_node_markup(plan, id, census) {
            census.layout_defaults.markdown.include(&markup);
            Some(format!("children:{}", markup.rows(id)))
        } else if crate::option_lines::has(plan, id) && tag != "select" {
            plan.facts.live_rows.borrow_mut().lines = true;
            text.map(|t| format!("...{}('{id}'+k,{t})", crate::option_lines::ROW))
        } else {
            text.map(|t| crate::live_replies::content(plan, id, t))
        };
        let finish = move |census: &mut Census, inner_scope: &Scope, content| {
            let tag = element.as_str();
            let mut shell_children = None;
            let content = match content {
                Content::Inline(content) => content,
                Content::Children(children) if window.is_some_and(|w| w.between.is_some()) => {
                    children
                }
                Content::Children(children) => {
                    let children =
                        crate::drawing::children(plan, &node, id, scope, census, children);
                    let blank = tag == "select" && !crate::projection::nodes::several(plan, id);
                    let children = if blank {
                        let button = crate::control_emission::optional(
                            crate::option_lines::has(plan, id),
                            || crate::option_lines::button_row(id) + ",",
                        );
                        format!(
                            "[{button}{{tag:'option',key:'b{id}'+k,attrs:{{'data-control-blank':'',role:'none',hidden:'',disabled:''}},text:''}},...{children}]"
                        )
                    } else {
                        children
                    };
                    // The port can read state that none of its rows read. A supplied loop
                    // already keeps its rows at the call. A role that changes needs a new array.
                    let own_rows = window.is_some_and(|w| w.measured && !w.project_sections)
                        && plan.slots_at(Some(node_id), node.arm).next().is_none()
                        && crate::plan::bindings(plan, &node)
                            .any(|b| active::depends(plan, b.expr));
                    let children = if tag == "select" || boundary || own_rows {
                        crate::bindings::kept_children(
                            plan,
                            &format!("'o{id}'"),
                            Some(NodesId(id as u32)),
                            node.arm,
                            scope,
                            children,
                            census,
                        )?
                    } else {
                        children
                    };
                    let children = if shell {
                        shell_children = Some(children);
                        // Only visits determine panel inertness. A placeholder has no inert flag.
                        let covered = "children.every(row=>row.inert??true)";
                        inert = format!(",inert:{covered}");
                        if crate::routes::joined(plan) {
                            attrs.push(crate::routes::pane_attr(plan, id, covered));
                        }
                        if split {
                            let top = if crate::viewport_list::enabled(plan) {
                                crate::viewport_list::TOP
                            } else {
                                "row.attrs['data-route-top']===true"
                            };
                            attrs.push(format!("'data-route-top':children.some(row=>{top})"));
                        }
                        "children".into()
                    } else {
                        children
                    };
                    let children = match props::binding(plan, id, PropId::Virtualized) {
                        Some(b) if !crate::list_window::styles_rows(plan, id, b) => children,
                        Some(b) => {
                            let enabled = lower(plan, b.expr, scope)?;
                            let estimate = |prop| {
                                props::binding(plan, id, prop)
                                    .map(|b| lower(plan, b.expr, scope))
                                    .transpose()
                            };
                            let (estimate, end) = match estimate(PropId::EstimatedItemWidth)? {
                                // The list's height decides how tall a skipped row is.
                                Some(width) => (width, "px 0"),
                                None => (
                                    estimate(PropId::EstimatedItemHeight)?.unwrap_or("32".into()),
                                    "px",
                                ),
                            };
                            let style = format!(
                                "({enabled})?'content-visibility:auto;contain-intrinsic-size:auto '+({estimate})+'{end};flex-shrink:0;':''"
                            );
                            if crate::viewport_list::enabled(plan) {
                                format!("viewportStyleRows({children},{style})")
                            } else {
                                format!(
                                    "{children}.map(row=>({{...row,attrs:{{...row.attrs,style:(row.attrs.style||'')+({style})}}}}))"
                                )
                            }
                        }
                        None => {
                            if shell {
                                children
                            } else {
                                crate::bindings::hidden(
                                    plan,
                                    id,
                                    scope,
                                    if always_shown { "" } else { &inert },
                                    split_key.is_some(),
                                    children,
                                    census,
                                )?
                            }
                        }
                    };
                    if let Some(key) = &split_key {
                        let media = split_width
                            .as_ref()
                            .map_or("&&routeSplitMedia.matches", |_| "");
                        let entry = split::visit_entry(plan, scope, node.arm);
                        let entry = entry.unwrap_or_else(|| split::visit_by_key(plan, key, false));
                        let below = split::beneath(plan, "v")
                            .map_or_else(String::new, |test| format!("||(v=>v&&{test})({entry})"));
                        format!(
                            "...routeSplitView('s{id}'+k,{key}==={outlet}||splitActive{media}{below},shown=>{children})"
                        )
                    } else {
                        format!("children:{children}")
                    }
                }
            };
            census.emitted_handlers += if node.handlers.len > 1 {
                handlers.len()
            } else {
                usize::from(press != "null")
            };
            let interaction = if let Some(action) = mounted_action {
                format!(",press:{press},action:{action},site:s,instance:k")
            } else if node.handlers.len > 1 {
                format!(",events:[{}]", handlers.join(","))
            } else if node.handlers.len == 0 && press == "null" {
                String::new()
            } else if scope.shared_press {
                format!(",press:{}", census.shared_press(id, &press))
            } else {
                format!(",press:{press}")
            };
            let event = node
                .handlers
                .iter()
                .next()
                .filter(|id| {
                    node.handlers.len == 1 && !plan.facts.route_inputs.contains(&(id.0 as usize))
                })
                .map(|id| plan.handler(id).event)
                .filter(|kind| {
                    crate::active::events::extended(*kind)
                        || (*kind == exact_plan::EventKind::Press
                            && ((node.node_type == NodeType::Control as u8
                                && matches!(tag, "input" | "select"))
                                || plan.facts.modules.admits_view(plan, &node)))
                        || (*kind == exact_plan::EventKind::Input
                            && (!(census.development || transactional(plan))
                                || crate::modules::is_file_input(plan, id, &node)))
                })
                .map(|kind| format!(",event:{}", events::node_event(plan, node_id, kind)))
                .unwrap_or_default();
            let own_site = level.is_none()
                && shell_children.is_none()
                && range_rows::own_site(plan, scope, row_plan.as_ref());
            let mut fields = range_rows::fields(census, scope, id, level, own_site, &attrs);
            fields.push_if(props::moves(plan, &node), ",offsets:1");
            fields.push_str(&plan.facts.motion.exit_row(
                plan,
                scope,
                id,
                &mut census.view_functions,
            )?);
            let pane = form_attrs.filter(|attrs| !attrs.is_empty());
            let form_inert = optional(pane.is_some(), || std::mem::take(&mut inert));
            let split_row = split_key.as_ref().map_or("", |_| ",split:splitActive");
            let window = window
                .map(|window| window.row_fields(plan, scope))
                .transpose()?
                .unwrap_or_default();
            let focus = crate::focus::row(plan, id);
            let media = crate::media::row_field(plan, &node, inner_scope)?;
            let native_view = crate::modules::view_row_field(plan, &node, inner_scope)?;
            let namespace_field = optional(namespace == crate::projection::nodes::SVG, || {
                props::artwork::namespace(namespace, &node, census.defer_art)
            });
            let row = format!(
                "{{tag:'{tag}'{namespace_field}{},{fields},{content}{interaction}{event}{within}{inert}{split_row}{split_ask}{route_frame}{choice}{pins}{pin}{window}{focus}{media}{native_view}{editor}}}",
                ["", ",control:1", ",control:2"][control as usize]
            );
            let row = props::artwork::wrap(plan, &node, row);
            let row = split::pane_row(row, split_key, split_width);
            let row = match shell_children {
                Some(children) if scope.flat => {
                    let env = crate::shapes::environment(plan, scope);
                    let mut params = vec!["children".to_owned(), "k".to_owned()];
                    params.extend(env);
                    let factory = census
                        .view_functions
                        .declare(&params.join(","), &format!("return {row}"));
                    format!("{factory}({children},{})", params[1..].join(","))
                }
                Some(children) => format!("((children)=>({row}))({children})"),
                None => row,
            };
            let row = if form {
                crate::control::submit::form_row(id, row, pane, &form_inert, login)
            } else {
                row
            };
            let row = part.wrap(plan, id, row);
            let row = match sheet_visit {
                Some(visit) => format!("routeSheet({visit},{row}{sheet_limit})"),
                None => row,
            };
            if let Some((shapes, site)) = shape {
                return Ok(shapes.row(site, row));
            }
            let row = match row_plan {
                Some(rp) => crate::binding_elide::row_with(plan, id, scope, rp, row, census)?,
                None => row,
            };
            Ok(Some(match shown {
                Some(shown) => format!("...{shown}?[{row}]:[]"),
                None => row,
            }))
        };
        Ok((node_scope.map(Box::new), content, Box::new(finish)))
    }
}

fn finish(
    view: View<'_>,
    census: &mut Census,
    mut rows: Rows,
    lazy_window: bool,
) -> Checked<String> {
    let View {
        plan,
        parent,
        arm,
        scope,
        split,
    } = view;
    for (use_idx, u) in plan.uses_at(parent, arm) {
        let call = crate::component_factories::emit_use_call(
            plan,
            exact_plan::ComponentUsesId(use_idx as u32),
            scope,
            census,
            split,
            |plan, def_arm, census, def_scope, split| {
                nested(plan, None, Some(def_arm), census, def_scope, split)
            },
        )?;
        rows.push((u.order, call));
    }
    let mut direct = lazy_window;
    for (id, sl) in plan.slots_at(parent, arm) {
        let key = crate::component_factories::fill_key(plan, census, scope, id);
        // Spreading the supplied rows would give the window a new array on every turn.
        direct |= parent
            .and_then(|list| crate::list_window::pitch(plan, list))
            .is_some_and(|window| window.measured || plan.keyed_fills().contains(&sl.def));
        let spread = choose(direct, "", "...");
        rows.push((sl.order, format!("{spread}($s?$s({key}):[])")));
    }
    rows.sort_by_key(|r| r.0);
    // Keep a lazy array or the actual fill intact. Spreading it among the marks would
    // materialize every row and give the list a different array on every turn.
    if census.list_windows.marks && rows.len() > 1 {
        if let Some(order) = parent.and_then(|list| crate::list_window::pitch(plan, list)?.between)
        {
            let at = rows
                .iter()
                .position(|r| r.0 == order)
                .ok_or("missing window loop")?;
            fn mark(row: &(u32, String)) -> &str {
                &row.1
            }
            let before = rows[..at].first().map_or("", mark);
            let after = rows[at + 1..].first().map_or("", mark);
            let body = &rows[at].1;
            let body = if direct {
                body.clone()
            } else {
                format!("[{body}]")
            };
            return Ok(format!(
                "children:{body},windowBefore:[{before}],windowAfter:[{after}]"
            ));
        }
    }
    let root = parent.is_none() && arm.is_none();
    let rows = rows
        .into_iter()
        .map(|r| r.1)
        .filter(|r| r != "...[]")
        .collect::<Vec<_>>()
        .join(",");
    let initializers = if let Some(owner) = arm.filter(|_| parent.is_none()) {
        view_arms::initializers(plan, owner, census, scope)
    } else if root && sources::delayed_roots(plan).next().is_some() {
        vec!["initialize()".into()]
    } else {
        Vec::new()
    };
    if !initializers.is_empty() {
        return Ok(format!("({},[{rows}])", initializers.join(",")));
    }
    Ok(
        if direct && (rows.starts_with("windowEach(") || rows.starts_with("($s?")) {
            rows
        } else {
            format!("[{rows}]")
        },
    )
}

pub(crate) fn slots<'a>(plan: &'a Plan) -> &'a [u32] {
    if let Some(cold) = &plan.facts.cold_region {
        &cold.slots
    } else {
        &active::reached(plan).slots
    }
}
pub(crate) use range_rows::each_runtime;

pub(crate) use sources::request_mount;

#[path = "resource_script.rs"]
mod activation;
pub(crate) use activation::{runtime, script, RUNTIME};

#[cfg(test)]
#[path = "resource_tests.rs"]
mod resource_tests;
