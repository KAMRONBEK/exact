use super::verify;

#[test]
fn a_signed_update_host_needs_the_release_bridge_even_when_the_apk_never_reads_seq() {
    let plan = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    let mut dex = [super::super::delivery::APPLICATION.to_owned()].into();
    let symbol = "00000100 T Java_exact_android_ExactDelivery_bindRelease";
    assert!(verify(&plan, false, &dex, symbol).is_err());
    dex.insert("exact.android.ExactDelivery".to_owned());
    assert!(verify(&plan, false, &dex, "").is_err());
    verify(&plan, false, &dex, symbol).unwrap();
    dex.clear();
    assert!(verify(&plan, false, &dex, symbol).is_err());
}

#[test]
fn an_update_host_has_the_refusal_bridge_only_if_the_plan_reads_it() {
    let release = "00000100 T Java_exact_android_ExactDelivery_bindRelease\n";
    let refusal = "00000100 T Java_exact_android_RefusalNative_set\n\
                   00000100 T Java_exact_android_RefusalNative_show\n";
    let host = [
        super::super::delivery::APPLICATION,
        "exact.android.ExactDelivery",
    ];
    let bridge = "exact.android.RefusalNative";
    for (field, read) in [
        ("seq: number", false),
        ("refusedReason: string", true),
        ("refusedSeq: number", true),
    ] {
        let source = format!(
            "type Release = {{ {field} }}\ncomponent App:\n  resource release = exactDelivery() as shape Release\n  view:\n    text \"Hello\"\n"
        );
        let plan = contract::compile(&source).unwrap();
        for (updates, bridged) in [(true, false), (true, true), (false, false), (false, true)] {
            let classes = host.iter().filter(|_| updates);
            let classes = classes.chain(bridged.then_some(&bridge));
            let dex = classes.map(|class| class.to_string()).collect();
            let symbols = [updates.then_some(release), bridged.then_some(refusal)];
            let symbols: String = symbols.into_iter().flatten().collect();
            let fits = verify(&plan, false, &dex, &symbols).is_ok();
            assert_eq!(
                fits,
                bridged == (updates && read),
                "{field}, {updates}, {bridged}"
            );
        }
    }
}

#[test]
fn a_screen_request_needs_both_sides_of_its_reader_only_when_selected() {
    let window: &[_] = &["capture", "brightness"];
    for (request, class, methods) in [
        (
            r#"transform="skewX(10deg)" transition="transform 1s""#,
            "ListNative",
            &["observe"][..],
        ),
        (
            "wakelock=\"screen\"",
            "power.WakeNative",
            &["takeDelta"][..],
        ),
        ("screencapture=\"none\"", "power.WindowNative", window),
        ("screenbrightness=1", "power.WindowNative", window),
        (
            "orientationlock=\"current\"",
            "orientation.OrientationNative",
            &["observe"],
        ),
    ] {
        let name = format!("exact.android.{class}");
        let exports = format!("Java_{}", name.replace('.', "_"));
        let every = (1 << methods.len()) - 1;
        for (prop, held) in [("", false), (request, true)] {
            let source = format!("component App:\n  view:\n    column {prop}\n");
            let plan = contract::compile(&source).unwrap();
            for linked in [false, true] {
                let classes = linked.then(|| name.clone()).into_iter().collect();
                for defined in 0..=every {
                    let symbols: String = (methods.iter().enumerate())
                        .map(|(index, method)| {
                            let kind = if defined & (1 << index) != 0 {
                                "T"
                            } else {
                                "U"
                            };
                            format!("00000100 {kind} {exports}_{method}\n")
                        })
                        .collect();
                    assert_eq!(
                        verify(&plan, false, &classes, &symbols).is_ok(),
                        held == linked && defined == if held { every } else { 0 },
                        "{prop} class={linked} defined={defined:b}"
                    );
                }
            }
        }
    }
}

