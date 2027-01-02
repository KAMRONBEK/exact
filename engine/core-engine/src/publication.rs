use super::*;
use exact_core::scene_names::{HostRow, NodeNumbers};
use exact_core::style_ir::Display;
use exact_core_plan::Site;
use exact_scene::{Font, Item, Kind, Node, Tables, Text, TextColour, TextStyle};

#[cfg(exact_accent_roles)]
pub(crate) mod accents;
#[cfg(any(exact_engine_development, all(exact_native, exact_bottom_bar)))]
pub(crate) mod bottom_bar;
mod labels;
#[cfg(exact_translate_math)]
pub(crate) mod offsets;
mod project;
#[cfg(all(exact_native, exact_window_rotors))]
pub(crate) mod rotors;
#[cfg(all(exact_tier2_text, feature = "uniform"))]
mod run_boxes;
mod sites;
mod structure;
mod typeset;
mod update;
pub(crate) mod visibility;
pub(super) use sites::{binds_href, Sites};

impl<const SELECT: u32> Sites<SELECT> {
    fn row_with_site(
        &self,
        core: &exact_core_plan::paint::Reader<'_>,
        host: HostRow,
        (kind, site): (Kind, Site),
        sides: &mut exact_scene::Sides,
    ) -> Result<Item, String> {
        let kind = if site.node_type == NodeType::Control as u8 {
            Self::kind(&self.plan, site, Some(&host.row), self.hidden_text())
                .map_err(fault)?
                .0
        } else {
            kind
        };
        let finish = |node, children| Ok(Item { node, children });
        let (row, node) = (&host.row, host.node);
        #[cfg(all(exact_native, exact_scene_admission))]
        if kind == Kind::Head {
            if !host.children.is_empty() {
                return Err("a Head holds no children; move them out of the Head".into());
            }
            if let Some(title) = self.native.and_then(|rows| rows.title) {
                title(&row.properties, node, sides)?;
            }
            let head = Node::new(node, host.generation, kind as u32, 0, 0., 0., 0., 0.);
            return finish(head, host.children);
        }
        if SELECT & exact_core_plan::PROPERTY_WORDS != 0 && row.properties.role().is_none() {
            if let Some(tokens) = row
                .properties
                .owned(StringProperty::RoleTokens)
                .map_err(fault)?
            {
                return Err(format!(
                    "role `{tokens}` is not in scene/tables/scene.json; add it there"
                ));
            }
        }
        let [x, y, width, height] = core.host_frame(row);
        let generation = if const { SELECT & exact_core_plan::WINDOWS != 0 } {
            core.list_generation(row.id).unwrap_or(host.generation)
        } else {
            host.generation
        };
        let record = |flags| Node::new(node, generation, kind as u32, flags, x, y, width, height);
        if const { SELECT & exact_core_plan::HIDDEN_TEXT != 0 } && site.hidden {
            return finish(record(exact_scene::flag::AUTHOREDINERT), host.children);
        }
        #[cfg(exact_native)]
        let presentation = self
            .presentation
            .binary_search_by_key(&site.declaration, |(declaration, _)| *declaration)
            .map(|index| self.presentation[index].1)
            .unwrap_or_default();
        if self.projects_visibility() && visibility::hidden(&core.reader(), row.id) {
            #[cfg(exact_native)]
            if presentation.transitions != 0
                && exact_core_plan::visibility::keeps_transform(&self.plan, site.declaration)
            {
                let paint = core.paint(site.declaration, row, [width, height]);
                crate::native::transform(sides, node, row, paint.as_ref(), presentation);
            }
            let empty = visibility::empty_box(&host, &site, generation, [x, y, width, height]);
            return finish(empty, host.children);
        }
        if cfg!(exact_text_root) {
            let text = row.text.try_string().map_err(fault)?;
            #[cfg(exact_android_canvas)]
            helpers::fixed_label(&host, sides, text);
            #[cfg(not(exact_android_canvas))]
            insert(sides, Text::new(node), text);
            return finish(record(kind.flags()), host.children);
        }
        let extended = core.reader_extended(row.id);
        let carried = (SELECT & exact_core_plan::CARRIED != 0)
            .then(|| row.properties.carried())
            .flatten();
        let carried_ref = carried.as_deref();
        #[cfg(all(exact_native, exact_route_motion))]
        if let Some(data) = carried_ref.and_then(|set| carried::column_text(set, PropId::Dataset)) {
            let texts = data.with_str(exact_core_plan::page_motion::page_motion);
            if texts.iter().any(Option::is_some) {
                let [enter, exit] = crate::page_motion::resolve(&self.plan, node, texts)
                    .map(|part| part.unwrap_or_default().1);
                insert(
                    sides,
                    exact_scene::RouteMotion::new(node),
                    format!("{enter}\n{exit}"),
                );
            }
        }
        #[cfg(all(exact_native, exact_glass_unions))]
        if kind == Kind::Button {
            let name = carried_ref.and_then(|set| carried::column_text(set, PropId::GlassUnion));
            if let Some(name) = name.filter(|name| name.with_str(|n| !matches!(n, "" | "none"))) {
                insert(
                    sides,
                    exact_scene::GlassUnion::new(node),
                    name.try_string().map_err(fault)?,
                );
            }
        }
        #[cfg(all(exact_native, exact_list_rotors))]
        if let Some(name) = carried_ref.and_then(|set| carried::column_text(set, PropId::ListRotor))
        {
            let name = name.try_string().map_err(fault)?;
            #[cfg(exact_window_rotors)]
            // Escape a mounted name so a single leading newline always marks a window.
            let name = if name.starts_with('\n') && cfg!(target_os = "ios") {
                format!("\n{name}")
            } else if const { SELECT & exact_core_plan::WINDOWS != 0 } {
                let declaration = self.plan.node(exact_plan::NodesId(site.declaration));
                if exact_core_plan::node_bindings(&self.plan, &declaration)
                    .any(|b| exact_core_plan::window_rotor(&b))
                {
                    rotors::project(core, row.id, name)
                } else {
                    name
                }
            } else {
                name
            };
            insert(sides, exact_scene::ListRotor::new(node), name);
        }
        #[cfg(all(exact_native, exact_keyboard_context))]
        if kind == Kind::Field {
            if let Some(role) =
                carried_ref.and_then(|set| carried::column_text(set, PropId::KeyboardContext))
            {
                insert(
                    sides,
                    exact_scene::KeyboardContext::new(node),
                    role.try_string().map_err(fault)?,
                );
            }
        }
        #[cfg(all(exact_native, exact_suggestions))]
        {
            let text = |key| {
                carried_ref
                    .and_then(|set| carried::column_text(set, key))
                    .map(|s| s.try_string())
                    .transpose()
            };
            let value = if matches!(kind, Kind::Field | Kind::Date | Kind::Range) {
                text(PropId::List)
            } else {
                match row.properties.string(StringProperty::SemanticTag) {
                    Some(tag) if tag == "datalist" => row.properties.owned(StringProperty::Id),
                    Some(tag) if tag == "option" => text(PropId::Title),
                    _ => Ok(None),
                }
            }
            .map_err(fault)?;
            if let Some(value) = value {
                insert(sides, exact_scene::Suggestion::new(node), value);
            }
        }
        let carried_flag = |id: PropId| {
            use exact_core::scene_delta::columns::Value;
            matches!(
                carried_ref.and_then(|s| s.get(id as u16)),
                Some(Value::Bool(true))
            )
        };
        #[cfg(not(exact_tab_images))]
        let size = [width, height];
        // The tab bar draws a photo that has no box. Its corners are a share of the authored size.
        #[cfg(exact_tab_images)]
        let size = match row.properties.string(StringProperty::ImageSource) {
            Some(_) if [width, height] == [0.; 2] => {
                core.computed_style(row.id).map_or([0.; 2], |style| {
                    [style.width, style.height].map(|v| match v {
                        exact_core::style_ir::StyleValue::Length(units) => units as f32 / 64.,
                        exact_core::style_ir::StyleValue::Points(bits) => f32::from_bits(bits),
                        _ => 0.,
                    })
                })
            }
            _ => [width, height],
        };
        let mut paint = (SELECT & exact_core_plan::MOUNTED_STYLE != 0)
            .then(|| core.paint(site.declaration, row, size))
            .flatten();
        if let Some(paint) = &mut paint {
            self.round(core, row, paint);
        }
        #[cfg(exact_translate_math)]
        self.know_offset(row.id, paint.as_ref().and_then(|paint| paint.offset));
        #[cfg(exact_accent_roles)]
        let accented = self.accent(core, row, paint.as_mut());
        #[cfg(exact_accent_roles)]
        let row = accented.as_ref().map_or(row, accents::Accented::row);
        #[cfg(exact_host_appkit)]
        let (selection_ink, paired_text) = helpers::appkit_text_colours(row, kind);
        #[cfg(exact_host_appkit)]
        let row = paired_text.as_ref().unwrap_or(row);
        #[cfg(any(
            exact_text_line_ink,
            all(
                not(exact_core_product),
                not(any(target_os = "android", target_os = "ios", exact_no_scene_colours))
            )
        ))]
        if let Some(p) = paint.as_ref().filter(|p| p.text_stroke_width > 0.) {
            let [light, dark] = p.text_stroke_color.unwrap_or_else(|| {
                row.layout
                    .filter(|l| l.text.colour() && !l.text.role_ink())
                    .map_or([0x000000ff, 0xffffffff], |l| l.text.ink(l.color, l.dark))
            });
            side(
                sides,
                exact_scene::TextStroke::new(node, p.text_stroke_width, light, dark),
            );
        }
        #[cfg(exact_host_appkit)]
        let run = kind == Kind::Text
            && (selection_ink != 0 || paint.as_ref().is_some_and(|p| p.roles[0] != 0))
            && row
                .layout
                .and_then(|l| l.parent)
                .and_then(|id| self.site(core, id))
                .is_some_and(|(parent, _)| parent == Kind::Text);
        #[cfg(exact_host_appkit)]
        if let Some(paint) = paint.as_mut().filter(|p| p.roles[0] != 0) {
            if kind == Kind::Scroll
                || run
                || helpers::header_flags::<SELECT>(&self.plan, site, row) != 0
            {
                paint.background = crate::border::apple_pair(paint.roles[0]);
                paint.roles[0] = 0;
            }
        }
        #[cfg(exact_native)]
        {
            let linked = self.native.copied();
            if kind == Kind::Field {
                let mut site = site;
                site.placeholder_colour = paint.as_ref().and_then(|p| p.placeholder);
                let dynamic_type = carried_ref
                    .and_then(|s| crate::carried::column_text(s, PropId::Type))
                    .and_then(|t| t.try_string().ok());
                let control = dynamic_type.as_deref().or_else(|| site.control(&self.plan));
                let margins = extended.map(|e| e.field_margins()).unwrap_or_default();
                crate::native::field(sides, node, margins, site, control, row, linked, &self.plan)?;
                #[cfg(exact_inline_atoms)]
                self.atoms.publish_field(
                    &self.plan,
                    row,
                    node,
                    sides,
                    #[cfg(exact_atom_press)]
                    self.hears_atoms(site),
                );
            }
            if kind == Kind::Box && SELECT & exact_core_plan::STYLE_MASK != 0 {
                helpers::mount_view_reader(core, row.id, node, sides);
            }
            if let Some(tables) = linked {
                if let Some(viewport) = tables.viewport {
                    let root = self.roots.first() == Some(&row.id);
                    viewport(&row.properties, node, root, sides)?;
                }
                if let Some(effect) = tables.effect {
                    let disabled = carried_flag(PropId::DisabledStyled);
                    effect(
                        node,
                        paint.as_ref().and_then(|p| p.opacity),
                        extended.and_then(|e| e.interactive),
                        disabled,
                        sides,
                    );
                }
            }
            #[cfg(exact_bottom_bar)]
            if bottom_bar::takes_space(kind) {
                bottom_bar::reserve(&core.reader(), row, node, sides);
            }
            #[cfg(any(exact_host_appkit, not(exact_core_product)))]
            if kind == Kind::Scroll
                && carried_ref
                    .and_then(|set| carried::column_text(set, PropId::ScrollerStyle))
                    .is_some_and(|value| value.with_str(|s| s == "overlay"))
            {
                use exact_scene::{ScrollPolicy, Side};
                let (policy, _) = ScrollPolicy::of_mut(sides)
                    .entry(node.into())
                    .or_insert_with(|| {
                        (
                            ScrollPolicy {
                                node,
                                ..Default::default()
                            },
                            String::new(),
                        )
                    });
                policy.indicators |= 4;
            }
            let insets = extended.and_then(|e| e.content_insets());
            let ignores = extended.is_some_and(|e| e.ignores_bottom());
            if (ignores || insets.is_some())
                && row
                    .properties
                    .string(StringProperty::NavigationKey)
                    .is_some()
            {
                helpers::route_insets(node, sides, insets.unwrap_or_default(), ignores);
            } else if let Some([top, right, bottom, left]) = insets.filter(|e| *e != [0.; 4]) {
                side(
                    sides,
                    exact_scene::FieldInsets::new(node, top, right, bottom, left),
                );
            }
        }
        let computed_style = (SELECT & exact_core_plan::STYLE_MASK != 0)
            .then(|| core.computed_style(row.id))
            .flatten();
        #[cfg(exact_accent_roles)]
        let paired = accented.as_ref().zip(computed_style.as_ref());
        #[cfg(exact_accent_roles)]
        let paired = paired.and_then(|(accented, style)| accented.style(style));
        #[cfg(exact_accent_roles)]
        let computed_style = paired.as_ref().or(computed_style.as_deref());
        #[cfg(feature = "development")]
        self.admit_colours(node, site.declaration)?;
        if let Some(style) = computed_style.as_ref() {
            let symbol = cfg!(exact_canvas_images)
                && row
                    .properties
                    .string(StringProperty::ImageSource)
                    .is_some_and(|s| s.starts_with("symbol:"));
            let project = if SELECT & exact_core_plan::BORDERS != 0 {
                crate::border::paint::<true>
            } else {
                crate::border::paint::<false>
            };
            let text_like = crate::carried::draws_text(kind)
                || (cfg!(exact_native) && kind == Kind::Button)
                || typeset::decorates_inside(kind, style);
            #[cfg(exact_platform_paint)]
            helpers::platform_paint(&self.plan, sides, node, style, text_like, paint.as_ref());
            let border = extended.map_or_else(Default::default, |e| e.border);
            #[cfg(exact_accent_roles)]
            let border = accented.as_ref().map_or(border, |row| row.border(border));
            if let Some(p) = project(
                sides,
                node,
                border,
                style,
                paint.as_ref(),
                text_like,
                symbol,
                cfg!(exact_native) && kind == Kind::Button,
            )? {
                side(sides, p);
            }
        }
        #[cfg(any(exact_apple_world, test))]
        if kind == Kind::Canvas {
            side(sides, exact_scene::Site::new(node, site.declaration));
        }
        #[cfg(all(exact_native, any(target_os = "ios", test)))]
        if presentation.grouped_edges == 0
            && carried_ref.is_some_and(|set| {
                set.get(exact_schema::PropId::NavigationDetent as u16)
                    .is_some()
            })
            && row
                .properties
                .string(StringProperty::NavigationKey)
                .is_some()
        {
            side(sides, exact_scene::Site::new(node, site.declaration));
        }
        #[cfg(all(exact_native, any(exact_host_appkit, target_os = "ios")))]
        if presentation.grouped_edges != 0 {
            let mut record = exact_scene::Site::new(node, site.declaration);
            record.grouped_edges =
                helpers::grouped_edges(presentation.grouped_edges, computed_style.as_deref());
            side(sides, record);
        }
        #[cfg(exact_geometry_observers)]
        input::observations::project(&self.plan, site.declaration, core, row, node, sides);
        #[cfg(any(exact_native, exact_box_paint))]
        if let Some(paint) = &paint {
            let style = computed_style.as_deref();
            crate::box_paint::publish(sides, node, [width, height], row, style, paint);
        }
        #[cfg(exact_native)]
        crate::native::present::<SELECT>(
            core,
            sides,
            node,
            kind,
            site.declaration,
            row,
            computed_style.as_deref(),
            paint.as_ref(),
            presentation,
        )?;
        #[cfg(all(exact_native, feature = "uniform"))]
        self.spinner_ink(core, sides, node, kind, row);
        #[cfg(exact_native)]
        if let Some(owner) = paint.as_ref().and_then(|p| p.press_owner) {
            self.place_press(sides, node, core, row.id, owner);
        }
        #[cfg(exact_native)]
        crate::input::input_scroll::placement_row::<SELECT>(sides, node, kind, core, row.id);
        #[cfg(all(exact_native, exact_scene_admission))]
        crate::native::record_colour_scope(sides, node, paint.as_ref());
        #[cfg(exact_canvas_images)]
        let tinted = kind == Kind::Image && paint.as_ref().is_some_and(|p| p.tint.is_some());
        #[cfg(not(exact_canvas_images))]
        let tinted = false;
        #[cfg(exact_native)]
        let has_material = SELECT & exact_core_plan::CARRIED != 0
            && crate::carried::material_row_in(
                node,
                carried_ref,
                computed_style.as_deref(),
                paint.as_ref().and_then(|p| p.glass_tint),
            )
            .is_some_and(|mat| {
                let isolates = mat.material != 0;
                side(sides, mat);
                isolates
            });
        #[cfg(exact_native)]
        if kind == Kind::Select
            || cfg!(exact_host_appkit)
                && matches!(kind, Kind::Field | Kind::Switch | Kind::Checkbox)
        {
            #[cfg(any(not(exact_core_product), exact_search_tokens))]
            if kind == Kind::Select && row.properties.flag(PropId::Multiple as u16) == Some(true) {
                // The label row and the edit both use NUL to separate strings.
                let reader = core.reader();
                let order = reader.child_order(row.id);
                let mut seen = alloc::collections::BTreeSet::new();
                for option in (0..order.len()).filter_map(|i| reader.get(order.get(i)?)) {
                    let value = option
                        .properties
                        .owned(StringProperty::Value)
                        .map_err(fault)?;
                    if !value.is_some_and(|id| !id.contains('\0') && seen.insert(id)) {
                        return Err(
                            "Give each search option a distinct value without NUL characters"
                                .into(),
                        );
                    }
                }
            }
            if let Some(control_size) = computed_style
                .as_deref()
                .map(|s| s.button_configuration()[1])
                .filter(|&size| size != 0)
            {
                side(
                    sides,
                    exact_scene::ButtonFace {
                        node,
                        control_size,
                        ..Default::default()
                    },
                );
            }
        } else if kind == Kind::Button {
            let reader = core.reader();
            let order = reader.child_order(row.id);
            let mut seen_text = false;
            let mut symbol_after_text = None;
            let mut first_text_style = None;
            for i in 0..order.len() {
                let Some(cid) = order.get(i) else { continue };
                let Some((_, csite)) = self.site(core, cid) else {
                    continue;
                };
                let text = csite.node_type == NodeType::Text as u8;
                if !text && csite.node_type != NodeType::Image as u8 {
                    continue;
                }
                let cstyle = (SELECT & exact_core_plan::STYLE_MASK != 0)
                    .then(|| core.computed_style(cid))
                    .flatten();
                if cstyle
                    .as_deref()
                    .is_some_and(|s| s.display == Display::None)
                {
                    continue;
                }
                if !text {
                    symbol_after_text.get_or_insert(seen_text);
                } else if reader
                    .get(cid)
                    .is_some_and(|cn| cn.text.with_str(|t| !t.trim().is_empty()))
                {
                    first_text_style = first_text_style.or(cstyle);
                    seen_text = true;
                }
            }
            let padding = computed_style
                .as_deref()
                .map(|style| crate::carried::padding(style, core.layout_driver(), row.id));
            if let Some(mut face) = crate::carried::button_face_row(
                node,
                carried_ref,
                computed_style.as_deref(),
                padding.unwrap_or_default(),
                first_text_style.as_deref(),
                paint.as_ref(),
                symbol_after_text.unwrap_or(false),
            ) {
                // A runtime corner style can reach a host or caption that cannot use a circle.
                if face.corner_style == 7
                    && (seen_text
                        || symbol_after_text.is_none()
                        || !(self.uikit || cfg!(exact_host_appkit)))
                {
                    face.corner_style = 5;
                }
                side(sides, face);
            }
        }
        // A menu stacks the two texts of a row unless its author wrote a horizontal direction.
        // The image placement cannot say so: a block with a trailing symbol has one too.
        #[cfg(exact_native)]
        if self.has_dialogs()
            && (crate::native::UIKIT_BAR_MENUS || cfg!(exact_host_appkit))
            && matches!(kind, Kind::Button | Kind::Pressable)
            && computed_style.as_deref().is_some_and(helpers::written_row)
            && core.any_parent(row, |parent| {
                parent
                    .properties
                    .carried()
                    .is_some_and(|c| c.get(PropId::Popover as u16).is_some())
            })
        {
            let (face, _) = sides.button_faces.entry(u64::from(node)).or_default();
            face.node = node;
            face.flags |= 1 << 8;
        }
        #[cfg(not(exact_native))]
        let has_material = carried_ref
            .and_then(|c| crate::carried::column_text(c, PropId::BackgroundMaterial))
            .is_some_and(|s| s.with_str(|w| exact_schema::MATERIALS.contains(&w)));
        if !self.stacking {
            let button = kind == Kind::Button
                && site.node_type == NodeType::Control as u8
                && crate::carried::button_policy_in(carried_ref);
            if let Some((positioned, policy)) = row.paint_position_for(
                tinted || button || has_material || kind == Kind::Canvas,
                SELECT & exact_core_plan::PROPERTY_WORDS != 0,
            ) {
                let rank = i64::from(positioned || policy);
                let order = exact_scene::PaintOrder::new(node, rank, 0, policy.into());
                side(sides, order);
            }
        }
        // An authored direction sets the inline start of text, progress and a button's caption, and
        // the starting side of controls and the direction of radio navigation.
        let picker =
            helpers::PICKERS && matches!(kind, Kind::Date | Kind::Time | Kind::DateTimeLocal);
        let directed = picker
            || matches!(
                kind,
                Kind::Text
                    | Kind::Field
                    | Kind::Progress
                    | Kind::Button
                    | Kind::Switch
                    | Kind::Radio
                    | Kind::Range
                    | Kind::Stepper
                    | Kind::Select
            );
        // A symbol such as a chevron points along the line.
        #[cfg(any(exact_canvas_images, not(exact_core_no_std)))]
        let directed = directed || site.node_type == NodeType::Image as u8;
        let rtl = directed
            && row.layout.is_some_and(|l| {
                l.text.directed() && l.direction() == exact_core_plan::Direction::Rtl
            });
        #[cfg(all(exact_native, exact_list_selection))]
        let bound_list = kind == Kind::Scroll && self.bound_list(site.declaration);
        #[cfg(all(exact_native, target_os = "ios"))]
        let leading_edge =
            presentation.grouped_edges & !exact_core_plan::presentation::GROUPED_TITLE != 0;
        #[cfg(all(exact_native, target_os = "ios", exact_list_selection))]
        let leading_edge = leading_edge || bound_list;
        #[cfg(all(exact_native, exact_host_appkit))]
        let leading_edge = presentation.grouped_edges
            & (exact_core_plan::presentation::GROUPED_TITLE
                | exact_core_plan::presentation::SECTION_DISCLOSURE)
            != 0;
        #[cfg(all(exact_native, any(exact_host_appkit, target_os = "ios")))]
        let rtl = rtl
            || (leading_edge
                && row
                    .layout
                    .is_some_and(|l| l.direction() == exact_core_plan::Direction::Rtl));
        // A scroller whose content continues to the left starts at its right end.
        let rtl = rtl
            || kind == Kind::Scroll
                && computed_style.as_ref().is_some_and(|s| s.scrolls_left())
                && extended
                    .and_then(|e| e.scroll())
                    .is_some_and(|s| s.travel().0 > 0.);
        let indicators = match extended.map(|e| e.scrollbar_width()) {
            Some(1) => exact_scene::flag::SCROLLBARTHIN,
            Some(2) => exact_scene::flag::SCROLLBARHIDDEN,
            _ => 0,
        };
        let mut listeners = 0;
        let mut scroll_events = 0;
        if SELECT & exact_core_plan::SCROLL_ACTIONS != 0
            && kind == Kind::Scroll
            && site.declaration != exact_core_plan::lists::VIEW
        {
            let declaration = self.plan.node(exact_plan::NodesId(site.declaration));
            for id in declaration.handlers.iter() {
                match self.plan.handler(id).event {
                    exact_plan::EventKind::Scrolldragstart
                    | exact_plan::EventKind::Scrolldragend => scroll_events |= 1,
                    exact_plan::EventKind::Scroll => listeners |= exact_scene::flag::SCROLLCHANGES,
                    exact_plan::EventKind::Scrollsnapchange => {
                        scroll_events |= 2;
                        listeners |= exact_scene::flag::SCROLLCOMPLETION
                    }
                    exact_plan::EventKind::Scrollend => {
                        listeners |= exact_scene::flag::SCROLLCOMPLETION
                    }
                    #[cfg(any(not(exact_core_product), exact_swipe_toggles))]
                    exact_plan::EventKind::Toggle
                        if exact_core_plan::swipes::has_swipe(&self.plan, &declaration) =>
                    {
                        listeners |= exact_scene::flag::SCROLLCOMPLETION
                    }
                    _ => {}
                }
            }
        }
        // UIKit can lead a fast drag to prefetch rows. A visibility reader needs
        // the actual offset of the list and of any scroller that clips it.
        if SELECT & exact_core_plan::WINDOWS != 0
            && self.uikit
            && kind == Kind::Scroll
            && core.needs_actual_offset(row.id)
        {
            listeners |= exact_scene::flag::SCROLLCHANGES;
        }
        // Capture needs the displayed scroll offset even without a scroll action.
        #[cfg(all(
            exact_native,
            exact_pointer_capture,
            any(exact_pointer_events, exact_host_appkit)
        ))]
        if kind == Kind::Scroll && self.pointer == Some(crate::carried::PointerListeners::Capture) {
            listeners |= exact_scene::flag::SCROLLCHANGES;
        }
        // UIKit can publish a text button without linking the native side tables.
        let text_action = cfg!(exact_native)
            || (cfg!(target_os = "ios") && SELECT & exact_core_plan::PROPERTY_WORDS != 0);
        // Without native_flags a pressed layout box still needs a control on Apple hosts.
        let box_action = !cfg!(exact_native)
            && kind == Kind::Box
            && (cfg!(exact_host_appkit)
                || cfg!(target_os = "ios") && SELECT & exact_core_plan::CARRIED != 0);
        let mut activation = if (text_action && kind == Kind::Text || box_action) && site.press {
            exact_scene::flag::PRESSABLE | exact_scene::flag::FOCUSABLE
        } else {
            0
        };
        if cfg!(all(
            target_os = "ios",
            any(not(exact_core_product), exact_control_focus)
        )) && matches!(
            kind,
            Kind::Button | Kind::Pressable | Kind::Box | Kind::Text
        ) && site.press
        {
            // An empty button and an href without a press handler are also pressable.
            activation |= exact_scene::flag::FIELDINPUT;
        }
        let flags = kind.flags()
            | activation
            | listeners
            | indicators
            | helpers::header_flags::<SELECT>(&self.plan, site, row)
            | if rtl { exact_scene::flag::LAYOUTRTL } else { 0 }
            | helpers::editor_flags(kind, row);
        #[cfg(exact_native)]
        let flags =
            if presentation.target && row.layout.is_some_and(|layout| layout.pinned_bottom()) {
                flags | exact_scene::flag::HEIGHTDRAGPINNEDBOTTOM
            } else {
                flags
            };
        #[cfg(exact_native)]
        let (mut flags, preview) = crate::submit::native_flags(self, site, row, flags);
        // Android shares bit 6 between field values and image measurement.
        #[cfg(all(exact_native, exact_canvas_images))]
        if exact_core::style_ir::ANDROID_IMAGE_SIZES && kind == Kind::Image {
            use exact_core::layout_seam::LayoutOutput;
            let needs_size = |l: LayoutOutput| l.appearance & LayoutOutput::IMAGE_SIZE != 0;
            if row.layout.is_none_or(needs_size) {
                flags |= exact_scene::flag::FIELDLITERAL;
            }
        }
        #[cfg(exact_native)]
        crate::native::publish_drop(node, &row.properties, sides, preview);
        #[cfg(exact_native)]
        let implicit_role = match row.properties.owned(StringProperty::Href).map_err(fault)? {
            Some(href) if !href.is_empty() => {
                crate::native::publish_drag_offer(node, &row.properties, sides, &self.plan, site)?;
                self.publish_href(
                    core,
                    row.id,
                    sides,
                    node,
                    href,
                    carried_flag(PropId::Springload),
                )?;
                flags |= exact_scene::flag::PRESSABLE | exact_scene::flag::FOCUSABLE;
                Some(exact_scene::Role::Link as u32)
            }
            _ => crate::carried::separator_role(kind, row, core),
        };
        #[cfg(exact_native)]
        let unset_href = row.properties.string(StringProperty::Href).is_none()
            && (kind == Kind::Pressable
                || row.properties.role() == Some(exact_scene::Role::Link as u32))
            && binds_href(&self.plan, site.declaration);
        #[cfg(exact_native)]
        if unset_href && !site.press {
            flags &= !(exact_scene::flag::PRESSABLE | exact_scene::flag::FOCUSABLE);
        }
        #[cfg(exact_canvas_images)]
        let loading = if kind == Kind::Image {
            crate::carried::ImageLoading::read(carried_ref)
        } else {
            Default::default()
        };
        // Carried columns put focus and disabled flags on the node and accessibility state on its row.
        let (flags, columns) = match (carried_ref.is_some(), self.columns) {
            (true, Some(columns)) => {
                use exact_scene::flag as f;
                let mut flags =
                    (columns.flags)(&row.properties, flags, [f::FOCUSABLE, f::DISABLED]);
                let state = (columns.state)(&row.properties);
                if carried_flag(PropId::Inert)
                    || columns.visibility()
                        && state.authored.0 & exact_scene::state::DISPLAYNONE != 0
                {
                    flags |= f::AUTHOREDINERT;
                }
                if carried_flag(PropId::Autofocus) {
                    flags |= f::AUTOFOCUS;
                }
                #[cfg(exact_canvas_images)]
                if loading == crate::carried::ImageLoading::Lazy {
                    flags |= f::IMAGELAZY;
                }
                (flags, state)
            }
            _ => (flags, Default::default()),
        };
        let mut state = columns.authored;
        #[cfg(all(exact_native, exact_android_canvas, exact_key_routes))]
        let flags = {
            let own = carried_ref.and(self.columns).map_or(0, |columns| {
                use exact_scene::flag::{DISABLED, FOCUSABLE};
                (columns.flags)(&row.properties, 0, [FOCUSABLE, DISABLED])
            });
            crate::submit::key_flags(self, core, row, flags, own)
        };
        #[cfg(exact_native)]
        let flags = if flags & exact_scene::flag::EDITABLE != 0
            || cfg!(any(exact_mac_focus, exact_key_routes, exact_control_events))
                && flags & exact_scene::flag::FOCUSABLE != 0
        {
            crate::submit::focus_flags(self, core, row, site, flags)
        } else {
            flags
        };
        #[cfg(all(feature = "painted-range", not(any(exact_native, exact_core_no_std))))]
        if matches!(
            kind,
            Kind::Range | Kind::Checkbox | Kind::Switch | Kind::Radio
        ) {
            use crate::forms::FormState;
            match FormState::read(kind, &row.properties) {
                Some(FormState::Range {
                    value, min, max, ..
                }) => crate::carried::range_position(value, min, max, &mut state),
                Some(FormState::Toggle { checked, .. }) if checked => {
                    state.0 |= exact_scene::state::CHECKED;
                }
                _ => {}
            }
        }
        #[cfg(exact_native)]
        {
            #[cfg(any(not(exact_core_product), exact_control_label))]
            if SELECT & exact_core_plan::PROPERTY_WORDS != 0
                && kind == Kind::Box
                && row
                    .properties
                    .string(StringProperty::SemanticTag)
                    .is_some_and(|tag| tag == "label")
            {
                side(
                    sides,
                    exact_scene::FormControl::new(node, 0, 0., 0., 0., 0.),
                );
            }
            // A listener alone needs a form row even without carried properties.
            let cancel = cfg!(any(not(exact_core_product), exact_file_cancel))
                && kind == Kind::File
                && exact_core_plan::handles(
                    &self.plan,
                    &self.plan.node(exact_plan::NodesId(site.declaration)),
                    exact_plan::EventKind::Cancel,
                );
            let file_error = cfg!(any(not(exact_core_product), exact_file_error))
                && kind == Kind::File
                && exact_core_plan::handles(
                    &self.plan,
                    &self.plan.node(exact_plan::NodesId(site.declaration)),
                    exact_plan::EventKind::Error,
                );
            let toggle_press = site.press
                && (cfg!(any(not(exact_core_product), exact_switch_control))
                    && kind == Kind::Switch
                    || cfg!(any(not(exact_core_product), exact_checkbox_control))
                        && kind == Kind::Checkbox);
            if SELECT & exact_core_plan::CARRIED != 0 || cancel || file_error || toggle_press {
                if let Some(mut fc) =
                    crate::carried::form_control_row(node, kind, &row.properties, &mut state)
                {
                    fc.flags |= (u32::from(cancel) << 6)
                        | (u32::from(toggle_press) << 7)
                        | (u32::from(file_error) << 8);
                    #[cfg(any(not(exact_core_product), exact_file_photos))]
                    if kind == Kind::File
                        && exact_core_plan::photo_input(
                            &self.plan,
                            &self.plan.node(exact_plan::NodesId(site.declaration)),
                            !cfg!(exact_host_appkit),
                        )
                    {
                        fc.flags |= 1 << 10;
                    }
                    #[cfg(exact_slider_limits)]
                    if kind == Kind::Range {
                        if let Some((low, high)) = crate::carried::slider_limits(&row.properties) {
                            let [low, high] = [low, high].map(crate::carried::scene_number);
                            side(sides, exact_scene::SliderLimits::new(node, low, high));
                        }
                    }
                    side(sides, fc);
                }
            }
        }
        #[cfg(exact_native)]
        self.publish_refresh(sides, node, kind, site.declaration, &row.properties);
        #[cfg(all(exact_native, exact_list_selection, exact_list_primary))]
        let flags = if cfg!(exact_host_appkit)
            && bound_list
            && site.press
            && state.0 & exact_scene::state::SELECTED != 0
            && self.primary_list(site.declaration)
        {
            flags | exact_scene::flag::PRESSABLE
        } else {
            flags
        };
        #[cfg(all(exact_native, exact_list_selection))]
        if kind == Kind::Scroll && self.list_selection(site.declaration).is_some() {
            use exact_scene::state::{BOUNDLIST, SELECTED, SELECTIONMODE};
            // Menus need a selection. A list can receive Paste even when it has no rows.
            if site.paste {
                side(
                    sides,
                    exact_scene::FieldHints {
                        node,
                        editor_events: 4,
                        ..Default::default()
                    },
                );
            }
            let deletes = cfg!(exact_host_appkit)
                && state.0 & SELECTED != 0
                && self
                    .plan
                    .node(exact_plan::NodesId(site.declaration))
                    .handlers
                    .iter()
                    .any(|h| self.plan.handler(h).event == exact_plan::EventKind::Delete);
            state.0 |= if bound_list { BOUNDLIST } else { 0 };
            state.0 |= if deletes { SELECTIONMODE } else { 0 };
        } else if row
            .properties
            .flag(PropId::AccessibilitySelected as u16)
            .is_some()
            && self
                .row_list(core, row.id)
                .is_some_and(|id| self.list_selection(id).is_some())
        {
            state.0 |= exact_scene::state::SELECTIONMODE;
        }
        if row.layout.is_some_and(|l| l.display == Display::None) {
            state.0 |= exact_scene::state::DISPLAYNONE;
        }
        if kind == Kind::Progress && SELECT & exact_core_plan::PROPERTY_WORDS != 0 {
            state.0 &= !exact_scene::state::VALUED;
            state.1 = 0;
            if let Some(scaled) =
                crate::carried::progress_valued_state(&row.properties).map_err(fault)?
            {
                state.0 |= exact_scene::state::VALUED;
                state.1 = scaled;
            }
        }
        #[cfg(exact_native)]
        crate::native::press_feedback(sides, node, flags, paint.as_ref());
        #[cfg(any(
            exact_hover_look,
            not(any(target_os = "android", target_os = "ios", exact_no_scene_colours))
        ))]
        if let Some(looks) = self.hovers.as_ref().and_then(|looks| looks.hover.as_ref()) {
            if let Some(hover) = self.look_row(looks, core, row, site, node, paint.as_ref()) {
                side(sides, hover);
            }
        }
        #[cfg(exact_focus_look)]
        if let Some(looks) = self.hovers.as_ref().and_then(|looks| looks.focus.as_ref()) {
            if let Some(look) = self.look_row(looks, core, row, site, node, paint.as_ref()) {
                use exact_scene::motion::hover_flag::{HAS_BG, HAS_OPACITY, HAS_SCALE};
                let background = if look.roles & 255 == 0 { HAS_BG } else { 0 };
                let flags = look.flags & (HAS_OPACITY | HAS_SCALE | background);
                if look.up == 0 {
                    #[cfg_attr(not(target_os = "ios"), allow(unused_mut))]
                    let mut focus = exact_scene::FocusFeedback {
                        node,
                        flags,
                        opacity: look.opacity,
                        scale_x: look.scale_x,
                        scale_y: look.scale_y,
                        bg_light: look.bg_light,
                        bg_dark: look.bg_dark,
                        ..Default::default()
                    };
                    #[cfg(target_os = "ios")]
                    if let Some(line) = looks
                        .of(site.declaration, core, row)
                        .and_then(|l| l.outline)
                    {
                        [focus.outline_width, focus.outline_offset] = line.dimensions(core, row);
                        focus.outline = if focus.outline_width == 0. {
                            1
                        } else if let Some(colour) = line.colour {
                            [focus.outline_light, focus.outline_dark] =
                                hover::outline_ink(row, colour);
                            2
                        } else {
                            3
                        };
                    }
                    if flags != 0 || focus.outline != 0 {
                        side(sides, focus);
                    }
                }
            }
        }
        let item = record(flags);
        let clips = site.clips.now(computed_style.as_deref());
        if clips || flags & super::viewport::SCROLL_OWNERS != 0 {
            super::viewport::publish_overflow::<SELECT>(
                core,
                sides,
                &host,
                clips,
                !self.plan.keyframes.is_empty(),
                scroll_events,
                extended,
                &item,
                computed_style.as_deref(),
            )?;
        }
        let fields = crate::carried::display_fields(row, kind).map_err(fault)?;
        #[cfg(exact_inset_clip)]
        if matches!(kind, Kind::Text | Kind::Button | Kind::Pressable)
            && site.declaration != exact_core_plan::lists::VIEW
        {
            let declaration = self.plan.node(exact_plan::NodesId(site.declaration));
            if let Some(([t, r, b, l], percent)) =
                exact_core_plan::inset::clip(&self.plan, &declaration)
            {
                side(
                    sides,
                    exact_scene::InsetClip::new(node, t, r, b, l, percent),
                );
            }
        }
        #[cfg(exact_box_edges)]
        if kind == Kind::Box && carried_ref.is_some() {
            let extend = crate::carried::image_edges(row).map_err(fault)?;
            if extend != 0 {
                side(sides, exact_scene::BoxEdges::new(node, extend));
            }
        }
        // The Apple image companion supplies the image later. Its font belongs
        // to the core snapshot that the bar and the button both read.
        #[cfg(not(exact_canvas_images))]
        if SELECT & exact_core_plan::IMAGES != 0 && site.node_type == NodeType::Image as u8 {
            if let Some(layout) = row.layout.filter(|l| l.text.font()) {
                if row
                    .properties
                    .string(StringProperty::ImageSource)
                    .is_some_and(|s| s.starts_with("symbol:"))
                {
                    side(sides, Font::new(node, layout.text.size(layout.font_size)));
                }
            }
        }
        #[cfg(exact_canvas_images)]
        if kind == Kind::Image {
            let resolve = if self.portable_symbols {
                (|s| s) as fn(&str) -> &str
            } else {
                exact_schema::apple_symbol_name
            };
            if let Some(image) = row.image(resolve).map_err(fault)? {
                let tint = self.image_paint(
                    core,
                    row,
                    image.kind,
                    image.tint,
                    paint.as_ref().and_then(|p| p.tint),
                );
                if let Some(layout) = row.layout.filter(|_| image.kind == 2) {
                    // Android draws the symbol of a button with the size layout measured.
                    if cfg!(exact_android_canvas) || layout.text.font() {
                        side(sides, Font::new(node, layout.text.size(layout.font_size)));
                    }
                    let weight = layout.text.scene_weight(false);
                    if weight != 0 {
                        side(
                            sides,
                            TextStyle {
                                node,
                                weight: weight.into(),
                                own_weight: layout.text.own_weight().into(),
                                ..Default::default()
                            },
                        );
                    }
                }
                insert(
                    sides,
                    exact_scene::ImageSource::new(node, loading.kind(image.kind)),
                    image.source,
                );
                let fit = paint.as_ref().map_or(0, |p| p.object_fit);
                let (ink, tint) = match tint {
                    Some(exact_core_plan::paint::Tint::Role(id)) if image.kind == 2 => {
                        (u32::from(id), None)
                    }
                    Some(t) => (0, Some(crate::border::image_tint(sides, node, row, t)?)),
                    None => (0, None),
                };
                let extend = crate::carried::image_edges(row).map_err(fault)?;
                let symbol = paint
                    .as_ref()
                    .map(|p| p.symbol(image.kind))
                    .unwrap_or_default();
                if let Some(s) =
                    exact_scene::ImageStyle::for_image(node, fit, extend, tint, ink, symbol)
                {
                    side(sides, s);
                }
            }
        }
        #[cfg(exact_native)]
        if kind == Kind::WebView {
            if let Some(src) = carried_ref.and_then(|c| crate::carried::column_text(c, PropId::Src))
            {
                #[cfg_attr(not(exact_android_frames), expect(unused_mut))]
                #[cfg(not(exact_reader_fetch))]
                let mut text = src.try_string().map_err(fault)?;
                #[cfg(exact_reader_fetch)]
                let text =
                    crate::carried::reader_source(carried_ref.unwrap(), src).map_err(fault)?;
                // The name of a partition can change at run time. It follows the address, which
                // is one line beside a partition.
                #[cfg(exact_android_frames)]
                if let Some(name) =
                    carried_ref.and_then(|c| crate::carried::column_text(c, PropId::Partition))
                {
                    text.push('\n');
                    text += &name.try_string().map_err(fault)?;
                }
                insert(sides, exact_scene::WebViewSource::new(node), text);
            }
        }
        #[cfg(exact_native)]
        if kind == Kind::Video {
            let fit = paint.as_ref().map_or(0, |p| p.object_fit);
            crate::carried::publish_media(sides, node, &row.properties, fit).map_err(fault)?;
            #[cfg(all(exact_canvas_images, exact_video_poster))]
            crate::carried::publish_poster(sides, node, &row.properties, fit).map_err(fault)?;
        }
        #[cfg(exact_native)]
        if let Some(payload) = crate::carried::native_view_payload(self, core, kind, row) {
            insert(sides, exact_scene::NativeViewData::new(node), payload);
        }
        #[cfg(all(exact_native, exact_hatches))]
        if let Some(payload) =
            crate::carried::hatch_payload(kind, &row.properties, &self.plan, self.uikit)
        {
            insert(sides, exact_scene::Hatch::new(node), payload);
        }
        #[cfg(exact_vectors)]
        if matches!(kind, Kind::Svg | Kind::SvgPart) {
            crate::border::project_vector_paint(
                &self.plan,
                #[cfg(exact_drawing_limits)]
                |element, limit| self.report_outline_limit(node, &row.properties, element, limit),
                self.uikit,
                sides,
                node,
                kind,
                site,
                row,
                paint.as_ref(),
                core,
                |id| self.site(core, id).map(|(_, s)| s),
                |colour| {
                    #[cfg(exact_accent_roles)]
                    let colour = self.drawn_accent(core, row.id, colour);
                    colour
                },
            )?;
        }
        #[cfg(exact_native)]
        let fields = {
            let mut fields = fields;
            #[cfg(any(exact_slider_text, exact_dynamic_slider_text))]
            {
                // No native control holds the number of an own spinbutton for a screen reader.
                let own = (cfg!(exact_own_spinbutton)
                    || !cfg!(target_os = "android") && (self.uikit || cfg!(exact_host_appkit)))
                    && kind == Kind::Box
                    && fields.role == Some(exact_scene::Role::Spinbutton as u32);
                #[cfg(exact_dynamic_slider_text)]
                let carried_ref = carried_ref.filter(|_| self.slider_text);
                let written = |set, prop| {
                    carried::column_text(set, prop).filter(|text| !text.with_str(str::is_empty))
                };
                // TalkBack does not adjust a range past its ends, so one without both has none.
                #[cfg(exact_own_spinbutton)]
                if own
                    && carried_ref.is_some_and(|set| {
                        written(set, PropId::AccessibilityValueMin).is_none()
                            || written(set, PropId::AccessibilityValueMax).is_none()
                    })
                {
                    state.0 &= !exact_scene::state::VALUED;
                    state.1 = 0;
                }
                if let Some(text) = carried_ref
                    .filter(|_| own || matches!(kind, Kind::Range | Kind::Stepper))
                    .and_then(|set| {
                        let written = |prop| written(set, prop);
                        let text = written(PropId::AccessibilityValueText);
                        if own {
                            text.or_else(|| written(PropId::AccessibilityValueNow))
                        } else {
                            text
                        }
                    })
                {
                    fields.text = Some(text.try_string().map_err(fault)?);
                }
            }
            if unset_href && fields.role == Some(exact_scene::Role::Link as u32) {
                fields.role = (!site.press).then_some(exact_scene::Role::None as u32);
            }
            fields.role = fields.role.or(implicit_role);
            #[cfg(exact_access_sets)]
            if fields.role.is_none() {
                let tag = row.properties.string(StringProperty::SemanticTag);
                fields.role = tag
                    .and_then(|tag| tag.with_str(carried::table_role))
                    .map(|role| role as u32);
            }
            #[cfg(any(exact_host_appkit, exact_android_canvas))]
            if fields.text.is_none() && crate::submit::selects_runs(self, site) {
                fields.text = Some(String::new());
            }
            fields
        };
        // The image companion replaces the box after roles and hints have been published.
        let (default_role, decorative) = if cfg!(all(
            exact_advisory,
            not(any(exact_canvas_images, exact_host_appkit))
        )) && site.node_type == NodeType::Image as u8
        {
            (exact_scene::Role::Image, true)
        } else {
            (kind.role(), kind.decorative_when_unnamed())
        };
        let authored = fields.authored_role(
            default_role as u32,
            decorative,
            exact_scene::Role::None as u32,
        );
        let role = authored.unwrap_or(default_role as u32);
        #[cfg(exact_choice_keys)]
        if matches!(
            exact_scene::Role::of(role),
            Some(exact_scene::Role::Listbox | exact_scene::Role::Tree)
        ) {
            // LAYOUTRTL on a scroller describes overflow. Key direction belongs to the group.
            state.1 = u32::from(
                row.layout
                    .is_some_and(|l| l.direction() == exact_core_plan::Direction::Rtl),
            );
            // A scroll box can also have authored listitem children. Only a
            // window backed by a list index can seek beyond its mounted rows.
            if SELECT & exact_core_plan::WINDOWS != 0
                && kind == Kind::Scroll
                && core.list_total_count(row.id).is_some()
            {
                state.1 |= 2;
            }
            if role == exact_scene::Role::Listbox as u32
                && carried_ref
                    .and_then(|s| carried::column_text(s, PropId::AccessibilityOrientation))
                    .is_some_and(|s| s.with_str(|word| word == "horizontal"))
            {
                state.0 |= exact_scene::state::HORIZONTALGROUP;
            }
        }
        #[cfg(any(exact_mac_combobox, exact_choice_keys))]
        carried::publish_combo_reference(sides, node, kind, role, &row.properties)
            .map_err(fault)?;
        #[cfg(exact_mac_meter)]
        let mut fields = fields;
        #[cfg(exact_mac_meter)]
        if kind == Kind::Box && role == exact_scene::Role::Meter as u32 {
            if let Some([min, max, value]) = columns.range {
                side(sides, exact_scene::MeterRange::new(node, min, max, value));
            }
            fields.text = carried::meter_text(fields.text, carried_ref).map_err(fault)?;
        }
        // UIKit gives a plain text its access itself, unless the text has this row.
        #[cfg(all(exact_access_options, not(exact_host_appkit)))]
        let placed = carried_ref.is_some_and(carried::places_touch);
        #[cfg(not(all(exact_access_options, not(exact_host_appkit))))]
        let placed = false;
        // A closed menu has no measured frames from which to read a caption's axis.
        #[cfg(exact_native)]
        if self.has_dialogs()
            && (crate::native::UIKIT_BAR_MENUS || cfg!(exact_host_appkit))
            && kind == Kind::Box
            && row
                .layout
                .and_then(|l| l.parent)
                .and_then(|id| self.site(core, id))
                .is_some_and(|(kind, _)| matches!(kind, Kind::Button | Kind::Pressable))
            && core.any_parent(row, |parent| {
                parent
                    .properties
                    .carried()
                    .is_some_and(|c| c.get(PropId::Popover as u16).is_some())
            })
        {
            state.0 &= !exact_scene::state::VERTICAL;
            if computed_style
                .as_deref()
                .is_some_and(|s| s.is_flex_column())
            {
                state.0 |= exact_scene::state::VERTICAL;
            }
        }
        if authored.is_some() || state.0 != 0 || placed {
            #[cfg(exact_native)]
            if (cfg!(any(exact_host_appkit, exact_bar_groups)) || crate::native::UIKIT_BAR_MENUS)
                && role == exact_scene::Role::Group as u32
            {
                use exact_core::style_ir::{Display, FlexDirection};
                if computed_style.as_ref().is_some_and(|style| {
                    style.display.blockified() == Display::Flex
                        && style.flex_direction == FlexDirection::Row
                }) {
                    state.0 |= exact_scene::state::HORIZONTALGROUP;
                    if carried_ref
                        .and_then(|s| carried::column_text(s, PropId::ToolbarPlacement))
                        .is_some_and(|s| s.with_str(|word| word == "menu"))
                    {
                        state.0 |= exact_scene::state::COMPACTGROUP;
                    }
                }
            }
            if helpers::custom_segments::<SELECT>(role, row) {
                state.0 |= exact_scene::state::CUSTOMSEGMENTS;
            }
            side(
                sides,
                exact_scene::Authored::new(node, role, state.0, state.1),
            );
        }
        #[cfg(all(exact_native, any(exact_host_appkit, exact_pointer_events)))]
        if self.pointer.is_some() {
            // Only macOS shows an authored cursor.
            let cursor = paint.as_ref().filter(|_| cfg!(exact_host_appkit));
            let cursor = cursor.map(|p| p.cursor).unwrap_or_default();
            let pressable = flags & exact_scene::flag::PRESSABLE != 0;
            crate::carried::pointer_target(&self.plan, site, node, cursor, pressable, sides);
        }
        self.publish_labels(
            core,
            sides,
            &item,
            row,
            (kind, site),
            fields,
            carried_ref,
            extended,
            computed_style.as_deref(),
            #[cfg(any(exact_advisory, exact_native))]
            role,
            #[cfg(exact_native)]
            state.0,
            #[cfg(any(
                exact_text_language,
                not(any(target_os = "android", target_os = "ios", exact_no_scene_colours))
            ))]
            picker,
            #[cfg(exact_host_appkit)]
            (selection_ink, run),
        )?;
        finish(item, host.children)
    }
}

#[path = "publication_helpers.rs"]
pub(crate) mod helpers;
#[cfg(any(
    exact_hover_look,
    exact_focus_look,
    not(any(target_os = "android", target_os = "ios", exact_no_scene_colours))
))]
#[path = "publication/hover.rs"]
mod hover;
use helpers::fault;
#[cfg(test)]
pub(super) use helpers::Defects;
pub(super) use helpers::{
    insert, is_split_placeholder, navigates, side, Keyed, Projection, Staged, UNNAMED_CONTROL,
};
#[cfg(not(any(
    exact_core_no_std,
    target_os = "android",
    target_os = "ios",
    exact_no_scene_colours
)))]
pub use hover::HeldLooks;

#[cfg(test)]
#[path = "publication_tests.rs"]
mod tests;
