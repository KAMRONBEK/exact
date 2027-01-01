use super::*;

#[path = "admission_tests/commands.rs"]
mod commands;
#[path = "admission_tests/scan.rs"]
mod scan;
#[path = "admission_tests/sheets.rs"]
mod sheets;
use exact_plan::asm::Asm;
use exact_plan::builder::PlanBuilder;
use exact_plan::{BindingKind, BindingsId, BindingsRow, EventKind, NodesId, TypeKind};
use exact_schema::{NodeType, PropId, StyleId};

#[test]
fn the_uikit_viewport_follows_the_presenter_even_with_shared_web_metrics() {
    let web = Some(StyleColumn::Web);
    let ios = Some(StyleColumn::Ios);
    assert!(AdmissionHost::UIKit.uikit_viewport(web));
    assert!(AdmissionHost::Portable.uikit_viewport(ios));
    assert!(!AdmissionHost::Portable.uikit_viewport(web));
    assert!(!AdmissionHost::AppKit.uikit_viewport(ios));
}

#[test]
fn an_action_that_nothing_calls_links_no_haptics() {
    for (press, required) in [(" press=go", true), ("", false)] {
        let plan = contract::compile(&format!(
            "component App:\n  action go:\n    haptic(\"success\")\n  view:\n    button \"Go\"{press}\n"
        ))
        .unwrap();
        assert!(any_command(&plan, |name, _| name == "haptic"));
        assert_eq!(haptic_commands_required(&plan), required);
    }
}

/// LLP 1263.004 D13: Android has no swipe groups, and reveals Delete for a row and a card.
#[test]
fn android_takes_a_cards_delete_and_no_authored_swipe_group() {
    let scroll = "scroll height=60 swipeContent=\"row\" swipeTrailing=SwipeActions(ids=[\"go\"], allowsFullSwipe=true) overflow-x=\"scroll\" overflow-y=\"hidden\" scroll-snap-type=\"x mandatory\":\n        row id=\"row\" width=\"100%\" scroll-snap-align=\"start\":\n          text \"Row\"\n        button \"Go\" id=\"go\" press=go width=80";
    for (view, refused) in [
        ("column delete=go:\n        text \"Card\"", None),
        (
            "list:\n        row delete=go:\n          text \"Row\"",
            None,
        ),
        (scroll, Some(1)),
    ] {
        let source = format!(
            "component App:\n  state count = 0\n  action go:\n    count = count + 1\n  view:\n    column width=390 height=600:\n      {view}\n"
        );
        let plan = contract::compile(&source).unwrap();
        let missing = |host| {
            let report = DYNAMIC.admit_on(host, &plan, |_, _| {}).unwrap();
            report.missing.get("value.SwipeActions").copied()
        };
        assert_eq!(missing(AdmissionHost::AndroidCanvas), refused, "{view}");
        assert_eq!(missing(AdmissionHost::UIKit), None, "{view}");
    }
}

/// LLP 1263.004 D14: Android, iOS and macOS report a row's swipe.
#[test]
fn a_swipes_toggle_is_named_on_each_host_that_does_not_report_it() {
    use AdmissionHost::*;
    let row = "column delete=go toggle=changed:\n        text \"Card\"";
    let popover = "column id=\"menu\" popover=\"auto\" toggle=changed:\n        text \"Menu\"";
    let menu = r#"column id="m" popover="auto" role="menu" toggle=changed:
        button "Item" role="menuitem" press=go"#;
    let alert = r#"dialog id="alert" role="alertdialog" aria-label="Question" popover="auto" toggle=changed:
        button "OK" press=go commandfor="alert" command="close""#;
    for (view, host, refused) in [
        (menu, UIKit, Some("handlers.toggle-target")),
        (menu, AndroidCanvas, None),
        (alert, UIKit, Some("handlers.toggle-target")),
        (alert, AndroidCanvas, Some("handlers.toggle-target")),
        (row, AndroidCanvas, None),
        (row, UIKit, None),
        (row, AppKit, None),
        (row, Gtk, Some("handlers.event.toggle")),
        (popover, AndroidCanvas, None),
        (popover, UIKit, None),
        (popover, Gtk, Some("handlers.event.toggle")),
    ] {
        let source = format!(
            "component App:\n  state shown = false\n  action go:\n    shown = false\n  action changed(e: ToggleEvent):\n    shown = e.newState == \"open\"\n  view:\n    column width=390 height=600:\n      {view}\n"
        );
        let plan = contract::compile(&source).unwrap();
        assert_eq!(presentation::has_swipe_toggles(&plan), view == row);
        let report = DYNAMIC.admit_on(host, &plan, |_, _| {}).unwrap();
        let named = report.missing.keys().filter(|k| k.contains("toggle"));
        assert_eq!(
            named.map(String::as_str).collect::<Vec<_>>(),
            refused.into_iter().collect::<Vec<_>>(),
            "{view}"
        );
    }
}

#[test]
fn android_open_url_share_and_show_file_need_the_command_drain() {
    let compile = |command: &str| {
        contract::compile(&format!(
            "component App:\n  action go:\n    {command}\n  view:\n    button id=\"status\" press=go:\n      text \"Open\"\n"
        )).unwrap()
    };
    let open = compile("openURL(\"app-settings:\")");
    let share = compile("share(text=\"Hi\")");
    let show = compile("showFile(\"app:/data/plan.pdf\")");
    let reply = compile("openURL(\"https://example.com\", \"status\")");
    assert!(open_url_required(&open) && !open_url_required(&reply));
    for host in [AdmissionHost::AndroidCanvas, AdmissionHost::Portable] {
        for drain in [false, true] {
            let mut links = DYNAMIC;
            links.property_mask |= TEXT_ROOT | IMAGE_ERRORS | ORIENTATIONLOCK;
            if drain {
                links.property_mask |= HOST_COMMANDS;
            }
            let missing =
                |plan: &exact_plan::Plan| links.admit_on(host, plan, |_, _| {}).unwrap().missing;
            let canvas = host == AdmissionHost::AndroidCanvas;
            let bridge = canvas && support::URL_ROWS;
            for (plan, key, linked) in [
                (&open, "command.openURL", bridge),
                (&share, "command.share", canvas && support::SHARE_ROWS),
                (&show, "command.showFile", canvas && support::SHOW_ROWS),
            ] {
                assert_eq!(missing(plan).contains_key(key), !(linked && drain), "{key}");
            }
            let refused = missing(&reply);
            assert_eq!(refused.contains_key("command.openURL.reply"), bridge);
            assert_eq!(refused.contains_key("command.openURL"), !bridge);
        }
    }
}

