//! The product screen's roles and states, read through UIKit's accessibility on a simulator,
//! equal a hand-built UIKit screen of the same content before and after each state change.
#[path = "accessibility/banner.rs"]
mod banner;
#[path = "accessibility/combobox.rs"]
mod combobox;
#[cfg(target_os = "macos")]
#[path = "accessibility/control_keys.rs"]
mod control_keys;
#[path = "accessibility/duplicate.rs"]
mod duplicate;
#[path = "hourly/mod.rs"]
mod hourly;
#[path = "accessibility/status.rs"]
mod status;
#[path = "accessibility/switch_touch.rs"]
mod switch_touch;
use exact_apple_tool::{
    build::{self, Options},
    root, run,
    simulator::Simulator,
    strings, Result,
};
use std::fs;

#[path = "accessibility/group_press.rs"]
mod group_press;
#[path = "navigation_forms/observer.rs"]
mod inline_observer;
#[path = "accessibility/press_point.rs"]
mod press_point;
#[path = "accessibility/reused_modals.rs"]
mod reused_modals;

#[test]
#[ignore = "checks the ink and touch target of a standalone text button on the simulator"]
fn text_buttons_draw_and_press_with_and_without_inline_links() -> Result<()> {
    let out = tempfile::tempdir().map_err(|e| e.to_string())?;
    let source = out.path().join("app.contract");
    let mut observe = include_str!("accessibility/TextButton.swift").to_owned();
    let mut device =
        Simulator::named_for_automation(&format!("text-button-{}", std::process::id()))?;
    let body = r##"component App:
  state count = 0
  action increment:
    count = count + 1
  view:
    column padding=32 gap=24 background-color="#FFFFFF" font-size=20:
      text `Press ${count}` role="button" press=increment color="#C2185B" testId="action"
"##;
    let linked = r#"      text:
        text "Or "
        text "read" href="https://example.com/""#;
    for (app, sentence) in [("plain-text-button", ""), ("linked-text-button", linked)] {
        fs::write(&source, format!("{body}{sentence}\n")).map_err(|e| e.to_string())?;
        let product = build::build_app_core_from(
            Options {
                simulator: true,
                development: false,
                reference: false,
            },
            app,
            &source,
        )?;
        inline_observer::install(&device.id, &product.bundle)?;
        observe = observe.replace(app, &product.identifier);
    }
    inline_observer::observe(&device.id, out.path(), &observe, "TextButton")?;
    device.delete()
}

#[test]
#[ignore = "toggles button titles in two languages and text sizes on a simulator"]
fn a_button_keeps_the_width_of_the_longest_title_it_names() -> Result<()> {
    let out = tempfile::tempdir().map_err(|e| e.to_string())?;
    let source = root().join("apple/tool/tests/accessibility/sizing-titles.contract");
    let options = Options {
        simulator: true,
        development: false,
        reference: false,
    };
    let product = build::build_app_core_from(options, "sizing-titles", &source)?;
    let mut device =
        Simulator::named_for_automation(&format!("sizing-titles-{}", std::process::id()))?;
    inline_observer::install(&device.id, &product.bundle)?;
    let observe = include_str!("accessibility/SizingTitles.swift")
        .replace("sizing-titles", &product.identifier);
    inline_observer::observe(&device.id, out.path(), &observe, "SizingTitles")?;
    device.delete()
}

#[test]
#[ignore = "holds a row on a simulator and looks at the children that it names"]
fn a_held_row_shows_the_press_of_the_children_it_names() -> Result<()> {
    let out = tempfile::tempdir().map_err(|e| e.to_string())?;
    let source = root().join("apple/tool/tests/accessibility/child-press.contract");
    let options = Options {
        simulator: true,
        development: false,
        reference: false,
    };
    let product = build::build_app_core_from(options, "child-press", &source)?;
    let mut device =
        Simulator::named_for_automation(&format!("child-press-{}", std::process::id()))?;
    inline_observer::install(&device.id, &product.bundle)?;
    let observe =
        include_str!("accessibility/ChildPress.swift").replace("child-press", &product.identifier);
    inline_observer::observe(&device.id, out.path(), &observe, "ChildPress")?;
    device.delete()
}

#[test]
#[ignore = "compares stacked buttons with UIKit's own on a simulator"]
fn a_native_button_that_stacks_two_texts_shows_uikits_subtitle() -> Result<()> {
    let out = tempfile::tempdir().map_err(|e| e.to_string())?;
    let source = root().join("apple/tool/tests/accessibility/subtitle.contract");
    let options = Options {
        simulator: true,
        development: false,
        reference: false,
    };
    let product = build::build_app_core_from(options, "button-subtitle", &source)?;
    let mut device =
        Simulator::named_for_automation(&format!("button-subtitle-{}", std::process::id()))?;
    inline_observer::install(&device.id, &product.bundle)?;
    let observe = include_str!("accessibility/Subtitle.swift")
        .replace("button-subtitle", &product.identifier);
    inline_observer::observe(&device.id, out.path(), &observe, "Subtitle")?;
    device.delete()
}

#[test]
#[ignore = "samples UIKit controls in light and dark appearances on a simulator"]
fn forma_accent_tints_native_controls() -> Result<()> {
    let product = build::build_app_core_from(
        Options {
            simulator: true,
            development: false,
            reference: false,
        },
        "control-tint",
        &root().join("apple/tool/tests/accessibility/tint/app.contract"),
    )?;
    let out = tempfile::tempdir().map_err(|error| error.to_string())?;
    let mut device =
        Simulator::named_for_automation(&format!("control-tint-{}", std::process::id()))?;
    inline_observer::install(&device.id, &product.bundle)?;
    let observe =
        include_str!("accessibility/tint/Observe.swift").replace("BUNDLE_ID", &product.identifier);
    inline_observer::observe(&device.id, out.path(), &observe, "Tint")?;
    device.delete()
}

// LLP 1172.020 E3
#[test]
#[ignore = "drags a slider and samples the controls that it recolours on a simulator"]
fn an_accent_that_follows_a_dial_tints_native_controls() -> Result<()> {
    let options = Options {
        simulator: true,
        development: false,
        reference: false,
    };
    let source = root().join("apple/tool/tests/accessibility/accent_dial/app.contract");
    let product = build::build_app_core_from(options, "accent-dial", &source)?;
    let out = tempfile::tempdir().map_err(|error| error.to_string())?;
    let mut device =
        Simulator::named_for_automation(&format!("accent-dial-{}", std::process::id()))?;
    inline_observer::install(&device.id, &product.bundle)?;
    let observe = include_str!("accessibility/accent_dial/Observe.swift")
        .replace("BUNDLE_ID", &product.identifier);
    inline_observer::observe(&device.id, out.path(), &observe, "AccentDial")?;
    device.delete()
}

