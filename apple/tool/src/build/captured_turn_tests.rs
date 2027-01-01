use super::*;

fn emit(clock: bool, selection: LinkSelection) -> (String, String) {
    let (mut header, mut swift) = (String::new(), String::new());
    CapturedInputs { clock, shown: true }.emit(&mut header, &mut swift, selection);
    (header, swift)
}

fn alias((header, swift): &(String, String), name: &str, symbol: &str) {
    assert!(header.contains(&format!("{symbol}(")), "{symbol}");
    let binding = format!("let exact_session_{name} = {symbol}");
    assert!(swift.lines().any(|line| line == binding), "{binding}");
}

fn drive_links((header, swift): &(String, String)) -> (bool, bool) {
    let alias = "let exact_session_drive = ";
    (
        header.contains("_drive("),
        swift.lines().any(|l| l.starts_with(alias)),
    )
}

#[test]
fn image_results_use_the_shown_publisher_without_native_decisions() {
    for clock in [false, true] {
        for native in [false, true] {
            let links = emit(
                clock,
                LinkSelection {
                    native,
                    image_events: true,
                    ..Default::default()
                },
            );
            let entry = if native { "native" } else { "image_result" };
            alias(&links, "native", &format!("exact_clock_shown_{entry}"));
            assert_eq!(links.0.contains("native_decision("), native);
        }
    }
}

#[test]
fn shown_run_binding_matches_the_host_and_clock() {
    for clock in [false, true] {
        for appkit in [false, true] {
            let (mut header, mut swift) = (String::new(), String::new());
            let inputs = CapturedInputs { clock, shown: true };
            if appkit {
                inputs.emit_appkit(&mut header, &mut swift, LinkSelection::default());
            } else {
                inputs.emit(&mut header, &mut swift, LinkSelection::default());
            }
            let receipts = clock || appkit;
            assert_eq!(header.contains("_has_posted_run("), clock && !appkit);
            for (name, selected) in [
                ("run_shown", !receipts),
                ("run_shown_with_delivery", receipts),
            ] {
                assert_eq!(header.contains(&format!("_{name}(")), selected, "{name}");
                assert_eq!(
                    swift.contains(&format!("let exact_session_{name} =")),
                    selected,
                    "{name}"
                );
            }
        }
    }
}

#[test]
fn viewport_updates_follow_the_publisher_that_queued_the_press() {
    for (companion, prefix) in [
        (true, "exact_images_clock_shown_"),
        (false, "exact_clock_shown_"),
    ] {
        let (header, swift) = emit(
            true,
            LinkSelection {
                native: true,
                motion: true,
                navigation: true,
                back_history: true,
                companion,
                ..Default::default()
            },
        );
        for entry in [
            "press",
            "pending_inputs",
            "has_posted_run",
            "run_shown_with_delivery",
            "traverse",
            "update_owner",
            "update_owner_with_keyboard",
            "update_controller",
            "update_controller_regions",
            "update_controller_chain",
            "update_controller_native",
            "resize_with_insets",
            "resize_with_sample",
            "resize_placed",
            "resize_placed_chain",
            "resize_native",
            "keyboard_settled",
            "display_corner",
            "window_corners",
        ] {
            assert!(header.contains(&format!(" {prefix}{entry}(")), "{entry}");
            assert!(
                swift.contains(&format!("let exact_session_{entry} = {prefix}{entry}\n")),
                "{entry}"
            );
        }
        assert!(
            swift.contains("let exact_session_viewport_cover = exact_clock_shown_viewport_cover\n")
        );
    }
}

#[test]
fn image_take_selects_paired_only_when_reports_selected() {
    for (reports, accessible, suffix) in [
        (false, false, ""),
        (false, true, "_accessible"),
        (true, false, "_paired"),
        (true, true, "_accessible_paired"),
    ] {
        let links = LinkSelection {
            reports,
            companion: true,
            accessible,
            ..Default::default()
        };
        let symbol = format!("exact_images_clock_shown_take{suffix}");
        alias(&emit(true, links), "take", &symbol);
    }
}