#[test]
fn only_an_app_that_reads_its_frame_counts_ships_the_counter() {
    let reads = "type Frames = { late: number }\ncomponent App:\n  resource frames = exactFrames() as shape Frames\n  view:\n    text `${frames.late}`\n";
    let plain = "component App:\n  view:\n    text \"Hello\"\n";
    let names = ["open", "add", "close", "refresh"];
    let exports = names.map(|n| format!("00000100 T Java_exact_android_FrameCountNative_{n}\n"));
    for (source, reads) in [(reads, true), (plain, false)] {
        let plan = contract::compile(source).unwrap();
        for (class, exports, whole) in [
            (true, &exports[..], reads),
            (true, &exports[..3], false),
            (false, &exports[..], false),
            (false, &[], !reads),
        ] {
            let dex = class.then(|| "exact.android.FrameCountNative".to_owned());
            let verdict = verify(&plan, false, &dex.into_iter().collect(), &exports.concat());
            assert_eq!(verdict.is_ok(), whole, "{class:?} {exports:?}: {verdict:?}");
        }
    }
}

#[test]
fn only_progress_apps_ship_the_canvas_indicator() {
    for (control, required) in [("progress", true), ("text \"Hello\"", false)] {
        let plan = contract::compile(&format!("component App:\n  view:\n    {control}\n")).unwrap();
        for present in [false, true] {
            let mut dex = std::collections::HashSet::new();
            if present {
                dex.insert("exact.android.ProgressKt".to_string());
            }
            assert_eq!(verify(&plan, false, &dex, "").is_ok(), required == present);
            dex.insert("exact.android.ProgressStubKt".to_string());
            assert!(verify(&plan, false, &dex, "").is_err());
        }
    }
}

#[test]
fn a_progress_in_a_widget_ships_the_canvas_indicator() {
    let compile =
        |control| contract::compile(&format!("component App:\n  view:\n    {control}\n")).unwrap();
    let app = compile("text \"Hello\"");
    let dex = ["exact.android.ProgressKt".to_owned()].into();
    for (control, ships) in [("progress", true), ("text \"Hello\"", false)] {
        let widget = compile(control).encode();
        let entries = [("assets/widgets/61.plan", &*widget)].into();
        let widgets = super::super::widgets::plans(&entries).unwrap();
        let verdict = super::bridges(&app, &widgets, false, false, &dex, "");
        assert_eq!(verdict.is_ok(), ships, "{control}: {verdict:?}");
    }
}

