//! What a source map answers about the declarations behind a refusal.
use super::*;

impl SourceMap {
    pub(crate) fn return_default_error(
        plan: &Plan,
        target: &str,
        map: Option<&Self>,
    ) -> Option<CompileError> {
        use exact_core_plan::{ancestor_nodes, native_tables, node_bindings, BindingKey};

        if matches!(target, "ios" | "macos") {
            return None;
        }
        let mut span = match map {
            Some(map) => map.sites.return_default?,
            None if native_tables::plan_uses_return_default(plan) => Span::default(),
            None => return None,
        };
        let message = if target == "web" {
            // Lowering already checked the shape and uniqueness. Only a dialog
            // owns the browser's modal focus and cancel handling.
            let (index, _) = plan.nodes.iter().enumerate().find(|(_, node)| {
                node_bindings(plan, node).any(|b| {
                    b.is_prop(PropId::ReturnPresses) && b.direct_text(plan) == Some("default")
                }) && !ancestor_nodes(plan, node.parent, node.arm)
                    .into_iter()
                    .any(|id| {
                        let parent = plan.node(id);
                        let has = |prop, value: &str| {
                            node_bindings(plan, &parent)
                                .any(|b| b.is_prop(prop) && b.direct_text(plan) == Some(value))
                        };
                        has(PropId::SemanticTag, "dialog")
                            && has(PropId::AccessibilityRole, "alertdialog")
                    })
            })?;
            if let Some((_, at)) =
                map.and_then(|m| m.named_binding_source(index, "-exact-return-presses"))
            {
                span = at;
            }
            r#"On the web, `-exact-return-presses="default"` needs a button in a `dialog role="alertdialog"`. Remove the attribute from a header or popover, or use a dialog for the alert."#.into()
        } else {
            format!(
                r#"`{target}` does not support `-exact-return-presses="default"`. Remove it or use an explicit confirmation control."#
            )
        };
        Some(
            contract_lower::LowerError {
                id: "lower-attr-value",
                span,
                message,
            }
            .into(),
        )
    }

    /// Reads in the actions that survived publication pruning.
    pub fn event_fields(&self) -> &contract_lower::EventFields {
        &self.sites.event_fields
    }

    /// What the source says about the files that links drag.
    pub fn drag_paths(&self) -> &[contract_lower::DragPath] {
        &self.sites.drag_paths
    }

    /// The `fn` bodies that the plan holds in place of calls.
    pub fn expansions(&self) -> &contract_lower::Expansions {
        &self.sites.expansions
    }

    /// What `target` leaves out of the `::backdrop` blocks that it accepts, with the place of each.
    pub fn backdrop_notes(&self, target: &str) -> Vec<(exact_diag::Range, &'static str)> {
        let notes = backdrops::notes(target, &self.sites.backdrops).into_iter();
        let place = |(span, message)| {
            let (file, _, _) = self.source_at(span)?;
            let mut ranges = self.site_ranges([(file, span)].into()).into_iter();
            Some((ranges.next()?, message))
        };
        notes.filter_map(place).collect()
    }

    pub(crate) fn check_host_support(
        &self,
        target: &str,
        plan: &Plan,
    ) -> Result<(), Vec<CompileError>> {
        self.check_host_declarations(target, plan, true)
    }