#[test]
fn captured_products_select_turn_record_inspection_only_outside_device_release() {
    for clock in [false, true] {
        for companion in [false, true] {
            for (simulator, development) in [(false, false), (true, false), (false, true)] {
                let selected = emit(
                    clock,
                    LinkSelection {
                        native: true,
                        reports: companion,
                        development,
                        inspect: simulator,
                        companion,
                        accessible: companion,
                        ..Default::default()
                    },
                );
                let (header, swift) = &selected;
                assert!(header.contains("_open(") && swift.contains("let exact_session_open = "));
                assert_eq!(header.contains("_deadline("), clock);
                assert_eq!(swift.contains("let exact_images_sizes = "), companion);
                let wanted = simulator || development;
                assert_eq!(swift.contains("let exact_session_keep_turns = "), wanted);
                assert_eq!(
                    drive_links(&selected),
                    (wanted, wanted),
                    "drive declaration and Swift binding: clock={clock}, companion={companion}, simulator={simulator}, development={development}"
                );
            }
        }
    }
}

#[test]
fn canvas_clock_links_do_not_emit_a_turn_record_reader() {
    use super::super::canvas::{self, Configuration};

    for clock in [false, true] {
        let canvas = Configuration {
            clock,
            ..Default::default()
        };
        let mut header = canvas::header();
        let mut swift = String::new();
        canvas.emit_clock(&mut header, &mut swift);
        assert!(header.contains("#define ExactCanvas"));
        assert_eq!(header.contains("exact_canvas_deadline("), clock);
        assert_eq!(swift.contains("let exact_session_deadline = "), clock);
        assert_eq!(drive_links(&(header, swift)), (false, false));
    }
}

#[test]
fn captured_dialog_links_measure_only_sheets_and_named_panels_without_navigation() {
    let plan = |role: &str| {
        contract::compile(&format!(
            r#"component App:
  view:
    dialog id="sample" {role}:
      text "Content"
      button "Close" commandfor="sample" command="close"
"#
        ))
        .unwrap()
    };
    let links = |plan: &exact_plan::Plan| {
        emit(
            true,
            LinkSelection {
                native: true,
                dialog_owner: crate::selection::dialog_sheet(plan)
                    || exact_apple_stamp::popovers::has_panel(plan),
                ..Default::default()
            },
        )
        .1
    };
    let sheet = links(&plan(""));
    assert!(sheet.contains("exact_session_update_controller ="));
    assert!(sheet.contains("exact_session_update_owner ="));
    assert!(!sheet.contains("exact_session_set_modal_bounds"));
    assert!(!links(&plan("role=\"alertdialog\"")).contains("exact_session_update_owner"));
    let panel = |role: &str| {
        contract::compile(&format!(
            r#"component App:
  view:
    column:
      button "Open" popovertarget="details"
      column id="details" popover="auto" {role}:
        button "Done" role="menuitem" popovertarget="details" popovertargetaction="hide"
"#
        ))
        .unwrap()
    };
    let adaptive = panel("navigationDetent=\"medium large\"");
    assert!(crate::selection::alerts(&adaptive));
    assert!(!crate::selection::dialog_sheet(&adaptive));
    assert_eq!(links(&adaptive), sheet);
    assert_eq!(links(&panel("")), sheet);
    assert!(!links(&panel("role=\"menu\"")).contains("exact_session_update_owner"));
}

