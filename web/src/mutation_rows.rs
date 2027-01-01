//! What the row writer does for each kind of node that a page can show.
use super::*;
use crate::active::events;
use crate::control_emission::RowHooks;
use crate::projection::props;
use crate::regions::Edit;
use exact_plan::EventKind as E;

/// What the patch reads about the rows.
pub(super) struct Rows {
    pub hooks: RowHooks,
    /// What runs when a row of a viewport list retires.
    pub retire: String,
    /// What a covered pane does.
    pub inert: String,
    pub split: bool,
}

pub(super) fn hooks(
    plan: &Plan,
    (authored, cap_plan): (Option<&Plan>, &Plan),
    (page, census): (&mut Page, &mut Census),
    (head, js): (&mut String, &mut String),
    controls: &mut crate::control::Hooks,
    build: Build,
    kinds: &[E],
    turn: &Turn,
    multi: bool,
) -> Checked<Rows> {
    let Build {
        development,
        routed,
        route_blur,
        cold_patch,
        retire,
        variable_address,
        panes,
        shaped,
        offsets,
        ..
    } = build;
    let Turn {
        window_pins,
        focus_loss,
        patch_guard,
        after_scroll,
        ..
    } = *turn;
    let drawing = plan.facts.drawings.enabled();
    let remove_tree = format!(
        "{}{}{}{}",
        pick(census.list_windows.enabled(), "windowDropTree(node);"),
        pick(window_pins, "dropPins(node);"),
        pick(retire, "retireEvents(node);"),
        crate::media::retire_surface_hooks(plan),
    );
    let mut row_hooks = controls.rows(&remove_tree);
    let embedded = census.fragment.is_some() || census.embed.is_some();
    row_hooks.stable_focus = crate::active::focus_placement(plan, embedded) || variable_address;
    // A managed field stops accepting events at controlDrop. Deliver its blur
    // before retirement when the patch owns focus loss.
    if patch_guard && row_hooks.control_drop && !retire && focus_loss {
        row_hooks.listeners.after(
            "function controlDrop(n){",
            "const a=r.getRootNode().activeElement;if(a?._control&&n.contains(a))a.blur();",
        )?;
    }
    row_hooks.holds_leaving = plan.facts.leaving.get().any;
    row_hooks.option_groups = exact_core_plan::option_groups(cap_plan).next().is_some();
    let range_retire = optional(
        crate::viewport_list::enabled(plan) && !row_hooks.retire.is_empty(),
        || std::mem::replace(&mut row_hooks.retire, "viewportRetire(node);".into()),
    );
    if offsets {
        row_hooks.attrs.insert_str(0, props::SKIP_OFFSETS);
        row_hooks.record.push_str(props::PLACE_OFFSETS);
    }
    row_hooks.window_rows = census.list_windows.enabled();
    row_hooks.window_items = census.list_windows.patch_items;
    row_hooks.window_reach = census.list_windows.reach;
    row_hooks.window_marks = census.list_windows.marks;
    row_hooks.window_across = census.list_windows.across;
    row_hooks.window_leftward = census.list_windows.leftward;
    row_hooks.window_snaps = census.list_windows.snaps;
    row_hooks.window_measured_reach = (
        census.list_windows.measured_reach,
        census.list_windows.measured_end,
    );
    row_hooks.window_scroll = census.list_windows.scroll;
    let list =
        crate::list_window::document_lists(plan).any(|node| crate::page_scroll::hears(plan, &node));
    row_hooks.page_events = crate::page_scroll::events(plan, list, after_scroll)
        .map(|(source, test)| (crate::page_scroll::presented(plan, source), test));
    row_hooks.after_scroll = after_scroll;
    row_hooks.window_margin = (census.list_windows.edge_margin, census.list_windows.margin);
    row_hooks.exits = census.motion.leaves_copies();
    row_hooks.contained_reach =
        !row_hooks.window_reach || crate::list_window::unwindowed_reach(plan);
    controls.select_inputs(plan, &mut row_hooks);
    row_hooks.retain_events = crate::viewport_list::retain_events(plan)
        && !(development && crate::window_mode::bare(plan).is_some());
    if development {
        row_hooks.attrs.insert_str(0, BIND_STYLE);
    }
    // The first patch adopts these rows, so it gives each recorded press its action.
    row_hooks.record += &optional(cold_patch, || page.cold.bind_action(plan, shaped));
    // The field's control has written the text that the ranges belong to.
    row_hooks.record.push_if(
        crate::decorations::used(plan),
        "if(row.decorations)syncDecorations(node,row);",
    );
    if drawing {
        row_hooks
            .record
            .push_str("if(row.draw){if(fresh)node.hidden=true;drawBatch.push([node,row.draw]);}");
    }
    crate::focus::wire_rows(plan, &mut row_hooks);
    crate::media::push_row_hooks(plan, &mut row_hooks);
    row_hooks.after_patch = crate::head::patch_end(authored.unwrap_or(plan), census);
    if routed && crate::route_scroll::enabled(plan) {
        // Mount precedes attribute writes. An adopted static row can have only its key.
        row_hooks.mount = if plan.facts.route_options.mark_scrollers {
            "routeScrollAdd(node,row.attrs?.['data-exact-scroll']!==undefined);"
        } else {
            "routeScrollAdd(node);"
        };
        row_hooks.record.push_str(
            "if(row.scrollFrame!==undefined)routeScrollFrames.set(node,row.scrollFrame);",
        );
    }
    let split = routed && crate::routes::split::active(plan, census);
    let media = plan.facts.media.enabled();
    let presenter = routed
        && !split
        && (crate::page_scroll::modal_presenter(plan) || census.list_windows.presented);
    if split || media || presenter {
        row_hooks.after_patch =
            crate::media::after_patch(!row_hooks.after_patch.is_empty(), split, media, presenter);
    }
    let routes = if census.split_regions {
        &mut *head
    } else {
        &mut *js
    };
    if presenter {
        routes.push_str(&crate::page_scroll::presenter_runtime(
            row_hooks.holds_leaving,
        ));
    }
    row_hooks.hold = optional(panes, || crate::output::hold_size(plan, split));
    let (guard, mut inert) = panes
        .then(|| crate::output::inert_patch(plan, controls.change, split))
        .unwrap_or_default();
    let sheets = routed && crate::routes::split::declared_sheets(plan);
    if routed {
        routes.push_str(&crate::route_window::runtime(plan, census, true));
        if sheets {
            let runtime = crate::routes::split::sheet_runtime(plan);
            let media = "routeCompactMedia.addEventListener(";
            if census.split_regions && runtime.contains(media) {
                page.region_edits.push(Edit::template(
                    routes.len(),
                    &runtime,
                    media,
                    "regionListen(routeCompactMedia,",
                )?);
            }
            routes.push_str(&runtime);
            inert.push_str("if(row.sheet)routeSheetMount(node,row);");
        }
    }
    // Restoring touch-action rewrites the entire attribute in the browser's spelling.
    if census.motion.surface && !development && !census.sdui_document {
        row_hooks.attrs.push_str("if(name==='style'&&node.$touchStyle&&!node.$live&&node.$touchStyle[0]===value&&node.$touchStyle[1]===node.getAttribute('style'))continue;");
    }
    if split {
        // A pane's inline style also holds its measured widths. Skip the write only while both
        // the authored style and that result are unchanged.
        // The development and SDUI writers manage their own styles.
        if !development && !census.sdui_document && crate::routes::split::has_resizable(plan) {
            row_hooks.attrs.push_str("if(name==='style'){const kept=routeSplitKept.get(node);if(kept&&kept.source===value&&kept.result===node.getAttribute(name))continue;}");
        }
        row_hooks.record.push_str("routeSplitRemember(node,row);");
        let runtime = crate::routes::split::runtime_for(
            plan,
            development,
            controls.change,
            census.embed.is_some(),
            census.app_id.as_deref(),
            census.list_windows,
        );
        if census.split_regions {
            page.region_edits.push(Edit::template(
                routes.len(),
                &runtime,
                "routeSplitMedia.addEventListener(",
                "regionListen(routeSplitMedia,",
            )?);
        }
        routes.push_str(&runtime);
        inert = format!("if(!row.split){{{inert}}}");
    }
    crate::bindings::attribute_steps(plan, &mut row_hooks.attrs, guard, census.sdui_document);
    row_hooks.settle_cancelled_input = !routed;
    row_hooks.artwork = crate::projection::nodes::split_artwork(plan);
    row_hooks.filled = crate::option_lines::any(plan);
    row_hooks.block_handles = !plan.facts.replies.handle_sites.is_empty();
    row_hooks.layout_pan = events::layout_pan(plan);
    row_hooks.inert = crate::control::Inert::for_plan(plan);
    row_hooks.popover_toggles = plan.popover_toggles();
    row_hooks.swipe_toggles = exact_core_plan::swipes::has_swipe_toggles(plan);
    row_hooks.pan_start = events::pan_start(plan);
    row_hooks.pan_switch = events::pan_switch(plan);
    row_hooks.fieldset = plan.session_fieldset(census);
    row_hooks.source_selection = events::selects_source(plan);
    let mount = crate::projection::props::idref::field::mount(plan);
    row_hooks.hosted = mount.hosted;
    row_hooks.embedded = mount.embedded;
    row_hooks.styled_markdown = mount.styled_markdown;
    row_hooks.pointer_fields = mount.pointer_fields;
    row_hooks.formats = events::selects_formats(plan);
    row_hooks.choices = events::chooses_several(plan);
    row_hooks.field_press = events::presses_field(plan);
    row_hooks.tables = events::selects_tables(plan);
    row_hooks.ranges = crate::text_ranges::commits(plan);
    row_hooks.root_capture = events::root_capture(plan);
    row_hooks.bound_dialog = contract::binds_dialog(plan);
    row_hooks.modal_keys = events::modal_keys(authored.unwrap_or(plan));
    row_hooks.press_keys = crate::press_keys::selected(cap_plan);
    row_hooks.focus_path = plan.shared_focus_path();
    row_hooks.client_shell = plan.facts.route_options.client_shell;
    row_hooks.menu_pointer = plan.view_handlers().any(|h| events::menu_record(plan, &h));
    row_hooks.character = plan.names_character();
    row_hooks.primary = plan.names_primary();
    row_hooks.every_pointer = plan.handlers.iter().any(|h| plan.reads_primary(h));
    row_hooks.paste_outside = events::pastes_outside(plan);
    row_hooks.drag_record = events::drag_record(plan);
    row_hooks.cancel_drag_entry =
        kinds.contains(&E::Dragenter) && crate::commands::cancels_drag_entry(cap_plan);
    row_hooks.drop_tokens = events::drops::DropTokens::of(plan);
    row_hooks.hover_pointer = plan.view_handlers().any(|h| plan.hover_pointer(&h));
    row_hooks.hover_record = events::hover_record(plan);
    row_hooks.paste_html = exact_core_plan::paste_html_required(plan);
    row_hooks.route_blur = route_blur;
    row_hooks.early_media = page.cold.sent() + crate::preview::attached(plan);
    // A lone input handler normally uses the control writer, which skips files.
    row_hooks.file_input = !multi
        && plan.facts.modules.file_input
        && kinds.contains(&E::Input)
        && plan.view_nodes().any(|(site, node)| {
            node.handlers.len == 1
                && events::handles(plan, &node, E::Input)
                && crate::modules::is_file_input(plan, site, &node)
        });
    row_hooks.unbound_multi_input = !routed
        && multi
        && plan.view_nodes().any(|(_, node)| {
            node.node_type == exact_kernel_style::NodeType::TextInput as u8
                && events::handles(plan, &node, E::Input)
                && !crate::projection::nodes::supplies_value(plan, &node)
        });
    Ok(Rows {
        hooks: row_hooks,
        retire: range_retire,
        inert,
        split,
    })
}