#[test]
#[ignore = "taps a grouped setting through its label and its UIKit control"]
fn setting_labels_activate_native_controls() -> Result<()> {
    observe_controls(
        "setting-labels",
        "apps/navigation-forms/app.contract",
        false,
        include_str!("accessibility/SettingLabels.swift"),
        "Settings",
    )
}

#[test]
#[ignore = "focuses an unstyled field from its title through XCTest"]
fn a_plain_label_focuses_its_field() -> Result<()> {
    observe_controls(
        "plain-label",
        "apple/tool/tests/accessibility/plain-label.contract",
        false,
        include_str!("accessibility/PlainLabel.swift"),
        "PlainLabel",
    )
}

#[test]
#[ignore = "reads list rows whose source label is drawn above the title through XCTest"]
fn a_row_reads_its_title_before_the_label_drawn_above_it() -> Result<()> {
    observe_controls(
        "title-first",
        "apple/tool/tests/accessibility/title-first.contract",
        false,
        include_str!("accessibility/TitleFirst.swift"),
        "TitleFirst",
    )
}

#[test]
#[ignore = "taps around the bounds of UIKit switches through XCTest"]
fn a_switch_takes_a_tap_in_its_44_points() -> Result<()> {
    observe_controls(
        "switch-target",
        "apple/tool/tests/accessibility/switch-target.contract",
        true,
        include_str!("accessibility/SwitchTarget.swift"),
        "SwitchTarget",
    )
}

#[test]
#[ignore = "taps around a UIKit switch in an app without appearance styles through XCTest"]
fn a_plain_app_gives_its_switch_the_same_target() -> Result<()> {
    observe_controls(
        "plain-switch",
        "apple/tool/tests/accessibility/plain-switch.contract",
        false,
        include_str!("accessibility/PlainSwitch.swift"),
        "PlainSwitch",
    )
}

#[test]
#[ignore = "moves the controls of a signed-out account app through XCTest"]
fn an_account_app_hears_its_native_controls() -> Result<()> {
    let name = "account-controls";
    let source = root().join("apple/tool/tests/accessibility/account-controls/app.contract");
    let observer = include_str!("accessibility/AccountControls.swift");
    let options = Options {
        simulator: true,
        development: false,
        reference: false,
    };
    let product = build::build_app_from(options, name, &source)?;
    observe_product(name, &product, observer, "AccountControls")
}

#[test]
#[ignore = "scrolls from the title of a grouped control through XCTest"]
fn scrolling_a_label_cancels_its_press() -> Result<()> {
    observe_controls(
        "label-scroll",
        "apple/tool/tests/accessibility/label-scroll.contract",
        false,
        include_str!("accessibility/LabelScroll.swift"),
        "LabelScroll",
    )
}

#[test]
#[ignore = "holds hardware keys through XCTest"]
fn a_page_hears_the_release_of_the_key_it_heard() -> Result<()> {
    observe_controls(
        "key-release",
        "apple/tool/tests/accessibility/key-release.contract",
        false,
        include_str!("accessibility/KeyRelease.swift"),
        "KeyRelease",
    )
}

#[test]
#[ignore = "pinches and drags a canvas that Rust draws through XCTest"]
fn a_surface_hears_fingers_and_reads_as_one_element() -> Result<()> {
    let app = tempfile::tempdir().map_err(|error| error.to_string())?;
    let meter = root().join("apps/surface-meter");
    let manifest = format!(
        "[package]\nname = \"surface-access\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\
         [lib]\npath = \"lib.rs\"\n[dependencies]\nmeter-view = {{ path = {meter:?} }}\n"
    );
    let config = r#"{ "app": { "id": "org.example.surface.access", "name": "Surface" }, "surfaces": { "meter": "meter_view::Meter" } }"#;
    for (name, text) in [
        ("lib.rs", ""),
        ("Cargo.toml", &manifest),
        ("app.json", config),
        (
            "app.contract",
            include_str!("accessibility/surface.contract"),
        ),
    ] {
        fs::write(app.path().join(name), text).map_err(|error| error.to_string())?;
    }
    observe_controls(
        "surface-access",
        app.path().join("app.contract").to_str().unwrap(),
        true,
        include_str!("accessibility/Surface.swift"),
        "Surface",
    )
}

#[test]
#[ignore = "presses the corners of a rounded UIKit button through XCTest"]
fn a_rounded_clip_shapes_where_a_button_is_pressed() -> Result<()> {
    observe_controls(
        "hit-shape",
        "apple/tool/tests/accessibility/hit-shape.contract",
        false,
        include_str!("accessibility/HitShape.swift"),
        "HitShape",
    )
}

#[test]
#[ignore = "reads and taps UIKit buttons that show a spinner or have a hit slop through XCTest"]
fn a_native_button_shows_a_spinner_and_takes_taps_in_its_slop() -> Result<()> {
    observe_controls(
        "button-states",
        "apple/tool/tests/accessibility/button-states.contract",
        false,
        include_str!("accessibility/ButtonStates.swift"),
        "ButtonStates",
    )
}

#[test]
#[ignore = "compares buttons too narrow for their title with UIKit's own at three text sizes"]
fn a_button_too_narrow_for_its_title_grows_to_the_lines_it_needs() -> Result<()> {
    observe_controls(
        "wrapped-title",
        "apple/tool/tests/accessibility/wrapped-title.contract",
        false,
        include_str!("accessibility/WrappedTitle.swift"),
        "WrappedTitle",
    )
}

#[test]
#[ignore = "reads the pixels of narrow UIKit buttons and taps them through XCTest"]
fn a_title_shrinks_to_its_limit_and_grows_back() -> Result<()> {
    observe_controls(
        "title-fit",
        "apple/tool/tests/accessibility/title-fit.contract",
        false,
        include_str!("accessibility/TitleFit.swift"),
        "TitleFit",
    )
}

