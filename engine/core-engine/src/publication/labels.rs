use super::*;

impl<const SELECT: u32> Sites<SELECT> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn publish_labels(
        &self,
        core: &exact_core_plan::paint::Reader<'_>,
        sides: &mut exact_scene::Sides,
        item: &Node,
        row: &TextNode,
        #[cfg_attr(not(any(exact_native, exact_typography)), allow(unused_variables))]
        (kind, site): (Kind, Site),
        fields: exact_core::scene_delta::DisplayFields,
        carried_ref: Option<&dyn exact_core::scene_delta::columns::Set>,
        extended: Option<exact_core::layout_seam::Extended>,
        computed_style: Option<&exact_core::style_ir::ComputedStyle>,
        #[cfg(any(exact_advisory, exact_native))] role: u32,
        #[cfg(exact_native)] state: u32,
        #[cfg(any(
            exact_text_language,
            not(any(target_os = "android", target_os = "ios", exact_no_scene_colours))
        ))]
        picker: bool,
        #[cfg(exact_host_appkit)] ink: (u8, bool),
    ) -> Result<(), String> {
        let node = item.node;
        #[cfg(any(
            exact_inline_atoms,
            exact_text_language,
            not(any(target_os = "android", target_os = "ios", exact_no_scene_colours))
        ))]
        let labelled = fields.label.is_some();
        if let Some(label) = fields.label {
            insert(sides, exact_scene::Label::new(node), label);
        }
        #[cfg(exact_access_sets)]
        if let Some(facts) = carried_ref.and_then(carried::WidgetFacts::read) {
            // -1 is a total that the author does not know.
            let total = |written: Option<i32>| written.unwrap_or(-2) as u32;
            let row = exact_scene::AccessSet {
                node,
                position: facts.position as u32,
                size: total(facts.size),
                rows: total(facts.rows),
                columns: total(facts.columns),
                row: facts.row as u32,
                column: facts.column as u32,
                multiselectable: facts.multiselectable.map_or(0, |on| 1 + u32::from(on)),
                ..Default::default()
            };
            insert(sides, row, facts.role_description.unwrap_or_default());
        }
        #[cfg(exact_shortcuts)]
        if let Some(keys) = carried::shortcut_prop(&row.properties) {
            insert(sides, exact_scene::Shortcut::new(node), keys);
        }
        #[cfg(any(exact_advisory, exact_native))]
        let advice = carried::advisory(kind, role, carried_ref).map_err(fault)?;
        #[cfg(exact_access_options)]
        let advice = carried::access_options(advice, carried_ref).map_err(fault)?;
        #[cfg(any(exact_advisory, exact_native))]
        if let Some(text) = advice {
            insert(sides, exact_scene::AdvisoryTitle::new(node), text);
        }
        #[cfg(all(
            any(exact_native, not(exact_core_no_std)),
            any(
                exact_scroll_zoom,
                exact_image_fade,
                not(any(target_os = "android", target_os = "ios", exact_no_scene_colours))
            )
        ))]
        if let Some(set) = carried_ref {
            carried::publish_optional(sides, node, kind, set, || {
                let declaration = self.plan.node(exact_plan::NodesId(site.declaration));
                declaration
                    .handlers
                    .iter()
                    .any(|id| self.plan.handler(id).event == exact_plan::EventKind::Zoomend)
            })
            .map_err(fault)?;
        }
        #[cfg(all(exact_native, exact_host_appkit))]
        if let Some(carried) = carried_ref {
            crate::carried::keyboard_hints(carried, node, role, sides).map_err(fault)?;
        }
        #[cfg(exact_native)]
        if let Some(carried) = carried_ref {
            let [menu_placement, key_shortcuts] =
                [PropId::MenuPlacement, PropId::AccessibilityKeyShortcuts].map(|id| {
                    crate::carried::column_text(carried, id)
                        .and_then(|s| s.try_string().ok())
                        .unwrap_or_default()
                });
            #[cfg(all(exact_list_selection, any(exact_host_appkit, target_os = "ios")))]
            let takes_keys = self
                .plan
                .nodes
                .get(site.declaration as usize)
                .is_some_and(|n| exact_core_plan::lists::takes_menu_keys(&self.plan, &n));
            #[cfg(not(all(exact_list_selection, any(exact_host_appkit, target_os = "ios"))))]
            let takes_keys = false;
            if !menu_placement.is_empty() || !key_shortcuts.is_empty() || takes_keys {
                let title = sides
                    .labels
                    .get(&u64::from(node))
                    .map(|(_, s)| s.as_str())
                    .filter(|s| !s.is_empty())
                    .or_else(|| fields.text.as_deref().filter(|s| !s.is_empty()))
                    .unwrap_or("");
                let disabled = (item.flags & exact_scene::flag::DISABLED) != 0;
                use exact_scene::state::{CHECKED, PRESSED, SELECTED};
                let checked = state & (CHECKED | PRESSED | SELECTED) != 0;
                let flags =
                    u32::from(disabled) | (u32::from(checked) << 1) | (u32::from(takes_keys) << 2);
                let spec = format!(
                    "{}:{menu_placement}{}:{key_shortcuts}{}:{title}",
                    menu_placement.len(),
                    key_shortcuts.len(),
                    title.len(),
                );
                insert(sides, exact_scene::MenuCommand::new(node, flags), spec);
                if !key_shortcuts.trim().is_empty() {
                    insert(sides, exact_scene::Shortcut::new(node), key_shortcuts);
                }
            }
        }
        if let Some((level, size, weight)) = fields.heading {
            side(sides, exact_scene::Heading::new(node, level, size, weight));
        }
        let is_markdown =
            !cfg!(exact_no_markdown) && kind == Kind::Text && carried::markdown_in(carried_ref);
        #[cfg(all(exact_native, exact_field_decorations))]
        let mut before_transform = None;
        let displayed = if let Some(mut text) = fields.text {
            let record = Text::new(node);
            #[cfg(exact_native)]
            let record = crate::submit::text_record(self, site, record);
            if kind == Kind::Text {
                let transform = computed_style.map_or(0, |s| s.text_transform());
                // The Markdown reader transforms the words it shows, never the source.
                if transform != 0 && !is_markdown {
                    let shown =
                        exact_core::style_ir::apply_text_transform(&text, transform).into_owned();
                    #[cfg(all(exact_native, exact_field_decorations))]
                    {
                        before_transform = Some((text, transform));
                    }
                    text = shown;
                }
                #[cfg(not(any(exact_core_no_std, exact_no_markdown)))]
                if is_markdown {
                    #[cfg(all(exact_native, exact_field_decorations))]
                    if transform != 0
                        && carried_ref
                            .and_then(|set| carried::column_text(set, PropId::Decorations))
                            .is_some()
                    {
                        before_transform = Some((carried::markdown_text(&text, 0), transform));
                    }
                    #[cfg(not(exact_inline_atoms))]
                    let pieces = carried::markdown_pieces(&text, transform);
                    #[cfg(exact_inline_atoms)]
                    let (pieces, pills) = self.atoms.read(
                        &self.plan,
                        &row.properties,
                        &text,
                        transform,
                        #[cfg(exact_atom_press)]
                        self.hears_atoms(site),
                    );
                    #[cfg(exact_inline_atoms)]
                    if let Some(name) = pills.spoken.clone().filter(|_| !labelled) {
                        insert(sides, exact_scene::Label::new(node), name);
                    }
                    #[cfg(exact_native)]
                    if record.selectable != 0 {
                        carried::publish_markdown_links(sides, node, &row.properties, &pieces);
                    }
                    #[cfg(exact_markdown_labels)]
                    let displayed = carried::markdown::publish(
                        pieces,
                        core,
                        row.id,
                        node,
                        sides,
                        #[cfg(exact_inline_atoms)]
                        pills,
                    )?;
                    #[cfg(not(exact_markdown_labels))]
                    let displayed = pieces.into_iter().map(|piece| piece.text).collect();
                    text = displayed;
                }
                #[cfg(any(
                    exact_typography,
                    not(any(
                        target_os = "android",
                        target_os = "ios",
                        exact_no_scene_colours,
                        exact_core_no_std
                    ))
                ))]
                if let Some(row) = extended {
                    let hyphens = crate::viewport::paragraph_hyphens(row.typography.hyphens);
                    text = hyphens.shown(text.into()).into_owned();
                }
            }
            Some((record, text))
        } else {
            None
        };
        #[cfg(all(exact_native, exact_field_decorations))]
        if matches!(kind, Kind::Field | Kind::Text) {
            crate::decorations::publish(
                &self.plan,
                sides,
                node,
                &row.properties,
                self.columns,
                displayed.as_ref().map_or("", |(_, text)| text),
                before_transform,
                kind == Kind::Field && (self.uikit || cfg!(exact_host_appkit)),
            )?;
        }
        if let Some((record, text)) = displayed {
            insert(sides, record, text);
        }
        #[cfg(exact_tier2_text)]
        if kind == Kind::Text {
            #[cfg_attr(not(feature = "uniform"), allow(unused_mut))]
            if let Some(mut wire) = core.glyph_lines(row.id) {
                #[cfg(feature = "uniform")]
                self.run_boxes(core, row.id, &mut wire)?;
                insert(sides, exact_scene::GlyphLines::new(node, 0), wire);
            }
        }
        self.typeset(
            core,
            sides,
            node,
            typeset::Typeset {
                kind,
                #[cfg(exact_typography)]
                site,
                row,
                carried_ref,
                extended,
                computed_style,
                typography: fields.typography,
                headed: fields.heading.is_some(),
                is_markdown,
                #[cfg(any(
                    exact_text_language,
                    not(any(target_os = "android", target_os = "ios", exact_no_scene_colours))
                ))]
                labelled,
                #[cfg(any(
                    exact_text_language,
                    not(any(target_os = "android", target_os = "ios", exact_no_scene_colours))
                ))]
                picker,
                #[cfg(exact_host_appkit)]
                ink,
            },
        )
    }
}