#[test]
fn hosts_that_scroll_a_box_and_read_scrollers_and_ranges() {
    let missing = |host, line: &str| {
        let plan = contract::compile(&format!(
            "component App:\n  state read = false\n  action go:\n    {line}\n  view:\n    scroll id=\"feed\" height=200 scroll-snap-type=\"y\":\n      button \"Stop\" scroll-snap-align=\"start\" scroll-snap-stop=\"always\"\n      button \"Go\" press=go\n      input id=\"docs\" type=\"file\" display=\"none\" aria-label=\"Documents\"\n"
        ))
        .unwrap();
        let mut links = DYNAMIC;
        links.property_mask |= HOST_COMMANDS;
        links.admit_on(host, &plan, |_, _| {}).unwrap().missing
    };
    for host in [
        AdmissionHost::UIKit,
        AdmissionHost::AppKit,
        AdmissionHost::AndroidCanvas,
        AdmissionHost::Gtk,
        AdmissionHost::Portable,
    ] {
        let apple = matches!(host, AdmissionHost::UIKit | AdmissionHost::AppKit);
        let page = matches!(host, AdmissionHost::Gtk | AdmissionHost::AndroidCanvas);
        for (key, call) in [
            ("command.scrollBy", "scrollBy(\"feed\", 0, 200)"),
            ("command.scrollBy.page", "scrollBy(0, 200)"),
            ("stdlib.scrollMetrics", "let m = scrollMetrics(\"feed\")"),
            ("stdlib.rangeFrame", "let r = rangeFrame(\"feed\", 0, 1)"),
            ("stdlib.elementFromPoint", "let e = elementFromPoint(0, 0)"),
            (
                "stdlib.elementsFromPoint",
                "let e = elementsFromPoint(0, 0)",
            ),
            ("command.showPicker", "showPicker(\"docs\")"),
        ] {
            let missing = missing(host, call);
            let reads = match key {
                "stdlib.rangeFrame" => apple || host == AdmissionHost::Gtk,
                "stdlib.elementFromPoint" | "stdlib.elementsFromPoint" => page,
                "command.showPicker" => {
                    apple
                        || host == AdmissionHost::Gtk
                        || (host == AdmissionHost::AndroidCanvas && support::PICKER_ROWS)
                }
                _ => apple || page,
            };
            assert_eq!(missing.contains_key(key), !reads, "{missing:?}");
        }
    }
}

#[test]
fn a_windows_display_moves_and_reads_a_scroller() {
    use native_tables::NativeTables;
    let plan = contract::compile(
        "component App:\n  state read = false\n  action go:\n    scrollBy(\"feed\", 0, 200)\n    scrollBy(0, 200)\n    let m = scrollMetrics(\"feed\")\n  view:\n    scroll id=\"feed\" height=200:\n      button \"Go\" press=go\n",
    )
    .unwrap();
    for native in [
        &const { NativeTables::DYNAMIC.with_windows_display(false) },
        &const { NativeTables::DYNAMIC.with_windows_display(true) },
    ] {
        let links = Links {
            native: Some(native),
            ..DYNAMIC
        };
        let admission = links
            .admit_on(AdmissionHost::Portable, &plan, |_, _| {})
            .unwrap();
        assert_eq!(admission.missing, Default::default());
    }
}

#[test]
fn a_windows_display_says_that_a_text_is_cut_and_where_a_scroll_rests() {
    use native_tables::NativeTables;
    let plan = contract::compile(
        "component App:\n  state cut = false\n  action check(truncated: bool):\n    cut = truncated\n  action settled:\n    cut = false\n  view:\n    scroll height=80 scroll-snap-type=\"y\" scrollsnapchange=settled:\n      text \"Meaning\" line-clamp=2 truncationchange=check\n",
    )
    .unwrap();
    for (native, tells) in [
        (&NativeTables::DYNAMIC, false),
        (
            &const { NativeTables::DYNAMIC.with_windows_display(false) },
            true,
        ),
        (
            &const { NativeTables::DYNAMIC.with_windows_display(true) },
            true,
        ),
    ] {
        let links = Links {
            native: Some(native),
            ..DYNAMIC
        };
        let admission = links
            .admit_on(AdmissionHost::Portable, &plan, |_, _| {})
            .unwrap();
        for key in [
            "handlers.event.truncationchange",
            "handlers.event.scrollsnapchange",
        ] {
            assert_eq!(!admission.missing.contains_key(key), tells, "{key}");
        }
    }
}

#[test]
fn only_a_windows_display_with_forms_opens_a_picker() {
    use native_tables::NativeTables;
    let plan = contract::compile(
        "component App:\n  action go:\n    showPicker(\"docs\")\n  view:\n    column:\n      button \"Go\" press=go\n      input id=\"docs\" type=\"file\" aria-label=\"Documents\"\n",
    )
    .unwrap();
    for (native, opens) in [
        (
            &const { NativeTables::DYNAMIC.with_windows_display(false) },
            false,
        ),
        (
            &const { NativeTables::DYNAMIC.with_windows_display(true) },
            true,
        ),
    ] {
        let mut links = Links {
            native: Some(native),
            ..DYNAMIC
        };
        links.property_mask |= HOST_COMMANDS;
        let admission = links
            .admit_on(AdmissionHost::Portable, &plan, |_, _| {})
            .unwrap();
        assert_eq!(!admission.missing.contains_key("command.showPicker"), opens);
    }
}