#[test]
#[ignore = "turns a UIKit page from left to right while a field has the focus"]
fn a_changed_direction_keeps_the_focus_the_words_and_the_scroll_place() -> Result<()> {
    observe_controls(
        "turned",
        "apple/tool/tests/accessibility/turned.contract",
        false,
        include_str!("accessibility/Turned.swift"),
        "Turned",
    )
}

#[test]
#[ignore = "drags UIKit sliders and reads the pixels of controls in both directions"]
fn controls_begin_at_the_side_at_which_lines_begin() -> Result<()> {
    observe_controls(
        "mirrored",
        "apple/tool/tests/accessibility/mirrored.contract",
        false,
        include_str!("accessibility/Mirrored.swift"),
        "Mirrored",
    )
}

#[test]
#[ignore = "types in a search field and presses controls in a list box, log, grid and dialog through XCTest"]
fn search_and_widget_roles_name_their_groups_and_keep_their_controls() -> Result<()> {
    observe_controls(
        "widget-roles",
        "apple/tool/tests/accessibility/widget-roles.contract",
        false,
        include_str!("accessibility/WidgetRoles.swift"),
        "WidgetRoles",
    )
}

#[test]
#[ignore = "opens the menu of a UIKit select through XCTest"]
fn the_options_of_a_select_say_their_accessible_names() -> Result<()> {
    observe_controls(
        "select-options",
        "apple/tool/tests/accessibility/select-options.contract",
        false,
        include_str!("accessibility/SelectOptions.swift"),
        "SelectOptions",
    )
}

#[test]
#[ignore = "drags a UIKit radio group and reads its buttons through XCTest"]
fn radio_segments_follow_their_buttons_across_rotation_and_remount() -> Result<()> {
    observe_controls(
        "radio-access",
        "apple/tool/tests/accessibility/radio.contract",
        true,
        include_str!("accessibility/RadioSnapshot.swift"),
        "Radio",
    )
}

fn observe_controls(
    name: &str,
    entry: &str,
    development: bool,
    observer: &str,
    prefix: &str,
) -> Result<()> {
    let product = build::build_app_core_from(
        Options {
            simulator: true,
            development,
            reference: false,
        },
        name,
        &root().join(entry),
    )?;
    observe_product(name, &product, observer, prefix)
}

fn observe_product(
    name: &str,
    product: &build::Product,
    observer: &str,
    prefix: &str,
) -> Result<()> {
    let out = tempfile::tempdir().map_err(|error| error.to_string())?;
    let mut device = Simulator::named_for_automation(&format!("{name}-{}", std::process::id()))?;
    let result = (|| -> Result<()> {
        inline_observer::install(&device.id, &product.bundle)?;
        let observe = observer.replace("BUNDLE_ID", &product.identifier);
        inline_observer::observe(&device.id, out.path(), &observe, prefix)?;
        Ok(())
    })();
    let deleted = device.delete();
    result?;
    deleted
}

#[test]
#[ignore = "reads the fields owned by a search bar and an alert on a simulator"]
fn native_editors_keep_their_descriptions() -> Result<()> {
    let product = build::build_app_core_from(
        Options {
            simulator: true,
            development: true,
            reference: false,
        },
        "editor-hints",
        &root().join("apple/tool/tests/accessibility/editor-hints.contract"),
    )?;
    let mut device =
        Simulator::named_for_automation(&format!("editor-hints-{}", std::process::id()))?;
    device.install(&product)?;
    let report = device.launch_once(
        &product,
        "accessibility.json",
        &["--accessibility-suite", "--editor-hints"],
    )?;
    eprintln!("{report}");
    assert_eq!(report["failures"], serde_json::json!([]), "{report}");
    assert_eq!(
        report["steps"],
        serde_json::json!([
            {"text": "Bags", "hint": "Find products"},
            {"text": "Blue", "hint": "Enter a color"}
        ])
    );
    device.delete()
}

#[test]
#[ignore = "searches UIKit's custom rotor on a simulator"]
fn rotor_follows_current_rows() -> Result<()> {
    assert_eq!(
        accessibility_steps("a-rotor")?,
        serde_json::json!([
            {"next":"B","previous":"A","presses":"Presses 0"},
            {"next":"C","previous":"A","presses":"Presses 0"},
            {"next":"C","previous":"A","presses":"Presses 0"}
        ])
    );
    Ok(())
}

#[test]
#[ignore = "searches beyond the mounted list window on a simulator"]
fn rotor_seeks_without_scroll_handlers() -> Result<()> {
    assert_eq!(
        accessibility_steps("a-rotor-quiet")?,
        serde_json::json!([{"overscan":true,"distant":true,"tail":true,"previous":true,"clamped":true}])
    );
    Ok(())
}

#[test]
#[ignore = "searches beyond the mounted list window on a simulator"]
fn rotor_seeks_unmounted_rows() -> Result<()> {
    assert_eq!(
        accessibility_steps("a-rotor-window")?,
        serde_json::json!([
            {"next":"C","previous":"B","state":"Presses 0 picked none count 2000"},
            {"previousWon":true,"superseded":true},
            {"moved":true,"cancelled":true},
            {"removed":true,"state":"Presses 0 picked none count 1999"}
        ])
    );
    Ok(())
}

#[test]
#[ignore = "searches from a pushed page and a presented sheet on a simulator"]
fn rotor_follows_the_presentation() -> Result<()> {
    assert_eq!(
        accessibility_steps("a-rotor-pages")?,
        serde_json::json!([
            {"name":"\nPage %","next":true,"previous":true},
            {"name":"Sheet","next":true,"previous":true},
        ])
    );
    Ok(())
}

#[test]
#[ignore = "runs VoiceOver list actions and answers native alerts on a simulator"]
fn list_actions_return_to_the_surviving_row() -> Result<()> {
    assert_eq!(
        accessibility_steps("list-menu")?,
        serde_json::json!([{"focus":"B"}, {"focus":"C"}, {"focus":"C"}, {"focus":"C"}])
    );
    Ok(())
}

#[test]
#[ignore = "asks the native scroll delegate for the status on the iOS simulator"]
fn scroll_status_follows_the_destination() -> Result<()> {
    assert_eq!(
        accessibility_steps("scroll-status")?,
        serde_json::json!([{"statuses": ["", "March 2027", "February", ""], "row": "July"}])
    );
    Ok(())
}