    /// Only a link that survives platform and component selection can open a window.
    pub(crate) fn check_host_declarations(
        &self,
        target: &str,
        plan: &Plan,
        selected: bool,
    ) -> Result<(), Vec<CompileError>> {
        let (full, map) = self.unpruned().map_or((plan, self), |(p, m)| (p, m));
        if let Some(error) = crate::module_targets::kept_mutation_refusal(plan, target, Some(self))
        {
            return Err(vec![error]);
        }
        let sites = &map.sites;
        let mut errors = image_refusals(full, target, Some(map));
        errors.extend(crate::dials::refusals(full, target, Some(map)));
        errors.extend(crate::module_targets::reminder_refusal(full, target));
        check_layout_and_press(full, target, Some(map), &mut errors);
        errors.extend(route_result_refusal(full, target, Some(sites)));
        errors.extend(middle_ellipsis_refusals(full, target, Some(map)));
        errors.extend(crate::share::refusals(full, target, Some(map)));
        errors.extend(crate::game_sends::refusals(full, target, Some(map)));
        errors.extend(crate::frames::refusals(full, target, Some(map)));
        errors.extend(crate::pictures::refusals(full, target, Some(map)));
        errors.extend(crate::surface_colors::refusals(full, target, Some(map)));
        if selected {
            errors.extend(crate::module_targets::visible_visits_refusal(
                plan,
                target,
                Some(self),
            ));
            check_tilts(plan, target, Some(self), &mut errors);
            check_window_placement(plan, target, Some(self), &mut errors);
            check_sidebar(plan, target, Some(self), &mut errors);
            check_templates(plan, target, Some(self), &mut errors);
        }
        check_node_features(full, target, Some(map), &mut errors);
        let refusal = |id, span, message| {
            CompileError::from(contract_lower::LowerError { id, message, span })
        };
        for (name, message) in crate::module_targets::option_refusals(full, target) {
            let span = crate::module_targets::import(map.parts().1, name).unwrap_or_default();
            errors.push(refusal("contract-module-target-unsupported", span, message));
        }
        errors.extend(Self::return_default_error(full, target, Some(map)));
        errors.extend(crate::module_targets::event_target_refusal(
            full,
            target,
            Some(map),
        ));
        if let Some(error) = sites
            .sheet_placement
            .and_then(|span| crate::module_targets::placement_refusal(target, span))
        {
            errors.push(error);
        }
        if let Some(error) = sites
            .inspector_width
            .and_then(|span| crate::module_targets::inspector_width_refusal(target, span))
        {
            errors.push(error);
        }
        if let Some(error) = sites
            .form_width
            .and_then(|span| crate::module_targets::form_width_refusal(target, span))
        {
            errors.push(error);
        }
        let split = sites.split_read;
        if let Some(span) = split.filter(|_| !crate::module_targets::can_read_split(target)) {
            errors.push(refusal(
                "route-split-target",
                span,
                Plan::SPLIT_REMEDY.into(),
            ));
        }
        let visit = sites.visit_visible.filter(|_| plan.visits_follow_split());
        if let Some(span) = visit.filter(|_| !crate::module_targets::can_read_split(target)) {
            errors.push(refusal(
                "route-split-target",
                span,
                Plan::VISIT_SPLIT_REMEDY.into(),
            ));
        }
        if let Some((name, span)) = &sites.pane_choice {
            let name = format!("`{name}`");
            errors.extend(crate::module_targets::pane_choice_refusal(
                target, &name, *span,
            ));
        }
        if let Some(span) = sites
            .list_selection
            .filter(|_| !crate::module_targets::can_select_rows(target))
        {
            errors.push(crate::module_targets::list_selection_refusal(target, span));
        }
        for only in crate::module_targets::APPLE_ONLY {
            errors.extend((only.site)(sites).and_then(|span| only.refusal(target, span)));
        }
        if let Some(span) = sites
            .dialog_bind
            .filter(|_| !crate::module_targets::can_bind_dialog(target))
        {
            errors.push(crate::module_targets::dialog_bind_refusal(target, span));
        }
        use exact_core_plan::SuggestionKind;
        for (site, kind) in [
            (sites.slider_marks, SuggestionKind::Range),
            (sites.field_suggestions, SuggestionKind::Text),
            (sites.date_suggestions, SuggestionKind::Date),
            (sites.picker_suggestions, SuggestionKind::Picker),
        ] {
            errors.extend(
                site.and_then(|span| {
                    crate::module_targets::suggestions_refusal(target, kind, span)
                }),
            );
        }
        if let Some(error) = sites
            .text_language
            .and_then(|span| crate::module_targets::text_language_refusal(target, span))
        {
            errors.push(error);
        }
        errors.extend(
            sites
                .bottom_bar
                .and_then(|span| crate::module_targets::bottom_bar_refusal(target, span)),
        );
        errors.extend(
            sites
                .scroller_style
                .and_then(|span| crate::module_targets::scroller_style_refusal(target, span)),
        );
        if let Some(error) = sites
            .scroll_clip_margin
            .and_then(|span| crate::module_targets::scroll_clip_margin_refusal(target, span))
        {
            errors.push(error);
        }
        errors.extend(crate::module_targets::drag_file_refusals(target, sites));
        errors.extend(
            sites
                .zoom_state
                .and_then(|span| crate::module_targets::zoom_state_refusal(target, span)),
        );
        if let Some(error) = sites
            .max_zoom
            .and_then(|span| crate::module_targets::max_zoom_refusal(target, span))
        {
            errors.push(error);
        }
        errors.extend(
            sites
                .image_fade
                .and_then(|span| crate::module_targets::image_fade_refusal(target, span)),
        );
        if let Some(error) = sites
            .list_action
            .and_then(|span| crate::module_targets::list_action_refusal(target, span))
        {
            errors.push(error);
        }
        errors.extend(
            sites
                .system_spacing
                .and_then(|span| system_spacing_error(target, span)),
        );
        let apple = matches!(target, "ios" | "macos");
        let reads = (apple || matches!(target, "windows" | "android"))
            .then(|| map.share_reads(full, target))
            .unwrap_or_default();
        // An Apple collection app has no file reader: its host's own refusal says so.
        let collection = apple && map.collection_source().is_some();
        if matches!(target, "ios" | "windows") && !sites.shown_files.is_empty() && !collection {
            // Quick Look uses the same grants but does not enable file sharing.
            let files = apple && !reads.is_empty() && map.shares_files_on(full, target);
            for (&call, (span, path)) in &sites.shown_files {
                if !skips_share(full, call, target, files)
                    && (reads.is_empty()
                        || path.as_ref().is_some_and(|p| {
                            !crate::grants::share_permitted(&reads, p)
                                || target == "windows" && !p.starts_with("app:/data/")
                        }))
                {
                    let roots = if target == "windows" {
                        "app:/data"
                    } else {
                        "app:/data, app:/cache or app:/tmp"
                    };
                    errors.push(refusal("command.showFile", *span, format!(
                        "`showFile` needs a file under {roots} and a matching grant in app.json, such as `fs.read app:/data`.")));
                }
            }
        }
        if !apple {
            for (&call, &span) in &sites.share_previews {
                if !skips_share(full, call, target, target == "web" || !reads.is_empty()) {
                    errors.push(refusal(
                        "share-preview-target",
                        span,
                        format!(
                            "`{target}` cannot show another picture in the share sheet. Remove \
                             `preview=`, or call this `share` only where the `platform` field of \
                             `exactPage()` is `\"ios\"` or `\"macos\"`."
                        ),
                    ));
                }
            }
        }
        if target == "web" {
            return self.resolve_refusals(errors);
        }
        if target == "windows" {
            for (&call, &span) in &sites.share_pictures {
                if !skips_share(full, call, target, !reads.is_empty()) {
                    errors.push(refusal(
                        "share-file-target",
                        span,
                        "`windows` cannot share a picture of an element yet. Share it only where \
                         the `canSharePictures` field of `exactPage()` is true, or share an app \
                         file or text."
                            .into(),
                    ));
                }
            }
        }
        if matches!(target, "ios" | "macos" | "android" | "windows") {
            let mut unavailable = BTreeSet::new();
            let mut denied = BTreeSet::new();
            for (&call, paths) in &sites.share_files {
                if skips_share(full, call, target, !reads.is_empty()) {
                    continue;
                }
                if collection {
                    unavailable.extend(paths.iter().map(|(span, _)| *span));
                } else {
                    for (span, path) in paths {
                        if !crate::grants::share_permitted(&reads, path)
                            || target == "windows" && !path.starts_with("app:/data/")
                        {
                            denied.insert(*span);
                        }
                    }
                }
            }
            for span in unavailable {
                errors.push(refusal(
                    "share-file-target",
                    span,
                    format!(
                        "`{target}` cannot share files yet in an app with a collection. Share them only where the `canShareFiles` \
                         field of `exactPage()` is true. It is false here, even with `fs.read`. \
                         Share text with `text=` or a picture with `files=[\"#id\"]`."
                    ),
                ));
            }
            let roots = match target {
                "windows" => "`app:/data`",
                _ => "`app:/data`, `app:/cache` or `app:/tmp`",
            };
            for span in denied {
                errors.push(refusal(
                    "share-file-target",
                    span,
                    format!(
                        "`{target}` needs an app file under {roots} \
                         with a matching `fs.read` grant in app.json. Add a line such as \
                         `fs.read app:/data` to `grants`, or share the contents with `text=`."
                    ),
                ));
            }
        }
        let handles = sites.block_handles;
        if let Some(span) = handles.filter(|_| !matches!(target, "ios" | "macos")) {
            errors.push(refusal(
                "lower-attr-tag",
                span,
                format!("`{target}` cannot draw Markdown block handles. Remove `-exact-block-handles` or target web, iOS or macOS."),
            ));
        }
        if let Some(span) = sites
            .pan_start
            .filter(|_| !matches!(target, "ios" | "macos" | "android"))
        {
            errors.push(refusal(
                "lower-attr-tag",
                span,
                format!("`{target}` cannot limit where a `pan` starts. Remove `-exact-pan-start`, or target web, iOS, macOS or Android."),
            ));
        }
        if let Some(span) = sites.pan_switch.filter(|_| target == "android") {
            errors.push(refusal(
                "lower-attr-tag",
                span,
                format!("`{target}` cannot turn a `pan` off with a condition. Name one action in `pan=`, and draw the content in a box without `pan` while the pan is off, or target web, iOS or macOS."),
            ));
        }
        if matches!(target, "ios" | "macos" | "android") {
            let undrawn = sites.undrawn_atoms;
            errors.extend(undrawn.map(|span| {
                refusal(
                    "lower-atom-field",
                    span,
                    format!("`{target}` draws inline atoms only with `atomFaces`. Add it, with `[]` for no faces, or remove `atoms` to show the source."),
                )
            }));
        } else if let Some(span) = sites.atoms {
            errors.push(refusal(
                "lower-atom-field", span,
                format!("`{target}` cannot draw inline atoms. Remove `atoms` and `atomFaces` to show the source, or target web, iOS, macOS or Android."),
            ));
        }
        if let Some((span, name, font)) = sites.decoration_font.as_ref().filter(|_| {
            !matches!(
                target,
                "web" | "ios" | "macos" | "android" | "linux" | "windows"
            )
        }) {
            errors.push(refusal(
                "lower-decoration-style",
                *span,
                format!("`{target}` cannot draw the `{font}` of `decoration {name}` in a field. Remove `decorations` to keep the plain field, or target web, iOS, macOS, Android, Linux or Windows."),
            ));
        }
        for (tag, uses) in &sites.svg_filters {
            let mut uses = uses.iter().copied();
            let Some(span) = uses.next() else { continue };
            let message = format!(
                "`{target}` cannot draw SVG `{tag}`. Remove the inline filter and its references or target web."
            );
            let mut error = refusal("lower-svg-content", span, message);
            error.related = uses
                .map(|span| RelatedLocation {
                    span,
                    file: None,
                    note: format!("Another use of `{tag}`."),
                })
                .collect();
            errors.push(error);
        }
        let grids = (sites.grid_reorder.iter()).filter(|_| !crate::collection::drags_tiles(target));
        for &span in grids {
            errors.push(crate::collection::grid_refusal(target, span).into());
        }
        let unfitted = sites
            .frame_sizing
            .iter()
            .filter(|_| !matches!(target, "ios" | "macos" | "android" | "linux" | "windows"));
        for &span in unfitted {
            errors.push(refusal(
                "lower-attr-tag",
                span,
                format!(
                    "`{target}` does not support `frame-sizing`. Omit `frame-sizing`. The web and Android accept it, as do iOS, macOS, Linux and Windows for local documents."
                ),
            ));
        }
        if !matches!(target, "ios" | "macos" | "windows") {
            for &span in &sites.button_subtitles {
                errors.push(refusal(
                    "lower-button-style-attr",
                    span,
                    format!("`{target}` shows the two `text`s of a native button on one line and cannot stack them. Write one `text`, or a custom button (`appearance=\"none\"`) with both, or target web, iOS, macOS or Windows."),
                ));
            }
        }
        errors.extend(
            sites
                .scale_pair
                .and_then(|span| scale_pair_error(target, span)),
        );
        if let Some((span, name)) = sites
            .animated_transform
            .as_ref()
            .or(sites.transform.as_ref())
        {
            errors.extend(transform_list_error(target, name.as_deref(), *span));
        }
        errors.extend(
            sites
                .page_motion
                .and_then(|span| page_motion_error(target, span)),
        );
        for (span, message) in backdrops::refusals(target, full, &sites.backdrops) {
            errors.push(refusal("lower-attr-tag", span, message));
        }
        if target != "macos" {
            for &span in &sites.alert_checkboxes {
                errors.push(alert_checkbox_refusal(target, span));
            }
        }
        let detail = sites.event_fields.get("MouseEvent.detail");
        if let Some(read) = detail.filter(|_| matches!(target, "ios" | "android")) {
            let plan = self.unpruned().map_or(plan, |(plan, _)| plan);
            if let Some((node, kind)) = press_detail::unsupported(plan, &read.actions, target) {
                errors.push(refusal(
                    "mouse-detail-target", sites.nodes[node].span,
                    format!("On `{target}` a native {kind} supplies no pointer count for `press`. Omit `MouseEvent.detail` here or use an ordinary button in the page."),
                ));
            }
        }
        let counts = matches!(target, "macos" | "ios" | "android" | "linux" | "windows");
        if let Some(read) = detail.filter(|_| !counts) {
            errors.push(refusal(
                "mouse-detail-target", read.first,
                format!("`{target}` cannot distinguish clicks from keyboard or assistive presses. Omit `MouseEvent.detail` or use a web or native window target."),
            ));
        }
        for field in ["MouseEvent.offsetX", "MouseEvent.offsetY"] {
            let Some(read) = sites.event_fields.get(field) else {
                continue;
            };
            if matches!(target, "ios" | "android") {
                let plan = self.unpruned().map_or(plan, |(plan, _)| plan);
                if let Some((node, kind)) = press_detail::unsupported(plan, &read.actions, target) {
                    errors.push(refusal(
                        "mouse-offset-target", sites.nodes[node].span,
                        format!("On `{target}` a native {kind} supplies no press point. Omit `{field}` here or use an ordinary button in the page."),
                    ));
                }
            } else if !counts {
                errors.push(refusal(
                    "mouse-offset-target", read.first,
                    format!("`{target}` cannot locate a press within its element. Omit `{field}` or use a web or native window target."),
                ));
            }
        }
        if !sites.event_fields.is_empty() {
            let plan = self.unpruned().map_or(plan, |(plan, _)| plan);
            let refused = event_facts::refusals(&sites.event_fields, plan, sites, target);
            errors.extend(refused.into_iter().map(CompileError::from));
        }
        let character = sites.event_fields.get("PointerEvent.characterRange");
        if let Some(read) = character.filter(|_| !matches!(target, "macos" | "ios")) {
            errors.push(refusal(
                "character-range-target", read.first,
                format!("`{target}` does not report the character under the pointer. Omit `characterRange` or target web, macOS or iOS."),
            ));
        }
        let within = sites.event_fields.get("FocusEvent.within");
        if let Some(read) =
            within.filter(|_| !matches!(target, "ios" | "macos" | "android" | "linux"))
        {
            errors.push(refusal(
                "focus-within-target", read.first,
                format!("`{target}` does not say whether the other element of a focus move is inside the listener. Comparing whole events also reads `FocusEvent.within`. Omit `within` or target web, iOS, macOS, Android or Linux."),
            ));
        }
        if let Some(span) = sites.section_reorder {
            errors.extend(section_reorder_error(target, span));
        }
        if let Some(span) = sites
            .interest
            .filter(|_| !matches!(target, "macos" | "ios" | "linux" | "windows" | "android"))
        {
            errors.push(refusal(
                "lower-attr-tag", span,
                format!("`interestfor` needs hover and keyboard tooltip presentation on `{target}`. Use `aria-describedby` for help text or an explicit `showPopover` on hosts with popovers."),
            ));
        }
        use exact_plan::EventKind::{Focusin, Focusout, Press};
        if !matches!(target, "macos" | "ios")
            && plan
                .handlers
                .iter()
                .any(|h| matches!(h.event, Focusin | Focusout))
        {
            let mut cache = Default::default();
            let mounts = exact_core_plan::Mounts::<{ u32::MAX }>::new(plan, &mut cache);
            let mut owners = BTreeSet::new();
            let mut forms = BTreeSet::new();
            for (index, node) in plan.nodes.iter().enumerate() {
                // A form can observe its fields even when it also has a submit button.
                if node.node_type == NodeType::TextInput as u8 {
                    forms.extend(mounts.ancestors(&node));
                    continue;
                }
                if !(matches!(
                    NodeType::from_wire(node.node_type),
                    Some(NodeType::Control | NodeType::Pressable)
                ) || exact_core_plan::binds_focus_or_link(plan, &node)
                    || node.handlers.iter().any(|h| plan.handler(h).event == Press))
                {
                    continue;
                }
                // A shared child can bubble to each call site, including slot fills.
                owners.insert(NodesId(index as u32));
                owners.extend(mounts.ancestors(&node));
            }
            for &owner in owners.difference(&forms) {
                for id in plan.node(owner).handlers.iter() {
                    let event = plan.handler(id).event;
                    let name = match event {
                        Focusin => "focusin",
                        Focusout => "focusout",
                        _ => continue,
                    };
                    let index = owner.0 as usize;
                    if let Some(span) = self
                        .handler_source(index, event)
                        .map(|(_, s)| s)
                        .or_else(|| self.node(index).map(|(_, (s, _))| s))
                    {
                        errors.push(refusal("lower-attr-tag", span, format!(
                                "`{target}` cannot deliver `{name}` from a non-field control. Select the pane explicitly with `press` or target iOS, macOS or web."
                            )));
                    }
                }
            }
        }
        self.resolve_refusals(errors)
    }