#[test]
fn captured_navigation_products_link_window_and_in_app_abi_only_when_selected() {
    let links = |navigation, styled, live_routes| {
        emit(
            true,
            LinkSelection {
                native: true,
                navigation,
                restoration_lookup: true,
                live_routes,
                core_in_app: navigation,
                styled,
                ..Default::default()
            },
        )
    };
    let (plain_h, plain_s) = links(false, false, false);
    assert!(!plain_h.contains("take_window_intent"));
    assert!(!plain_h.contains("traverse") && !plain_s.contains("traverse"));
    assert!(!plain_h.contains("update_owner"));
    assert!(!plain_s.contains("exact_session_create_in_app"));

    for styled in [false, true] {
        let bindings = links(true, styled, false);
        let constructor = if styled {
            "create_styled_in_app"
        } else {
            "create_in_app"
        };
        for name in
            "allows_handoff target_id set_modal_bounds update_owner update_owner_with_keyboard
        update_controller update_controller_regions update_controller_chain
        next_view_geometry update_view_geometry next_scroll_sample update_scroll_geometry
        scroll_terms scroll_padding scroll_clearance navigation_clearance take_window_intent
        sync_auth_fence restoration_ticket export_nav restore_nav"
                .split_ascii_whitespace()
                .chain([constructor])
        {
            alias(&bindings, name, &format!("exact_clock_shown_{name}"));
        }
    }
    let live = links(true, false, true);
    let (nav_h, nav_s) = links(true, false, false);
    for reader in [
        "inset_readers",
        "sheet_preferences",
        "route_stops",
        "page_stops",
    ] {
        assert!(!nav_h.contains(reader) && !nav_s.contains(reader));
        alias(&live, reader, &format!("exact_clock_shown_{reader}"));
    }
}

#[test]
fn dialog_products_select_their_constructor_and_acknowledgement_together() {
    let compile = |path| contract::compile_path(&crate::root().join(path)).unwrap();
    let ordinary = compile("apple/tool/tests/navigation_forms/dialog_commands.contract");
    let forms = compile("apps/navigation-forms/app.contract");
    let hello = compile("apps/hello/app.contract");
    assert!(DialogEntries::for_plan(&hello, false, false, false).is_none());
    assert!(DialogEntries::for_plan(&forms, true, false, false).is_none());
    assert!(crate::selection::native(&forms, "Image"));
    assert!(!crate::selection::native(&ordinary, "Image"));
    for (plan, companion, prefix) in [
        (&ordinary, false, "exact_clock_shown_"),
        (&forms, true, "exact_images_clock_shown_"),
    ] {
        let dialogs = DialogEntries::for_plan(plan, false, false, companion)
            .expect("each publication selects its own dialog acknowledgement");
        let mut create = format!("{prefix}create_styled_inputs");
        let mut header = String::new();
        let mut swift = String::new();
        dialogs.emit(&mut create, &mut header, &mut swift, false);
        assert_eq!(create, format!("{prefix}create_styled_inputs_dialogs"));
        assert!(header.contains(&format!("{prefix}acknowledge_dialogs")));
        assert!(header.contains(&format!("{prefix}set_presented_dialogs")));
        assert!(swift.contains(&format!(
            "let takeDialogCommands = {prefix}acknowledge_dialogs"
        )));
        assert!(swift.contains(&format!(
            "{prefix}set_presented_dialogs(session, open, count, host?.snapshot?.raw)"
        )));
    }
}

#[test]
fn back_guard_products_use_the_ordinary_acknowledgement() {
    let plan = contract::compile(include_str!(
        "../../tests/navigation_forms/guard_only.contract"
    ))
    .unwrap();
    for (companion, prefix) in [
        (false, "exact_clock_shown_"),
        (true, "exact_images_clock_shown_"),
    ] {
        let selected = DialogEntries::for_plan(&plan, false, false, companion).unwrap();
        assert!(selected.guards && !selected.commands);
        for kind in [
            "create",
            "create_styled",
            "create_inputs",
            "create_styled_inputs",
        ] {
            let mut constructor = format!("{prefix}{kind}");
            let mut header = String::new();
            let mut swift = String::new();
            selected.emit(&mut constructor, &mut header, &mut swift, false);
            assert_eq!(constructor, format!("{prefix}{kind}_back_guards"));
            assert!(header.is_empty() && swift.is_empty());
        }
    }
}