/// Runs the checks of one fixture in its app, and gives what they recorded.
fn accessibility_steps(app: &str) -> Result<serde_json::Value> {
    let product = build::build_app_core_from(
        Options {
            simulator: true,
            development: true,
            reference: false,
        },
        app,
        &root().join(if app == "a-rotor" {
            "apps/apple-list/a-rotor.contract".to_owned()
        } else if app == "list-menu" {
            "apple/tool/tests/gestures/list-menu/app.contract".to_owned()
        } else {
            format!("apple/tool/tests/accessibility/{app}.contract")
        }),
    )?;
    let mut device = Simulator::named_for_automation(&format!("{app}-{}", std::process::id()))?;
    let report = device.install(&product).and_then(|()| {
        let arguments = ["--accessibility-suite", &format!("--{app}")];
        if app == "collection-items" {
            let seed = [arguments, ["--applier-seed", "tab-without-selected"]].concat();
            let without_selection = device.launch_once(&product, "accessibility.json", &seed)?;
            assert_eq!(
                without_selection["steps"][0]["selected"],
                serde_json::json!([])
            );
        }
        device.launch_once(&product, "accessibility.json", &arguments)
    });
    device.delete()?;
    let report = report?;
    eprintln!("{report}");
    assert_eq!(report["failures"], serde_json::json!([]), "{report}");
    Ok(report["steps"].clone())
}

#[test]
#[ignore = "resizes a native radio picker on the simulator"]
fn radio_picker_keeps_its_selection_and_control_when_resized() -> Result<()> {
    assert_eq!(
        accessibility_steps("radio-size")?.as_array().unwrap().len(),
        5
    );
    Ok(())
}

#[test]
#[ignore = "activates a list box option through UIKit on a simulator"]
fn collection_items_expose_their_names_states_and_press() -> Result<()> {
    assert_eq!(
        accessibility_steps("collection-items")?,
        serde_json::json!([{"selected":["Banana"]}, {"selected":["Cherry"]}])
    );
    Ok(())
}

#[test]
#[ignore = "asks UIKit for the next page and reads its selectable paragraphs on a simulator"]
fn reading_turns_once_and_stops_at_the_last_page() -> Result<()> {
    let page = |n: u32, next: bool| {
        let resume =
            serde_json::json!({"first": format!("Page {n}"), "scrolled": true, "settled": true});
        serde_json::json!({
            "resumed": if n == 1 { vec![] } else { vec![resume] },
            "paragraphs": [format!("Page {n}"), format!("Last line of page {n}")],
            "hidden": [n == 3, n == 3, n < 3, n < 3],
            "turns": [false, next], "accepted": next, "presses": u32::from(next),
        })
    };
    assert_eq!(
        accessibility_steps("page-turn")?,
        serde_json::json!([page(1, true), page(2, true), page(3, false)])
    );
    Ok(())
}

#[test]
#[ignore = "taps Next without asking UIKit for a fresh tree on a simulator"]
fn reading_keeps_the_mark_current_after_a_tap() -> Result<()> {
    assert_eq!(
        accessibility_steps("page-turn-manual")?,
        serde_json::json!([
            {"last":"Last line of page 1", "marked":true},
            {"last":"Last line of page 2", "marked":true},
            {"last":"Last line of page 3", "marked":false},
        ])
    );
    Ok(())
}

#[test]
#[ignore = "turns from a pushed page and an undimmed sheet on a simulator"]
fn reading_turns_in_the_front_page() -> Result<()> {
    assert_eq!(
        accessibility_steps("page-turn-routes")?,
        serde_json::json!([
            {"first":"Reader 2", "scrolled":true, "settled":true},
            {"first":"Sheet 2", "scrolled":true, "settled":true},
        ])
    );
    Ok(())
}

#[test]
#[ignore = "loads a page while a clock updates the scene on a simulator"]
fn reading_waits_for_the_page_through_a_clock_tick() -> Result<()> {
    assert_eq!(
        accessibility_steps("page-turn-delay")?,
        serde_json::json!([
            {"first":"Page 2", "scrolled":true, "settled":true},
            {"first":"Page 3", "scrolled":true, "settled":true},
        ])
    );
    Ok(())
}

#[test]
#[ignore = "resolves Magic Tap and Escape in a presented UIKit stack"]
fn system_actions_follow_the_presentation() -> Result<()> {
    assert_eq!(
        accessibility_steps("system-actions")?,
        serde_json::json!([
            {"magic": false}, {"magic": false}, {"magic": true}, {"magic": false},
            {"magic": false}, {"magic": false}, {"escape": false}, {"escape": false},
            {"magic": true}, {"escape": true}, {"escape": false}, {"magic": false},
            {"magic": false}, {"magic": true}, {"magic": true}
        ])
    );
    Ok(())
}

#[test]
#[ignore = "sends UIKit's accessibility focus notification on a simulator"]
fn a_group_hears_when_voiceover_comes_and_goes() -> Result<()> {
    let step = |heard: &str| serde_json::json!({"heard": heard, "editing": true, "selected": 9});
    assert_eq!(
        accessibility_steps("access-focus")?,
        serde_json::json!([
            step(""),
            step("reader+ bar+ "),
            step("reader+ bar+ bar- "),
            step("reader+ bar+ bar- bar+ "),
            step("reader+ bar+ bar- bar+ bar- reader- "),
            step("reader+ bar+ bar- bar+ bar- reader- reader+ bar+ "),
            step("reader+ bar+ bar- bar+ bar- reader- reader+ bar+ bar- reader- "),
        ])
    );
    Ok(())
}

#[test]
#[ignore = "reads the names that Voice Control takes for a button on a simulator"]
fn a_button_takes_other_spoken_names() -> Result<()> {
    let step = |names: &[&str], voice: &str, text: &str| {
        serde_json::json!({
            "names": [names, ["Plain names"], []],
            "voice": voice, "hint": "Word audio", "bare": true, "text": text,
        })
    };
    let first = ["Play pronunciation", "Listen, now: 100%", "もう一度"];
    assert_eq!(
        accessibility_steps("input-labels")?,
        serde_json::json!([
            step(&first, "Play pronunciation", "0 presses"),
            step(&["Stop"], "Stop", "1 presses"),
            step(&[], "Stop", "1 presses"),
        ])
    );
    Ok(())
}

