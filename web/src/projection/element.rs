//! Opens the element of a node: its tag, attributes, styles and the content before its children.
use super::*;

// Keep attribute and style projection off the stack while visiting descendants.
pub(super) struct OpenElement {
    pub(super) close: String,
    pub(super) place_after: Option<usize>,
    pub(super) collect_links: bool,
    pub(super) interactive: bool,
    pub(super) label: bool,
    pub(super) saved_preloads: Option<usize>,
    /// Around a covered page, whether the markup before it shows live Markdown.
    pub(super) saved_live_markdown: Option<bool>,
    pub(super) literal_press: Option<String>,
    pub(super) enabled: bool,
    pub(super) window: Option<crate::list_window::Window>,
}

pub(super) fn open(
    node: SsrNode<'_>,
    page: &mut Page,
    context: &mut Context<'_>,
    mut collect_links: bool,
    mut interactive: bool,
    position: Option<(crate::list_window::Widget, usize, usize)>,
) -> Result<Option<OpenElement>, Box<Diagnostic>> {
    let runner = context.runner;
    let Context {
        runner: _,
        resource_keys,
        path,
        row_markup,
        plan,
        ranges,
        routes,
        census,
        live,
        split,
        split_root,
        outlet,
        top,
        ids,
        pending_offsets,
    } = context;
    let site = runner.view_site(node.id).ok_or_else(|| {
        if node.props.str(PropId::ListItemKey).is_some() {
            refusal(
                STATIC,
                "A windowed list row needs its live web projection",
                "Remove virtualized=true to render this as an ordinary list",
            )
        } else {
            unsupported("A node lacks its plan site")
        }
    })?;
    if node.is_root {
        page.open_root(plan, site, &node, *live, runner, census)?;
    }
    if !*live
        && !*split
        && node.props.str(PropId::NavigationKey).is_some()
        && runner.inactive(node.id)
    {
        return Ok(None);
    }
    let authored = plan.node(site);
    if top.is_some()
        && node.props.str(PropId::NavigationKey) != *top
        && split::visit_page(plan, &authored)
    {
        return Ok(None);
    }
    let at = site.0 as usize;
    if !*live && (node.props.contains(PropId::Popover) || styles::dialog(plan, at)) {
        page.note_popover(plan, at);
    }
    if census.native {
        for key in crate::census::sites(site, &authored) {
            if !census.drops(&key) {
                census.record(key, "markup");
            }
        }
    }
    let occurrences = || runner.view_occurrences(node.id);
    let suffix = if plan.facts.variable_address || plan.facts.scroll_keys.contains(&node.id) {
        escape(&crate::component_factories::qualified_path(
            plan,
            occurrences(),
        ))
    } else if *resource_keys {
        escape(&crate::resource::row_suffix(
            plan,
            String::new(),
            occurrences(),
        ))
    } else {
        // The documents of a development app with routes and keyed content all remove the script
        // before they count rows, so the scripts stay equal and can share one file.
        let alike = plan.facts.development && plan.router.is_some();
        let any = || !plan.component_uses.is_empty() || plan.regions.iter().any(|r| r.kind == Each);
        page.stamp_keys |= *live && (alike && any() || occurrences().next().is_some());
        String::new()
    };
    let live_key = |prefix: char| {
        live.then(|| {
            let mut key = format!(" data-k=\"{prefix}{}{suffix}\"", site.0);
            key.push_if(
                prefix == 'n' && plan.marked_scroller(site.0 as usize),
                " data-exact-scroll",
            );
            key
        })
        .unwrap_or_default()
    };
    // The outlet adopts visits as direct children. A window rail would be
    // adopted as the first visit and leave its old row inside the new one.
    let cold_mount = *live
        && node.node_type == NodeType::List
        && node.props.bool(PropId::Virtualized) == Some(true)
        && !crate::list_window::visit_list(plan, site);
    let window = (cold_mount || census.native && node.node_type == NodeType::List)
        .then(|| crate::list_window::shown(plan, runner, node.id))
        .flatten()
        .filter(|w| *live || w.complete(runner.collection(node.id)));
    // A scalar script never patches the list, so an empty one is published whole.
    let empty = census.split_regions
        && runner
            .collection(node.id)
            .is_some_and(|list| list.count == 0);
    if cold_mount && window.is_none() && !empty && !(*split && split::pane(plan, site.0 as usize)) {
        if census.split_regions {
            page.region_site(site, &suffix);
        }
        page.keyed += usize::from(*live);
        page.html.push_str(&format!("<div{}></div>", live_key('n')));
        return Ok(None);
    }
    let range = ranges
        .as_mut()
        .map(|(ranges, app)| ranges.range(site.0 as usize, app))
        .transpose()
        .map_err(unsupported)?;
    let at = |mut d: Diagnostic| {
        d.range.clone_from(&range);
        d
    };
    let needs = |e| at(unsupported(format!("Node {} needs {e}", site.0)));
    if node.node_type == NodeType::Head {
        for (id, value) in node.props.iter() {
            crate::head::validate(id, value.as_str()).map_err(|why| at(unsupported(why)))?;
            if id == PropId::HeadImage {
                let source = value.as_str().unwrap_or_default();
                if let Some(refusal) = crate::head::unaddressed(plan, census, source) {
                    census.record_refusal(format!("node:{}", site.0), at(refusal));
                }
                if let Some(path) = crate::assets::image_paths::request(plan, value.as_str()) {
                    census.image_requests.insert((path, site.0 as usize));
                }
            }
        }
        if !*live {
            for id in authored.bindings.iter() {
                if !page.active.bound(site, plan.binding(id).id) {
                    census.record(crate::census::binding_key(site, id), "markup");
                }
            }
        }
        return Ok(None);
    }
    let drawing = plan.facts.drawings.admits(plan, &authored);
    let world = plan.facts.worlds.admits(plan, &authored);
    let native_view = plan.facts.modules.view_tag(plan, &authored);
    let kind = if drawing || world || native_view.is_some() {
        NodeType::View
    } else {
        node.node_type
    };
    let jumps = crate::media::jumps(plan, &authored);
    let (tag, namespace) = if jumps {
        (nodes::CUTS, nodes::HTML)
    } else if crate::preview::managed(plan, &authored) {
        ("exact-preview", nodes::HTML)
    } else if kind == NodeType::Pressable && props::has_prop(plan, site.0 as usize, PropId::Href) {
        // A refused href can become valid on the next turn without replacing the node.
        ("a", nodes::HTML)
    } else if kind == NodeType::Image
        && node
            .props
            .str(PropId::ImageSource)
            .is_some_and(|source| plan.facts.templates.contains_key(source))
    {
        ("svg", nodes::SVG)
    } else if let Some(custom_tag) = native_view {
        (custom_tag, nodes::HTML)
    } else if let Some(why) = nodes::undrawn(plan, &authored) {
        return Err(needs(why).into());
    } else {
        nodes::element(kind, node.props).map_err(needs)?
    };
    let tag = match node.is_inline_run() {
        true => nodes::inline_run(tag, props::has_prop(plan, site.0 as usize, PropId::Href)),
        false => tag,
    };
    let row = row_markup
        .map(|bake| {
            bake.content(
                site.0 as usize,
                node.props.str(PropId::Text).unwrap_or_default(),
            )
        })
        .transpose()
        .map_err(unsupported)?
        .flatten();
    let constant = if row.is_none() {
        crate::static_pages::project_node_markup(
            plan,
            site.0 as usize,
            node.props.str(PropId::Text).unwrap_or_default(),
            node.props.str(PropId::AtomFaces),
            *live,
            *row_markup,
        )?
    } else {
        None
    };
    // A covered page can itself be the text or the field.
    let live_markdown_before = page.shows_live_markdown;
    let mut saved_live_markdown =
        (tag == "dialog" || node.props.contains(PropId::Popover)).then_some(live_markdown_before);
    page.shows_live_markdown |= crate::live_replies::opens(plan, site.0 as usize, tag, node.props);
    let heading = heading_tag(node.props).map_err(|e| at(unsupported(e)))?;
    let tag = heading.as_deref().unwrap_or(tag);
    if tag == "button" && node.props.bool(PropId::Destructive) == Some(true) {
        page.destructive_ink.include(plan, site.0 as usize);
    }
    let pressable = node.node_type == NodeType::Pressable && tag == "button";
    interactive &= node.props.bool(PropId::Inert) != Some(true);
    let enabled = interactive
        && node.props.bool(PropId::Disabled) != Some(true)
        && !(page.disabled_fieldset && matches!(tag, "input" | "textarea" | "select" | "button"));
    page.media
        .hear(plan, (site.0 as usize, &authored), Some(node.props), census);
    page.cold.module_controls.include(tag.as_bytes());
    if enabled && *live {
        page.cold.module_controls.observe(plan, &authored);
    }
    let early = early_controls(
        plan,
        page,
        census,
        (site.0 as usize, &authored),
        tag,
        node.props.str(PropId::Type),
        Some((enabled, *live)),
    );
    let reset = optional(pressable, || props::pressable_reset(plan, site.0 as usize));
    let default_css =
        nodes::default_css(node.node_type, tag, node.style.mask.has(StyleId::OverflowY));
    let img_auto = crate::img_dims::auto_css(plan, site.0 as usize, tag);
    let fixed = crate::css_sheet::fixed_context(plan, site);
    let inherits = nodes::inherits_ink(plan, site.0 as usize, &authored, tag);
    let ink = crate::control_emission::pick(inherits, "color:inherit;");
    let prefix = format!("{fixed}{reset}{default_css}{ink}{img_auto}");
    let (excluded, hoist) = if census.development {
        (std::collections::BTreeSet::new(), Hoist::None)
    } else {
        crate::css_sheet::class_split(plan, site.0 as usize, tag, &census.pointer)
    };
    // A static route has no activation that could remount a row in a different document.
    let share = (census.native && census.css_sheet.enabled)
        || crate::css_sheet::can_share_class(plan, site, census);
    let split_prefix = share && hoist == Hoist::Prefix;
    let share_mode = *live
        && share
        && hoist != Hoist::None
        && !excluded.is_empty()
        && crate::mode::retained(plan)
        && crate::mode::folded(plan, site).is_none();
    let label = live
        .then(|| crate::resource::range_rows::plain_label(plan, site, tag))
        .flatten();
    let (body_css, dyn_css) = styles(
        &node,
        label.is_some_and(|l| l.native_display),
        site.0,
        plan,
        census,
        (census.literal_window.is_some() || share_mode || crate::dial::enabled(plan))
            .then_some(runner),
        if split_prefix { Some(&excluded) } else { None },
    );
    let [body_css, dyn_css] = [body_css, dyn_css].map(|css| {
        crate::svg_refs::published(plan, site.0 as usize, css, |targets, name| {
            ids.views.row_copy(plan, runner, node.id, targets, name)
        })
    });
    let (css, prefix_split) = if census.development {
        (format!("{prefix}{body_css}"), None)
    } else if split_prefix {
        let static_css = crate::css_sheet::normalize_css(&prefix, &body_css, &excluded);
        if !static_css.is_empty() {
            (String::new(), Some((static_css, dyn_css)))
        } else {
            (dyn_css, None)
        }
    } else {
        (
            crate::css_sheet::normalize_css(&prefix, &body_css, &excluded),
            None,
        )
    };
    page.autofocus |= node.props.bool(PropId::Autofocus) == Some(true);
    for id in node.style.mask.iter() {
        page.sides |= styles::row_sides(node.style, id, node.style.written.has(id));
    }
    page.sides.pair |= crate::live_replies::pairs_face_colors(plan, site.0 as usize);
    if *live && !page.sides.pair && crate::bindings::styles::has_live_shadow(plan, site) {
        census.mounted_shadows.insert(site.0 as usize);
    }
    let mut custom = String::new();
    let mut row_id = String::new();
    if *live && census.split_regions {
        page.region_site(site, &suffix);
    }
    let mut attrs = live_key('n') + if pressable { " type=\"button\"" } else { "" };
    attrs.push_if(
        crate::text_fit::wraps(plan, site.0 as usize, &plan.node(site)),
        &props::html_attribute(crate::text_fit::ATTRIBUTE, ""),
    );
    if let Some(axis) = crate::view_that_fits::axis(plan, &plan.node(site)) {
        attrs.push_str(&props::html_attribute(
            crate::view_that_fits::ATTRIBUTE,
            axis,
        ));
    }
    let part = grouped::part(plan, site.0 as usize);
    let part = part.html(plan, runner, node, site.0 as usize, &mut attrs);
    if styles::svg_region(node.node_type) {
        for id in node
            .style
            .mask
            .iter()
            .filter(|&id| styles::region_length(id))
        {
            let value = styles::region_value(tag, node.style, id, plan).map_err(needs)?;
            attrs.push_str(&format!(" {}=\"{}\"", styles::css_name(id), escape(&value)));
        }
    }
    if *live && crate::mode::has_pin(plan, site) && crate::mode::folded(plan, site).is_none() {
        let tuple = crate::mode::words(plan, runner.view_tuple_at(node.id)).join(" ");
        attrs.push_str(&format!(" data-exact-mode=\"{}\"", escape(&tuple)));
    }
    if tag == "dialog" && styles::alert_inherits_scheme(plan, site.0 as usize) == Some(true) {
        attrs.push_str(" data-exact-inherit");
    }
    let role = node.props.str(PropId::AccessibilityRole);
    nodes::input_attributes(plan, site, tag, role, |name, value| {
        attrs.push_str(&format!(r#" {name}="{value}""#));
    });
    if let Some(number) = census.control_number(site.0 as usize) {
        page.control_sites.insert(number);
        attrs.push_str(&format!(" data-exact-control-{number}"));
    }
    let exit = &node.style.rare.exit_animation;
    if let Some(exit) = plan.facts.motion.closing_exit(site.0 as usize, exit) {
        attrs.push_str(&format!(" data-exact-exit=\"{exit}\""));
    }
    if node.style.mask.has(StyleId::AnimationStartTime) {
        let name = crate::animation_start::ATTRIBUTE;
        // The style holds a single-precision number. The page writes the exact one.
        let start = crate::mode::style(plan, &authored, StyleId::AnimationStartTime)
            .and_then(|b| runner.view_value(node.id, b.expr)?.as_number())
            .unwrap_or(f64::from(node.style.animation_start_time));
        attrs.push_str(&format!(" {name}=\"{start}\""));
    }
    if plan.facts.motion.scopes_drags(plan, site) {
        attrs.push_str(" data-exact-scope");
    }
    let transitions = &node.style.rare.layout_transition;
    if let Some(mark) = plan.facts.motion.layout_mark(site.0 as usize, transitions) {
        attrs.push_str(&format!(" {}{mark}\"", crate::motion::LAYOUT_MARK));
    }
    if let Some((name, paint)) = census.pointer.marker(site.0) {
        page.sides |= paint.sides;
        page.media_styles = true;
        attrs.push_str(&format!(" {name}=\"{}\"", site.0));
    }
    if let Some(name) = plan.facts.tab_keys.marker(site.0) {
        attrs.push_str(&format!(" {name}=\"\""));
    }
    let mask = node.style.mask.union(node.style.written);
    if let Some(m) = census.layout_marker(plan, site, tag, heading.is_some(), pressable, mask) {
        attrs.push_str(&format!(" data-exact-layout=\"{m}\""));
    }
    if early.point {
        attrs.push_str(" data-exact-point");
    }
    if early.control_press {
        crate::control::admission::writer();
        attrs.push_str(" data-control-press");
    }
    if let Some(slot) = early.slot {
        attrs.push_str(&format!(" data-gesture-slot=\"{slot}\""));
    }
    if early.persisted {
        attrs.push_str(" data-exact-persist");
    }
    attrs.push_if(
        crate::control::readonly(plan, site.0 as usize, &authored),
        " readonly",
    );
    attrs.push_if(props::switches(plan, site.0 as usize), " switch");
    // Adoption by position keeps the published attributes on the upgraded field.
    attrs.push_if(
        plan.facts.replies.handle_sites.contains(&(site.0 as usize))
            && node.props.str(PropId::Atoms).is_none(),
        " data-exact-editor",
    );
    let stepped_range = props::stepped_range(plan, site.0 as usize);
    if stepped_range {
        attrs.push_str(&format!(
            " min=\"{}\"",
            exact_kernel_style::Range::of(node.props).min
        ));
    }
    if *split && namespace == nodes::HTML && crate::resource::navigation_shell(plan, site) {
        let top = split::cold_shell_top(plan, runner, &node, |site, key| {
            outlet.covers(plan, site, Some(key), census.pattern_cover)
        });
        attrs.push_str(&format!(r#" data-route-top="{top}""#));
        if !top {
            saved_live_markdown = Some(live_markdown_before);
            collect_links = false;
            if node.props.bool(PropId::Inert) != Some(true) {
                interactive = false;
                attrs.push_str(" inert");
            }
        }
    }
    // The empty panel of another tab would lie over the page.
    if top.is_some()
        && node.props.bool(PropId::Inert) != Some(true)
        && crate::resource::navigation_shell(plan, site)
        && !(node.child_nodes()).any(|page| page.props.str(PropId::NavigationKey) == *top)
    {
        attrs.push_str(" inert");
    }
    let implicit_role = match (node.node_type, tag) {
        (NodeType::Text, "a") => Some("link"),
        (NodeType::TextInput, _) => Some("textbox"),
        (NodeType::Pressable, _) => Some(if pressable { "button" } else { "link" }),
        (NodeType::Control, "progress") => Some("progressbar"),
        (NodeType::Control, "select") => Some(nodes::select_role(plan, site.0 as usize)),
        (NodeType::Control, _) => Some("button"),
        _ => None,
    };
    let inline_symbol = node.node_type == NodeType::Image && tag == "svg";
    let decorative =
        inline_symbol && props::artwork::symbol_control(plan, site).initial(runner, node);
    let mut symbol = None;
    let mut region_link = None;
    let mut img_src_at = None;
    let form = crate::active::events::form(plan, &authored);
    let mut form_attrs = (form && *split && !plan.route_splits.is_empty()).then(String::new);
    let visit = split
        .then(|| split::cold_visit_key(plan, runner, &node, site))
        .flatten();
    let implied = visit
        .as_ref()
        .filter(|_| node.props.str(PropId::NavigationKey).is_none())
        .map(|key| (PropId::NavigationKey, key));
    let mut opening = String::new();
    let mut video_attrs = String::new();
    for (id, value) in node.props.iter().chain(implied) {
        let key = format!("property {}:{}", site.0, id.name());
        census.want(key.clone());
        if census.drops(&key) {
            continue;
        }
        let mut attribute = || {
            // A canvas and a view print the same element.
            if id == PropId::InputMode && node.node_type == NodeType::View {
                return Err(needs(
                    "property inputMode is not supported on a view; put it on an input, textarea or canvas"
                        .into(),
                ));
            }
            props::attribute_at(plan, runner, node, id, value, (tag, namespace), ids).map_err(needs)
        };
        let result = (|| -> Result<(), Box<Diagnostic>> {
            match id {
                PropId::Dataset => {
                    let fields = crate::expr::dataset::attributes(Some(plan), value, &mut custom)
                        .map_err(needs)?;
                    if !custom.is_empty() {
                        census.local_insets |= styles::reads_local_inset(&custom);
                    }
                    attrs.push_str(&fields);
                }
                PropId::ImageSource if inline_symbol => {
                    let art = props::symbol(plan, value.as_str().unwrap_or_default())
                        .map_err(needs)?
                        .at_site(plan, site);
                    attrs.push_str(&art.attributes(plan, site.0 as usize, decorative, node));
                    art.note_retry(&mut page.file_symbol);
                    symbol = Some(art);
                }
                PropId::Min if stepped_range => {}
                PropId::NativeViewModuleName | PropId::NativeViewProps if native_view.is_some() => {
                }
                PropId::AccessibilityRole
                    if part.role.is_some()
                        || part.wrapper.is_some() && value.as_str() == Some("listitem") => {}
                PropId::AccessibilityRole
                    if implicit_role.is_some() && value.as_str() == implicit_role => {}
                PropId::Text
                    if matches!(
                        node.node_type,
                        NodeType::Text | NodeType::SvgText | NodeType::SvgTSpan
                    ) => {}
                PropId::NavigationKey if namespace == nodes::HTML => {
                    let key = value.as_str();
                    let id = visit.as_ref().and_then(|v| v.as_str());
                    let covered = match id {
                        Some(id) => !split::cold_top(plan, runner, id),
                        None => outlet.covers(plan, site, key, census.pattern_cover),
                    };
                    let list = (split_root.as_deref() == key)
                        .then(|| split::width(plan, site.0 as usize))
                        .flatten();
                    let pane = *split && (implied.is_some() || split::pane(plan, site.0 as usize));
                    let attrs = form_attrs.as_mut().unwrap_or(&mut attrs);
                    let modal = pane
                        .then(|| split::cold_modal(plan, &node, runner))
                        .flatten();
                    let shown = pane
                        && split::append_cold_split_attrs(
                            plan,
                            runner,
                            id.or(key),
                            census.embed.is_some(),
                            covered,
                            list,
                            &split::cold_collapsed(plan, runner, &node),
                            split::cold_empty(runner, &node),
                            modal,
                            list.is_some() && covered && split::cold_over(plan, &node, runner),
                            attrs,
                        );
                    split::append_cold_modal_attrs(plan, runner, site.0 as usize, &node, id, attrs);
                    if covered {
                        page.covered = true;
                        collect_links = false;
                        // Only the browser knows whether the list fits beside its detail.
                        saved_live_markdown = Some(live_markdown_before);
                        if !shown || modal.is_some() {
                            attrs.push_if(!*split, " data-route-pane");
                            if !*split
                                && (crate::page_scroll::modal_presenter(plan)
                                    || crate::list_window::presents_modal(plan))
                                && cold_presents_modal(
                                    plan,
                                    runner,
                                    &node,
                                    *outlet,
                                    census.pattern_cover,
                                )
                            {
                                attrs.push_str(" data-route-presenter");
                            }
                            if node.props.bool(PropId::Inert) != Some(true) {
                                interactive = false;
                                attrs.push_str(" inert");
                            }
                        }
                    } else if !*split && crate::output::marks_page(plan, &plan.node(site)) {
                        attrs.push_str(" data-route-pane=\"0\"");
                    }
                }
                PropId::NavigationKey => {}
                PropId::NavigationDetent if !split::owns_stops(plan, site.0 as usize) => {}
                PropId::NavigationSplit
                    if *split
                        && split::width(plan, site.0 as usize).is_some()
                        && !split::stack_root(&node, runner) =>
                {
                    return Err(at(unsupported(
                        "navigationSplit belongs on the stack's root visit pane",
                    ))
                    .into());
                }
                PropId::NavigationSplit
                    if *split && split::is_placeholder(plan, site.0 as usize) =>
                {
                    attrs.push_str(" data-route-split-empty=\"\"");
                    if node.props.bool(PropId::Inert) != Some(true)
                        && split::cold_modal(plan, &node, runner).is_some()
                    {
                        interactive = false;
                        attrs.push_str(" inert");
                    }
                }
                id if *split && split::owns_property(plan, site.0 as usize, id) => {}
                id if split::browser_default(id, || value.as_str()) => {}
                PropId::Fe => {}
                PropId::SemanticTag => {
                    if value.as_str() == Some("remote-surface") {
                        attrs.push_str(" data-exact-surface=\"remote\"");
                    } else if value.as_str() == Some("widget-surface") {
                        attrs.push_str(" data-exact-surface=\"widget\"");
                    }
                }
                PropId::NavigationBack => {
                    if let Some(name) = value.as_str().filter(|s| !s.is_empty()) {
                        // Only a route session reads the name.
                        if split::names_back(plan) && crate::routes::stateful(plan) {
                            attrs.push_str(&format!(" data-sheet-back=\"{}\"", escape(name)));
                        }
                    }
                }
                PropId::Href if namespace == nodes::HTML => {
                    if tag != "a" {
                        return Err(
                            at(unsupported("A link handler needs anchor projection")).into()
                        );
                    }
                    let raw = value.as_str().unwrap_or("");
                    let unreachable =
                        |why| at(unsupported(format!("Unreachable link {raw}: {why}")));
                    props::href_url(raw).map_err(unreachable)?;
                    let href = crate::routes::href(plan, raw).map_err(unreachable)?;
                    let target = href.split('#').next().unwrap();
                    let sibling = crate::routes::external(plan, raw);
                    if !sibling
                        && href.starts_with('/')
                        && !href.starts_with("//")
                        && (!runner.route_matches(target)
                            || (!*live
                                && !census.native
                                && !routes.iter().any(|(url, _)| url == target)))
                    {
                        return Err(at(unsupported(format!("Unreachable link {href}"))).into());
                    }
                    if census.defer_route_links && census.deferred_route_hrefs.contains(&site) {
                        page.deferred_href = true;
                    } else {
                        attrs.push_str(&format!(" href=\"{}\"", escape(&href)));
                    }
                    // Formatting a local link can make it look like a sibling.
                    attrs.push_if(
                        !sibling && crate::routes::external(plan, &href),
                        " data-exact-local=\"1\"",
                    );
                    if collect_links && !sibling {
                        region_link = Some(href);
                    }
                }
                PropId::ScrollTop | PropId::ScrollLeft
                    if !crate::page_scroll::scrolls(plan, site) =>
                {
                    page.bound_scroll = true;
                    let separate = !*live || census.split_regions || census.data_regions;
                    if separate || !census.development && page.viewport_reads.is_some() {
                        let axis = if id == PropId::ScrollTop {
                            "top"
                        } else {
                            "left"
                        };
                        let offset = value.as_float().expect("scroll offsets are numbers");
                        let target = if separate { &mut attrs } else { &mut opening };
                        target.push_str(&format!(" data-exact-{axis}=\"{offset}\""));
                    }
                }
                PropId::ScrollStart => attrs.push_if(
                    crate::scroll_start::opens_at_end(plan, site.0 as usize, &plan.node(site)),
                    &props::html_attribute(crate::scroll_start::ATTRIBUTE, ""),
                ),
                PropId::ScrollClipMargin => attrs.push_if(
                    crate::scroll_clip::margin(plan, &plan.node(site)).is_some(),
                    &props::html_attribute(crate::scroll_clip::ATTRIBUTE, &site.0.to_string()),
                ),
                PropId::Target if tag == "a" && namespace == nodes::HTML => {
                    let raw = value.as_str().unwrap_or("");
                    let win_mode = props::exact_link_window(raw);
                    let needs_noopener = win_mode.is_some() || raw.eq_ignore_ascii_case("_blank");
                    if let Some(mode) = win_mode {
                        attrs.push_str(&format!(" target=\"_blank\" data-route-window=\"{mode}\""));
                    } else {
                        attrs.push_str(&attribute()?);
                    }
                    attrs.push_if(
                        needs_noopener && node.props.str(PropId::Rel).is_none(),
                        " rel=\"noopener\"",
                    );
                }
                PropId::Rel if tag == "a" && namespace == nodes::HTML => {
                    let needs_noopener = node.props.str(PropId::Target).is_some_and(|t| {
                        t.eq_ignore_ascii_case("_blank") || props::exact_link_window(t).is_some()
                    });
                    if needs_noopener {
                        let merged = props::merge_noopener(value.as_str());
                        attrs.push_str(&format!(" rel=\"{}\"", escape(&merged)));
                    } else {
                        attrs.push_str(&attribute()?);
                    }
                }
                // The page's script starts a video that plays one part of its file, since the
                // browser would start it at the beginning of the file.
                PropId::Autoplay
                    if !jumps
                        && [PropId::StartTime, PropId::EndTime]
                            .iter()
                            .any(|id| node.props.contains(*id)) => {}
                PropId::Type if pressable => {}
                PropId::Type
                    if node.node_type == NodeType::Control
                        && matches!(tag, "progress" | "select") => {}
                PropId::Type if node.node_type == NodeType::Control && tag == "button" => {
                    attrs.push_str(" type=\"button\"")
                }
                PropId::AccessibilityRole | PropId::AccessibilityHeadingLevel
                    if heading.is_some() => {}
                PropId::FontShorthand if heading.is_some() => {}
                _ => {
                    let attr = attribute()?;
                    if jumps
                        && matches!(
                            id,
                            PropId::Src
                                | PropId::Poster
                                | PropId::Muted
                                | PropId::Preload
                                | PropId::Crossorigin
                                | PropId::Disableremoteplayback
                                | PropId::Playsinline
                        )
                    {
                        video_attrs.push_str(&attr);
                    }
                    if id == PropId::Inert && !attr.is_empty() {
                        collect_links = false;
                    }
                    if tag == "img" && id == PropId::ImageSource {
                        img_src_at = Some(attrs.len());
                    }
                    if matches!(
                        id,
                        PropId::ImageSource | PropId::Poster | PropId::ImagePlaceholder
                    ) {
                        if let Some(path) =
                            crate::assets::image_paths::request(plan, value.as_str())
                        {
                            census.image_requests.insert((path, site.0 as usize));
                        }
                    }
                    if id == PropId::TestId && label.is_some_and(|l| l.fixed) {
                        row_id = attr;
                    } else if tag == "img" && id == PropId::Loading {
                        if let Some(pos) = img_src_at {
                            attrs.insert_str(pos, &attr);
                            img_src_at = Some(pos + attr.len());
                        } else {
                            attrs.push_str(&attr);
                        }
                    } else {
                        attrs.push_str(&attr);
                    }
                }
            }
            Ok(())
        })();
        if let Err(d) = result {
            let owner = property_owner(runner, site, id);
            let prefix = format!("Node {} needs ", site.0);
            census.refuse(owner, d.message.strip_prefix(&prefix).unwrap_or(&d.message));
        }
        // Document identity and native anchor roles are supplied by the HTML element.
        for binding in authored.bindings.iter() {
            let b = plan.binding(binding);
            if b.kind == exact_plan::BindingKind::Prop
                && b.id == id as u16
                && !*live
                && !crate::active::reads_state(plan, b.expr)
            {
                census.record(crate::census::binding_key(site, binding), "markup");
            }
        }
        census.record(key, "markup");
    }
    let literal_press = census
        .literal_window
        .filter(|_| authored.handlers.len == 1)
        .map(|tuple| crate::window_mode::bare_script(plan, tuple, &page.root_mode));
    if literal_press.is_some() {
        census.record("handler 0".into(), "script");
    } else if !*live
        && !census.native
        && page.active.node(
            plan,
            site,
            tag,
            Some(node.props),
            crate::active::form(plan),
            census,
        )
    {
        attrs.push_str(&format!(" data-{}=\"{}\"", props::ACTIVE_SITE_WORD, site.0));
    }
    attrs.push_if(
        crate::css_sheet::anchor_scope(plan, site),
        " data-exact-anchor-row",
    );
    attrs.push_if(page.selected_options.remove(&node.id), " selected");
    attrs.push_if(
        window.is_some() && node.props.str(PropId::AccessibilityRole).is_none(),
        " role=\"list\"",
    );
    use crate::list_window::Widget;
    let mut default_aria = |id: PropId, value: usize| {
        if !props::has_prop(plan, site.0 as usize, id) {
            attrs.push_str(&format!(r#" {}="{value}""#, id.widget_aria().unwrap().name));
        }
    };
    if window.is_some_and(|w| w.widget == Some(Widget::Grid)) {
        if let Some(collection) = runner.collection(node.id) {
            default_aria(PropId::AccessibilityRowCount, collection.count);
        }
    }
    match position {
        Some((Widget::Set, position, total)) => {
            default_aria(PropId::AccessibilityPosInSet, position);
            default_aria(PropId::AccessibilitySetSize, total);
        }
        Some((Widget::Grid, position, _)) => default_aria(PropId::AccessibilityRowIndex, position),
        None => (),
    }
    let in_dialog = tag == "dialog";
    let hero_visible = interactive && !in_dialog;
    if let Some(role) = part.wrapper {
        let hidden =
            crate::control_emission::pick(grouped::excluded(node), r#" aria-hidden="true""#);
        page.html.push_str(&format!(
            r#"<div role="{role}" {}{hidden}{}>"#,
            grouped::WRAP,
            live_key('g')
        ));
    }
    let login = submit::cold(plan, site, census, occurrences, &mut attrs);
    page.cold.login |= !*live && login.is_some() && census.embed.is_none();
    if form {
        if early.submit {
            crate::control::admission::writer();
            attrs.push_str(" data-submit");
        }
        submit::open(&mut page.html, form_attrs, login.as_deref(), live_key('f'));
    }
    if census.development {
        page.elements
            .insert(path.clone(), range.expect("development ranges"));
    }
    if *live {
        let canvas = usize::from(world);
        page.keyed += 1 + usize::from(part.wrapper.is_some()) + usize::from(form) + canvas;
    }
    if let Some(paint) = census
        .uniform
        .as_ref()
        .filter(|paint| !*live || paint.routed())
    {
        let marked = paint.mark(plan, site.0 as usize, &mut attrs);
        page.uniform_paint |= marked;
        page.initial_uniform_owner |= marked && hero_visible;
    }
    page.html.push_str(&format!("<{tag}{attrs}"));
    if let Some((static_css, dyn_css)) = prefix_split {
        if dyn_css.is_empty() {
            page.html.push_str(&census.css_sheet.html_attr(&static_css));
        } else {
            page.html
                .push_str(&census.css_sheet.html_prefix_attr(&static_css));
            page.html
                .push_str(&styles::html_css(&dyn_css, styles::HtmlCss::Attribute));
            page.html.push('"');
        }
    } else if !css.is_empty() || !custom.is_empty() {
        if share && hoist == Hoist::Site {
            page.html.push_str(&census.css_sheet.html_attr(&css));
        } else {
            let css = styles::html_css(&css, styles::HtmlCss::Attribute);
            page.html
                .push_str(&format!(" style=\"{css}{}\"", escape(&custom)));
        }
    }
    // Group the attributes shared across rows before the item identifier.
    page.html.push_str(&row_id);
    let attributes_end = page.html.len();
    page.html.push('>');
    if jumps {
        // The browser can load the first element while the script waits to start the part.
        page.html.push_str(&format!(r#"<template shadowrootmode="open"><div><video{video_attrs} style="width:100%;height:100%;object-fit:inherit;object-position:inherit"></video></div></template>"#));
    }
    if let Some(href) = region_link.filter(|_| collect_links) {
        record_region_link(&mut page.region_links, &href);
    }
    if hero_visible {
        let fixed = !census.answered;
        let preloads = &mut page.hero_preloads;
        props::record_hero_preload(plan, site.0 as usize, tag, &node, fixed, preloads);
    }
    if world {
        page.html.push_str(&crate::world::cold_canvas_html(
            plan,
            &authored,
            site.0 as usize,
            *live,
        ));
    }
    if tag == "select" && !nodes::several(plan, site.0 as usize) {
        let chosen = runner.select_chosen(node.id).map(|choice| choice.view);
        page.selected_options.extend(chosen);
        if crate::option_lines::has(plan, site.0 as usize) {
            page.keyed += 2 * usize::from(*live);
            page.html
                .push_str(&crate::option_lines::button(site, &suffix));
        }
        page.keyed += usize::from(*live);
        page.html.push_str(&format!(
            "<option data-k=\"b{}{suffix}\" data-control-blank role=\"none\" hidden disabled{}></option>",
            site.0,
            if chosen.is_none() { " selected" } else { "" }
        ));
    }
    if let Some(art) = symbol {
        page.html.push_str(&art.content);
    }
    let void = nodes::is_void(tag);
    let mut close = crate::control_emission::optional(!void, || format!("</{tag}>"));
    // A textarea would display a script inside it. Place the box after its end tag,
    // before any enclosing form or list wrapper closes.
    let place_after = (!opening.is_empty()).then_some(close.len());
    page.keyed += usize::from(*live && login.is_some());
    close.push_if(login.is_some(), submit::BUTTON);
    close.push_if(form, "</form>");
    close.push_if(part.wrapper.is_some(), "</div>");
    if void || cold_mount && window.is_none() {
        page.html.push_str(&close);
        return Ok(None);
    }
    if place_after.is_some() {
        pending_offsets.push((attributes_end, Opening::Attributes(opening)));
    }
    if !cold_mount {
        if tag == "textarea" {
            crate::control::textarea_markup(&mut page.html, node.props.str(PropId::Value));
        } else if let Some(markup) = row.or(constant.as_ref()) {
            census.layout_defaults.markdown.include(markup);
            let links = collect_links.then_some((*plan, &mut page.region_links));
            // Content::data gives baked children keys local to their row.
            let suffix = if row.is_some() { "" } else { &suffix };
            let (html, elements) = markup.html(live.then_some((site.0 as usize, suffix)), links);
            page.keyed += if *live { elements } else { 0 };
            page.html.push_str(&html);
        } else if matches!(
            node.node_type,
            NodeType::Text | NodeType::SvgText | NodeType::SvgTSpan
        ) {
            let text = escape(node.props.str(PropId::Text).unwrap_or(""));
            if crate::option_lines::has(plan, site.0 as usize) {
                page.keyed += 2 * usize::from(*live);
                page.html
                    .push_str(&crate::option_lines::markup(site, &suffix, &text));
            } else {
                page.html.push_str(&text);
            }
        }
    }
    Ok(Some(OpenElement {
        close,
        place_after,
        collect_links,
        interactive,
        label: label.is_some(),
        saved_preloads: in_dialog.then(|| page.hero_preloads.len()),
        saved_live_markdown,
        literal_press,
        enabled,
        window,
    }))
}

/// Whether `node` is the immediate cold presenter of an active non-fullscreen modal sibling.
fn cold_presents_modal(
    plan: &Plan,
    runner: &DevStyleSnapshot,
    node: &SsrNode<'_>,
    outlet: ColdOutlet<'_>,
    pattern_cover: bool,
) -> bool {
    let Some(parent) = node.parent.and_then(|id| runner.view_node(id)) else {
        return false;
    };
    let Some(next) = parent
        .child_nodes()
        .skip_while(|child| child.id != node.id)
        .nth(1)
    else {
        return false;
    };
    let Some(site) = runner.view_site(next.id) else {
        return false;
    };
    split::owns_modal_presentation(plan, site.0 as usize)
        && matches!(
            next.props.str(PropId::NavigationPresentation),
            Some("modal" | "sheet")
        )
        && next.props.bool(PropId::Inert) != Some(true)
        && !outlet.covers(
            plan,
            site,
            next.props.str(PropId::NavigationKey),
            pattern_cover,
        )
}

// The published script also serves the settled document. An answer can mount any
// branch of the route before the browser starts reading the page.
pub(super) fn request_inputs(
    plan: &Plan,
    runner: &DevStyleSnapshot,
    page: &mut Page,
    census: &crate::census::Census,
) {
    // A client shell serves every address. A route document has one known route name.
    let mut route = plan.selection();
    if !plan.facts.route_options.client_shell {
        route.facts.route_arms = Some(crate::regions::selection(plan, runner)).into();
    }
    for (site, node) in plan.view_nodes() {
        if !crate::regions::included(&route, node.parent, node.arm) {
            continue;
        }
        page.media.hear(plan, (site, &node), None, census);
        page.cold.module_controls.observe(plan, &node);
        let field = matches!(
            NodeType::from_wire(node.node_type),
            Some(NodeType::TextInput | NodeType::Control)
        );
        if !field && !crate::active::events::handles(plan, &node, exact_plan::EventKind::Press) {
            continue;
        }
        if let Ok((tag, _)) = nodes::plan_element(plan, &node) {
            if !field && !matches!(tag.as_str(), "button" | "label") {
                continue;
            }
            let input_type = props::literal(plan, site, PropId::Type);
            page.cold.module_controls.include(tag.as_bytes());
            early_controls(
                plan,
                page,
                census,
                (site, &node),
                &tag,
                input_type.as_deref(),
                None,
            );
        }
    }
    page.cold_unread.sort_unstable();
    page.cold_unread.dedup();
}

// An answer can change a bound condition, but cannot open a permanently closed control.
fn answer_can_enable(plan: &Plan, site: usize, tag: &str) -> bool {
    let fixed = |site, id| {
        props::binding(plan, site, id).and_then(|b| crate::bindings::constant_value(plan, b.expr))
            == Some(exact_plan::Value::Bool(true))
    };
    if fixed(site, PropId::Disabled) || fixed(site, PropId::Inert) {
        return false;
    }
    let mut child = NodesId(site as u32);
    let mut modal = false;
    let field = matches!(tag, "input" | "textarea" | "select" | "button");
    for parent in crate::mode::ancestry(plan, crate::mode::parent(plan, &plan.node(child))) {
        let id = parent.0 as usize;
        if !modal && fixed(id, PropId::Inert) {
            return false;
        }
        let element = props::direct(plan, id, PropId::SemanticTag);
        modal |= element == Some("dialog");
        // A legend can be the fieldset's first legend in the answered document.
        if field
            && element == Some("fieldset")
            && fixed(id, PropId::Disabled)
            && props::direct(plan, child.0 as usize, PropId::SemanticTag) != Some("legend")
        {
            return false;
        }
        child = parent;
    }
    true
}

struct Early {
    point: bool,
    control_press: bool,
    submit: bool,
    slot: Option<u32>,
    persisted: bool,
}

fn early_controls(
    plan: &Plan,
    page: &mut Page,
    census: &crate::census::Census,
    (site, authored): (usize, &exact_plan::NodesRow),
    tag: &str,
    input_type: Option<&str>,
    mounted: Option<(bool, bool)>,
) -> Early {
    let kind = crate::control::row_kind(plan, site, authored);
    let (enabled, live) = mounted.unwrap_or((true, true));
    let handles = |event| plan.events(authored).any(|kind| kind == event);
    let reader = handles(exact_plan::EventKind::Input) || handles(exact_plan::EventKind::Change);
    let text_reader = kind == 2 && matches!(tag, "input" | "textarea") && reader;
    if plan.router.is_some()
        && enabled
        && kind == 1
        && !reader
        && nodes::bound_value(plan, authored)
    {
        page.cold.unread = true;
        page.cold_unread.push(site as u32);
    }
    page.cold.mounted_reader |= text_reader;
    page.cold.reader |= enabled && text_reader;
    page.cold.starts |= handles(exact_plan::EventKind::Compositionstart);
    if enabled && kind == 1 && reader {
        page.cold.choice_reader = true;
        page.cold.select_reader |= tag == "select";
        page.cold.checked_reader |= matches!(input_type, Some("checkbox" | "switch"));
        page.cold.calendar_reader |= matches!(input_type, Some("date" | "time" | "datetime-local"));
        page.cold.range_reader |= input_type == Some("range");
        let own_script = !census.split_regions && census.literal_window.is_none();
        if own_script && crate::control::admission::outside(plan) {
            let kept = crate::control::large_presses::picks(plan, authored, mounted.is_none());
            if let Some(picks) = kept {
                page.cold.picked.get_or_insert(picks).request |= picks.request;
            }
        }
    }
    if live
        && matches!(
            NodeType::from_wire(authored.node_type),
            Some(NodeType::TextInput | NodeType::Control)
        )
        && kind != 0
    {
        page.cold.mounted = true;
        page.cold.discrete |= kind == 1;
    }
    let persisted = live && text_reader && crate::web_persist::persisted_field(plan, census, site);
    page.cold.persisted_text |= persisted;

    let enabled = enabled && (mounted.is_some() || answer_can_enable(plan, site, tag));
    let control_press = plan.router.is_some() && kind == 1;
    let records_press =
        enabled && (tag == "button" || control_press) && handles(exact_plan::EventKind::Press);
    page.cold.press |= records_press;
    page.cold.control_press |= records_press && control_press;
    let labelled = tag == "label" && enabled && handles(exact_plan::EventKind::Press);
    let queued = (records_press || labelled)
        && !census.split_regions
        && census.literal_window.is_none()
        && crate::control::admission::outside(plan)
        && crate::control::large_presses::presses(plan)
            .kept
            .contains(&site);
    page.cold.pressed |= queued;
    page.cold.labelled |= queued && labelled;
    page.cold.focuses |= queued && crate::control::large_presses::presses(plan).focuses;
    let point = authored
        .handlers
        .iter()
        .any(|id| plan.reads_mouse_offsets(&plan.handler(id)));
    page.cold.press_point |= point && (records_press || queued);
    let slot = crate::control::gesture_values::slots(plan)
        .get(&site)
        .copied();
    page.cold.gesture_values |= slot.is_some() && (mounted.is_some() || enabled);
    let submit = enabled
        && crate::active::events::form(plan, authored)
        && !crate::control::admission::outside(plan);
    page.cold.submit |= submit;
    Early {
        point,
        control_press: records_press && control_press && !crate::control::admission::outside(plan),
        submit,
        slot,
        persisted,
    }
}