#[test]
fn orientationlock_requires_its_own_consumer_and_a_wired_host() {
    let plan = contract::compile(
        "component App\n  view\n    column orientationlock=\"current\"\n      text \"a\"\n",
    )
    .unwrap();
    assert!(orientationlock_required(&plan));
    assert!(!wakelock_required(&plan));
    check_screen_column(PropId::Orientationlock, support::ORIENTATION_ROWS);
    // A reader cannot consume a column the product omitted.
    let without_columns = DYNAMIC
        .with_orientationlock(true)
        .admit_linked::<false, 0>(&plan)
        .unwrap();
    assert!(without_columns.missing.contains_key("prop.orientationlock"));
    for (name, host) in SCREEN_HOSTS {
        for linked in [false, true] {
            let links = DYNAMIC.with_wakelock(!linked).with_orientationlock(linked);
            let admission = links.admit_on(host, &plan, |_, _| {}).unwrap();
            let allowed = linked
                && support::ORIENTATION_ROWS
                && !matches!(host, AdmissionHost::AppKit | AdmissionHost::Gtk);
            assert_eq!(
                admission.missing.contains_key("prop.orientationlock"),
                !allowed,
                "{name} linked={linked}"
            );
            assert_eq!(links.selection(), DYNAMIC.selection());
        }
    }
}

#[test]
fn seeded_portable_copy_needs_both_the_command_link_and_the_writer() {
    let plan = contract::compile(
        r#"component App:
  action copy:
    copyText("tea")
  view:
    button "Copy" press=copy
"#,
    )
    .unwrap();
    for linked in [false, true] {
        for command in [None, DYNAMIC.clipboard] {
            let links = Links {
                clipboard: command,
                ..DYNAMIC.with_clipboard_writer(linked)
            };
            let checked = links
                .admit_on(AdmissionHost::Portable, &plan, |_, _| {})
                .unwrap();
            assert_eq!(
                checked.missing.contains_key("command.copyText"),
                !(linked && command.is_some()),
                "linked={linked}, command={}",
                command.is_some()
            );
        }
    }
}