#[test]
#[ignore = "reads the value of a button beside its name on a simulator"]
fn a_button_has_a_value_beside_its_name() -> Result<()> {
    let step = |edit: &str, meaning: &str, save: &str| {
        serde_json::json!({
            "values": [edit, meaning, save, "none", edit],
            "names": ["Edit reading for 生", "Edit meaning", "Save", "Next", "Preview"],
        })
    };
    assert_eq!(
        accessibility_steps("button-value")?,
        serde_json::json!([
            step("せい", "raw", "Draft"),
            step("なま, 100%", "none", "Draft"),
            step("none", "none", "Draft"),
            // The words of the spinner stand in for the value until it stops.
            step("none", "none", "Saving"),
            step("none", "none", "Draft"),
        ])
    );
    Ok(())
}

#[test]
#[ignore = "reads where VoiceOver's touch starts in a control on a simulator"]
fn a_control_places_the_touch_of_voiceover() -> Result<()> {
    let step = |share: u32, width: u32, text: &str| {
        // The place in the plain text is later no point, so the touch returns to the middle.
        let take = if share > 50 { [0, 20] } else { [50, 10] };
        serde_json::json!({
            "points": [[share, 24], [100, 8], take, [50, 22]],
            "width": width, "text": text, "route": [true, true],
        })
    };
    assert_eq!(
        accessibility_steps("activation-point")?,
        serde_json::json!([
            step(80, 240, "0 presses, detail -1"),
            // The press has no pointer, so its detail is zero.
            step(80, 240, "1 presses, detail 0"),
            step(25, 240, "1 presses, detail 0"),
            step(25, 120, "1 presses, detail 0"),
        ])
    );
    Ok(())
}

#[test]
#[ignore = "activates inline controls in UIKit and taps the displayed words through XCTest"]
fn inline_controls_follow_their_words_across_reflow() -> Result<()> {
    let fixture = root().join("apple/tool/tests/accessibility/inline.contract");
    let product = build::build_app_core_from(
        Options {
            simulator: true,
            development: true,
            reference: false,
        },
        "inline-access",
        &fixture,
    )?;
    let out = tempfile::tempdir().map_err(|error| error.to_string())?;
    let mut device =
        Simulator::named_for_automation(&format!("inline-access-{}", std::process::id()))?;
    let result = (|| -> Result<()> {
        inline_observer::install(&device.id, &product.bundle)?;
        let mut read = |seed: &str| -> Result<serde_json::Value> {
            let path = device.documents(&product)?.join("accessibility.json");
            let _ = fs::remove_file(path);
            let arguments = [
                "--accessibility-suite",
                "--inline-controls",
                "--applier-seed",
                seed,
            ];
            let pid = device.start(&product, &arguments)?;
            let report = device.tree(&product, "accessibility.json", pid);
            device.stop(pid)?;
            report
        };
        let report = read("control")?;
        eprintln!("{report}");
        assert_eq!(report["failures"], serde_json::json!([]), "{report}");
        assert_eq!(report["steps"].as_array().unwrap().len(), 3, "{report}");
        // The third step replaces the button that the sentence names.
        let stale = read("keeps-first-action-button")?;
        assert_eq!(
            stale["failures"],
            serde_json::json!([
                r#"Message offers ["Unpin"] at step 2"#,
                r#"Move a offers ["Move down"] at step 2"#,
                "actions [[], []] at step 2"
            ])
        );
        let stale = read("keeps-first-spoken")?;
        assert_eq!(
            stale["failures"],
            serde_json::json!([
                r#"the card reads 猫, Cat with ["Seen: 12 times"] at step 1"#,
                "the box reads <Say cat> at step 1"
            ])
        );
        let observe = include_str!("accessibility/InlineSnapshot.swift")
            .replace("BUNDLE_ID", &product.identifier);
        inline_observer::observe(&device.id, out.path(), &observe, "Inline")?;
        Ok(())
    })();
    let deleted = device.delete();
    result?;
    deleted
}

#[test]
#[ignore = "taps the displayed words of shaped paragraphs through XCTest"]
fn a_shaped_paragraph_keeps_the_controls_among_its_words() -> Result<()> {
    // One balanced text gives every paragraph of the app the shaped renderer.
    let source = include_str!("accessibility/inline.contract").replace(
        "    column padding=32 gap=16:\n",
        "    column padding=32 gap=16:\n      text \"Balanced\" text-wrap=\"balance\"\n",
    );
    let out = tempfile::tempdir().map_err(|error| error.to_string())?;
    let fixture = out.path().join("app.contract");
    fs::write(&fixture, source).map_err(|error| error.to_string())?;
    let options = Options {
        simulator: true,
        development: true,
        reference: false,
    };
    let product = build::build_app_core_from(options, "inline-shaped", &fixture)?;
    let mut device =
        Simulator::named_for_automation(&format!("inline-shaped-{}", std::process::id()))?;
    let observe = include_str!("accessibility/InlineSnapshot.swift")
        .replace("BUNDLE_ID", &product.identifier);
    let result = inline_observer::install(&device.id, &product.bundle)
        .and_then(|()| inline_observer::observe(&device.id, out.path(), &observe, "Inline"));
    let deleted = device.delete();
    result?;
    deleted
}

#[test]
#[ignore = "opens a disclosure in UIKit and through XCTest's taps on a simulator"]
fn a_disclosure_speaks_its_state_and_gives_up_the_keyboard() -> Result<()> {
    let product = build::build_app_core_from(
        Options {
            simulator: true,
            development: true,
            reference: false,
        },
        "disclosure-access",
        &root().join("apple/tool/tests/accessibility/disclosure.contract"),
    )?;
    let out = tempfile::tempdir().map_err(|error| error.to_string())?;
    let mut device =
        Simulator::named_for_automation(&format!("disclosure-access-{}", std::process::id()))?;
    let result = (|| -> Result<()> {
        inline_observer::install(&device.id, &product.bundle)?;
        let report = device.launch_once(
            &product,
            "accessibility.json",
            &["--accessibility-suite", "--disclosure"],
        )?;
        eprintln!("{report}");
        assert_eq!(report["failures"], serde_json::json!([]), "{report}");
        let step = |label: i32| {
            serde_json::json!({
                "states": [label, 2, label, 0],
                "traits": true,
                "trails": [true, true],
                "mirrored": [false, true],
                "inset": true
            })
        };
        assert_eq!(report["steps"], serde_json::json!([step(2), step(1)]));
        let observe = include_str!("accessibility/Disclosure.swift")
            .replace("BUNDLE_ID", &product.identifier);
        inline_observer::observe(&device.id, out.path(), &observe, "Disclosure")?;
        Ok(())
    })();
    let deleted = device.delete();
    result?;
    deleted
}