#[test]
fn compile_clock_check_refuses_divergent_flags_and_archives() {
    let flags = crate::strings(&["-D", "CLOCK", "-D", "CAPTURED_CLOCK"]);
    let inputs = Some(CapturedInputs::CLOCK_SHOWN);
    assert!(check_clock(true, inputs, "inputs", &flags).is_ok());
    assert!(check_clock(false, None, "images_shown", &[]).is_ok());
    for result in [
        check_clock(true, inputs, "inputs", &flags[..2]),
        check_clock(true, inputs, "shown", &flags),
        check_clock(false, None, "vectors", &[]),
    ] {
        let error = result.unwrap_err().to_string();
        assert!(
            error.contains("disagree with the plan clock selection"),
            "{error}"
        );
    }
}

#[test]
fn only_keyed_or_reloadable_windows_link_back_history() {
    for (file, keyed) in [
        ("apps/notes/release/app.contract", false),
        ("apple/tool/tests/navigation/back_history.contract", true),
    ] {
        let compiled =
            contract::compile_path_ported_for_target(&crate::root().join(file), "ios").unwrap();
        let plan = match &compiled {
            contract::PortCompiled::Ordinary(plan, _) => plan,
            contract::PortCompiled::Collection(app) => app.plan.plan(),
        };
        assert!(plan.router.is_some());
        for reloadable in [false, true] {
            let mut hooks = super::super::swift_hooks::SwiftHooks::default();
            hooks.account_view = matches!(compiled, contract::PortCompiled::Collection(_));
            hooks.configure_window_hosts(plan, true, false, false, false, reloadable);
            let mut sources = Vec::new();
            hooks.attach_window_sources(&mut sources);
            let linked = sources.iter().any(|p| p.ends_with("HistoryPop.swift"));
            assert_eq!(
                linked,
                keyed || reloadable,
                "{file} reloadable={reloadable}"
            );
            let mut swift = String::new();
            hooks.emit(&mut swift);
            assert_eq!(swift.contains("struct HistoryPops"), !linked);
            assert_eq!(
                swift.contains("exact_account_view_traverse"),
                hooks.account_view && linked
            );
        }
    }
}

#[test]
fn package_views_and_context_clicks_select_shown_input_before_a_view_mounts() {
    let plan = contract::compile("component App:\n  view:\n    text \"Ready\"\n").unwrap();
    for (native_views, context_events) in [(false, false), (true, false), (false, true)] {
        let hosts = super::super::swift_hooks::SwiftHooks {
            native_views,
            context_events,
            ..Default::default()
        };
        let shown = hosts.needs_shown_input(false);
        let inputs = CapturedInputs::for_plan(&plan, false, false, false, shown);
        let expected = native_views || context_events;
        assert_eq!(inputs.is_some_and(|inputs| inputs.shown), expected);
        assert_eq!(hosts.needs_native_hints(&plan), expected);
    }
}

#[test]
fn only_a_frame_timer_links_the_display_link_and_the_120_hz_key() {
    for (interval, framed) in [("100", false), ("frame", true)] {
        let plan = contract::compile(&format!(
            "component App:\n  state n = 0\n  action tick:\n    n = n + 1\n  task t mount:\n    every({interval}, tick)\n  view:\n    text `${{n}}`\n"
        ))
        .unwrap();
        assert_eq!(crate::selection::frame_timers(&plan), framed);
        let mut swift = String::new();
        super::super::swift_hooks::SwiftHooks {
            clock: true,
            captured_clock: true,
            frame_timers: framed,
            ..Default::default()
        }
        .emit(&mut swift);
        assert_eq!(swift.contains("CADisplayLink("), framed);
        assert_eq!(swift.contains("struct FrameWake {"), !framed);
    }
}