#[cfg(feature = "desktop-audio")]
#[test]
fn seeded_desktop_audio_requires_its_own_presenter() {
    let compile = |leaf: &str| {
        contract::compile(&format!(
            r#"component App:
  state paused = true
  action finish:
    paused = true
  action reject(reason: string):
    paused = true
  action clock(seconds: number):
    paused = seconds == 0
  view:
    column:
      {leaf}
"#
        ))
        .unwrap()
    };
    let audio = r#"audio "track" paused=paused ended=finish error=reject"#;
    let links = Links {
        native: Some(&native_tables::NativeTables::DESKTOP_AUDIO),
        ..DYNAMIC
    };
    let admits = |links: Links, leaf: &str| {
        links
            .admit_on(AdmissionHost::Portable, &compile(leaf), |_, _| {})
            .unwrap()
            .missing
            .is_empty()
    };
    assert!(!admits(DYNAMIC, audio));
    assert!(admits(links, audio));
    assert!(admits(links, r#"audio "track""#));
    let movies = Links {
        native: Some(&native_tables::NativeTables::DESKTOP_VIDEO),
        ..DYNAMIC
    };
    assert!(admits(movies, audio));
    let video = audio.replace("audio ", "video ");
    assert!(admits(movies, &video));
    let parts = Links {
        native: Some(&const { native_tables::NativeTables::DESKTOP_VIDEO.with_video_parts() }),
        ..DYNAMIC
    };
    let bounded = format!("{video} startTime=1 endTime=2 loop=true");
    assert!(admits(parts, &bounded));
    assert!(!admits(
        parts,
        &format!(r#"{video} -exact-video-cuts="1:5,7:10""#)
    ));
    assert!(!admits(movies, &bounded));
    assert!(!admits(parts, &format!("{audio} startTime=1 endTime=2")));
    assert!(!admits(parts, &format!("{video} controls=true")));
    let speed = Links {
        native: Some(&const { native_tables::NativeTables::DESKTOP_VIDEO.with_media_rate(true) }),
        ..DYNAMIC
    };
    let adjustable = Links {
        native: Some(&const { native_tables::NativeTables::DESKTOP_VIDEO.with_media_volume(true) }),
        ..DYNAMIC
    };
    assert!(!admits(speed, r#"button "Go" ratechange=finish"#));
    for leaf in [audio, &video] {
        let quiet = format!("{leaf} volume=0.25 muted=paused");
        assert!(!admits(movies, &quiet));
        assert!(admits(adjustable, &quiet));
        assert!(!admits(adjustable, &format!("{quiet} loop=true")));
        let fast = format!("{leaf} playbackRate=1.5");
        assert!(!admits(adjustable, &fast));
        assert!(admits(speed, &fast));
        let reported = format!("{fast} ratechange=finish");
        assert!(admits(speed, &reported));
        assert!(!admits(adjustable, &reported));
        assert!(!admits(speed, &quiet));
    }
    let timed = Links {
        native: Some(&const { native_tables::NativeTables::DESKTOP_VIDEO.with_media_time(true) }),
        ..DYNAMIC
    };
    let seek = contract::compile(
        r#"component App:
  action jump:
    fastSeek("track", 10)
  view:
    column:
      audio "music" id="track"
      button "Jump" press=jump
"#,
    )
    .unwrap();
    let player = Links {
        native: Some(
            &const {
                native_tables::NativeTables::DESKTOP_VIDEO
                    .with_media_time(true)
                    .with_media_seek(true)
            },
        ),
        ..DYNAMIC
    };
    for handler in [
        "play=finish",
        "playing=clock",
        "pause=finish",
        "seeked=finish",
    ] {
        assert!(admits(player, &format!("{video} {handler}")));
        assert!(!admits(player, &format!("{audio} {handler}")));
    }
    let seeking = Links {
        native: Some(
            &const {
                native_tables::NativeTables::DESKTOP_AUDIO
                    .with_media_time(true)
                    .with_media_seek(true)
            },
        ),
        ..DYNAMIC
    };
    for (presenter, allowed) in [(links, false), (timed, false), (seeking, true)] {
        let checked = presenter
            .admit_on(AdmissionHost::Portable, &seek, |_, _| {})
            .unwrap();
        assert_eq!(checked.missing.contains_key("command.fastSeek"), !allowed);
    }
    for handler in ["timeupdate", "durationchange"] {
        for leaf in [audio, &video] {
            let element = format!("{leaf} {handler}=clock");
            assert!(!admits(movies, &element));
            assert!(!admits(links, &element));
            assert!(admits(timed, &element));
        }
    }
    for option in ["controls=true", "loop=true", "muted=true", "playbackRate=2"] {
        assert!(!admits(movies, &format!("{video} {option}")));
    }
    for leaf in [
        &format!("{audio} controls=true"),
        &format!("{audio} volume=0.5"),
        &format!("{audio} loop=true"),
        r#"video "track""#,
        &audio.replace("audio ", "video "),
        r#"image "plant.png" error=reject"#,
    ] {
        assert!(!admits(links, leaf), "{leaf}");
    }
}

#[test]
fn android_pan_needs_one_drag_owner() {
    let source = r#"component App:
  state x = 0
  action shift(dx: number, dy: number):
    x = x + dx
  view:
    view pan=shift
"#;
    for extra in [
        "",
        r#" gesture="swipe(both, knee=28, commit=56)""#,
        r#" reorderFor="items""#,
        r#" heightDragFor="sheet""#,
        r#" transformDragFor="photo""#,
    ] {
        let plan =
            contract::compile(&source.replace("pan=shift", &format!("pan=shift{extra}"))).unwrap();
        let check = DYNAMIC
            .admit_on(AdmissionHost::AndroidCanvas, &plan, |_, _| {})
            .unwrap();
        if extra.is_empty() {
            assert!(check.missing.is_empty(), "{:?}", check.missing);
            assert_eq!(presentation::resolve(&plan)[0].1.touch, 4);
        } else {
            assert_eq!(
                check.missing.get("handlers.pan-target"),
                Some(&1),
                "{extra}"
            );
        }
    }
}

#[test]
fn every_host_admits_a_swipe_that_cancels_a_press_at_its_knee() {
    use AdmissionHost::*;
    let source = r#"component App:
  state n = 0
  action more:
    n = n + 1
  view:
    column gesture="swipe(both, cancel-press=knee)" swiperight=more:
      button "More" press=more
"#;
    let plan = contract::compile(source).unwrap();
    for host in [Gtk, AndroidCanvas, AndroidHybrid, UIKit, AppKit, Portable] {
        let gaps = DYNAMIC.admit_on(host, &plan, |_, _| ()).unwrap();
        let gesture = |key: &&String| key.starts_with("prop.gesture");
        assert_eq!(gaps.missing.keys().find(gesture), None, "{}", host as u8);
    }
}

#[test]
fn only_a_host_that_plays_a_swipe_cue_takes_the_choice() {
    use AdmissionHost::*;
    let both = r#""swipe(both, haptic=both)""#;
    let none = r#""swipe(both, haptic = none , knee=64)""#;
    let bound = r#"(n > 1 ? "swipe(both, haptic=both)" : "swipe(both, haptic=none)")"#;
    let quiet = r#"(n > 1 ? "swipe(both, haptic=none)" : "swipe(both)")"#;
    let cut = "`swipe(both, haptic=none${n > 1 ? \", knee=30\" : \"\"})`";
    let built = "`swipe(both, haptic=${n > 1 ? \"both\" : \"none\"})`";
    for (gesture, refused) in [
        (r#""swipe(both)""#, &[][..]),
        (both, &[Gtk]),
        (none, &[]),
        (bound, &[Gtk]),
        (quiet, &[]),
        (cut, &[]),
        (built, &[Gtk]),
        (r#""swipe(both, haptic=outward)""#, &[Gtk]),
    ] {
        let source =
            format!("component App:\n  state n = 0\n  view:\n    column gesture={gesture}\n");
        let plan = contract::compile(&source).unwrap();
        for host in [Portable, Gtk, UIKit, AppKit, AndroidCanvas, AndroidHybrid] {
            let mut sites = 0;
            let gaps = DYNAMIC.admit_on(host, &plan, |at, key| {
                let named = matches!(at, AdmissionSite::NodeBinding(..));
                sites += usize::from(named && key == presentation::SWIPE_HAPTIC);
            });
            let missing = gaps.unwrap().missing;
            let count = missing.get(presentation::SWIPE_HAPTIC).copied();
            let expected = usize::from(refused.contains(&host));
            let host = host as u8;
            assert_eq!(
                (count.unwrap_or(0) as usize, sites),
                (expected, expected),
                "{host} {gesture}"
            );
        }
    }
}

#[cfg(exact_native)]
#[test]
fn viewport_fit_can_follow_the_top_route_only_with_valid_results() {
    let missing = |yes: &str, no: &str| {
        let plan = contract::compile(&format!(
            r#"routes nav
  contained "/"
  covered "/covered"
component App
  view
    main viewport-fit=(top(nav).name == "covered" ? "{yes}" : "{no}")
      text "Reading"
"#
        ))
        .unwrap();
        DYNAMIC
            .admit_on(AdmissionHost::UIKit, &plan, |_, _| {})
            .unwrap()
            .missing
    };
    for fallback in ["auto", "contain"] {
        let gaps = missing("cover", fallback);
        assert!(gaps.is_empty(), "{gaps:?}");
    }
    for (yes, no) in [("unknown", "auto"), ("cover", "unknown")] {
        assert_eq!(missing(yes, no).get("value.prop.viewportFit"), Some(&1));
    }
}

#[cfg(exact_native)]
#[test]
fn apple_and_android_hosts_take_file_filters_on_native_drop_targets() {
    for (accepted, gap) in [
        ("x-exact/card", None),
        ("x-exact/card, x-exact/note", Some(&1)),
        ("x-exact/card ", Some(&1)),
        ("X-Exact/card", Some(&1)),
        ("text/plain", Some(&1)),
        ("text/uri-list", Some(&1)),
        ("x-exact/card,.csv", Some(&1)),
        ("files", Some(&1)),
        ("text/csv", Some(&1)),
        ("text/csv,.csv", Some(&1)),
        ("image/*, .csv", Some(&1)),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state got = false
  action take:
    got = true
  view:
    column dropAccept="{accepted}" drop=take:
      text `${{got}}`
"#
        ))
        .unwrap();
        for host in [
            AdmissionHost::UIKit,
            AdmissionHost::AppKit,
            AdmissionHost::AndroidCanvas,
        ] {
            let missing = DYNAMIC.admit_on(host, &plan, |_, _| {}).unwrap().missing;
            let filter = matches!(
                accepted,
                "files" | "text/csv" | "text/csv,.csv" | "image/*, .csv"
            );
            let expected = if filter { None } else { gap };
            assert_eq!(missing.get("value.prop.dropAccept"), expected, "{accepted}");
        }
    }
}

#[cfg(exact_native)]
#[test]
fn a_canvas_asks_for_a_text_keyboard_or_none_and_a_view_for_no_keyboard() {
    let missing = |tag, mode| {
        let plan = contract::compile(&format!(
            r#"component App
  state on = false
  action hear(key: string)
    on = !on
  view
    column
      {tag} tabindex=0 inputmode={mode} keydown=hear
"#
        ))
        .unwrap();
        DYNAMIC
            .admit_on(AdmissionHost::UIKit, &plan, |_, _| {})
            .unwrap()
            .missing
    };
    for mode in [r#""text""#, r#"(on ? "text" : "none")"#] {
        assert!(missing("canvas", mode).is_empty(), "{mode}");
    }
    for (tag, mode) in [
        ("canvas", r#""email""#),
        ("canvas", r#"(on ? "numeric" : "none")"#),
        ("view", r#""text""#),
        ("view", r#""none""#),
    ] {
        assert_eq!(
            missing(tag, mode).get("value.prop.inputMode"),
            Some(&1),
            "{tag} {mode}"
        );
    }
}

/// A size can matter to the host when no layout box moves. The node it is mounted at decides
/// that. Each bind gets a plan whose nodes name no binding, so a search of them for a
/// rectangle panics. The plan is searched for datasets once in a mount and never in admission.
#[test]
fn a_mounted_node_decides_whether_its_width_and_height_are_tracked() {
    use crate::native_tables::DATASET_SCANS;
    const STYLES: StyleUnit = StyleUnit {
        bind: Some(|p, b, parse, at| {
            let mut p = p.clone();
            let past_the_end = p.bindings.len() as u32;
            for node in p.nodes.to_mut() {
                node.node_type = NodeType::SvgRect as u8;
                node.bindings.start = past_the_end;
                node.bindings.len = 1;
            }
            bind_painted_style(&p, b, parse, at)
        }),
        ..*DYNAMIC.styles.unwrap()
    };
    let links = Links {
        styles: Some(&STYLES),
        ..DYNAMIC
    };
    let compile = |handle: &str, tall: u32| {
        contract::compile(&format!(
            r#"theme:
  short = "5px"
  tall = "{tall}px"

component App:
  state wide = 10
  action grow:
    wide = 20
  view:
    column testId="root":
      button "Grow" testId="grow" press=grow
      view testId="handle" height=20 {handle}
      svg width=40 height=40 viewBox="0 0 40 40":
        rect testId="rectangle" width=(wide + 1) height=(wide == 10 ? "short" : "tall") fill="red"
      view testId="first" width=(wide + 1) height=(wide + 2)
      view testId="second" width=(wide == 10 ? 3 : 4) height=(wide == 10 ? "short" : "tall")
"#
        ))
        .unwrap()
    };
    let tracked = |session: &Session| {
        ["rectangle", "first", "second"].map(|name| {
            let slot = session.target(name).unwrap();
            let node = session.reader().get(slot).unwrap();
            [StyleId::Width, StyleId::Height].map(|id| {
                node.properties
                    .style_choice(id as u16)
                    .map(|units| units / 64)
            })
        })
    };
    let gesture = "gesture=\"height-drag(min=0,max=300,detents=0 180)\"";
    for (handle, any_height) in [("", false), (gesture, true)] {
        let plan = compile(handle, 6);
        let height = |points| any_height.then_some(points);
        DATASET_SCANS.set(0);
        let admitted = Admitted::<true, { u32::MAX }>::new(&plan, links).unwrap();
        assert_eq!(DATASET_SCANS.get(), 0, "admission");
        let mut session = admitted
            .boot(1, Constraints::new(20480, 40960), "/", 0.)
            .unwrap();
        assert_eq!(DATASET_SCANS.get(), 1, "boot");
        let sizes = |wide: u32, token: u32| {
            [
                [Some(wide + 1), Some(token)],
                [None, height(wide + 2)],
                [None, height(token)],
            ]
        };
        assert_eq!(tracked(&session), sizes(10, 5), "boot, {handle:?}");
        let grow = session.target("grow").unwrap();
        session
            .dispatch(grow, exact_plan::EventKind::Press, None)
            .unwrap();
        assert_eq!(tracked(&session), sizes(20, 6), "turn, {handle:?}");
        let root = session.target("root").unwrap();
        session
            .replace_design_plan(PlanRef::new(compile(handle, 9)), links, &[root])
            .unwrap();
        assert_eq!(tracked(&session), sizes(20, 9), "edit, {handle:?}");
        assert_eq!(DATASET_SCANS.get(), 2, "edit");
    }
}

/// The host draws a rectangle at its size whatever the plan's datasets are, and a product whose
/// sizes all move a layout box binds them without the tracking.
#[test]
fn a_boot_searches_for_datasets_only_with_a_style_that_tracks_a_height() {
    use crate::native_tables::DATASET_SCANS;
    const STYLES: StyleUnit = StyleUnit {
        bind: Some(bind_style),
        ..*DYNAMIC.styles.unwrap()
    };
    let links = Links {
        styles: Some(&STYLES),
        ..DYNAMIC
    };
    let view = "view width=(wide ? 1 : 2) height=(wide ? 3 : 4)";
    let rectangle = "svg width=40 height=40 viewBox=\"0 0 40 40\":
        rect width=(wide ? 1 : 2) height=(wide ? 3 : 4)";
    for (content, links, scans) in [
        (view, DYNAMIC, 1),
        (view, links, 0),
        (rectangle, DYNAMIC, 0),
    ] {
        let compile = |color: &str| {
            contract::compile(&format!(
                r#"theme:
  ink = "{color}"

component App:
  state wide = true
  view:
    column testId="root" color="ink":
      {content}
"#
            ))
            .unwrap()
        };
        let plan = compile("#111111");
        let admitted = Admitted::<true, { u32::MAX }>::new(&plan, links).unwrap();
        DATASET_SCANS.set(0);
        let mut session = admitted
            .boot(1, Constraints::new(20480, 40960), "/", 0.)
            .unwrap();
        assert_eq!(DATASET_SCANS.get(), scans, "boot, {content}");
        let root = session.target("root").unwrap();
        session
            .replace_design_plan(PlanRef::new(compile("#222222")), links, &[root])
            .unwrap();
        assert_eq!(DATASET_SCANS.get(), 2 * scans, "edit, {content}");
    }
}

#[test]
fn appkit_wheel_events_require_native_rows_in_products() {
    let lookup = DYNAMIC.target_lookup::<UNREAD_ROWS>(AdmissionHost::AppKit);
    for key in APPKIT_WHEEL_KEYS.split_whitespace() {
        assert_eq!(
            lookup(key).is_some(),
            cfg!(any(not(exact_core_product), exact_native)),
            "{key}"
        );
    }
}

#[test]
fn android_controls_cannot_present_motion_on_an_overlay() {
    let panel = ":\n      input aria-label=\"Title\"";
    for (node, content, turns, moves) in [
        ("view", "", true, true),
        ("view", panel, false, true),
        (r#"input aria-label="Title""#, "", false, false),
        (r#"scroll height=40"#, panel, false, false),
        (r#"view height=40 overflow="hidden""#, panel, false, true),
        (r#"view height=40 overflow-y="auto""#, panel, false, false),
        (r#"view width=40 overflow-x="scroll""#, panel, false, false),
        (r#"dialog id="d""#, panel, false, false),
        (r#"view id="m" popover="auto""#, panel, false, false),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    {node} rotate=\"30deg\" -exact-layout-transition=\"1s linear\"{content}\n"
        ))
        .unwrap();
        for controls in [0, CONTROLS] {
            let mut links = DYNAMIC;
            links.property_mask |= controls;
            let report = links
                .admit_on(AdmissionHost::AndroidCanvas, &plan, |_, _| {})
                .unwrap();
            for (key, plays) in [
                ("value.style.rotate", turns),
                ("value.style.rotate_axis", turns),
                ("value.style.layout_transition", moves),
            ] {
                assert_eq!(
                    report.missing.contains_key(key),
                    !plays,
                    "{node} {content} {controls} {key}"
                );
            }
        }
    }
}

/// An Android host flies a shared element that has no layout transition of its own (LLP 1013.000).
#[test]
fn a_shared_element_tells_android_that_it_turns_its_motion_off() {
    let bits = |attributes: &str, host| {
        let source = format!("component App:\n  view:\n    text \"Find\" {attributes}\n");
        let plan = contract::compile(&source).unwrap();
        let rows = presentation::resolve_for(&plan, None, host);
        rows.iter()
            .map(|(_, row)| row.transitions)
            .collect::<Vec<_>>()
    };
    let none = r#"-exact-layout-transition="none""#;
    let shared = format!("sharedElement=\"label\" {none}");
    for host in [AdmissionHost::AndroidCanvas, AdmissionHost::AndroidHybrid] {
        assert_eq!(bits(&shared, host), [16]);
        assert!(bits(none, host).is_empty());
        assert!(bits("sharedElement=\"label\"", host).is_empty());
    }
    assert!(bits(&shared, AdmissionHost::UIKit).is_empty());
}

#[test]
fn page_target_needs_a_declared_platform_and_a_matching_provider() {
    let source = r#"type Facts = { platform: string }
component App:
  resource page = exactPage() as shape Facts
  view:
    text "Ready"
"#;
    let mut plan = contract::compile(source).unwrap();
    plan.bind_page_target(exact_plan::page::HOST_PLATFORM)
        .unwrap();
    let plan = Plan::decode(&plan.encode()).unwrap();
    assert_eq!(plan.page_platform(), Some(std::env::consts::OS));
    assert_eq!(DYNAMIC.admit(&plan).unwrap().used["table.page_targets"], 1);
    let mut foreign = contract::compile(source).unwrap();
    let target = if cfg!(target_os = "android") {
        "ios"
    } else {
        "android"
    };
    foreign.bind_page_target(target).unwrap();
    assert_eq!(DYNAMIC.admit(&foreign).is_err(), cfg!(exact_core_product));
    let links = Links {
        data: Some(SOURCES),
        ..DYNAMIC
    };
    assert_eq!(links.admit(&plan).unwrap().missing["table.page_targets"], 1);

    let mut builder = PlanBuilder::from_plan(
        contract::compile(&source.replace("platform: string", "onLine: bool")).unwrap(),
    );
    let platform = builder.str("android");
    let mut stray = builder.finish().unwrap();
    stray
        .page_targets
        .push(exact_plan::PageTargetsRow { platform });
    assert!(matches!(
        Plan::decode(&stray.encode()),
        Err(exact_plan::PlanError::BadReference {
            table: "page_targets",
            ..
        })
    ));
}

#[test]
fn a_portable_page_refuses_an_incompatible_target_before_binding() {
    let mut plan = contract::compile(
        r#"enum Browser = *"web" | "ios"
type Facts = { platform: Browser }
component App:
  resource page = exactPage() as shape Facts
  view:
    text page.platform
"#,
    )
    .unwrap();
    let bytes = plan.encode();
    assert!(plan.bind_page_target("android").is_err());
    assert_eq!(bytes, plan.encode());
    assert!(
        PlanInput::decode::<{ exact_plan::table_id::BASE_MASK }>(&bytes)
            .unwrap()
            .for_page_target("android")
            .is_err()
    );
}

#[test]
fn an_android_host_links_the_key_route_for_a_tab_stop_that_hears_keys() {
    // The key route, and the canvas that opens the software keyboard.
    for (body, links) in [
        ("canvas tabindex=0 keydown=hear", (true, false)),
        (
            "canvas tabindex=0 keydown=hear inputmode=\"text\"",
            (true, true),
        ),
        ("view tabindex=0 keydown=hear", (true, false)),
        ("view keydown=hear", (false, false)),
        ("canvas tabindex=0", (false, false)),
        (
            "input keydown=hear tabindex=0 inputmode=\"text\" aria-label=\"A\"",
            (true, false),
        ),
        ("input aria-label=\"A\"", (false, false)),
        ("canvas tabindex=0 keyup=hear", (true, false)),
        (
            "column keydown=hear:\n        input aria-label=\"A\"",
            (false, false),
        ),
        (
            "column keycapture=hear:\n        input aria-label=\"A\"",
            (true, false),
        ),
        (
            "column keycapture=hear:\n        text last\n      input aria-label=\"A\"",
            (false, false),
        ),
        (
            "input type=\"checkbox\" keydown=hear aria-label=\"A\"",
            (false, false),
        ),
    ] {
        let plan = |stop: &str| {
            contract::compile(&format!(
            "component App:\n  state last = \"\"\n  action hear(k: string):\n    last = k{stop}\n  view:\n    column:\n      {body}\n"
        ))
        .unwrap()
        };
        let quiet = plan("");
        assert_eq!(
            (
                routes_keys(&quiet),
                canvas_keyboard(&quiet, &[EventKind::Key])
            ),
            links,
            "{body}"
        );
        // The route carries `stopPropagation()` for any key.
        let stops = plan("\n    stopPropagation()");
        assert_eq!(
            (
                routes_keys(&stops),
                canvas_keyboard(&stops, &[EventKind::Key])
            ),
            (true, links.1),
            "{body}"
        );
    }
}

/// An app with native views on Linux compiles this crate with `exact_native`.
#[test]
fn seeded_desktop_hosts_stop_a_key_and_no_press() {
    for host in [AdmissionHost::Portable, AdmissionHost::Gtk] {
        for (handler, param, refused) in [("keydown", "(k: string)", false), ("press", "", true)] {
            let plan = contract::compile(&format!(
                "component App:\n  state last = \"\"\n  action stop{param}:\n    last = \"x\"\n    stopPropagation()\n  view:\n    column:\n      button \"Go\" {handler}=stop\n      text last\n"
            ))
            .unwrap();
            let report = DYNAMIC.admit_on(host, &plan, |_, _| {}).unwrap();
            assert_eq!(
                report.missing.contains_key("command.stopPropagation"),
                refused,
                "{handler}: {:?}",
                report.missing
            );
        }
    }
}

#[test]
fn routes_render_cached_is_admitted_on_native_hosts() {
    let plan = contract::compile(
        r#"routes nav
  home "/" render=cached Home
component App
  view
    main navigationKey=`${top(nav).id}`
      outlet
component Home
  view
    text "Home"
"#,
    )
    .unwrap();
    for host in [
        AdmissionHost::Portable,
        AdmissionHost::UIKit,
        AdmissionHost::AppKit,
        AdmissionHost::AndroidCanvas,
    ] {
        let report = DYNAMIC.admit_on(host, &plan, |_, _| {}).unwrap();
        assert!(
            !report.missing.contains_key("routes.render.cached"),
            "unexpected refusal on host: {:?}",
            report.missing
        );
        assert_eq!(report.used.get("routes.render.cached"), Some(&1));
    }
}

#[test]
fn hosts_that_keep_a_dragged_item_in_the_app() {
    use AdmissionHost::*;
    let plan = |offer: &str, action: &str| {
        contract::compile(&format!(
            r#"component App:
  state done = ""
  action finish{action}
  view:
    link href="/a" draggable=true dataTransfer=DataTransfer({offer}) dragend=finish:
      text done
"#
        ))
        .unwrap()
    };
    let private = r#"type="x-exact/card", data="a", effectAllowed="move""#;
    let public = r#"text="A", type="x-exact/card", data="a""#;
    let reads = "(e: DragEvent):\n    done = e.dropEffect";
    let plain = ":\n    done = \"yes\"";
    let (item, record) = ("value.prop.dataTransfer", "handlers.dragend-event");
    for (offer, action, keys) in [
        (private, reads, vec![record, item]),
        (private, plain, vec![item]),
        (public, reads, vec![record]),
        (public, plain, vec![]),
    ] {
        let plan = plan(offer, action);
        for host in [UIKit, AppKit, AndroidCanvas, AndroidHybrid, Gtk, Portable] {
            let mut sites = Vec::new();
            let admitted = DYNAMIC.admit_on(host, &plan, |_, key| sites.push(key.to_owned()));
            let missing = admitted.unwrap().missing;
            let expected = if matches!(host, UIKit | AppKit | Gtk | Portable) {
                vec![]
            } else {
                keys.clone()
            };
            let ours: Vec<_> = missing
                .keys()
                .map(String::as_str)
                .filter(|key| [item, record].contains(key))
                .collect();
            assert_eq!(ours, expected, "{} {offer} {action}", host as u8);
            assert!(expected.iter().all(|key| sites.iter().any(|s| s == key)));
        }
    }
}

/// A list that names only values of a drawing leaves the box to its gesture, as an omitted one does.
#[test]
fn only_none_turns_off_the_spring_of_a_gesture() {
    let off = |node: &str, parse| {
        let source = format!(
            "component App:\n  view:\n    column:\n      {node} gesture=\"pan\" transition="
        );
        ["none", " NONE ", "", "stroke-dashoffset 1s", "translate 1s"].map(|text| {
            let plan = contract::compile(&format!("{source}\"{text}\"\n")).unwrap();
            let rows = presentation::resolve_for(&plan, parse, AdmissionHost::AndroidCanvas);
            rows.iter()
                .any(|(_, row)| row.timing[2].curve == u32::MAX && row.transitions == 1 | 4 | 128)
        })
    };
    for parse in [
        None,
        Some(presentation::css_declaration as crate::StyleLink),
    ] {
        let svg = "svg width=10 height=10 viewBox=\"0 0 10 10\"";
        assert_eq!(off("view", parse), [true, true, false, false, false]);
        assert_eq!(off(svg, parse), [true, true, false, false, false]);
    }
}

/// The canvas refuses the bit of `manipulation` on every other element.
#[test]
fn a_scroll_that_zooms_keeps_manipulation_and_its_pinch() {
    let touches = |zoom: &str, action: &str| {
        let source = format!(
            r#"component App:
  view:
    scroll height=200 {zoom} touch-action="{action}":
      button "Next" touch-action="{action}"
"#
        );
        let plan = contract::compile(&source).unwrap();
        let rows = presentation::resolve_for(&plan, None, AdmissionHost::AndroidCanvas);
        rows.iter().map(|(_, row)| row.touch).sum::<u32>()
    };
    let both = |action| [touches("-exact-max-zoom=4", action), touches("", action)];
    assert_eq!(both("manipulation"), [32, 0]);
    assert_eq!(both("pinch-zoom"), [66, 66]);
    assert_eq!(both("none"), [2, 2]);
}

#[test]
fn gtk_admits_hover_boxes_and_only_sized_symbols_in_a_paragraph() {
    for (image, accepted) in [
        (r#"image "symbol:star" width=12 height=10"#, true),
        (r#"image "symbol:star" width=12"#, false),
        (r#"image "photo.png" width=12 height=10"#, false),
    ] {
        let plan = contract::compile(&format!(
            r#"component Status:
  state left = 0
  action point(inside: bool, e: HoverEvent):
    left = e.x
  view:
    text hover=point user-select="text":
      text hover=point:
        {image}
        text " ready"
"#
        ))
        .unwrap();
        let missing = DYNAMIC
            .admit_on(AdmissionHost::Gtk, &plan, |_, _| {})
            .unwrap()
            .missing;
        assert!(
            !missing.contains_key("value.style.user_select"),
            "{missing:?}"
        );
        assert!(!missing.contains_key("handlers.hover-event"), "{missing:?}");
        assert!(
            !missing.contains_key("nodes.parent.non-container"),
            "{missing:?}"
        );
        assert_eq!(
            missing.contains_key("nodes.image-in-text"),
            !accepted,
            "{image}: {missing:?}"
        );
    }
}

#[test]
fn only_a_linux_markdown_field_reports_the_formats_of_its_selection() {
    let missing = |host, field: &str| {
        let plan = contract::compile(&format!(
            "component App:\n  state flag = true\n  action hear(s: MarkdownSelection):\n    flag = s.mixed\n  action plain(e: InputEvent):\n    flag = e.isComposing\n  view:\n    {field} aria-label=\"Draft\" value=\"a\"\n"
        ))
        .unwrap();
        DYNAMIC.admit_on(host, &plan, |_, _| {}).unwrap().missing
    };
    let markdown = "textarea markup=\"markdown\" select=hear";
    let bound = "textarea markup=(flag ? \"markdown\" : \"none\") select=hear";
    for field in [markdown, bound] {
        let gtk = missing(AdmissionHost::Gtk, field);
        assert!(gtk.is_empty(), "{field}: {gtk:?}");
    }
    for field in [
        "textarea select=plain",
        "textarea markup=\"none\" select=plain",
        "input select=plain",
    ] {
        let gtk = missing(AdmissionHost::Gtk, field);
        let target = gtk.get("handlers.select-target");
        assert_eq!(target, Some(&1), "{field}: {gtk:?}");
    }
    for host in [
        AdmissionHost::UIKit,
        AdmissionHost::AppKit,
        AdmissionHost::AndroidCanvas,
        AdmissionHost::Portable,
    ] {
        assert!(missing(host, markdown).contains_key("handlers.event.select"));
    }
}

#[test]
fn native_hover_pointer_admission() {
    let plan = contract::compile(
        r#"component App:
  state x = 0
  action over(tag: number, inside: bool, e: PointerEvent):
    x = tag + e.clientX
  view:
    Pad(hear=over(3))
component Pad(hear: action(bool, PointerEvent)):
  view:
    box width=50 height=50 hover=hear
"#,
    )
    .unwrap();
    for host in [
        AdmissionHost::AppKit,
        AdmissionHost::UIKit,
        AdmissionHost::Gtk,
        AdmissionHost::AndroidCanvas,
        AdmissionHost::Portable,
    ] {
        let missing = DYNAMIC.admit_on(host, &plan, |_, _| {}).unwrap().missing;
        assert_eq!(
            missing.contains_key("handlers.hover-pointer"),
            !matches!(
                host,
                AdmissionHost::UIKit
                    | AdmissionHost::AppKit
                    | AdmissionHost::Gtk
                    | AdmissionHost::AndroidCanvas
            ),
            "{missing:?}"
        );
    }
}

#[test]
fn android_hover_pointer_requires_a_canvas_box() {
    let mut plan = contract::compile(
        r#"component App:
  state x = 0
  action over(inside: bool, e: PointerEvent):
    x = e.clientX
  view:
    text:
      text "word" hover=over
"#,
    )
    .unwrap();
    for kind in [
        NodeType::TextInput,
        NodeType::NativeView,
        NodeType::WebView,
        NodeType::Text,
    ] {
        let source = plan
            .nodes
            .to_mut()
            .iter_mut()
            .find(|node| node.handlers.len != 0)
            .unwrap();
        source.node_type = kind as u8;
        let missing = DYNAMIC
            .admit_on(AdmissionHost::AndroidCanvas, &plan, |_, _| {})
            .unwrap()
            .missing;
        assert!(
            missing.contains_key("handlers.pointer-source"),
            "{kind:?} {missing:?}"
        );
    }
}

#[test]
fn windows_hover_records() {
    use native_tables::NativeTables;
    let links = Links {
        native: Some(&const { NativeTables::DYNAMIC.with_windows_display(false) }),
        ..DYNAMIC
    };
    for record in ["PointerEvent", "HoverEvent"] {
        let plan = contract::compile(&format!(
            "component App:\n  state on = false\n  action over(inside: bool, e: {record}):\n    on = inside\n  view:\n    box width=50 height=50 hover=over\n"
        )).unwrap();
        let missing = links
            .admit_on(AdmissionHost::Portable, &plan, |_, _| {})
            .unwrap()
            .missing;
        assert_eq!(
            missing.contains_key("handlers.hover-pointer"),
            record == "PointerEvent"
        );
        if record == "HoverEvent" {
            assert!(missing.is_empty());
        }
        #[cfg(feature = "windows-cursor")]
        {
            let window = Links {
                columns: Some(
                    &const {
                        ColumnLink {
                            windows_cursor: true,
                            ..COLUMNS
                        }
                    },
                ),
                ..links
            };
            let admission = window
                .admit_on(AdmissionHost::Portable, &plan, |_, _| {})
                .unwrap();
            assert_eq!(admission.missing, Default::default(), "{record}");
        }
    }
}