#[test]
#[ignore = "builds the product screen and presents it on a dedicated simulator"]
fn the_product_screen_reads_as_a_hand_built_uikit_screen_through_each_state_change() -> Result<()> {
    hourly::catalogue(true)?;
    let options = Options {
        simulator: true,
        development: true,
        reference: false,
    };
    let product = build::build_app(options, "product-tabs")?;
    let resident = build::build_resident_from(
        "accessibility",
        &root().join("target/accessibility-resident"),
        &root().join("apps/product-tabs/app.contract"),
    )?;
    let mut device = Simulator::named(&format!("accessibility-{}", std::process::id()))?;
    let result = (|| -> Result<()> {
        for (kind, product) in [("app", &product), ("resident", &*resident)] {
            device.install(product)?;
            let out = root().join("target/accessibility");
            fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            // Each seed mutates one behaviour the presenter claims; the check must name it.
            for (seed, refusal) in [
                ("control", ""),
                ("steals-inline-dialog", "tree after Delete item"),
                ("modal-without-name", "announcements:"),
                ("tab-without-selected", "tree first revision"),
                ("recreates-on-state", "identity after Reviews"),
                ("hidden-reachable", "tree after Hide promo"),
                ("dialog-behind-reachable", "tree after Delete item"),
                ("container-swallows", "tree first revision"),
                ("progress-keeps-value", "tree after Upload more"),
            ] {
                let report = device.documents(product)?.join("accessibility.json");
                let _ = fs::remove_file(&report);
                let socket = socket_path("product");
                let witness = root().join("target/accessibility-witness");
                let _ = fs::remove_file(&socket);
                let pid = device.start(
                    product,
                    &[
                        "--accessibility-suite",
                        "--applier-seed",
                        seed,
                        "--host-socket",
                        socket.to_str().unwrap(),
                        "--host-witness",
                        witness.to_str().unwrap(),
                    ],
                )?;
                let _stream = if kind == "resident" {
                    Some(open_resident(pid, "product")?)
                } else {
                    None
                };
                let row = device.tree(product, "accessibility.json", pid)?;
                device.stop(pid)?;
                fs::write(
                    out.join(format!("{kind}-{seed}.json")),
                    serde_json::to_vec_pretty(&row).unwrap(),
                )
                .map_err(|e| e.to_string())?;
                let failures: Vec<String> = row["failures"]
                    .as_array()
                    .ok_or("the report has no failures")?
                    .iter()
                    .map(|f| f.as_str().unwrap_or_default().to_string())
                    .collect();
                eprintln!("{kind} {seed}: {failures:?}");
                if refusal.is_empty() {
                    assert!(failures.is_empty(), "control: {failures:#?}");
                    assert_eq!(
                        row["steps"].as_array().map(Vec::len),
                        Some(11),
                        "every state compared"
                    );
                } else {
                    assert!(
                        failures.iter().any(|f| f.starts_with(refusal)),
                        "seed {seed} escaped: {failures:#?}"
                    );
                }
            }
        }
        Ok(())
    })();
    let deleted = device.delete();
    result?;
    deleted
}

/// Selection by use, read from the device link maps: the fixture links the reader of state and its publisher; hello links neither
/// (the device ratchet holds hello's bytes).
#[test]
#[ignore = "links the product screen's device product from the prepared catalogue"]
fn the_product_screen_links_the_reader_of_state_and_hello_does_not() -> Result<()> {
    hourly::catalogue(false)?;
    let live = |map: &str, symbol: &str| {
        map.lines()
            .any(|l| l.ends_with(symbol) && !l.starts_with("<<dead>>"))
    };
    let options = Options {
        simulator: false,
        development: false,
        reference: false,
    };
    let hello = build::build(options)?;
    let product = build::build_app(options, "product-tabs")?;
    let map = |p: &build::Product| {
        String::from_utf8_lossy(&fs::read(p.bundle.parent().unwrap().join("link.map")).unwrap())
            .into_owned()
    };
    for symbol in ["_exact_links_accessibility_walk"] {
        assert!(live(&map(&product), symbol), "the fixture links {symbol}");
        assert!(!live(&map(&hello), symbol), "hello links {symbol}");
    }
    let source = mixed_source()?;
    let mixed = build::build_app_from(options, "image-accessibility", &source)?;
    let images = build::build_app(options, "apple-images")?;
    for (product, expected) in [(&mixed, true), (&images, false), (&hello, false)] {
        assert_eq!(
            live(&map(product), "_exact_images_clock_shown_take_accessible"),
            expected
        );
    }
    eprintln!(
        "mixed device: executable {} bytes, bundle {} bytes; state reader selected by use",
        mixed.executable_bytes, mixed.bundle_bytes
    );
    eprintln!(
        "product-tabs: executable {} bytes, bundle {} bytes",
        product.executable_bytes, product.bundle_bytes
    );
    eprintln!(
        "hello: executable {} bytes, bundle {} bytes",
        hello.executable_bytes, hello.bundle_bytes
    );
    Ok(())
}

fn socket_path(fixture: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!(
        "accessibility-{fixture}-{}.sock",
        std::process::id()
    ))
}

#[test]
fn the_resident_accessibility_socket_names_its_fixture() {
    let expected = format!("accessibility-products-{}.sock", std::process::id());
    let path = socket_path("products");
    assert_eq!(
        path.file_name().and_then(|name| name.to_str()),
        Some(expected.as_str())
    );
}