    fn resolve_refusals(&self, errors: Vec<CompileError>) -> Result<(), Vec<CompileError>> {
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors
                .into_iter()
                .map(|e| self.sources.resolve(e))
                .collect())
        }
    }

    /// Resolve a host style key that already names the node that rejected it.
    pub fn named_binding_source(&self, index: usize, name: &str) -> Option<(&Path, Span)> {
        let (kind, id) = style_id_by_key(name)
            .map(|id| (BindingKind::Style, id as u16))
            .or_else(|| prop_id_by_key(name).map(|id| (BindingKind::Prop, id)))?;
        self.binding_source(index, kind, id)
            .or_else(|| self.node(index).map(|(file, (start, _))| (file, start)))
    }

    /// Locate a refusal reported only by its admission key. A specific site
    /// takes precedence even when it has no corresponding source declaration.
    pub fn admission_key_ranges(
        &self,
        plan: &Plan,
        host: &str,
        key: &str,
    ) -> Vec<exact_diag::Range> {
        use AdmissionSite::{Binding, Handler, Node, Resource};
        if let Some(name) = key.strip_prefix("command.") {
            return self.command_ranges(plan, host, name);
        }
        let attribute = key.strip_prefix("value.").unwrap_or(key);
        let binding = attribute
            .strip_prefix("style.")
            .and_then(style_id_by_key)
            .map(|id| (BindingKind::Style, id as u16))
            .or_else(|| {
                let name = attribute.strip_prefix("prop.")?;
                prop_id_by_key(name).map(|id| (BindingKind::Prop, id))
            });
        let mut sites = BTreeSet::new();
        if let Some((kind, wire)) = binding {
            for (idx, b) in plan.bindings.iter().enumerate() {
                if b.kind == kind && b.id == wire {
                    sites.insert(Binding(BindingsId(idx as u32)));
                }
            }
        } else if let Some(name) = key.strip_prefix("handlers.event.") {
            for (idx, node) in plan.nodes.iter().enumerate() {
                for id in node.handlers.iter() {
                    let event = plan.handler(id).event;
                    if format!("{event:?}").eq_ignore_ascii_case(name) {
                        sites.insert(Handler(NodesId(idx as u32), id));
                    }
                }
            }
        } else if let Some(name) = key.strip_prefix("node.") {
            for (idx, node) in plan.nodes.iter().enumerate() {
                let audio =
                    name == "video" && exact_core_plan::native_tables::is_audio(plan, &node);
                if !audio
                    && NodeType::from_wire(node.node_type)
                        .is_some_and(|ty| ty.name().eq_ignore_ascii_case(name))
                {
                    sites.insert(Node(NodesId(idx as u32)));
                }
            }
        } else if let Some(name) = ["resource.", "completion."]
            .iter()
            .find_map(|part| key.strip_prefix(part))
        {
            for (idx, resource) in plan.resources.iter().enumerate() {
                if plan.str(resource.source) == name {
                    sites.insert(Resource(exact_plan::ResourcesId(idx as u32)));
                }
            }
        } else if key == "regions.container" {
            // A direct conditional can lift the root SVG into one drawing per arm.
            for (idx, node) in plan.nodes.iter().enumerate() {
                if node.parent.is_none()
                    && node.node_type == NodeType::Svg as u8
                    && node
                        .arm
                        .is_some_and(|arm| plan.region(plan.arm(arm).region).parent.is_none())
                {
                    sites.insert(Node(NodesId(idx as u32)));
                }
            }
        }
        self.admission_ranges(plan, &sites)
    }

    /// Each authored call once, including uses of an imported alias.
    pub(crate) fn call_sites(
        &self,
        plan: &Plan,
        actions: impl Iterator<Item = ActionsId>,
        matches: impl Fn(Instruction, StrId) -> bool,
    ) -> BTreeSet<(&Path, Span)> {
        let mut sites = BTreeSet::new();
        for id in actions {
            let body = plan.code_at(plan.action(id).body);
            for op in exact_plan::bytecode::instructions_of(body).flatten() {
                let name = match op.op {
                    Opcode::Command => op.args[0],
                    Opcode::Send => op.args[1],
                    _ => continue,
                };
                if matches(op, StrId(name as u32)) {
                    sites.extend(self.command(id, op.pc));
                }
            }
        }
        sites
    }

    /// An unsupported overload shares its spelling with calls the host can run.
    fn command_ranges(&self, plan: &Plan, host: &str, name: &str) -> Vec<exact_diag::Range> {
        use exact_core_plan::{native_action_entries, AdmissionHost::AppKit};
        let clipboard = exact_core_plan::builtin_clipboard_command(plan) == Some(name);
        let command = |ins: Instruction, id| {
            let called = plan.str(id);
            let arity = ins.args[1];
            ins.op == Opcode::Command
                && match name {
                    _ if clipboard => exact_core_plan::clipboard_command(plan, called),
                    "scrollBy" => called == name && arity == 3,
                    "scrollBy.page" => called == "scrollBy" && arity == 2,
                    "requestFullscreen.window" => called == "requestFullscreen" && arity == 0,
                    "scrollIntoView.then" => called.starts_with(exact_plan::REVEAL_THEN),
                    "setSelectionRange.then" => called.starts_with(exact_plan::SELECTION_THEN),
                    "motion.then" => called.starts_with(exact_plan::MOTION_THEN),
                    "openURL.reply" => called == "openURL" && arity == 2,
                    "setSelectionRange.direction" => called == "setSelectionRange" && arity == 4,
                    _ if host == "macos" && AppKit.is_text_export(plan, called, arity) => {
                        name == "saveFile.text"
                    }
                    _ => called == name,
                }
        };
        let sites = if clipboard || name == "saveFile.text" {
            self.call_sites(plan, native_action_entries(plan), command)
        } else {
            let actions = (0..plan.actions.len() as u32).map(ActionsId);
            self.call_sites(plan, actions, command)
        };
        self.site_ranges(sites)
    }

    /// A module refusal names the source shared by calls and resources.
    /// A send refusal covers only the matching `send` calls.
    pub fn admission_ranges(
        &self,
        plan: &Plan,
        ids: &BTreeSet<AdmissionSite>,
    ) -> Vec<exact_diag::Range> {
        use AdmissionSite::{Binding, ModuleSource, NodeBinding, Send};
        let locate = |site| {
            let chosen = self.chosen_sources(plan, site);
            let source = chosen.is_empty().then(|| self.admission_source(plan, site));
            chosen.into_iter().chain(source.flatten())
        };
        let mut sites: BTreeSet<_> = ids.iter().copied().flat_map(locate).collect();
        if ids.iter().any(|s| matches!(s, ModuleSource(_) | Send(_))) {
            let actions = (0..plan.actions.len() as u32).map(ActionsId);
            sites.extend(self.call_sites(plan, actions, |op, name| {
                ids.contains(&ModuleSource(name))
                    || (op.op == Opcode::Send && ids.contains(&Send(name)))
            }));
            for (index, resource) in plan.resources.iter().enumerate() {
                if ids.contains(&ModuleSource(resource.source)) {
                    sites.extend(self.resource_source(exact_plan::ResourcesId(index as u32)));
                }
            }
        }
        let shared = ids.iter().copied().filter(|s| matches!(s, Binding(_)));
        for (node, id) in binding_declarations(plan, shared.collect()) {
            sites.extend(node.into_iter().flat_map(|n| locate(NodeBinding(n, id))));
        }
        self.site_ranges(sites)
    }

    /// The declarations between which a conditional class chooses this style. A binding with one
    /// authored attribute has none.
    fn chosen_sources(&self, plan: &Plan, site: AdmissionSite) -> Vec<(&Path, Span)> {
        let AdmissionSite::NodeBinding(node, id) = site else {
            return Vec::new();
        };
        let b = plan.binding(id);
        if b.kind != BindingKind::Style
            || self.binding_source(node.0 as usize, b.kind, b.id).is_some()
        {
            return Vec::new();
        }
        let key = (u64::from(node.0) << 32) | u64::from(b.id);
        let chosen = self.sites.selections.iter().filter(|s| s.key == key);
        let spans = chosen.flat_map(|s| s.candidates.iter().copied());
        spans.map(|span| (self.sources.path(span), span)).collect()
    }

    fn site_ranges(&self, sites: BTreeSet<(&Path, Span)>) -> Vec<exact_diag::Range> {
        sites
            .into_iter()
            .filter_map(|(file, span)| self.diagnostic_range(&file.to_string_lossy(), span))
            .map(|(_, range)| range)
            .collect()
    }
}