#[test]
fn only_apps_with_a_drawn_control_ship_its_drawing() {
    for (control, toggle, slider) in [
        (r#"input type="checkbox" aria-label="Sync""#, true, false),
        (
            r#"input type="checkbox" switch aria-label="Sync""#,
            true,
            false,
        ),
        (r#"input type="range" aria-label="Level""#, false, true),
        (
            r#"input type="radio" value="a" aria-label="A""#,
            false,
            false,
        ),
        (r#"input aria-label="Name""#, false, false),
    ] {
        let plan = contract::compile(&format!("component App:\n  view:\n    {control}\n")).unwrap();
        for (class, ships) in [
            ("TogglesKt", toggle),
            ("SliderKt", slider),
            ("TextKt", !toggle && !slider),
            ("TogglesStubKt", false),
            ("SliderStubKt", false),
        ] {
            let mut dex = std::collections::HashSet::from([format!("exact.android.{class}")]);
            // A control that is on or off ships the words for its state too.
            let words = toggle || control.contains("radio");
            dex.extend(words.then(|| "exact.android.StateWordsKt".to_owned()));
            let verdict = verify(&plan, false, &dex, "");
            assert_eq!(verdict.is_ok(), ships, "{control}, {class}: {verdict:?}");
        }
    }
}

/// R8 can merge a class whose name the APK verifier needs.
#[test]
fn a_release_build_keeps_the_class_of_each_drawn_control() {
    let rules = include_str!("../../../hybrid/app/proguard-rules.pro");
    // Only the sanitizers the app calls may survive shrinking.
    assert!(rules.contains(
        "-keepclasseswithmembernames class exact.modules.exact_clipboard.ExactClipboardSanitizer {"
    ));
    let delivery = include_str!("../../../hybrid/app/proguard-delivery.pro");
    let widgets = include_str!("../../../hybrid/app/proguard-widgets.pro");
    let plan = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    let bridges = super::bridge_classes(&plan, &[], false, &Default::default())
        .into_iter()
        .map(|(class, _, _)| class)
        .filter(|class| !class.ends_with("StubKt"))
        .map(|class| format!("exact.android.{class}"));
    let others = [
        "exact.android.GestureController$StyleSlot",
        super::super::APP_SURFACE_CLASS,
        "exact.android.SurfaceNative",
        "dev.exact.shell.ExactSurfaceText",
        "exact.android.SurfaceKeyboard",
        "exact.android.StreamNative",
        "exact.android.SocketStream",
    ];
    let mut missing = Vec::new();
    for class in bridges.chain(others.map(String::from)) {
        let source = match class.as_str() {
            "exact.android.ExactDelivery" | "exact.android.RefusalNative" => delivery,
            "exact.android.WidgetValuesNative" => widgets,
            _ => rules,
        };
        if !source.lines().any(|line| {
            line.strip_prefix("-keep class ")
                .and_then(|rest| rest.split_whitespace().next())
                == Some(&class)
        }) {
            missing.push(class);
        }
    }
    assert!(missing.is_empty(), "missing keep rules for {missing:?}");
}

#[test]
fn only_apps_with_a_date_a_file_input_or_a_select_ship_its_picker() {
    let select = "select aria-label=\"Size\":\n      option \"Small\" value=\"s\"";
    let (none, date): (&[_], &[_]) = (&[], &["ExactPickerHost"]);
    let files: &[_] = &["FileInputHost"];
    let folders: &[_] = &["FileInputHost", "FileFoldersKt"];
    let drops: &[_] = &["DropHost"];
    let (time, menu): (&[_], &[_]) = (&["ExactPickerHost", "TimePickerKt"], &["SelectHost"]);
    for (control, picker) in [
        ("text \"Hello\"", none),
        ("input type=\"text\" aria-label=\"Name\"", none),
        ("input type=\"date\" aria-label=\"Date\"", date),
        ("input type=\"time\" aria-label=\"Time\"", time),
        ("input type=\"datetime-local\" aria-label=\"At\"", time),
        ("input type=\"file\" aria-label=\"Import\"", files),
        (
            r#"input type="file" webkitdirectory=true aria-label="Album""#,
            folders,
        ),
        (select, menu),
        (
            "column dropAccept=\"image/*\" drop=take:\n      text \"Drop here\"",
            drops,
        ),
    ] {
        let plan = contract::compile(&format!("component App:\n  state seen = false\n  action take:\n    seen = true\n  view:\n    {control}\n")).unwrap();
        let ships = |classes: &[&str]| {
            let dex = classes.iter().map(|c| format!("exact.android.{c}"));
            verify(&plan, false, &dex.collect(), "").is_ok()
        };
        for present in [none, date, time, files, folders, menu, drops] {
            assert_eq!(ships(present), picker == present, "{control}, {present:?}");
        }
        for stub in [
            "FileFoldersStubKt",
            "ExactPickerHostStubKt",
            "FilePickerStubKt",
            "FileDropsStubKt",
            "TimePickerStubKt",
            "SelectMenuStubKt",
        ] {
            let classes: Vec<_> = picker.iter().copied().chain([stub]).collect();
            assert!(!ships(&classes), "{control}, {stub}");
        }
    }
}

#[test]
fn every_windowed_list_needs_the_complete_placement_bridge_and_plain_apps_omit_it() {
    let class = "exact.android.PlacementNative";
    let exports = ["scale", "answer", "scroll"];
    let chat = include_str!("../../../hybrid/tests/fixtures/list-placement/app.contract");
    let start = chat.replace(r#"scroll-start="end" scrollFollowEnd=true"#, "");
    for (source, selected) in [
        ("component App:\n  view:\n    text \"Hello\"\n", false),
        (start.as_str(), true),
        (chat, true),
    ] {
        let plan = contract::compile(source).unwrap();
        for mask in 0..16 {
            let classes = (mask & 8 != 0)
                .then(|| class.to_string())
                .into_iter()
                .collect();
            let symbols = exports
                .iter()
                .enumerate()
                .filter(|(index, _)| mask & (1 << index) != 0)
                .map(|(_, method)| {
                    format!("00000100 T Java_exact_android_PlacementNative_{method}\n")
                })
                .collect::<String>();
            assert_eq!(
                verify(&plan, false, &classes, &symbols).is_ok(),
                mask == if selected { 15 } else { 0 }
            );
        }
    }
}

#[test]
fn launch_facts_need_both_sides_for_time_or_installed_version() {
    for (reads, source) in [
        (false, "component App:\n  view:\n    text \"Hello\"\n"),
        (true, "component App:\n  resource wall = exactTime()\n  view:\n    text wall.timeZone\n"),
        (true, "component App:\n  view:\n    time datetime=0 format=\"time-short\"\n"),
        (true, "type Build = { buildNumber: string }\ncomponent App:\n  resource release = exactDelivery() as shape Build\n  view:\n    text release.buildNumber\n"),
    ] {
        let plan = contract::compile(source).unwrap();
        for class in [false, true] {
            let classes = class
                .then(|| "exact.android.WallClockNative".to_owned())
                .into_iter()
                .collect();
            for (create_kind, refresh_kind) in [("T", "T"), ("T", "U"), ("U", "T"), ("U", "U")] {
                let symbols = format!(
                    "00000100 {create_kind} Java_exact_android_WallClockNative_create\n\
                     00000200 {refresh_kind} Java_exact_android_WallClockNative_refresh\n"
                );
                let both_exported = create_kind == "T" && refresh_kind == "T";
                let none_exported = create_kind == "U" && refresh_kind == "U";
                let expected = if reads {
                    class && both_exported
                } else {
                    !class && none_exported
                };
                assert_eq!(
                    verify(&plan, false, &classes, &symbols).is_ok(),
                    expected,
                    "reads={reads} class={class} create={create_kind} refresh={refresh_kind}"
                );
            }
        }
    }
}

#[test]
fn action_bridges_require_both_the_dex_class_and_jni_export_only_when_used() {
    let hello = contract::compile_path(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/hello/app.contract"),
    )
    .unwrap();
    for (command, bridge) in [
        (r#"haptic("impact-heavy")"#, "HapticNative"),
        (r#"openURL("app-settings:")"#, "OpenUrlNative"),
    ] {
        let action = contract::compile(&format!(
            "component App:\n  action go:\n    {command}\n  view:\n    button \"Go\" press=go\n"
        ))
        .unwrap();
        for (plan, required) in [(&action, true), (&hello, false)] {
            for class in [false, true] {
                let classes = class
                    .then(|| format!("exact.android.{bridge}"))
                    .into_iter()
                    .collect();
                for exported in [false, true] {
                    let kind = if exported { "T" } else { "U" };
                    let symbol = format!("00000100 {kind} Java_exact_android_{bridge}_take");
                    assert_eq!(
                        verify(plan, false, &classes, &symbol).is_ok(),
                        required == class && required == exported,
                        "{bridge} required={required} class={class} exported={exported}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_command_ships_its_class_and_no_other_app_does() {
    let commands = [
        (
            r#"captureScreenshot("ink", "app:/tmp/a.png")"#,
            "CanvasCaptures",
            "CanvasCaptureStubKt",
        ),
        (r#"showPicker("day")"#, "ShowPickerKt", "ShowPickerStubKt"),
    ];
    for (source, _, _) in commands.into_iter().chain([(r#"focus("day")"#, "", "")]) {
        let plan = contract::compile(&format!(
            "component App:\n  action go:\n    {source}\n  view:\n    column:\n      canvas id=\"ink\" width=100 height=50\n      input id=\"day\" type=\"date\" aria-label=\"Day\"\n      button \"Go\" press=go\n"
        ))
        .unwrap();
        let ships = |classes: &[&str]| {
            let dex = ["ExactPickerHost"].iter().chain(classes);
            let dex = dex.map(|class| format!("exact.android.{class}")).collect();
            verify(&plan, false, &dex, "").is_ok()
        };
        let own = commands.iter().find(|(command, ..)| *command == source);
        assert_eq!(ships(&[]), own.is_none(), "{source}");
        for (command, class, stub) in commands {
            assert_eq!(ships(&[class]), command == source, "{source} {class}");
            let mut classes = vec![stub];
            classes.extend(own.map(|(_, class, _)| *class));
            assert!(!ships(&classes), "{source} {stub}");
        }
    }
}

#[test]
fn the_share_sheet_must_match_the_plan() {
    for (command, shares) in [
        (r#"openURL("app-settings:")"#, false),
        (r#"share(text="Hi")"#, true),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  action go:\n    {command}\n  view:\n    button \"Go\" press=go\n"
        ))
        .unwrap();
        for sheet in [false, true] {
            for exported in [false, true] {
                let classes = ["OpenUrlNative", "ShareKt"][..1 + usize::from(sheet)]
                    .iter()
                    .map(|class| format!("exact.android.{class}"))
                    .collect();
                let kind = if exported { "T" } else { "U" };
                let symbol = format!("00000100 {kind} Java_exact_android_OpenUrlNative_take");
                assert_eq!(
                    verify(&plan, false, &classes, &symbol).is_ok(),
                    sheet == shares && exported,
                    "{command} sheet={sheet} exported={exported}"
                );
            }
        }
        let mut classes = vec!["OpenUrlNative", "ShareStubKt"];
        classes.extend(shares.then_some("ShareKt"));
        let classes = classes.iter().map(|class| format!("exact.android.{class}"));
        let symbol = "00000100 T Java_exact_android_OpenUrlNative_take";
        let left = verify(&plan, false, &classes.collect(), symbol);
        assert!(left.is_err(), "{command} with a leftover stub");
    }
}

#[test]
fn root_settings_require_both_the_class_and_export_only_for_persisted_slots() {
    for persist in [false, true] {
        let marker = if persist { " persist" } else { "" };
        let plan = contract::compile(&format!(
            "component App\n  state count = 0{marker}\n  view\n    text `${{count}}`\n"
        ))
        .unwrap();
        for class in [false, true] {
            let classes = class
                .then(|| "exact.android.SettingsNative".to_owned())
                .into_iter()
                .collect();
            for kind in ["T", "U"] {
                let symbol = format!("00000100 {kind} Java_exact_android_SettingsNative_createApp");
                assert_eq!(
                    verify(&plan, false, &classes, &symbol).is_ok(),
                    persist == class && persist == (kind == "T")
                );
            }
        }
    }
}

#[test]
fn seeded_page_bridge_must_match_the_fields_android_publishes() {
    for (field, required) in [
        ("hasFocus: bool", true),
        ("visibilityState: string", true),
        ("persisted: bool, restores: number", false),
        ("platform: string", false),
    ] {
        let plan = contract::compile(&format!(
            "type Page = {{ {field} }}\ncomponent App:\n  resource page = exactPage() as shape Page\n  view:\n    text \"Hello\"\n"
        ))
        .unwrap();
        for class in [false, true] {
            let dex = class
                .then(|| "exact.android.PageNative".to_owned())
                .into_iter()
                .collect();
            for kind in ["T", "U"] {
                let symbol = format!("00000100 {kind} Java_exact_android_PageNative_set");
                assert_eq!(
                    verify(&plan, false, &dex, &symbol).is_ok(),
                    required == class && required == (kind == "T"),
                    "{field}, class={class}, symbol={kind}"
                );
            }
        }
    }
}

#[test]
fn seeded_player_bridge_must_match_the_handlers_of_a_player() {
    let dex = ["exact.android.PlayerNative".to_owned()].into();
    let symbol = "00000100 T Java_exact_android_PlayerNative_report";
    for (element, required) in [
        ("video \"assets/clip.mp4\"", false),
        ("video \"assets/clip.mp4\" pause=stop", true),
        ("audio \"assets/song.mp3\" ended=stop", true),
        ("button \"Stop\" press=stop", false),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  state on = true\n  action stop:\n    on = false\n  view:\n    {element}\n"
        ))
        .unwrap();
        let empty = Default::default();
        assert_eq!(verify(&plan, false, &empty, "").is_ok(), !required);
        assert_eq!(verify(&plan, false, &dex, symbol).is_ok(), required);
        assert!(verify(&plan, false, &dex, "").is_err());
        assert!(verify(&plan, false, &empty, symbol).is_err());
    }
}

#[test]
fn seeded_the_layer_bridge_must_match_a_plan_that_finds_points_and_opens_a_dialog() {
    let dex = ["exact.android.LayerNative".to_owned()].into();
    let symbol = "00000100 T Java_exact_android_LayerNative_show";
    let find = r#"at = elementsFromPoint(5, 5).join(" ")"#;
    let ask = "      dialog id=\"ask\" aria-label=\"Ask\":\n        text \"Ask\"\n";
    for (step, dialog, required) in [
        (find, "", false),
        (r#"at = "none""#, ask, false),
        (find, ask, true),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  state at = \"\"\n  action find:\n    {step}\n  view:\n    column:\n      button \"Find\" press=find\n{dialog}"
        ))
        .unwrap();
        let empty = Default::default();
        assert_eq!(verify(&plan, false, &empty, "").is_ok(), !required);
        assert_eq!(verify(&plan, false, &dex, symbol).is_ok(), required);
        assert!(verify(&plan, false, &dex, "").is_err());
        assert!(verify(&plan, false, &empty, symbol).is_err());
    }
}

#[test]
fn seeded_viewport_bridges_match_their_fields() {
    for (class, fields) in [
        ("MotionNative", &["prefersReducedMotion: bool"][..]),
        (
            "ScreenTurnNative",
            &[
                "orientationType: string",
                "orientationAngle: number",
                "accessibilityTextSize: bool",
            ],
        ),
        (
            "PointersNative",
            &[
                "pointer: string",
                "hover: string",
                "anyPointer: string[]",
                "anyHover: string",
            ],
        ),
    ] {
        let dex = [format!("exact.android.{class}")].into();
        let symbol = format!("00000100 T Java_exact_android_{class}_set");
        for field in ["width: number"].iter().chain(fields) {
            let required = fields.contains(field);
            let plan = contract::compile(&format!(
                "type Media = {{ {field} }}\ncomponent App:\n  resource media = exactViewport() as shape Media\n  view:\n    text \"Hello\"\n"
            ))
            .unwrap();
            let empty = Default::default();
            assert_eq!(verify(&plan, false, &empty, "").is_ok(), !required);
            assert_eq!(verify(&plan, false, &dex, &symbol).is_ok(), required);
            assert!(verify(&plan, false, &dex, "").is_err());
            assert!(verify(&plan, false, &empty, &symbol).is_err());
        }
    }
}

#[test]
fn corner_bridge_must_match_a_style_that_reads_the_display() {
    let dex = ["exact.android.CornerNative".to_owned()].into();
    let symbol = "00000100 T Java_exact_android_CornerNative_set";
    for (style, required) in [
        ("border-radius=8", false),
        // The name as the text of an app reads nothing.
        (r#"aria-label="env(-exact-display-corner-radius)""#, false),
        (
            r#"border-radius="max(8px, env(-exact-display-corner-radius, 0px))""#,
            true,
        ),
        (r#"padding="env(-exact-display-corner-radius, 0px)""#, true),
    ] {
        let source =
            format!("component App:\n  view:\n    column {style}:\n      text \"Hello\"\n");
        let plan = contract::compile(&source).unwrap();
        let empty = Default::default();
        assert_eq!(verify(&plan, false, &empty, "").is_ok(), !required);
        assert_eq!(verify(&plan, false, &dex, symbol).is_ok(), required);
        assert!(verify(&plan, false, &dex, "").is_err());
        assert!(verify(&plan, false, &empty, symbol).is_err());
    }
}

#[test]
fn app_scheme_bridge_must_match_the_set_scheme_command() {
    // Other host commands link their own bridge and none of this one.
    for (body, required, own) in [
        ("setScheme(\"dark\")", true, None),
        ("focus(\"note\")", false, None),
        (
            "openURL(\"https://example.com\")",
            false,
            Some("OpenUrlNative"),
        ),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  action go:\n    {body}\n  view:\n    button press=go:\n      text \"Go\"\n"
        ))
        .unwrap();
        for class in [false, true] {
            let dex = own
                .into_iter()
                .chain(class.then_some("SchemeNative"))
                .map(|name| format!("exact.android.{name}"))
                .collect();
            for kind in ["T", "U"] {
                let mut symbols = format!("00000100 {kind} Java_exact_android_SchemeNative_take\n");
                if let Some(own) = own {
                    symbols += &format!("00000200 T Java_exact_android_{own}_take\n");
                }
                assert_eq!(
                    verify(&plan, false, &dex, &symbols).is_ok(),
                    required == class && required == (kind == "T"),
                    "{body}, class={class}, symbol={kind}"
                );
            }
        }
    }
}

#[test]
fn an_app_keeps_only_the_sanitizers_that_it_calls() {
    let class = "exact.modules.exact_clipboard.ExactClipboardSanitizer";
    let classes = [class.to_owned()].into_iter().collect();
    let export = |method| {
        format!("00000100 T Java_exact_modules_exact_1clipboard_ExactClipboardSanitizer_{method}\n")
    };
    let html = export("sanitizeHtml") + &export("plainText");
    let png = export("sanitizePng");
    for (app, own, other) in [("sensitive", &html, &png), ("picture", &png, &html)] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../modules/packages/clipboard/tests")
            .join(app)
            .join("app.contract");
        let plan = contract::compile_path_for_build(&path, Default::default(), Some("android"))
            .unwrap()
            .compiled
            .0
            .unwrap()
            .0;
        verify(&plan, false, &classes, own).unwrap();
        assert!(verify(&plan, false, &Default::default(), own).is_err());
        for symbols in [
            own.lines().skip(1).collect(),
            format!("{own}{other}"),
            format!("{own}00000120 T exact_clipboard_buffer_free"),
        ] {
            assert!(
                verify(&plan, false, &classes, &symbols).is_err(),
                "{symbols}"
            );
        }
    }
}

#[test]
fn only_a_plan_with_an_activity_ships_its_bridge() {
    let dex = ["exact.android.LiveUpdateNative".to_owned()].into();
    let exports = ["take", "answer", "running"]
        .map(|method| format!("00000100 T Java_exact_android_LiveUpdateNative_{method}\n"))
        .concat();
    for (read, ships) in [
        ("", false),
        (
            "  resource running = exactActivities() as shape Running\n",
            true,
        ),
    ] {
        let source = format!("type Running = {{ linked: bool }}\ncomponent App:\n{read}  view:\n    text \"Hello\"\n");
        let plan = contract::compile(&source).unwrap();
        assert_eq!(
            verify(&plan, false, &dex, &exports).is_ok(),
            ships,
            "{read}"
        );
        // An app that declares no activity can still use one, and links nothing for it.
        verify(&plan, false, &Default::default(), "").unwrap();
    }
}

#[test]
fn only_a_picture_app_has_the_png_provider_in_dex() {
    for (args, pictures) in [(r#"text="Hi""#, false), (r##"files=["#card"]"##, true)] {
        let plan = contract::compile(&format!(
            "component App:\n  action go:\n    share({args})\n  view:\n    button \"Go\" id=\"card\" press=go\n"
        ))
        .unwrap();
        let mut classes = ["exact.android.OpenUrlNative", "exact.android.ShareKt"]
            .map(String::from)
            .into_iter()
            .collect();
        let symbol = "00000100 T Java_exact_android_OpenUrlNative_take";
        assert_eq!(verify(&plan, false, &classes, symbol).is_ok(), !pictures);
        classes.insert("exact.modules.exact_share.SharedPngs".into());
        assert_eq!(verify(&plan, false, &classes, symbol).is_ok(), pictures);
    }
}

#[test]
fn only_an_app_that_lends_a_file_has_the_viewer_and_its_provider() {
    let sheet = "exact.android.ShareKt";
    let pictures = "exact.modules.exact_share.SharedPngs";
    for (command, shows, also) in [
        (r#"openURL("app-settings:")"#, false, &[] as &[&str]),
        (r#"showFile("app:/data/plan.pdf")"#, true, &[]),
        (r#"share(text="Hi")"#, false, &[sheet]),
        (r##"share(files=["#go"])"##, false, &[sheet, pictures]),
        (
            r#"share(files=["app:/data/plan.pdf"])"#,
            true,
            &[sheet, pictures],
        ),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  action go:\n    {command}\n  view:\n    button(\"Go\", id=\"go\", press=go)\n"
        ))
        .unwrap();
        let symbol = "00000100 T Java_exact_android_OpenUrlNative_take";
        let bridge = "exact.android.OpenUrlNative";
        let host = "exact.android.ShowFileKt";
        let provider = "exact.modules.exact_share.ShownFiles";
        for (classes, right) in [
            (vec![bridge], !shows),
            (vec![bridge, host], false),
            (vec![bridge, provider], false),
            (vec![bridge, host, provider], shows),
            (vec![host, provider], false),
            (
                vec![bridge, host, provider, "exact.android.ShowFileStubKt"],
                false,
            ),
        ] {
            let dex = classes.iter().chain(also).map(|class| class.to_string());
            let dex = dex.collect();
            let verified = verify(&plan, false, &dex, symbol);
            assert_eq!(
                verified.is_ok(),
                right,
                "{command} {classes:?}: {verified:?}"
            );
        }
    }
}

#[test]
fn the_list_transition_stub_never_ships() {
    let plan = contract::compile("component App:\n  view:\n    box\n").unwrap();
    let dex = ["exact.android.ListTransitionsStubKt".to_owned()].into();
    assert!(verify(&plan, false, &dex, "").is_err());
}