fn open_resident(_pid: i32, fixture: &str) -> Result<std::os::unix::net::UnixStream> {
    use std::{
        io::{BufRead, BufReader, Write},
        os::unix::net::UnixStream,
        time::{Duration, Instant},
    };
    let until = Instant::now() + Duration::from_secs(30);
    let mut stream = loop {
        match UnixStream::connect(socket_path(fixture)) {
            Ok(s) => break s,
            Err(e) if Instant::now() >= until => return Err(e.to_string().into()),
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    };
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .map_err(|e| e.to_string())?;
    stream
        .write_all(b"{\"open\":\"/\"}\n")
        .map_err(|e| e.to_string())?;
    let mut reply = String::new();
    BufReader::new(&mut stream)
        .read_line(&mut reply)
        .map_err(|e| e.to_string())?;
    let value: serde_json::Value = serde_json::from_str(&reply).map_err(|e| e.to_string())?;
    assert!(value.get("error").is_none(), "{value}");
    Ok(stream)
}

#[test]
#[ignore = "presents an image inside a tab panel in release and in the shared development host"]
fn images_and_accessibility_share_the_published_state() -> Result<()> {
    let source = mixed_source()?;
    let release = build::build_app_from(
        Options {
            simulator: true,
            development: false,
            reference: false,
        },
        "image-accessibility",
        &source,
    )?;
    let resident = build::build_resident_from(
        "mixed",
        &root().join("target/image-accessibility-resident"),
        &source,
    )?;
    let mut device = Simulator::named(&format!("image-accessibility-{}", std::process::id()))?;
    let result = (|| -> Result<()> {
        for (kind, product) in [("release", &release), ("resident", &*resident)] {
            device.install(product)?;
            for seed in if kind == "release" {
                vec!["control"]
            } else {
                vec!["control", "tab-without-selected"]
            } {
                let report = device.documents(product)?.join("image-accessibility.json");
                let _ = fs::remove_file(&report);
                let socket = socket_path("images");
                let _ = fs::remove_file(&socket);
                let witness = root().join("target/mixed-witness");
                let pid = device.start(
                    product,
                    &[
                        "--image-accessibility-suite",
                        "--applier-seed",
                        seed,
                        "--host-socket",
                        socket.to_str().unwrap(),
                        "--host-witness",
                        witness.to_str().unwrap(),
                    ],
                )?;
                let _stream = if kind == "resident" {
                    Some(open_resident(pid, "images")?)
                } else {
                    None
                };
                let row = device.tree(product, "image-accessibility.json", pid)?;
                device.stop(pid)?;
                eprintln!("mixed {kind} {seed}: {row}");
                if seed == "control" {
                    assert_eq!(row["failures"], serde_json::json!([]));
                    assert_eq!(row["steps"].as_array().unwrap().len(), 2);
                } else {
                    assert!(row["failures"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|s| s.as_str().unwrap().contains("tab selected")));
                }
                // Created here: no other test may be assumed to have run first.
                fs::create_dir_all(root().join("target/lane")).map_err(|e| e.to_string())?;
                fs::write(
                    root().join(format!("target/lane/mixed-{kind}-{seed}.json")),
                    serde_json::to_vec_pretty(&row).unwrap(),
                )
                .map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    })();
    let deleted = device.delete();
    result?;
    deleted
}

fn mixed_source() -> Result<std::path::PathBuf> {
    let source = root().join("target/image-accessibility-source");
    fs::create_dir_all(&source).map_err(|e| e.to_string())?;
    fs::copy(
        root().join("apple/tool/tests/images/accessibility.contract"),
        source.join("app.contract"),
    )
    .map_err(|e| e.to_string())?;
    fs::copy(root().join("apps/hello/app.json"), source.join("app.json"))
        .map_err(|e| e.to_string())?;
    Ok(source.join("app.contract"))
}

#[test]
#[ignore = "XCTest reads the mounted leaves of a hidden row from outside both publications"]
fn a_hidden_viewless_row_keeps_its_leaves_out_of_automation() -> Result<()> {
    hourly::catalogue(true)?;
    let tests = root().join("apple/tool/tests");
    let fixture = tests.join("accessibility");
    let temp = root()
        .join("target/hidden-row-xctest")
        .join(std::process::id().to_string());
    let project = temp.join("Observe.xcodeproj");
    let scheme = "xcshareddata/xcschemes/Observe.xcscheme";
    fs::create_dir_all(project.join(scheme).parent().unwrap()).map_err(|e| e.to_string())?;
    let template = tests.join("dialog_access/Observe.xcodeproj");
    for path in ["project.pbxproj", scheme] {
        fs::copy(template.join(path), project.join(path)).map_err(|e| e.to_string())?;
    }
    fs::copy(fixture.join("Observe.swift"), temp.join("Observe.swift"))
        .map_err(|e| e.to_string())?;
    let products = [true, false].map(|development| {
        build::build_app_from(
            Options {
                simulator: true,
                development,
                reference: false,
            },
            "hidden-row-access",
            &fixture.join("hidden-row.contract"),
        )
    });
    let derived = temp.join("build");
    let common = strings(&[
        "-project",
        project.to_str().unwrap(),
        "-scheme",
        "Observe",
        "-derivedDataPath",
        derived.to_str().unwrap(),
        "-jobs",
        "6",
        "-parallel-testing-enabled",
        "NO",
        "ARCHS=arm64",
        "CODE_SIGNING_ALLOWED=NO",
    ]);
    let mut command = common.clone();
    command.extend(strings(&[
        "-destination",
        "generic/platform=iOS Simulator",
        "-quiet",
        "build-for-testing",
    ]));
    run("xcodebuild", &command)?;
    let mut device =
        Simulator::named_for_automation(&format!("hidden-row-{}", std::process::id()))?;
    let [development, release] = products;
    let development = development?;
    device.install(&development)?;
    device.install(&release?)?;
    for (name, contract) in [
        ("hidden-region-access", "hidden-region.contract"),
        ("hidden-prompt-access", "hidden-prompt.contract"),
        ("self-hidden-prompt-access", "self-hidden-prompt.contract"),
    ] {
        for development in [true, false] {
            device.install(&build::build_app_from(
                Options {
                    simulator: true,
                    development,
                    reference: false,
                },
                name,
                &fixture.join(contract),
            )?)?;
        }
    }
    for (seed, resize) in [
        ("control", false),
        ("hidden-visits-retained", false),
        ("control", true),
        ("hidden-rewalks-mounted", true),
    ] {
        let path = device.documents(&development)?.join("accessibility.json");
        let _ = fs::remove_file(path);
        let mut args = vec![
            "--accessibility-suite",
            "--visibility-work",
            "--applier-seed",
            seed,
        ];
        if resize {
            args.push("--visibility-resize");
        }
        let pid = device.start(&development, &args)?;
        let result = device.tree(&development, "accessibility.json", pid);
        device.stop(pid)?;
        let result = result?;
        let failures = result["failures"]
            .as_array()
            .expect("visibility work findings");
        eprintln!(
            "hidden work {seed}, resize={resize}: {}, failures {failures:?}",
            result["steps"]
        );
        let steps = result["steps"]
            .as_array()
            .expect("visibility work readings");
        assert_eq!(steps.len(), 2, "{result}");
        for (step, retained) in steps.iter().zip([8, 64]) {
            assert_eq!(step["retained"], retained, "{result}");
            assert_eq!(step["publications"], 1, "{result}");
        }
        if resize {
            for (step, retained) in steps.iter().zip([8, 64]) {
                assert_eq!(
                    step["visits"],
                    retained * if seed == "control" { 1 } else { 2 },
                    "{result}"
                );
            }
        }
        if seed == "control" {
            assert!(failures.is_empty(), "{result}");
        } else if resize {
            assert_eq!(failures.len(), 2, "{result}");
            assert!(failures.iter().all(|failure| failure
                .as_str()
                .unwrap()
                .starts_with("combined resize and hide")));
        } else {
            assert!(
                steps[1]["reads"].as_u64().is_some_and(|reads| reads > 42),
                "{result}"
            );
            assert!(
                failures.iter().any(|failure| {
                    failure
                        .as_str()
                        .is_some_and(|text| text.starts_with("hidden work with 64 retained"))
                }),
                "{result}"
            );
        }
    }
    let mut command = common;
    command.extend(strings(&[
        "-destination",
        &format!("id={}", device.id),
        "test-without-building",
    ]));
    let report = run("xcodebuild", &command);
    let report = report?;
    for line in report.lines().filter(|line| line.contains("Test Case")) {
        eprintln!("{line}");
    }
    assert!(
        report.contains("Executed 12 tests, with 0 failures"),
        "{report}"
    );
    device.delete()
}

#[test]
#[ignore = "checks independent section disclosures in an iPad split"]
fn sidebar_sections_keep_the_selected_deck() -> Result<()> {
    let product = build::build_app_core_from(
        Options {
            simulator: true,
            development: true,
            reference: false,
        },
        "sidebar-disclosure",
        &root().join("apps/apple-list/disclosure.contract"),
    )?;
    let out = tempfile::tempdir().map_err(|e| e.to_string())?;
    let mut device = Simulator::pad(&format!("b-disclosure-{}", std::process::id()))?;
    let result = (|| -> Result<()> {
        inline_observer::install(&device.id, &product.bundle)?;
        let report = device.launch_once(
            &product,
            "accessibility.json",
            &["--accessibility-suite", "--sidebar-disclosure"],
        )?;
        eprintln!("{report}");
        assert_eq!(report["failures"], serde_json::json!([]), "{report}");
        let observe = include_str!("accessibility/SidebarDisclosure.swift")
            .replace("BUNDLE_ID", &product.identifier);
        inline_observer::observe(&device.id, out.path(), &observe, "Sidebar")?;
        Ok(())
    })();
    let deleted = device.delete();
    result?;
    deleted
}

#[test]
#[ignore = "sends hardware keys to focused controls in a release app on an iPad simulator"]
fn focused_button_keys_on_ipad() -> Result<()> {
    let product = build::build_app_core_from(
        Options {
            simulator: true,
            development: false,
            reference: false,
        },
        "button-keys",
        &root().join("apple/tool/tests/accessibility/button-keys.contract"),
    )?;
    let mut device = Simulator::pad("f3-ipad-space-activates-button")?;
    inline_observer::install(&device.id, &product.bundle)?;
    let test =
        include_str!("accessibility/ButtonKeys.swift").replace("BUNDLE_ID", &product.identifier);
    let out = tempfile::tempdir()?;
    inline_observer::observe(&device.id, out.path(), &test, "ButtonKeys")?;
    device.delete()
}

#[test]
#[ignore = "reads UIKit keyboard focus on a dedicated iPad simulator"]
fn keyboard_focus_on_ipad() -> Result<()> {
    let app = "keyboard-focus";
    let product = build::build_app_core_from(
        Options {
            simulator: true,
            development: true,
            reference: false,
        },
        app,
        &root().join("apple/tool/tests/accessibility/keyboard-focus.contract"),
    )?;
    let mut device = Simulator::pad("f4-toolbar-keys-ipad-focus")?;
    device.install(&product)?;
    let report = device.launch_once(
        &product,
        "accessibility.json",
        &["--accessibility-suite", "--keyboard-focus"],
    )?;
    device.delete()?;
    eprintln!("{report}");
    assert_eq!(report["failures"], serde_json::json!([]));
    assert_eq!(report["steps"].as_array().unwrap().len(), 65);
    assert_eq!(report["steps"][0]["focused"], "Code");
    assert_eq!(report["announcements"], serde_json::json!([]));
    Ok(())
}

// The simulator can report a nil cursor even after a direct screenChanged post.
#[test]
fn keyboard_recovery_does_not_post_to_voiceover() {
    for source in [
        include_str!("../../keyboard/ControlFocus.swift"),
        include_str!("../../keyboard/GridKeys.swift"),
        include_str!("../../keyboard/ToolbarKeys.swift"),
        include_str!("../../keyboard/ToolbarGates.swift"),
    ] {
        assert!(!source.contains("UIAccessibility"));
        assert!(!source.contains("AccessibilityNotification"));
    }
}

#[test]
#[ignore = "checks the accessibility tree and taps the same point twice in a release app"]
fn bound_visibility_keeps_space_and_passes_presses_through() -> Result<()> {
    observe_controls(
        "bound-visibility",
        "apple/tool/tests/accessibility/visibility.contract",
        false,
        include_str!("accessibility/BoundVisibility.swift"),
        "BoundVisibility",
    )
}

#[test]
#[ignore = "observes the drawer in a stamped development app"]
fn bound_visibility_on_the_resident_host() -> Result<()> {
    let app = tempfile::tempdir().map_err(|error| error.to_string())?;
    let source = app.path().join("app.contract");
    fs::copy(
        root().join("apple/tool/tests/accessibility/visibility.contract"),
        &source,
    )
    .map_err(|error| error.to_string())?;
    fs::copy(
        root().join("apps/hello/app.json"),
        app.path().join("app.json"),
    )
    .map_err(|error| error.to_string())?;
    let product = build::build_resident_from("visibility", &app.path().join("stamp"), &source)?;
    observe_product(
        "resident-visibility",
        &product,
        include_str!("accessibility/BoundVisibility.swift"),
        "BoundVisibility",
    )
}
